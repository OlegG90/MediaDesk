//! Renaming files: a plan the user sees first, then applies in part or whole.
//! Whatever proposes the names, the checks here hold: a name is a plain file
//! name with the same extension, and nothing is ever written over.

use crate::busy::Write;
use crate::carry::{carry, is_stopped, remove_copied, Carried, Watch};
use crate::library::{is_unchanged, lower, modified, Entry};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::spawn_blocking;
use tokio::time::timeout;

const TIMEOUT: Duration = Duration::from_secs(120);

/// A new name for a file. Those in `beside` carry the file's name with more
/// after it, like subtitles, and are renamed along.
pub struct Wanted {
    pub entry: Entry,
    pub name: String,
    pub beside: Vec<Entry>,
}

/// One file's renames, ready to be applied.
struct Planned {
    /// The file itself, then those beside it.
    moves: Vec<(Entry, String)>,
    conflict: Option<String>,
}

/// One file's renames as the window shows them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub key: String,
    pub folder: String,
    pub old_name: String,
    pub new_name: String,
    /// The new names of the files beside it.
    pub beside: Vec<String>,
    /// Why it can't be applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<String>,
}

/// What became of an applied plan.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Outcome {
    /// How many files got their new name or place, without those beside them.
    pub done: usize,
    /// What wasn't done, and why.
    pub notes: Vec<String>,
    /// The files that have another name now. Paths stay out of the window.
    #[serde(skip)]
    pub moved: Vec<Moved>,
}

/// A file's change of name or place, and the file as it was then.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
    size: u64,
    mtime: u64,
    /// The folders to make for it first, the outer ones before those in them.
    /// They go again when it is undone, if nothing else is in them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) made: Vec<PathBuf>,
}

/// The same renames the other way round.
fn back(groups: &[Vec<Moved>]) -> Vec<Vec<Moved>> {
    let back = |one: &Moved| Moved { from: one.to.clone(), to: one.from.clone(), ..one.clone() };
    groups.iter().map(|group| group.iter().map(back).collect()).collect()
}

pub struct Plan(Vec<Planned>);

impl Plan {
    /// Checks the names and leaves out files that have theirs already. Looks at
    /// the disk, so it may block.
    pub fn new(mut wanted: Vec<Wanted>) -> Self {
        // One source may lie inside another: the same file is then there twice.
        let mut seen = HashSet::new();
        wanted.retain(|one| seen.insert(lower(&one.entry.path)));
        let mut all: Vec<Planned> = wanted.into_iter().filter_map(planned).collect();
        let mut targets: HashMap<String, usize> = HashMap::new();
        for (entry, name) in all.iter().flat_map(|one| &one.moves) {
            *targets.entry(lower(&entry.path.with_file_name(name))).or_default() += 1;
        }
        for one in &mut all {
            let twice = |(entry, name): &&(Entry, String)| targets[&lower(&entry.path.with_file_name(name))] > 1;
            if one.conflict.is_none() {
                one.conflict = one.moves.iter().find(twice).map(|(_, name)| format!("two files would be {name}"));
            }
        }
        Plan(all)
    }

    /// The plan for the window, without paths.
    pub fn changes(&self) -> Vec<Change> {
        let change = |one: &Planned| {
            let (entry, name) = &one.moves[0];
            Change {
                key: entry.key.clone(),
                folder: entry.folder.clone(),
                old_name: entry.name.clone(),
                new_name: name.clone(),
                beside: one.moves[1..].iter().map(|(_, name)| name.clone()).collect(),
                conflict: one.conflict.clone(),
            }
        };
        self.0.iter().map(change).collect()
    }

    /// Renames the files with these keys, except those in conflict. A file that
    /// changed since the plan was made is left alone, and so are all of a
    /// video's files when one of them can't be renamed. With a `log` the last
    /// renames can be undone; without its record nothing is renamed. Blocks
    /// until it ends.
    pub fn apply(&self, keys: &[String], log: Option<&UndoLog>) -> Result<Outcome, String> {
        let chosen = self.0.iter().filter(|one| one.conflict.is_none() && keys.contains(&one.moves[0].0.key));
        let groups: Vec<Vec<Moved>> = chosen.map(Planned::moved).collect();
        match log {
            Some(log) => log.record(groups, SILENT),
            None => Ok(run(groups, Way::Forth, SILENT).0),
        }
    }
}

