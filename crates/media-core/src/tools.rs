//! Tools: operations that make a new file out of one, such as a copy of a film
//! without some of its tracks. Each describes itself and does the work; what
//! holds for all of them is kept here, so that none can break it: the original
//! isn't touched, unless the user chose a change to the file itself, and a new
//! file gets its name only once it is whole. The design is in `docs/tools.md`.

use crate::busy::Write;
use crate::library::{is_unchanged, modified, Entry, PART};
use crate::modules::{self, Module};
use crate::programs::Program;
use crate::rename::{file_name, move_file, stem};
use serde::Serialize;
use serde_json::Value;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// One operation on one file.
pub trait Tool: Sync {
    /// `tool:<name>`, as the settings keep it.
    fn id(&self) -> &'static str;
    /// Its name in the menu and among the modules, e.g. `Edit tracks`.
    fn label(&self) -> &'static str;
    /// What it is doing while it runs, e.g. `Editing tracks`.
    fn doing(&self) -> &'static str;
    /// What it does, for the list of modules.
    fn what(&self) -> &'static str;
    /// The files it is for, in words, for the list of modules.
    fn takes(&self) -> &'static [&'static str];
    /// Whether it makes sense for the file.
    fn accepts(&self, file: &Entry) -> bool;
    /// The programs it runs.
    fn needs(&self) -> &'static [Program];
    /// The new file's extension, without the dot.
    fn extension(&self, file: &Entry, options: &Value) -> String;
    /// Writes the new file, and ends early once the job is cancelled. Returns
    /// what speaks for keeping the original, if something does.
    fn run(&self, run: &Run) -> Result<Option<String>, String>;
    /// The program that can make some changes to this file itself, without a new one.
    fn editor(&self, _file: &Entry) -> Option<&'static Program> {
        None
    }
    /// Whether the new file is the same one put right, which is no smaller for it.
    fn is_repair(&self) -> bool {
        false
    }
    /// Whether the file itself has room for such a change, as far as can be
    /// told before it is chosen. Reads the file.
    fn has_room(&self, _file: &Entry) -> bool {
        true
    }
    /// Whether the user chose a change to the file itself.
    fn is_edit(&self, _options: &Value) -> bool {
        false
    }
    /// Changes the file itself, for options that are such a change. The
    /// programs are the editor, then those of `needs`. It isn't cancelled half
    /// way. Returns what went wrong with a file that was changed all the same.
    fn edit(&self, _run: &Run) -> Result<Option<String>, String> {
        Err("this can't be done in the file itself".into())
    }
}

/// What a tool is run with.
pub struct Run<'a> {
    pub file: &'a Entry,
    pub options: &'a Value,
    /// An empty file with another name until it is whole; for a change to the file itself, that one.
    pub output: &'a Path,
    /// Where the programs are, in the order of `needs`; for a change to the file itself, after the editor.
    pub programs: &'a [PathBuf],
    /// Hears how far it is.
    pub job: &'a Job,
}

/// Finds a program on this computer.
pub type Find<'a> = &'a dyn Fn(&Program) -> Option<PathBuf>;

/// A tool for some files, as the window offers it.
#[derive(Debug, PartialEq, Serialize)]
pub struct Offer {
    id: &'static str,
    label: &'static str,
    /// The files it is for.
    keys: Vec<String>,
    /// Why it can't run now.
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<String>,
}

/// The tools that are for any of the files, without those whose ids are in `off`.
pub fn offers(tools: &[&dyn Tool], files: &[Entry], off: &[String], find: Find) -> Vec<Offer> {
    let offer = |tool: &&dyn Tool| {
        let keys: Vec<_> = files.iter().filter(|file| tool.accepts(file)).map(|file| file.key.clone()).collect();
        (!keys.is_empty()).then(|| Offer { id: tool.id(), label: tool.label(), keys, problem: programs(*tool, find).err() })
    };
    tools.iter().filter(|tool| modules::is_on(tool.id(), off)).filter_map(offer).collect()
}

/// Every tool, for the settings.
pub fn modules(tools: &[&dyn Tool], off: &[String], find: Find) -> Vec<Module> {
    let module = |tool: &&dyn Tool| Module {
        id: tool.id().into(),
        label: tool.label(),
        what: tool.what(),
        takes: tool.takes(),
        on: modules::is_on(tool.id(), off),
        problem: programs(*tool, find).err(),
    };
    tools.iter().map(module).collect()
}

/// The tool with this id, unless it is turned off.
pub fn find<'a>(tools: &[&'a dyn Tool], id: &str, off: &[String]) -> Result<&'a dyn Tool, String> {
    let tool = tools.iter().find(|tool| tool.id() == id).ok_or("there is no such tool")?;
    modules::check(tool.id(), tool.label(), off)?;
    Ok(*tool)
}

/// Where the programs of a tool are, or which of them is missing.
fn programs(tool: &dyn Tool, find: Find) -> Result<Vec<PathBuf>, String> {
    tool.needs().iter().map(|program| place(program, find)).collect()
}

