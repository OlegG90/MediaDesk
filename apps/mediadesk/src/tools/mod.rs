//! The tools the app has, and their runs: one file after another, while the
//! user does something else.

pub(crate) mod cmds;
mod convert;
mod edit_tracks;
mod ffmpeg;
mod matroska;

use crate::file_ops::{self, Operation};
use media_core::busy::Write;
use media_core::desk::Desk;
use media_core::library::Entry;
use media_core::scanner;
use media_core::tools::{self, Job, Tool};
use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::async_runtime::{spawn, spawn_blocking};
use tauri::{AppHandle, Manager};

/// Every tool, in the order of the menu.
pub(crate) const ALL: &[&dyn Tool] = &[&edit_tracks::EditTracks, &convert::Convert];

/// A file waiting for its tool.
pub(crate) struct Task {
    tool: &'static dyn Tool,
    file: Entry,
    options: Value,
}

impl Task {
    pub(crate) fn new(tool: &'static dyn Tool, file: Entry, options: Value) -> Self {
        Task { tool, file, options }
    }
}

/// A new file, and the one it was made from.
#[derive(Clone)]
struct Made {
    original: Entry,
    path: PathBuf,
    size: u64,
    /// The original is to stay: something was wrong with it.
    doubtful: bool,
    /// It is the original put right.
    repaired: bool,
}

/// What came of a file, or is yet to.
#[derive(Clone, Serialize)]
#[serde(rename_all = "lowercase", tag = "state")]
pub(crate) enum Fate {
    Waiting,
    Running {
        percent: u8,
        /// About how many seconds it still takes, once that can be told.
        left: Option<u64>,
    },
    /// There is a new file, of this size.
    Made { new_size: u64 },
    /// The file itself was changed.
    Edited,
    Failed,
    /// The user stopped the run before it was done.
    Stopped,
}

/// A file of the runs, as the window lists it.
#[derive(Clone, Serialize)]
pub(crate) struct Listed {
    name: String,
    size: u64,
    #[serde(flatten)]
    fate: Fate,
    /// How many seconds it took.
    took: Option<u64>,
    /// Why it failed, or what is wrong with what was made.
    why: Option<String>,
}

impl Listed {
    fn is_over(&self) -> bool {
        !matches!(self.fate, Fate::Waiting | Fate::Running { .. })
    }
}

/// The file being worked on.
struct Now {
    tool: &'static dyn Tool,
    /// Its place among the files.
    at: usize,
    started: Instant,
    job: Arc<Job>,
}

/// The runs since the last time there were none, and what came of them.
#[derive(Default)]
struct State {
    /// Each with its place among the files.
    waiting: VecDeque<(usize, Task)>,
    now: Option<Now>,
    /// Someone works through the list.
    busy: bool,
    /// Every file of the runs, in the order they are worked on.
    files: Vec<Listed>,
    made: Vec<Made>,
    stopped: bool,
}

#[derive(Default)]
pub(crate) struct Runs(Mutex<State>);

/// What the window shows of the runs.
#[derive(Serialize)]
#[serde(rename_all = "lowercase", tag = "state")]
pub(crate) enum Progress {
    Idle,
    Running {
        doing: &'static str,
        name: String,
        /// Which file it is, from one, and of how many.
        at: usize,
        total: usize,
        /// How much of all the files is done, by their size.
        percent: u8,
        /// About how many seconds all of it still takes, once that can be told.
        left: Option<u64>,
        files: Vec<Listed>,
    },
    Over(Report),
}

#[derive(Serialize)]
pub(crate) struct Report {
    /// The names of the new files.
    made: Vec<String>,
    /// The names of the files that were changed themselves.
    edited: Vec<String>,
    /// All the new files are repaired ones.
    repaired: bool,
    /// What the originals take beyond the new files.
    saved: u64,
    /// What wasn't done, and why.
    notes: Vec<String>,
    stopped: bool,
    /// How many originals can be replaced by their new files.
    replaceable: usize,
    files: Vec<Listed>,
}