impl Planned {
    fn moved(&self) -> Vec<Moved> {
        self.moves.iter().map(|(entry, name)| moved(entry, entry.path.with_file_name(name))).collect()
    }
}

/// The move of a file as it is now.
pub(crate) fn moved(entry: &Entry, to: PathBuf) -> Moved {
    Moved { from: entry.path.clone(), to, size: entry.size, mtime: entry.mtime, made: Vec::new() }
}

/// For renames, which take no time.
const SILENT: Watch = &|_, _, _| true;

/// What is done with the files.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// They go to new places, for which folders may be made.
    Forth,
    /// So they do, and stay at their old ones too.
    Copy,
    /// They go back, and then so do the folders made for them.
    Back,
}

/// Moves each group, all of it or none. Returns the groups done as well, as
/// the files are now, and those that failed for a reason that may pass. Once the user stops it, the
/// rest are left where they are.
fn run(groups: Vec<Vec<Moved>>, way: Way, watch: Watch) -> (Outcome, Vec<Vec<Moved>>, Vec<Vec<Moved>>) {
    let (mut outcome, mut done, mut later) = (Outcome::default(), Vec::new(), Vec::new());
    let mut groups = groups.into_iter();
    while let Some(group) = groups.next() {
        // A rename is over before it could be stopped: that is asked here.
        let goes_on = group.first().is_none_or(|one| watch(&one.from, 0, one.size));
        let moved = if goes_on { move_together(&group, way, watch) } else { Err(Failure::stopped()) };
        // What couldn't be put back is where it was to go, and can be undone.
        let (mut group, stuck) = (group, moved.as_ref().err().map(|failure| failure.stuck.clone()).unwrap_or_default());
        if !stuck.is_empty() {
            group.retain(|one| !stuck.iter().any(|other| other.to == one.to));
            outcome.moved.extend(stuck.iter().cloned());
            done.push(stuck);
        }
        match moved {
            Ok((moved, notes)) => {
                outcome.notes.extend(notes);
                outcome.done += 1;
                outcome.moved.extend(moved.iter().cloned());
                done.push(moved);
            }
            Err(failure) if failure.stopped => {
                later.push(group);
                later.extend(groups.by_ref());
                outcome.notes.push(match later.len() {
                    1 => "stopped: 1 file was left where it is".into(),
                    left => format!("stopped: {left} files were left where they are"),
                });
            }
            Err(failure) => {
                outcome.notes.push(failure.why);
                if failure.may_pass {
                    later.push(group);
                }
            }
        }
    }
    (outcome, done, later)
}

/// How many applies can be undone, one after another.
const KEPT: usize = 50;

/// The renames and moves applied, the last one at the end: each a list of files
/// with those beside them.
#[derive(Default, Serialize, Deserialize)]
struct Applied(Vec<Vec<Vec<Moved>>>);

/// What was renamed or moved, kept in a file so that it can be undone.
pub struct UndoLog {
    store: Store<Applied>,
    /// Held while files get other names: the record and the files change together.
    turn: Mutex<()>,
}

