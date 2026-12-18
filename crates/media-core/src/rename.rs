//! Renaming files: a plan the user sees first, then applies in part or whole.
//! Whatever proposes the names, the checks here hold: a name is a plain file
//! name with the same extension, and nothing is ever written over.

use crate::busy::Write;
use crate::library::{lower, modified, Entry};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;
use std::sync::Mutex;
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
    /// How many files got their new name, without those beside them.
    pub done: usize,
    /// What wasn't done, and why.
    pub notes: Vec<String>,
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
    /// video's files when one of them can't be renamed. Blocks until it ends.
    pub fn apply(&self, keys: &[String]) -> Outcome {
        let mut outcome = Outcome::default();
        for one in self.0.iter().filter(|one| one.conflict.is_none() && keys.contains(&one.moves[0].0.key)) {
            match rename_together(&one.moves) {
                Ok(()) => outcome.done += 1,
                Err(why) => outcome.notes.push(why),
            }
        }
        outcome
    }
}

/// A file there is no name for.
#[derive(Serialize)]
pub struct Skipped {
    pub name: String,
    pub why: String,
}

/// A plan as the window shows it before anything is written.
#[derive(Serialize)]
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
    pub async fn apply(&self, id: u64, keys: Vec<String>) -> Result<Outcome, String> {
        let plan = self.take(id)?;
        let apply = spawn_blocking(move || {
            let _write = Write::start();
            plan.apply(&keys)
        });
        match timeout(TIMEOUT, apply).await {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(_)) => Err("the rename crashed".into()),
            Err(_) => Err("the rename takes long and goes on by itself".into()),
        }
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
    let read = moves.iter_mut().try_for_each(|(entry, _)| {
        let meta = entry.path.symlink_metadata().map_err(|e| format!("{}: {e}", entry.name))?;
        (entry.size, entry.mtime) = (meta.len(), modified(&meta));
        Ok(())
    });
    let conflict = checked.and(read).err().or_else(|| {
        let taken = moves.iter().find(|(entry, name)| is_taken(&entry.path, &entry.path.with_file_name(name)));
        taken.map(|(_, name)| format!("{name} is there already"))
    });
    Some(Planned { moves, conflict })
}

/// Whether another file than `from` is at `to`.
fn is_taken(from: &Path, to: &Path) -> bool {
    // Windows takes a name in other capitals for the same file.
    lower(from) != lower(to) && to.symlink_metadata().is_ok()
}

/// Renames a file and those beside it, all or none: a subtitle left behind
/// would no longer be found by its name.
fn rename_together(moves: &[(Entry, String)]) -> Result<(), String> {
    for (entry, _) in moves {
        let meta = entry.path.symlink_metadata().map_err(|e| format!("{}: {e}", entry.name))?;
        if meta.len() != entry.size || modified(&meta) != entry.mtime {
            return Err(format!("{}: left alone, it has changed since the preview", entry.name));
        }
    }
    for (done, (entry, name)) in moves.iter().enumerate() {
        let Err(e) = move_file(&entry.path, &entry.path.with_file_name(name)) else { continue };
        let mut why = match e.kind() {
            io::ErrorKind::AlreadyExists => format!("{}: left alone, {name} is there already", entry.name),
            _ => format!("{}: {e}", entry.name),
        };
        for (entry, name) in &moves[..done] {
            if let Err(e) = move_file(&entry.path.with_file_name(name), &entry.path) {
                why.push_str(&format!("; {name} could not get its old name back: {e}"));
            }
        }
        return Err(why);
    }
    Ok(())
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
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let wide = |path: &Path| -> Vec<u16> { verbatim(path).as_os_str().encode_wide().chain([0]).collect() };
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated UTF-16 strings that outlive the call.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(not(windows))]
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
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
    use crate::library::{scan_source, Source, Status};
    use crate::media::MediaType;
    use std::fs;

    /// The files as a scan finds them, each with its own name as content.
    fn files(dir: &Path, names: &[&str]) -> Vec<Entry> {
        for name in names {
            fs::write(dir.join(name), name).unwrap();
        }
        let source = Source { id: "s1".into(), path: dir.to_path_buf(), status: Status::unknown() };
        let (_, found) = scan_source(&source, MediaType::Video);
        names.iter().map(|name| found.iter().find(|e| e.name == *name).unwrap().clone()).collect()
    }

    fn wanted(entry: &Entry, name: &str) -> Wanted {
        Wanted { entry: entry.clone(), name: name.into(), beside: vec![] }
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
        assert!(plan.apply(&[]).done == 0 && dir.path().join("a.mkv").exists());
        assert_eq!(plan.apply(&keys(&plan)), Outcome { done: 1, notes: vec![] });
        assert_eq!(fs::read(dir.path().join("B.(2010).mkv")).unwrap(), b"a.mkv");
        assert_eq!(fs::read(dir.path().join("B.(2010).ukr.srt")).unwrap(), b"A.ukr.srt");
    }

    #[test]
    fn never_writes_over_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "b.mkv", "c.mkv"]);
        let plan = Plan::new(vec![wanted(&found[0], "B.mkv"), wanted(&found[1], "new.mkv"), wanted(&found[2], "NEW.mkv")]);
        assert!(plan.changes().iter().all(|change| change.conflict.is_some()));
        assert_eq!(plan.apply(&keys(&plan)), Outcome::default());

        // Taken only after the plan was made.
        let plan = Plan::new(vec![wanted(&found[0], "late.mkv")]);
        fs::write(dir.path().join("late.mkv"), b"late").unwrap();
        let outcome = plan.apply(&keys(&plan));
        assert_eq!((outcome.done, outcome.notes.len()), (0, 1));
        assert_eq!(fs::read(dir.path().join("late.mkv")).unwrap(), b"late");
        assert_eq!(fs::read(dir.path().join("a.mkv")).unwrap(), b"a.mkv");
    }

    #[test]
    fn leaves_a_changed_file_and_those_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "a.srt"]);
        let plan = Plan::new(vec![Wanted { entry: found[0].clone(), name: "b.mkv".into(), beside: vec![found[1].clone()] }]);
        fs::write(dir.path().join("a.mkv"), b"longer than before").unwrap();
        assert_eq!(plan.apply(&keys(&plan)).notes.len(), 1);
        assert!(dir.path().join("a.mkv").exists() && dir.path().join("a.srt").exists());
    }

    #[test]
    fn renames_all_of_a_videos_files_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["a.mkv", "a.en.srt", "a.uk.srt"]);
        let plan = Plan::new(vec![Wanted { entry: found[0].clone(), name: "b.mkv".into(), beside: found[1..].to_vec() }]);
        fs::write(dir.path().join("b.uk.srt"), b"late").unwrap();
        let outcome = plan.apply(&keys(&plan));
        assert_eq!((outcome.done, outcome.notes.len()), (0, 1));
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
        assert_eq!(plan.apply(&keys(&plan)), Outcome { done: 1, notes: vec![] });
    }

    #[test]
    fn changes_the_capitals_and_skips_what_is_named_already() {
        let dir = tempfile::tempdir().unwrap();
        let found = files(dir.path(), &["film.mkv", "done.mkv"]);
        let plan = Plan::new(vec![wanted(&found[0], "Film.mkv"), wanted(&found[1], "done.mkv")]);
        assert_eq!(plan.changes().len(), 1);
        assert_eq!(plan.apply(&keys(&plan)).done, 1);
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
        assert_eq!(plan.apply(&keys(&plan)), Outcome { done: 1, notes: vec![] });
        assert!(deep.join(name).exists());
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