impl Runs {
    /// Adds the files to those that wait. Whoever gets `true` works them off.
    fn add(&self, tasks: Vec<Task>) -> bool {
        let mut state = self.0.lock().unwrap();
        if !state.busy {
            *state = State::default();
        }
        // They are to be made, whatever was stopped before them.
        state.stopped = false;
        let listed = |task: &Task| Listed { name: task.file.name.clone(), size: task.file.size, fate: Fate::Waiting, took: None, why: None };
        let first = state.files.len();
        state.files.extend(tasks.iter().map(listed));
        state.waiting.extend((first..).zip(tasks));
        !std::mem::replace(&mut state.busy, true)
    }

    /// Works through the files until none waits; `done` hears of each that is over. Blocks.
    fn work(&self, find: tools::Find, done: impl Fn()) {
        while let Some((task, job)) = self.next() {
            let made = tools::run(task.tool, &task.file, &task.options, find, &job);
            self.end(task.file, made, job.is_cancelled());
            done();
        }
    }

    /// Takes the next file that waits; without one, the one who works is free to go.
    fn next(&self) -> Option<(Task, Arc<Job>)> {
        let mut state = self.0.lock().unwrap();
        let Some((at, task)) = state.waiting.pop_front() else {
            state.busy = false;
            return None;
        };
        let job = Arc::new(Job::default());
        state.files[at].fate = Fate::Running { percent: 0, left: None };
        state.now = Some(Now { tool: task.tool, at, started: Instant::now(), job: job.clone() });
        Some((task, job))
    }

    /// Notes what came of the file.
    fn end(&self, original: Entry, made: Result<tools::Made, String>, cancelled: bool) {
        let mut state = self.0.lock().unwrap();
        let Some(now) = state.now.take() else { return };
        let (fate, why) = match made {
            Ok(tools::Made { edited: true, doubt, .. }) => (Fate::Edited, doubt),
            Ok(tools::Made { path, doubt, .. }) => {
                let size = path.metadata().map_or(0, |meta| meta.len());
                state.made.push(Made { original, path, size, doubtful: doubt.is_some(), repaired: now.tool.is_repair() });
                (Fate::Made { new_size: size }, doubt)
            }
            Err(_) if cancelled => (Fate::Stopped, None),
            Err(why) => (Fate::Failed, Some(why)),
        };
        let file = &mut state.files[now.at];
        (file.fate, file.why, file.took) = (fate, why, Some(now.started.elapsed().as_secs()));
    }

    /// Ends the run and forgets the files that wait; the new ones stay.
    pub(crate) fn stop(&self) {
        let mut state = self.0.lock().unwrap();
        if !state.busy {
            return;
        }
        for (at, _) in std::mem::take(&mut state.waiting) {
            state.files[at].fate = Fate::Stopped;
        }
        state.stopped = true;
        if let Some(now) = &state.now {
            now.job.cancel();
        }
    }

    /// Whether files are being worked on and no one has stopped that.
    pub(crate) fn goes_on(&self) -> bool {
        let state = self.0.lock().unwrap();
        state.busy && !state.stopped
    }

    fn progress(&self) -> Progress {
        let state = self.0.lock().unwrap();
        if state.busy {
            let mut files = state.files.clone();
            let (mut doing, mut name, mut rest) = ("", String::new(), None);
            if let Some(now) = &state.now {
                let (took, percent, size) = (now.started.elapsed(), now.job.percent(), files[now.at].size);
                let waiting = state.waiting.iter().map(|(_, task)| task.file.size).sum();
                (doing, name, rest) = (now.tool.doing(), files[now.at].name.clone(), left(took, percent, size, waiting));
                files[now.at].fate = Fate::Running { percent, left: left(took, percent, size, 0) };
            }
            return Progress::Running {
                doing,
                name,
                at: (files.iter().filter(|file| file.is_over()).count() + 1).min(files.len()),
                total: files.len(),
                percent: done(&files),
                left: rest,
                files,
            };
        }
        if state.files.is_empty() {
            return Progress::Idle;
        }
        let name = |made: &Made| made.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Progress::Over(Report {
            made: state.made.iter().map(name).collect(),
            edited: state.files.iter().filter(|file| matches!(file.fate, Fate::Edited)).map(|file| file.name.clone()).collect(),
            repaired: !state.made.is_empty() && state.made.iter().all(|made| made.repaired),
            saved: state.made.iter().map(|made| made.original.size.saturating_sub(made.size)).sum(),
            notes: state.files.iter().filter_map(|file| Some(format!("{}: {}", file.name, file.why.as_ref()?))).collect(),
            stopped: state.stopped,
            replaceable: replaceable(&state.made).len(),
            files: state.files.clone(),
        })
    }