impl UndoLog {
    pub fn load(path: PathBuf) -> Self {
        UndoLog { store: Store::load(path), turn: Mutex::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.last().is_none()
    }

    /// What would be undone, such as "Film.mkv and 2 more".
    pub fn last(&self) -> Option<String> {
        self.store.read(|applied| {
            let last = applied.0.last()?;
            let name = file_name(&last.first()?.first()?.to);
            Some(if last.len() > 1 { format!("{name} and {} more", last.len() - 1) } else { name })
        })
    }

    /// Moves the files and keeps the moves done. They are written down before
    /// the first one too, for a process that ends in the middle.
    pub(crate) fn record(&self, groups: Vec<Vec<Moved>>, watch: Watch) -> Result<Outcome, String> {
        let _turn = self.turn.lock().unwrap();
        self.store.update(|applied| applied.0.push(groups.clone()));
        if let Err(e) = self.store.save() {
            self.store.update(|applied| applied.0.pop());
            return Err(format!("nothing was done: the record for undoing it can't be written: {e}"));
        }
        let (mut outcome, done, _) = run(groups, Way::Forth, watch);
        self.settle(done, &mut outcome);
        Ok(outcome)
    }

    /// Copies the files. There is nothing to undo: the old ones stay.
    pub(crate) fn copy(&self, groups: Vec<Vec<Moved>>, watch: Watch) -> Outcome {
        let _turn = self.turn.lock().unwrap();
        run(groups, Way::Copy, watch).0
    }

    /// Gives the files of the last apply their old names and places back. One
    /// that changed, is gone or has its old name taken is left alone for good;
    /// one that is in use or whose disk or share is away can be tried again.
    /// Blocks until it ends.
    pub fn undo_last(&self, watch: Watch) -> Result<Outcome, String> {
        let _turn = self.turn.lock().unwrap();
        let last = self.store.read(|applied| applied.0.last().cloned()).ok_or("there is nothing to undo")?;
        let (mut outcome, _, later) = run(back(&last), Way::Back, watch);
        self.settle(back(&later), &mut outcome);
        Ok(outcome)
    }

    /// Puts `left` in place of the last apply; with nothing left it goes.
    fn settle(&self, left: Vec<Vec<Moved>>, outcome: &mut Outcome) {
        self.store.update(|Applied(applied)| {
            applied.pop();
            if !left.is_empty() {
                applied.push(left);
            }
            applied.drain(..applied.len().saturating_sub(KEPT));
        });
        if let Err(e) = self.store.save() {
            outcome.notes.push(format!("the record for undoing can't be written: {e}"));
        }
    }
}

/// A file there is no name for.
#[derive(Clone, Serialize)]
pub struct Skipped {
    pub name: String,
    pub why: String,
}

/// A plan as the window shows it before anything is written.
#[derive(Clone, Serialize)]
pub struct Preview {
    pub id: u64,
    pub changes: Vec<Change>,
    pub skipped: Vec<Skipped>,
    /// How many files are named so already.
    pub unchanged: usize,
}

/// The last plan shown, kept for when the window says to apply it.
#[derive(Default)]
pub struct LastPlan(Mutex<Last>);

#[derive(Default)]
struct Last {
    /// The number of the last preview asked for.
    asked: u64,
    plan: Option<Plan>,
}

impl LastPlan {
    /// Makes a plan on a background thread and keeps it in place of the one
    /// before. `wanted` says the names, and the files that get none.
    pub async fn preview(
        &self,
        wanted: impl FnOnce() -> (Vec<Wanted>, Vec<Skipped>) + Send + 'static,
    ) -> Result<Preview, String> {
        let id = self.ask();
        let make = spawn_blocking(move || {
            let (wanted, skipped) = wanted();
            let named = wanted.len();
            (Plan::new(wanted), skipped, named)
        });
        let (plan, skipped, named) = match timeout(TIMEOUT, make).await {
            Ok(Ok(made)) => made,
            Ok(Err(_)) => return Err("the preview crashed".into()),
            Err(_) => return Err("the preview timed out".into()),
        };
        let changes = plan.changes();
        self.keep(id, plan);
        Ok(Preview { id, unchanged: named - changes.len(), changes, skipped })
    }

    /// Applies the plan of the preview `id` to the files with these keys; a
    /// plan is applied once. The folders are to be scanned again afterwards,
    /// also when it fails: some files may have their new names.
    pub async fn apply(&self, id: u64, keys: Vec<String>, log: Option<Arc<UndoLog>>) -> Result<Outcome, String> {
        let plan = self.take(id)?;
        write(move || plan.apply(&keys, log.as_deref())).await
    }

    /// Counts a new preview, which makes the one before out of date.
    fn ask(&self) -> u64 {
        let mut last = self.0.lock().unwrap();
        last.asked += 1;
        last.plan = None;
        last.asked
    }