fn place(program: &Program, find: Find) -> Result<PathBuf, String> {
    find(program).ok_or_else(|| format!("{} wasn't found: choose it in System > Programs", program.id))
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

/// A new file beside the original, or the original with a change.
#[derive(Debug)]
pub struct Made {
    pub path: PathBuf,
    /// It is the original.
    pub edited: bool,
    /// What speaks for keeping the original, or what went wrong with the change to it.
    pub doubt: Option<String>,
}

/// Makes the new file beside the original, or changes that one if the user chose
/// so. Blocks until it is done, the tool fails, or the job is cancelled; no new
/// file is left behind then.
pub fn run(tool: &dyn Tool, file: &Entry, options: &Value, find: Find, job: &Job) -> Result<Made, String> {
    let _write = Write::start();
    let cancelled = || if job.is_cancelled() { Err("cancelled".to_string()) } else { Ok(()) };
    cancelled()?;
    let mut programs = programs(tool, find)?;
    if !tool.accepts(file) {
        return Err(format!("{} is not for this file", tool.label()));
    }
    unchanged(file)?;
    if tool.is_edit(options) {
        let editor = tool.editor(file).ok_or("this type of file can't be changed itself")?;
        programs.insert(0, place(editor, find)?);
        let doubt = tool.edit(&Run { file, options, output: &file.path, programs: &programs, job })?;
        return Ok(Made { path: file.path.clone(), edited: true, doubt });
    }
    let extension = tool.extension(file, options);
    let part = Part::claim(&file.path, &format!("{extension}{PART}"))?;
    let made = tool.run(&Run { file, options, output: &part.0, programs: &programs, job });
    cancelled()?;
    let doubt = made?;
    // A copy of two versions of the file would be of neither.
    unchanged(file)?;
    loop {
        let target = free(&file.path, &extension);
        match move_file(&part.0, &target) {
            Ok(()) => return Ok(Made { path: target, edited: false, doubt }),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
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
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Fails when the file isn't the one the library knows.
pub fn unchanged(file: &Entry) -> Result<(), String> {
    match is_unchanged(&file.path, file.size, file.mtime) {
        Ok(true) => Ok(()),
        Ok(false) => Err("left alone, it has changed in the meantime".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// The size and time by which a file is known, as they are now.
pub fn stamp(path: &Path) -> Result<(u64, u64), String> {
    path.metadata().map(|meta| (meta.len(), modified(&meta))).map_err(|e| e.to_string())
}

/// The name a new file beside this one gets now.
pub fn new_name(file: &Entry, extension: &str) -> String {
    file_name(&free(&file.path, extension))
}

/// Gives the file at `made` the name of the original, which is gone, but for
/// the extension if it is of another type. Never writes over anything.
pub fn take_name(made: &Path, original: &Path) -> Result<(), String> {
    let name = made.extension().map_or_else(|| original.to_path_buf(), |extension| original.with_extension(extension));
    move_file(made, &name).map_err(|e| e.to_string())
}

/// A name beside the file that nothing has: `Film (2).mkv`, as Explorer does.
fn free(path: &Path, extension: &str) -> PathBuf {
    let name = file_name(path);
    let numbered = (2u32..).map(|n| path.with_file_name(format!("{} ({n}).{extension}", stem(&name))));
    // What can't be looked at counts as free: writing there says what is wrong.
    numbered.into_iter().find(|path| path.symlink_metadata().is_err()).expect("the numbers don't run out")
}

/// How many bytes the user may still write in the folder, if Windows tells.
#[cfg(windows)]
pub fn free_space(folder: &Path) -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(folder: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    // A share's own folder has to end with a separator.
    let folder = crate::rename::wide(&folder.join(""));
    let mut available = 0;
    // SAFETY: `folder` is a NUL-terminated UTF-16 string, and only the number asked for is written.
    let told = unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut()) };
    (told != 0).then_some(available)
}

#[cfg(not(windows))]
pub fn free_space(_folder: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::FileKind;
    use crate::programs::FFMPEG;
    use std::fs;

    /// Copies the start of a file; what it does besides is up to the test.
    struct Cut {
        during: fn(&Entry, &Job) -> Result<(), String>,
    }

    const CUT: Cut = Cut { during: |_, _| Ok(()) };

    impl Tool for Cut {
        fn id(&self) -> &'static str {
            "tool:cut"
        }
        fn label(&self) -> &'static str {
            "Cut"
        }
        fn doing(&self) -> &'static str {
            "Cutting"
        }
        fn what(&self) -> &'static str {
            "The start of a film"
        }
        fn takes(&self) -> &'static [&'static str] {
            &["Video"]
        }
        fn accepts(&self, file: &Entry) -> bool {
            file.kind == FileKind::Video
        }
        fn needs(&self) -> &'static [Program] {
            &[FFMPEG]
        }
        fn extension(&self, _: &Entry, _: &Value) -> String {
            "mp4".into()
        }
        fn run(&self, run: &Run) -> Result<Option<String>, String> {
            let content = fs::read(&run.file.path).unwrap();
            fs::write(run.output, &content[..run.options["bytes"].as_u64().unwrap() as usize]).unwrap();
            run.job.progress(50);
            (self.during)(run.file, run.job).map(|()| None)
        }
    }

    fn there(_: &Program) -> Option<PathBuf> {
        Some("ffmpeg.exe".into())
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
            kind: FileKind::Video,
        }
    }

    fn cut(tool: &Cut, file: &Entry, job: &Job) -> Result<PathBuf, String> {
        run(tool, file, &serde_json::json!({ "bytes": 4 }), &there, job).map(|made| made.path)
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
        let job = Job::default();
        assert_eq!(new_name(&file, "mp4"), "Film (2).mp4");
        let made = cut(&CUT, &file, &job).unwrap();
        assert_eq!((fs::read(&made).unwrap(), job.percent()), (b"0123".to_vec(), 50));
        assert_eq!(fs::read(&file.path).unwrap(), b"0123456789");
        assert_eq!(names(dir.path()), ["Film (2).mp4", "Film.mkv"]);
        fs::write(dir.path().join("Film.mp4"), "other").unwrap();
        assert!(take_name(&made, &file.path).is_err());
        fs::remove_file(dir.path().join("Film.mp4")).unwrap();
        fs::remove_file(&file.path).unwrap();
        take_name(&made, &file.path).unwrap();
        // What is in it is still an MP4.
        assert_eq!(names(dir.path()), ["Film.mp4"]);
        assert!(free_space(dir.path()).is_some());
    }

    #[test]
    fn never_writes_over_a_file_that_came_in_the_meantime() {
        let dir = tempfile::tempdir().unwrap();
        let tool = Cut {
            during: |file, _| fs::write(file.path.with_file_name("Film (2).mp4"), "other").map_err(|e| e.to_string()),
        };
        let made = cut(&tool, &film(dir.path()), &Job::default()).unwrap();
        assert_eq!(file_name(&made), "Film (3).mp4");
        assert_eq!(fs::read(dir.path().join("Film (2).mp4")).unwrap(), b"other");
    }

    #[test]
    fn leaves_nothing_behind_when_it_fails_or_is_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        let failing = Cut { during: |_, _| Err("no room".into()) };
        assert_eq!(cut(&failing, &file, &Job::default()).unwrap_err(), "no room");

        // A tool that ended well in spite of it doesn't count either.
        let stopped = Cut { during: |_, job| { job.cancel(); Ok(()) } };
        assert_eq!(cut(&stopped, &file, &Job::default()).unwrap_err(), "cancelled");

        let crashing = Cut { during: |_, _| panic!("a bug") };
        let crashed = std::panic::catch_unwind(|| cut(&crashing, &file, &Job::default()));
        assert!(crashed.is_err());
        assert_eq!(names(dir.path()), ["Film.mkv"]);
        // The crash doesn't keep the next one from running.
        assert!(cut(&CUT, &file, &Job::default()).is_ok());
    }

    #[test]
    fn leaves_a_changed_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        fs::write(&file.path, "another film").unwrap();
        assert!(cut(&CUT, &file, &Job::default()).unwrap_err().contains("has changed"));
        let late = film(dir.path());
        let changing = Cut { during: |file, _| fs::write(&file.path, "another film").map_err(|e| e.to_string()) };
        assert!(cut(&changing, &late, &Job::default()).unwrap_err().contains("has changed"));
        assert_eq!(names(dir.path()), ["Film.mkv"]);
    }

    #[test]
    fn a_tool_that_is_off_is_gone_and_one_that_cannot_run_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let file = film(dir.path());
        let tools: &[&dyn Tool] = &[&CUT];
        let off = ["tool:cut".to_string()];
        let gone: Find = &|_| None;
        let why = "ffmpeg wasn't found: choose it in System > Programs";

        let text = Entry { kind: FileKind::Other, key: "s:a.txt".into(), ..file.clone() };
        let offered = offers(tools, &[file.clone(), text.clone()], &[], gone);
        assert_eq!(offered, [Offer { id: "tool:cut", label: "Cut", keys: vec![file.key.clone()], problem: Some(why.into()) }]);
        assert!(offers(tools, std::slice::from_ref(&file), &off, &there).is_empty() && offers(tools, &[text], &[], &there).is_empty());
        assert_eq!(modules(tools, &[], &there)[0].takes, ["Video"]);
        assert_eq!((modules(tools, &[], &there)[0].on, modules(tools, &off, &there)[0].on), (true, false));
        assert_eq!(find(tools, "tool:cut", &off).err().unwrap(), "Cut is turned off in System > Modules");
        assert!(find(tools, "tool:cut", &[]).is_ok() && find(tools, "tool:paste", &[]).is_err());
        assert_eq!(run(&CUT, &file, &Value::Null, gone, &Job::default()).unwrap_err(), why);
    }
}