    /// Forgets what came of the runs that are over.
    fn forget(&self) {
        let mut state = self.0.lock().unwrap();
        if !state.busy {
            *state = State::default();
        }
    }

    /// The new files of the runs that are over whose originals may go.
    fn made(&self) -> Result<Vec<Made>, String> {
        let state = self.0.lock().unwrap();
        if state.busy { Err("files are still being made".into()) } else { Ok(replaceable(&state.made)) }
    }

    /// Takes off the list the new files whose originals are gone.
    fn replaced(&self, gone: &[PathBuf]) {
        self.0.lock().unwrap().made.retain(|made| !gone.contains(&made.original.path));
    }
}

/// Works the tasks off in the background, after those that wait already.
pub(crate) fn start(app: AppHandle, runs: &Runs, tasks: Vec<Task>) {
    if tasks.is_empty() || !runs.add(tasks) {
        return;
    }
    spawn_blocking(move || {
        let desk = app.state::<Desk>();
        // The new file shows up while the next one is made.
        let rescan = || {
            let app = app.clone();
            spawn(async move { scanner::rescan(&app.state::<Desk>()).await });
        };
        app.state::<Runs>().work(&|program| desk.find(program), rescan);
    });
}

/// How much of the files is done, in percent of their size.
fn done(files: &[Listed]) -> u8 {
    let all: u64 = files.iter().map(|file| file.size).sum();
    let part = |file: &Listed| match file.fate {
        Fate::Waiting => 0.0,
        Fate::Running { percent, .. } => file.size as f64 * f64::from(percent) / 100.0,
        _ => file.size as f64,
    };
    (files.iter().map(part).sum::<f64>() * 100.0 / all.max(1) as f64) as u8
}

/// How many seconds are left by the time that a part of this file took. Those
/// that wait take as long for their size. The first moments tell nothing yet.
fn left(took: Duration, percent: u8, size: u64, waiting: u64) -> Option<u64> {
    if took < Duration::from_secs(10) || percent < 2 {
        return None;
    }
    let whole = took.as_secs_f64() * 100.0 / f64::from(percent);
    let others = if size == 0 { 0.0 } else { whole * waiting as f64 / size as f64 };
    Some((whole - took.as_secs_f64() + others) as u64)
}

/// The new files that can take the place of their originals: not where the
/// original is a new file itself, or has several new ones.
fn replaceable(all: &[Made]) -> Vec<Made> {
    let can = |made: &&Made| {
        let original = &made.original.path;
        let new_ones = all.iter().filter(|other| other.original.path == *original).count();
        !made.doubtful && new_ones == 1 && !all.iter().any(|other| other.path == *original)
    };
    all.iter().filter(can).cloned().collect()
}

/// What became of the originals.
#[derive(Default, Serialize)]
pub(crate) struct Replaced {
    /// How many are deleted.
    done: usize,
    /// How many new files have the names of theirs.
    named: usize,
    notes: Vec<String>,
    #[serde(skip)]
    gone: Vec<PathBuf>,
}