    /// Keeps the plan, unless another was asked for in the meantime.
    fn keep(&self, id: u64, plan: Plan) {
        let mut last = self.0.lock().unwrap();
        if last.asked == id {
            last.plan = Some(plan);
        }
    }

    fn take(&self, id: u64) -> Result<Plan, String> {
        let mut last = self.0.lock().unwrap();
        let plan = if last.asked == id { last.plan.take() } else { None };
        plan.ok_or_else(|| "the preview is out of date".into())
    }
}

/// Undoes the last apply on a background thread, however long it takes: files
/// may have to be copied back.
pub async fn undo_last(
    log: Arc<UndoLog>,
    watch: impl Fn(&Path, u64, u64) -> bool + Send + 'static,
) -> Result<Outcome, String> {
    let work = spawn_blocking(move || {
        let _write = Write::start();
        log.undo_last(&watch)
    });
    work.await.unwrap_or_else(|_| Err("the undo crashed".into()))
}

/// Runs renames where they may block; the app stays open until they end.
async fn write(work: impl FnOnce() -> Result<Outcome, String> + Send + 'static) -> Result<Outcome, String> {
    let work = spawn_blocking(move || {
        let _write = Write::start();
        work()
    });
    match timeout(TIMEOUT, work).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(_)) => Err("the rename crashed".into()),
        Err(_) => Err("the rename takes long and goes on by itself".into()),
    }
}

/// One file's renames with the first reason against them, or `None` when
/// nothing would change.
fn planned(Wanted { entry, name, beside }: Wanted) -> Option<Planned> {
    if name == entry.name {
        return None;
    }
    let (old_stem, new_stem) = (stem(&entry.name).len(), stem(&name).to_string());
    let checked = check(&name).and_then(|()| match extension(&name) == extension(&entry.name) {
        true => Ok(()),
        false => Err("the extension would change".into()),
    });
    let mut moves = vec![(entry, name)];
    for other in beside {
        // A stem is no longer than the name it begins.
        let rest = other.name.get(old_stem..).unwrap_or_default().to_string();
        moves.push((other, format!("{new_stem}{rest}")));
    }
    // The scan may be old; what counts is the file the user sees renamed.
    let read = moves.iter_mut().try_for_each(|(entry, _)| look_at(entry));
    let conflict = checked.and(read).err().or_else(|| {
        let taken = moves.iter().find(|(entry, name)| is_taken(&entry.path, &entry.path.with_file_name(name)));
        taken.map(|(_, name)| format!("{name} is there already"))
    });
    Some(Planned { moves, conflict })
}

/// Reads the file's present size and time.
pub(crate) fn look_at(entry: &mut Entry) -> Result<(), String> {
    let meta = entry.path.symlink_metadata().map_err(|e| format!("{}: {e}", entry.name))?;
    (entry.size, entry.mtime) = (meta.len(), modified(&meta));
    Ok(())
}

/// Whether another file than `from` is at `to`.
pub(crate) fn is_taken(from: &Path, to: &Path) -> bool {
    // Windows takes a name in other capitals for the same file.
    lower(from) != lower(to) && to.symlink_metadata().is_ok()
}

#[derive(Default)]
struct Failure {
    why: String,
    /// The same move may work later: the file is in use, or its disk is away.
    may_pass: bool,
    /// The user stopped it.
    stopped: bool,
    /// The files that are at their new places all the same.
    stuck: Vec<Moved>,
}

impl Failure {
    fn stopped() -> Self {
        Failure { stopped: true, ..Failure::default() }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Whether the disk or share the path is on can't be reached. A folder that is
/// missing on one that can is gone for good.
fn is_away(path: &Path) -> bool {
    !path.ancestors().last().is_some_and(Path::exists)
}

/// The folder and those above it that aren't there, the outer ones first.
fn missing(folder: &Path) -> Vec<PathBuf> {
    let mut missing: Vec<PathBuf> = folder.ancestors().take_while(|folder| !folder.is_dir()).map(Path::to_path_buf).collect();
    missing.reverse();
    missing
}

/// Makes the folders, those that aren't there yet.
fn make_folders(folders: &[PathBuf]) -> Result<(), Failure> {
    for folder in folders {
        match std::fs::create_dir(folder) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                remove_empty(folders);
                let why = format!("the folder {} can't be made: {e}", file_name(folder));
                return Err(Failure { why, may_pass: true, ..Failure::default() });
            }
            _ => {}
        }
    }
    Ok(())
}

