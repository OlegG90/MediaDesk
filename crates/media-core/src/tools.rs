//! Tools: operations that make a new file out of one, such as a copy of a film
//! without some of its tracks. Each describes itself and does the work; what
//! holds for all of them is kept here, so that none can break it: the original
//! is never touched, and a new file gets its name only once it is whole. The
//! design is in `docs/tools.md`.

use crate::busy::Write;
use crate::library::{is_unchanged, Entry};
use crate::media::MediaType;
use crate::rename::{move_file, stem};
use serde::Serialize;
use serde_json::Value;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};

/// The tools of a section, in the order of the menu. There are none yet.
pub fn of(media_type: MediaType) -> &'static [&'static dyn Tool] {
    match media_type {
        MediaType::Video | MediaType::Music => &[],
    }
}

/// One operation on one file.
pub trait Tool: Sync {
    /// `tool:<name>`, as the settings keep it.
    fn id(&self) -> &'static str;
    /// Its name in the menu and among the modules, e.g. `Remove tracks`.
    fn label(&self) -> &'static str;
    /// What it does, for the list of modules.
    fn what(&self) -> &'static str;
    /// Whether it makes sense for the file.
    fn accepts(&self, file: &Entry) -> bool;
    /// Why it can't run on this computer, for one that needs another program.
    fn ready(&self) -> Result<(), String>;
    /// What it would make of the file. Writes nothing.
    fn draft(&self, file: &Entry, options: &Value) -> Result<Draft, String>;
    /// Writes the new file to `output`, an empty file with another name until
    /// it is whole. Says how far it is through `job`, and ends early once that is
    /// cancelled.
    fn run(&self, file: &Entry, options: &Value, output: &Path, job: &Job) -> Result<(), String>;
}

/// What a tool would make.
pub struct Draft {
    /// The new file's extension, without the dot.
    pub extension: String,
    /// About how big it would be, when that can be told.
    pub size: Option<u64>,
}

/// A tool for a file, as the window offers it.
#[derive(Debug, PartialEq, Serialize)]
pub struct Offer {
    id: &'static str,
    label: &'static str,
    /// Why it can't run now.
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
}

/// A tool as the settings list it.
#[derive(Debug, PartialEq, Serialize)]
pub struct Module {
    id: &'static str,
    label: &'static str,
    what: &'static str,
    on: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
}

/// The tools for a file, without those whose ids are in `off`.
pub fn offers(tools: &[&dyn Tool], file: &Entry, off: &[String]) -> Vec<Offer> {
    let offered = tools.iter().filter(|tool| is_on(**tool, off) && tool.accepts(file));
    offered.map(|tool| Offer { id: tool.id(), label: tool.label(), problem: tool.ready().err() }).collect()
}

/// Every tool, for the settings.
pub fn modules(tools: &[&dyn Tool], off: &[String]) -> Vec<Module> {
    let module = |tool: &&dyn Tool| Module {
        id: tool.id(),
        label: tool.label(),
        what: tool.what(),
        on: is_on(*tool, off),
        problem: tool.ready().err(),
    };
    tools.iter().map(module).collect()
}

/// The tool with this id, unless it is turned off.
pub fn find<'a>(tools: &[&'a dyn Tool], id: &str, off: &[String]) -> Result<&'a dyn Tool, String> {
    let tool = tools.iter().find(|tool| tool.id() == id).ok_or("there is no such tool")?;
    if !is_on(*tool, off) {
        return Err(format!("{} is turned off in System > Modules", tool.label()));
    }
    Ok(*tool)
}

fn is_on(tool: &dyn Tool, off: &[String]) -> bool {
    !off.iter().any(|id| id == tool.id())
}

/// How far a run is, shared by the one who runs it and the one who waits.
#[derive(Default)]
pub struct Job {
    percent: AtomicU8,
    cancelled: AtomicBool,
}

impl Job {
    pub fn progress(&self, percent: u8) {
        self.percent.store(percent.min(100), Ordering::Relaxed);
    }