/// Deletes the originals, about which Windows asks, and gives the new files
/// their names. An original that changed, or whose new file isn't as it was
/// made, is left alone.
fn replace(made: Vec<Made>, owner: Option<isize>) -> Result<Replaced, String> {
    let _write = Write::start();
    let mut replaced = Replaced::default();
    let (sound, odd): (Vec<_>, Vec<_>) = made.into_iter().partition(|made| {
        let is_there = made.path.metadata().is_ok_and(|meta| meta.len() == made.size);
        is_there && tools::unchanged(&made.original).is_ok()
    });
    replaced.notes.extend(odd.iter().map(|made| format!("{}: left alone, it or its new file has changed", made.original.name)));
    if sound.is_empty() {
        return Ok(replaced);
    }
    let deleted = file_ops::run(Operation::Delete, sound.iter().map(|made| made.original.path.clone()).collect(), owner);
    for Made { original, path, .. } in sound {
        // Whatever Windows said: this one is still there, or the whole folder can't be reached.
        if path.symlink_metadata().is_err() || !matches!(original.path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            continue;
        }
        match take_name(&path, &original) {
            Ok(()) => replaced.named += 1,
            Err(why) => replaced.notes.push(format!("{}: deleted, but the new file couldn't take its name: {why}", original.name)),
        }
        replaced.done += 1;
        replaced.gone.push(original.path);
    }
    if let Err(why) = deleted {
        replaced.notes.push(why);
    }
    Ok(replaced)
}