/// Moves a file and those beside it, all or none: a subtitle left behind would
/// no longer be found by its name. Returns the files as they are at their new
/// places, and what is still to be said.
fn move_together(moves: &[Moved], way: Way, watch: Watch) -> Result<(Vec<Moved>, Vec<String>), Failure> {
    let failure = |one: &Moved, e: &io::Error| Failure {
        why: format!("{}: {e}", file_name(&one.from)),
        // Windows says so of a file that is gone and of a share that is away.
        may_pass: e.kind() != io::ErrorKind::NotFound || is_away(&one.from) || is_away(&one.to),
        stopped: is_stopped(e),
        stuck: Vec::new(),
    };
    for one in moves {
        if !is_unchanged(&one.from, one.size, one.mtime).map_err(|e| failure(one, &e))? {
            let why = format!("{}: left alone, it has changed in the meantime", file_name(&one.from));
            return Err(Failure { why, ..Failure::default() });
        }
    }
    let made: Vec<PathBuf> = moves.iter().flat_map(|one| one.made.clone()).collect();
    let folders = match way {
        // The old folder may have been deleted since.
        Way::Back => moves.iter().filter_map(|one| one.to.parent()).flat_map(missing).collect(),
        Way::Forth | Way::Copy => made.clone(),
    };
    make_folders(&folders)?;
    let mut carried = Vec::new();
    for one in moves {
        let e = match carry(&one.from, &one.to, way == Way::Copy, watch) {
            Ok(how) => {
                carried.push((how, arrived(one)));
                continue;
            }
            Err(e) => e,
        };
        let mut failure = failure(one, &e);
        if e.kind() == io::ErrorKind::AlreadyExists {
            failure.why = format!("{}: left alone, {} is there already", file_name(&one.from), file_name(&one.to));
            failure.may_pass = false;
        }
        for (how, one) in carried {
            let undone = match how {
                Carried::Moved => move_file(&one.to, &one.from),
                Carried::Copied => remove_copied(&one.to, one.size, one.mtime),
            };
            if let Err(e) = undone {
                failure.why.push_str(&format!("; {} could not be put back: {e}", file_name(&one.to)));
                if how == Carried::Moved {
                    failure.stuck.push(one);
                }
            }
        }
        remove_empty(&folders);
        return Err(failure);
    }
    let mut notes = Vec::new();
    // Only now that all of them are there.
    for (one, (how, there)) in moves.iter().zip(&carried) {
        if *how == Carried::Moved || way == Way::Copy {
            continue;
        }
        let removed = match there.size == one.size && there.to.metadata().is_ok_and(|meta| meta.len() == one.size) {
            true => remove_copied(&one.from, one.size, one.mtime),
            false => Err(io::Error::other("the new one isn't complete")),
        };
        if let Err(e) = removed {
            notes.push(format!("{} is at its new place, but the old file is still there too: {e}", file_name(&one.from)));
        }
    }
    if way == Way::Back {
        remove_empty(&made);
    }
    Ok((carried.into_iter().map(|(_, one)| one).collect(), notes))
}

/// The move with the size and time the file has at its new place: not every
/// disk keeps times to the second.
fn arrived(one: &Moved) -> Moved {
    let mut one = one.clone();
    if let Ok(meta) = one.to.symlink_metadata() {
        (one.size, one.mtime) = (meta.len(), modified(&meta));
    }
    one
}

/// Removes those of the folders that have nothing in them, the inner ones first.
fn remove_empty(folders: &[PathBuf]) {
    for folder in folders.iter().rev() {
        // Windows removes no folder that has something in it.
        let _ = std::fs::remove_dir(folder);
    }
}