    pub fn percent(&self) -> u8 {
        self.percent.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// What a tool is about to do, for the user to look at first.
pub struct Plan<'a> {
    tool: &'a dyn Tool,
    file: Entry,
    options: Value,
    extension: String,
    /// The name the new file gets, beside the original.
    pub name: String,
    pub size: Option<u64>,
}

/// One run at a time: the others wait here.
static TURN: Mutex<()> = Mutex::new(());

impl<'a> Plan<'a> {
    /// Asks the tool what it would do. Looks at the disk, so it may block.
    pub fn new(tool: &'a dyn Tool, file: Entry, options: Value) -> Result<Self, String> {
        tool.ready()?;
        if !tool.accepts(&file) {
            return Err(format!("{} is not for this file", tool.label()));
        }
        unchanged(&file)?;
        let Draft { extension, size } = tool.draft(&file, &options)?;
        let name = file_name(&free(&file.path, &extension));
        Ok(Plan { tool, file, options, extension, name, size })
    }

    /// Makes the new file and returns where it is. Blocks until it is there,
    /// the tool fails, or the job is cancelled; nothing is left behind then.
    pub fn run(self, job: &Job) -> Result<PathBuf, String> {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let _write = Write::start();
        let cancelled = || if job.is_cancelled() { Err("cancelled".to_string()) } else { Ok(()) };
        cancelled()?;
        unchanged(&self.file)?;
        let part = Part::claim(&self.file.path, &format!("{}.part", self.extension))?;
        let made = self.tool.run(&self.file, &self.options, &part.0, job);
        cancelled()?;
        made?;
        // A copy of two versions of the file would be of neither.
        unchanged(&self.file)?;
        loop {
            // The name from the plan, unless it was taken in the meantime.
            let target = free(&self.file.path, &self.extension);
            match move_file(&part.0, &target) {
                Ok(()) => return Ok(target),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("{}: {e}", file_name(&target))),
            }
        }
    }
}

/// A file being written; it goes unless it got its own name.
struct Part(PathBuf);

impl Part {
    /// Creates the file, so that no one else's is taken for it.
    fn claim(beside: &Path, extension: &str) -> Result<Self, String> {
        loop {
            let path = free(beside, extension);
            match File::create_new(&path) {
                Ok(_) => return Ok(Part(path)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("{}: {e}", file_name(&path))),
            }
        }
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn unchanged(file: &Entry) -> Result<(), String> {
    match is_unchanged(&file.path, file.size, file.mtime) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("{}: left alone, it has changed in the meantime", file.name)),
        Err(e) => Err(format!("{}: {e}", file.name)),
    }
}