/// A server may hold on to the name for a moment after the file is deleted.
fn take_name(made: &Path, original: &Entry) -> Result<(), String> {
    const TRIES: u32 = 10;
    let mut last = Ok(());
    for _ in 0..TRIES {
        last = tools::take_name(made, &original.path);
        if last.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_core::media::FileKind;
    use media_core::programs::Program;
    use media_core::tools::Run;

    /// Copies a file; one with `bad` in its name fails.
    struct Copy;

    impl Tool for Copy {
        fn id(&self) -> &'static str {
            "tool:copy"
        }
        fn label(&self) -> &'static str {
            "Copy"
        }
        fn doing(&self) -> &'static str {
            "Copying"
        }
        fn what(&self) -> &'static str {
            ""
        }
        fn accepts(&self, _: &Entry) -> bool {
            true
        }
        fn needs(&self) -> &'static [Program] {
            &[]
        }
        fn extension(&self, _: &Entry, _: &Value) -> String {
            "mkv".into()
        }
        fn run(&self, run: &Run) -> Result<Option<String>, String> {
            if run.file.name.contains("bad") {
                return Err("no".into());
            }
            std::fs::write(run.output, "x").map(|()| None).map_err(|e| e.to_string())
        }
        fn editor(&self, _: &Entry) -> Option<&'static Program> {
            Some(&media_core::programs::MKVPROPEDIT)
        }
        fn is_edit(&self, options: &Value) -> bool {
            !options.is_null()
        }
        fn edit(&self, run: &Run) -> Result<Option<String>, String> {
            self.run(run)
        }
    }

    fn task(dir: &Path, name: &str) -> Task {
        let path = dir.join(name);
        std::fs::write(&path, "0123").unwrap();
        let mtime = path.metadata().unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let file = Entry {
            key: name.into(),
            path,
            folder: String::new(),
            name: name.into(),
            size: 4,
            mtime,
            source_id: "s".into(),
            kind: FileKind::Video,
        };
        Task { tool: &Copy, file, options: Value::Null }
    }

    #[test]
    fn works_through_the_files_and_says_what_came_of_them() {
        let dir = tempfile::tempdir().unwrap();
        let runs = Runs::default();
        assert!(runs.add(vec![task(dir.path(), "a.mkv"), task(dir.path(), "bad.mkv")]));
        // Those added later are worked off by the same one.
        assert!(!runs.add(vec![task(dir.path(), "c.mkv")]));
        assert!(runs.goes_on() && runs.made().is_err());
        runs.work(&|_| None, || {});
        let Progress::Over(report) = runs.progress() else { panic!() };
        assert_eq!((report.made, report.saved, report.stopped), (vec!["a (2).mkv".into(), "c (2).mkv".to_string()], 6, false));
        assert_eq!(report.notes, ["bad.mkv: no"]);

        // A new run starts from nothing.
        assert!(runs.add(vec![task(dir.path(), "d.mkv")]));
        assert!(matches!(runs.progress(), Progress::Running { at: 1, total: 1, .. }));
        runs.work(&|_| None, || {});
        assert_eq!(runs.made().unwrap().len(), 1);
        runs.forget();
        assert!(matches!(runs.progress(), Progress::Idle));
    }

    #[test]
    fn lists_what_becomes_of_each_file() {
        let dir = tempfile::tempdir().unwrap();
        let states = |files: &[Listed]| -> Vec<String> {
            files.iter().map(|file| serde_json::to_value(file).unwrap()["state"].as_str().unwrap().into()).collect()
        };
        let runs = Runs::default();
        runs.add(["bad.mkv", "a.mkv", "b.mkv", "c.mkv"].map(|name| task(dir.path(), name)).into());
        let (bad, _) = runs.next().unwrap();
        runs.end(bad.file, Err("no".into()), false);
        let (_, job) = runs.next().unwrap();
        job.progress(50);
        let Progress::Running { at, total, percent, files, .. } = runs.progress() else { panic!() };
        assert_eq!((at, total, percent), (2, 4, 37));
        assert_eq!(states(&files), ["failed", "running", "waiting", "waiting"]);
        assert_eq!(files[0].why.as_deref(), Some("no"));

        // One added after a stop is worked on, those that were stopped aren't.
        runs.stop();
        runs.add(vec![task(dir.path(), "d.mkv")]);
        runs.end(task(dir.path(), "a.mkv").file, Err("cancelled".into()), true);
        let Progress::Running { at, percent, .. } = runs.progress() else { panic!() };
        assert_eq!((at, percent), (5, 80));
        runs.work(&|_| None, || {});
        let Progress::Over(report) = runs.progress() else { panic!() };
        assert_eq!(states(&report.files), ["failed", "stopped", "stopped", "stopped", "made"]);
        assert!(matches!(report.files[4].fate, Fate::Made { new_size: 1 }) && report.files[4].took.is_some());
    }

    #[test]
    fn tells_how_long_the_rest_takes() {
        let took = Duration::from_secs(60);
        assert_eq!(left(took, 25, 100, 0), Some(180));
        assert_eq!(left(took, 25, 100, 150), Some(180 + 360));
        assert_eq!((left(took, 1, 100, 0), left(Duration::from_secs(5), 50, 100, 0)), (None, None));
    }

    #[test]
    fn tells_a_changed_file_from_a_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let edit = || Task { options: Value::Bool(true), ..task(dir.path(), "a.mkv") };
        let runs = Runs::default();
        runs.add(vec![edit()]);
        runs.work(&|_| None, || {});
        let Progress::Over(report) = runs.progress() else { panic!() };
        assert!(report.edited.is_empty() && report.notes[0].contains("System > Programs"));

        runs.add(vec![edit(), task(dir.path(), "b.mkv")]);
        runs.work(&|_| Some("editor.exe".into()), || {});
        let Progress::Over(report) = runs.progress() else { panic!() };
        assert_eq!((report.edited, report.made, report.replaceable), (vec!["a.mkv".into()], vec!["b (2).mkv".to_string()], 1));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn replaces_only_an_original_that_has_one_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let made = |original: &str, new: &str, doubtful: bool| Made {
            original: task(dir.path(), original).file,
            path: dir.path().join(new),
            size: 1,
            doubtful,
            repaired: false,
        };
        let all = [
            made("a", "a (2)", false),
            made("b", "b (2)", false),
            made("b (2)", "b (2) (2)", false),
            made("c", "c (2)", false),
            made("c", "c (3)", false),
            made("d", "d (2)", true),
        ];
        let names: Vec<_> = replaceable(&all).into_iter().map(|made| made.original.name).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn stops_before_the_files_that_wait() {
        let dir = tempfile::tempdir().unwrap();
        let runs = Runs::default();
        runs.add(vec![task(dir.path(), "a.mkv"), task(dir.path(), "b.mkv")]);
        let (first, job) = runs.next().unwrap();
        runs.stop();
        assert!(job.is_cancelled() && !runs.goes_on());
        runs.end(first.file, Err("cancelled".into()), true);
        runs.work(&|_| None, || {});
        let Progress::Over(report) = runs.progress() else { panic!() };
        assert!(report.stopped && report.made.is_empty() && report.notes.is_empty());
    }
}