/// Why Windows wouldn't take the name, or would read it as something else.
pub fn check(name: &str) -> Result<(), String> {
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    if let Some(c) = name.chars().find(|c| c.is_control() || r#"/\:*?"<>|"#.contains(*c)) {
        return Err(format!("a file name can't have {c:?}"));
    }
    if stem(name).trim().is_empty() || name.starts_with(' ') || name.ends_with(['.', ' ']) {
        return Err("a file name can't be empty, begin with a space or end with a space or a dot".into());
    }
    let device = name.split('.').next().unwrap_or_default().trim().to_uppercase();
    let is_port = ["COM", "LPT"].iter().any(|port| {
        device.strip_prefix(port).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| "0123456789¹²³".contains(c)))
    });
    if is_port || RESERVED.contains(&device.as_str()) {
        return Err(format!("Windows keeps the name {device} for itself"));
    }
    if name.encode_utf16().count() > 255 {
        return Err("the name is too long".into());
    }
    Ok(())
}

/// The name without its extension.
pub fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// What follows the last dot, if there is one.
fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, extension)| extension)
}

/// Moves a file, and fails when there is something at `to`:
/// `std::fs::rename` would replace it.
#[cfg(windows)]
pub(crate) fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated UTF-16 strings that outlive the call.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// The path as Windows' own functions take it.
#[cfg(windows)]
pub(crate) fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    verbatim(path).as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(not(windows))]
pub(crate) fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    // A link fails when the name is taken, unlike a rename.
    std::fs::hard_link(from, to)?;
    std::fs::remove_file(from)
}