/// A name beside the file that nothing has: `Film (2).mkv`, as Explorer does.
fn free(path: &Path, extension: &str) -> PathBuf {
    let name = file_name(path);
    let numbered = (2u32..).map(|n| path.with_file_name(format!("{} ({n}).{extension}", stem(&name))));
    // What can't be looked at counts as free: writing there says what is wrong.
    numbered.into_iter().find(|path| path.symlink_metadata().is_err()).expect("the numbers don't run out")
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::modified;
    use crate::media::FileKind;
    use std::fs;

    /// Copies the start of a file; what it does besides is up to the test.
    struct Cut {
        ready: bool,
        during: fn(&Entry, &Job) -> Result<(), String>,
    }

    const CUT: Cut = Cut { ready: true, during: |_, _| Ok(()) };

    impl Tool for Cut {
        fn id(&self) -> &'static str {
            "tool:cut"
        }
        fn label(&self) -> &'static str {
            "Cut"
        }
        fn what(&self) -> &'static str {
            "The start of a film"
        }
        fn accepts(&self, file: &Entry) -> bool {
            file.kind == FileKind::Media
        }
        fn ready(&self) -> Result<(), String> {
            if self.ready { Ok(()) } else { Err("needs scissors".into()) }
        }
        fn draft(&self, _: &Entry, options: &Value) -> Result<Draft, String> {
            let size = options["bytes"].as_u64().ok_or("how much?")?;
            Ok(Draft { extension: "mp4".into(), size: Some(size) })
        }
        fn run(&self, file: &Entry, options: &Value, output: &Path, job: &Job) -> Result<(), String> {
            let content = fs::read(&file.path).unwrap();
            fs::write(output, &content[..options["bytes"].as_u64().unwrap() as usize]).unwrap();
            job.progress(50);
            (self.during)(file, job)
        }
    }

    fn film(dir: &Path) -> Entry {
        let path = dir.join("Film.mkv");
        fs::write(&path, "0123456789").unwrap();
        let meta = path.metadata().unwrap();
        Entry {
            key: "s:Film.mkv".into(),
            path,
            folder: String::new(),
            name: "Film.mkv".into(),
            size: meta.len(),
            mtime: modified(&meta),
            source_id: "s".into(),
            kind: FileKind::Media,
        }
    }

    fn plan<'a>(tool: &'a Cut, file: &Entry) -> Plan<'a> {
        Plan::new(tool, file.clone(), serde_json::json!({ "bytes": 4 })).ok().unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|file| file_name(&file.unwrap().path())).collect();
        names.sort();
        names
    }

    #[test]
    fn makes_a_new_file_beside_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        let (first, job) = (plan(&CUT, &file), Job::default());
        assert_eq!((first.name.as_str(), first.size), ("Film (2).mp4", Some(4)));
        assert_eq!(names(dir.path()), ["Film.mkv"]);

        let made = first.run(&job).unwrap();
        assert_eq!((fs::read(&made).unwrap(), job.percent()), (b"0123".to_vec(), 50));
        assert_eq!(fs::read(&file.path).unwrap(), b"0123456789");
        assert_eq!(names(dir.path()), ["Film (2).mp4", "Film.mkv"]);
    }

    #[test]
    fn never_writes_over_a_file_that_came_in_the_meantime() {
        let dir = tempfile::tempdir().unwrap();
        let tool = Cut {
            during: |file, _| fs::write(file.path.with_file_name("Film (2).mp4"), "other").map_err(|e| e.to_string()),
            ..CUT
        };
        let made = plan(&tool, &film(dir.path())).run(&Job::default()).unwrap();
        assert_eq!(file_name(&made), "Film (3).mp4");
        assert_eq!(fs::read(dir.path().join("Film (2).mp4")).unwrap(), b"other");
    }

    #[test]
    fn leaves_nothing_behind_when_it_fails_or_is_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        let failing = Cut { during: |_, _| Err("no room".into()), ..CUT };
        assert_eq!(plan(&failing, &file).run(&Job::default()).unwrap_err(), "no room");

        // A tool that ended well in spite of it doesn't count either.
        let stopped = Cut { during: |_, job| { job.cancel(); Ok(()) }, ..CUT };
        assert_eq!(plan(&stopped, &file).run(&Job::default()).unwrap_err(), "cancelled");

        let crashing = Cut { during: |_, _| panic!("a bug"), ..CUT };
        let crashed = std::panic::catch_unwind(|| plan(&crashing, &file).run(&Job::default()));
        assert!(crashed.is_err());
        assert_eq!(names(dir.path()), ["Film.mkv"]);
        // The crash doesn't keep the next one from running.
        assert!(plan(&CUT, &file).run(&Job::default()).is_ok());
    }

    #[test]
    fn leaves_a_changed_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        let late = plan(&CUT, &file);
        fs::write(&file.path, "another film").unwrap();
        assert!(late.run(&Job::default()).unwrap_err().contains("has changed"));
        assert!(Plan::new(&CUT, file, Value::Null).is_err());
        assert_eq!(names(dir.path()), ["Film.mkv"]);
    }

    #[test]
    fn a_tool_that_is_off_is_gone_and_one_that_cannot_run_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        let broken = Cut { ready: false, ..CUT };
        let tools: &[&dyn Tool] = &[&broken];
        let off = ["tool:cut".to_string()];

        let offered = offers(tools, &file, &[]);
        assert_eq!(offered, [Offer { id: "tool:cut", label: "Cut", problem: Some("needs scissors".into()) }]);
        assert!(offers(tools, &file, &off).is_empty());
        assert!(offers(tools, &Entry { kind: FileKind::Other, ..file.clone() }, &[]).is_empty());
        assert_eq!((modules(tools, &[])[0].on, modules(tools, &off)[0].on), (true, false));
        assert_eq!(find(tools, "tool:cut", &off).err().unwrap(), "Cut is turned off in System > Modules");
        assert!(find(tools, "tool:cut", &[]).is_ok() && find(tools, "tool:paste", &[]).is_err());
        assert_eq!(Plan::new(&broken, file, Value::Null).err().unwrap(), "needs scissors");
    }
}