/// The path in the form that may be longer than 260 characters.
#[cfg(windows)]
fn verbatim(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let text = path.to_string_lossy();
    if text.starts_with(r"\\?\") || path.to_str().is_none() {
        return path;
    }
    match text.strip_prefix(r"\\") {
        Some(share) => format!(r"\\?\UNC\{share}").into(),
        None => format!(r"\\?\{text}").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{scan_source, Source};
    use std::fs;

    /// The files as a scan finds them, each with its own name as content.
    fn files(dir: &Path, names: &[&str]) -> Vec<Entry> {
        for name in names {
            fs::write(dir.join(name), name).unwrap();
        }
        let source = Source { id: "s1".into(), path: dir.to_path_buf(), ..Source::default() };
        let (_, found) = scan_source(&source);
        names.iter().map(|name| found.iter().find(|e| e.name == *name).unwrap().clone()).collect()
    }

    fn wanted(entry: &Entry, name: &str) -> Wanted {
        Wanted { entry: entry.clone(), name: name.into(), beside: vec![] }
    }

    /// Applies all of the plan; how many were done, and how many notes.
    fn apply(plan: &Plan) -> (usize, usize) {
        let outcome = plan.apply(&keys(plan), None).unwrap();
        (outcome.done, outcome.notes.len())
    }

    fn keys(plan: &Plan) -> Vec<String> {
        plan.changes().into_iter().map(|change| change.key).collect()
    }

    #[test]
    fn renames_a_file_with_those_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "A.ukr.srt"]);
        let plan = Plan::new(vec![Wanted { entry: found[0].clone(), name: "B.(2010).mkv".into(), beside: vec![found[1].clone()] }]);
        assert_eq!(plan.changes()[0].beside, ["B.(2010).ukr.srt"]);
        assert!(plan.apply(&[], None).unwrap().done == 0 && dir.path().join("a.mkv").exists());
        assert_eq!(apply(&plan), (1, 0));
        assert_eq!(fs::read(dir.path().join("B.(2010).mkv")).unwrap(), b"a.mkv");
        assert_eq!(fs::read(dir.path().join("B.(2010).ukr.srt")).unwrap(), b"A.ukr.srt");
    }

    #[test]
    fn never_writes_over_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "b.mkv", "c.mkv"]);
        let plan = Plan::new(vec![wanted(&found[0], "B.mkv"), wanted(&found[1], "new.mkv"), wanted(&found[2], "NEW.mkv")]);
        assert!(plan.changes().iter().all(|change| change.conflict.is_some()));
        assert_eq!(apply(&plan), (0, 0));

        // Taken only after the plan was made.
        let plan = Plan::new(vec![wanted(&found[0], "late.mkv")]);
        fs::write(dir.path().join("late.mkv"), b"late").unwrap();
        assert_eq!(apply(&plan), (0, 1));
        assert_eq!(fs::read(dir.path().join("late.mkv")).unwrap(), b"late");
        assert_eq!(fs::read(dir.path().join("a.mkv")).unwrap(), b"a.mkv");
    }

    #[test]
    fn leaves_a_changed_file_and_those_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "a.srt"]);
        let plan = Plan::new(vec![Wanted { entry: found[0].clone(), name: "b.mkv".into(), beside: vec![found[1].clone()] }]);
        fs::write(dir.path().join("a.mkv"), b"longer than before").unwrap();
        assert_eq!(apply(&plan), (0, 1));
        assert!(dir.path().join("a.mkv").exists() && dir.path().join("a.srt").exists());
    }

    #[test]
    fn renames_all_of_a_videos_files_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "a.en.srt", "a.uk.srt"]);
        let plan = Plan::new(vec![Wanted { entry: found[0].clone(), name: "b.mkv".into(), beside: found[1..].to_vec() }]);
        fs::write(dir.path().join("b.uk.srt"), b"late").unwrap();
        assert_eq!(apply(&plan), (0, 1));
        assert!(["a.mkv", "a.en.srt", "a.uk.srt"].iter().all(|name| dir.path().join(name).exists()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
    }

    #[test]
    fn takes_a_file_written_since_the_scan_and_one_listed_twice() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv"]);
        fs::write(dir.path().join("a.mkv"), b"new tags").unwrap();
        let again = Entry { key: "s2:a.mkv".into(), ..found[0].clone() };
        let plan = Plan::new(vec![wanted(&found[0], "b.mkv"), wanted(&again, "b.mkv")]);
        assert_eq!(plan.changes().len(), 1);
        assert_eq!(apply(&plan), (1, 0));
    }

    #[test]
    fn changes_the_capitals_and_skips_what_is_named_already() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["film.mkv", "done.mkv"]);
        let plan = Plan::new(vec![wanted(&found[0], "Film.mkv"), wanted(&found[1], "done.mkv")]);
        assert_eq!(plan.changes().len(), 1);
        assert_eq!(apply(&plan), (1, 0));
        assert!(fs::read_dir(dir.path()).unwrap().any(|f| f.unwrap().file_name() == "Film.mkv"));
    }

    #[test]
    fn takes_only_plain_names() {
        for name in ["a/b.mkv", r"..\a.mkv", "a:b.mkv", "a\0.mkv", "NUL.mkv", "com1.x.mkv", ".mkv", " a.mkv", "a.mkv.", "a.mkv "] {
            assert!(check(name).is_err(), "{name:?}");
        }
        assert!(check(&format!("{}.mkv", "a".repeat(252))).is_err());
        for name in ["Condor.S01E01.[What Loneliness].mkv", "Com.(2010).mkv", "Фільм.(2024).mkv"] {
            assert_eq!(check(name), Ok(()));
        }
    }

    #[test]
    fn keeps_the_extension() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv"]);
        assert!(Plan::new(vec![wanted(&found[0], "a.exe")]).changes()[0].conflict.is_some());
    }

    #[cfg(windows)]
    #[test]
    fn renames_past_260_characters() {
        let dir = tempfile::tempdir().unwrap();
        let deep = dir.path().join("d".repeat(120)).join("e".repeat(120));
        fs::create_dir_all(&deep).unwrap();
        let found = files(&deep, &["a.mkv"]);
        let name = format!("{}.mkv", "b".repeat(100));
        let plan = Plan::new(vec![wanted(&found[0], &name)]);
        assert_eq!(apply(&plan), (1, 0));
        assert!(deep.join(name).exists());
    }

    #[test]
    fn undoes_the_last_apply_also_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let log = || UndoLog::load(state.path().join("undo.json"));
        let found = files(dir.path(), &["a.mkv", "a.srt", "b.mkv", "c.mkv"]);
        let beside = Wanted { entry: found[0].clone(), name: "A1.mkv".into(), beside: vec![found[1].clone()] };
        let plan = Plan::new(vec![beside, wanted(&found[2], "B1.mkv")]);
        assert_eq!(plan.apply(&keys(&plan), Some(&log())).unwrap().moved.len(), 3);
        let plan = Plan::new(vec![wanted(&found[3], "C1.mkv")]);
        plan.apply(&keys(&plan), Some(&log())).unwrap();

        let log = log();
        assert_eq!(log.undo_last(SILENT).unwrap().done, 1);
        assert!(dir.path().join("c.mkv").exists() && dir.path().join("A1.mkv").exists());
        // Changed since: it keeps its new name, and the rest go back.
        fs::write(dir.path().join("B1.mkv"), b"changed since").unwrap();
        let outcome = log.undo_last(SILENT).unwrap();
        assert_eq!((outcome.done, outcome.notes.len()), (1, 1));
        assert!(["a.mkv", "a.srt", "B1.mkv"].iter().all(|name| dir.path().join(name).exists()));
        assert!(log.is_empty() && log.undo_last(SILENT).is_err());
    }

    #[test]
    fn undo_never_writes_over_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let log = UndoLog::load(dir.path().join("undo.json"));
        let found = files(dir.path(), &["a.mkv"]);
        let plan = Plan::new(vec![wanted(&found[0], "b.mkv")]);
        plan.apply(&keys(&plan), Some(&log)).unwrap();
        fs::write(dir.path().join("a.mkv"), b"another").unwrap();
        assert_eq!(log.undo_last(SILENT).unwrap().done, 0);
        assert_eq!(fs::read(dir.path().join("a.mkv")).unwrap(), b"another");
        // It doesn't stand in the way of the applies before it.
        assert!(log.is_empty());
    }

    #[test]
    fn undo_waits_only_for_a_disk_that_is_away() {
        let dir = tempfile::tempdir().unwrap();
        let log = UndoLog::load(dir.path().join("undo.json"));
        let found = files(dir.path(), &["a.mkv"]);
        let free = ('D'..='Z').map(|letter| PathBuf::from(format!("{letter}:\\"))).find(|disk| !disk.exists()).unwrap();
        let Entry { path, size, mtime, .. } = &found[0];
        let from_away = Moved { from: free.join("old/a.mkv"), to: path.clone(), size: *size, mtime: *mtime, made: vec![] };
        log.store.update(|applied| applied.0.push(vec![vec![from_away]]));
        assert_eq!(log.undo_last(SILENT).unwrap().done, 0);
        assert!(path.exists() && !log.is_empty());

        // A file deleted with its folder is gone: it isn't in the way of the rest.
        let gone = Moved { from: path.clone(), to: dir.path().join("gone/a.mkv"), size: 1, mtime: 1, made: vec![] };
        log.store.update(|applied| applied.0 = vec![vec![vec![gone]]]);
        assert_eq!(log.undo_last(SILENT).unwrap().done, 0);
        assert!(log.is_empty());
    }

    #[test]
    fn renames_nothing_it_could_not_undo() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "x.srt"]);
        // A folder can't be made where a file is.
        let log = UndoLog::load(dir.path().join("x.srt").join("undo.json"));
        let plan = Plan::new(vec![wanted(&found[0], "b.mkv")]);
        assert!(plan.apply(&keys(&plan), Some(&log)).is_err());
        assert!(dir.path().join("a.mkv").exists() && log.is_empty());
    }

    #[test]
    fn a_plan_is_applied_once_and_only_the_last() {
        let last = LastPlan::default();
        let (first, second) = (last.ask(), last.ask());
        last.keep(second, Plan::new(vec![]));
        // The answer to an earlier question comes late.
        last.keep(first, Plan::new(vec![]));
        assert!(last.take(first).is_err());
        assert!(last.take(second).is_ok());
        assert!(last.take(second).is_err());
    }
}
