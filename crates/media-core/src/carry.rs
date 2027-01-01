//! Carries a file to another folder, also on another disk or computer, where it
//! has to be copied. A file half copied never has the name it is to get.

use crate::library::{is_unchanged, modified, PART};
use crate::rename::move_file;
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

/// Hears how many bytes of the file are copied, and of how many. The copy stops
/// when it answers false.
pub type Watch<'a> = &'a dyn Fn(&Path, u64, u64) -> bool;

/// What Windows answers when a file can't be moved without copying it.
const NOT_THE_SAME_DISK: i32 = 17;
/// What it answers when the copy was stopped.
const STOPPED: i32 = 1235;

/// How the file got where it is.
#[derive(Debug, PartialEq)]
pub(crate) enum Carried {
    Moved,
    /// The file is still at its old place too.
    Copied,
}

/// Moves the file, or copies it when that can't be done or it is to be kept.
/// Fails when there is something at `to`.
pub(crate) fn carry(from: &Path, to: &Path, keep: bool, watch: Watch) -> io::Result<Carried> {
    if !keep {
        match move_file(from, to) {
            Err(e) if e.raw_os_error() == Some(NOT_THE_SAME_DISK) => {}
            moved => return moved.map(|()| Carried::Moved),
        }
    }
    // Before a long copy; the move at its end makes sure.
    if to.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let part = part_of(to);
    let copied = copy(from, &part, watch).and_then(|()| complete(from, &part)).and_then(|()| move_file(&part, to));
    if copied.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    copied.map(|()| Carried::Copied)
}

/// Makes sure that all of the copy is on the disk: the other file may go next.
fn complete(from: &Path, part: &Path) -> io::Result<()> {
    match OpenOptions::new().write(true).open(part) {
        Ok(file) => file.sync_all()?,
        // The copy of a read-only file is read-only too.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
        Err(e) => return Err(e),
    }
    match part.metadata()?.len() == from.metadata()?.len() {
        true => Ok(()),
        false => Err(io::Error::other("the copy isn't complete")),
    }
}

/// Removes the file that was copied, if it is still the one that was.
pub(crate) fn remove_copied(from: &Path, size: u64, mtime: u64) -> io::Result<()> {
    match is_unchanged(from, size, mtime)? {
        true => std::fs::remove_file(from),
        false => Err(io::Error::other("it has changed in the meantime")),
    }
}

/// Whether the user stopped the copy.
pub(crate) fn is_stopped(error: &io::Error) -> bool {
    error.raw_os_error() == Some(STOPPED)
}

/// Changes a file through a copy beside it, which takes its place when `work`
/// is done with it: the file is never there half written. Returns what `work` does.
pub(crate) fn change<T>(path: &Path, work: impl FnOnce(&Path) -> io::Result<T>) -> io::Result<T> {
    change_after(path, work, None)
}

/// Takes a file away from its place, to where it can be had back from.
pub type TakeAway<'a> = &'a dyn Fn(&Path) -> io::Result<()>;

/// The same; when `take_away` is given, the old file goes that way first, and
/// isn't just written over.
pub(crate) fn change_after<T>(path: &Path, work: impl FnOnce(&Path) -> io::Result<T>, take_away: Option<TakeAway>) -> io::Result<T> {
    const ACCESS_DENIED: i32 = 5;
    let old = path.metadata()?;
    if old.permissions().readonly() {
        return Err(io::Error::from_raw_os_error(ACCESS_DENIED));
    }
    let part = part_of(path);
    let changed = copy(path, &part, &|_, _, _| true).and_then(|()| work(&part)).and_then(|done| {
        let file = OpenOptions::new().write(true).open(&part)?;
        // Not every disk keeps it.
        let _ = keep_created(&file, &old);
        file.sync_all()?;
        drop(file);
        match is_unchanged(path, old.len(), modified(&old))? {
            true => Ok(done),
            false => Err(io::Error::other("it has changed in the meantime")),
        }
    });
    let changed = match take_away {
        None => changed.and_then(|done| std::fs::rename(&part, path).map(|()| done)),
        Some(take_away) => match changed.and_then(|done| take_away(path).map(|()| done)) {
            Ok(done) => {
                // The old one is gone, so the new one stays whatever comes.
                let name = part.file_name().unwrap_or_default().to_string_lossy();
                let failed = |e| io::Error::other(format!("the new file couldn't take its name and is there as {name}: {e}"));
                return move_file(&part, path).map(|()| done).map_err(failed);
            }
            failed => failed,
        },
    };
    if changed.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    changed
}

/// Gives the file the time the old one was made at.
#[cfg(windows)]
fn keep_created(file: &std::fs::File, old: &std::fs::Metadata) -> io::Result<()> {
    use std::os::windows::fs::FileTimesExt;
    file.set_times(std::fs::FileTimes::new().set_created(old.created()?))
}

#[cfg(not(windows))]
fn keep_created(_: &std::fs::File, _: &std::fs::Metadata) -> io::Result<()> {
    Ok(())
}

/// What the file is called until all of it is there: no service takes that for media.
fn part_of(to: &Path) -> PathBuf {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let start: String = name.chars().take(100).collect();
    to.with_file_name(format!("{start}{PART}"))
}

/// Copies the file with its times, over what an earlier copy left there.
#[cfg(windows)]
fn copy(from: &Path, to: &Path, watch: Watch) -> io::Result<()> {
    use crate::rename::wide;
    use std::ffi::c_void;

    /// What the callback needs, behind one thin pointer.
    struct Heard<'a> {
        file: &'a Path,
        watch: Watch<'a>,
    }
    type Callback = unsafe extern "system" fn(i64, i64, i64, i64, u32, u32, *mut c_void, *mut c_void, *const c_void) -> u32;
    #[link(name = "kernel32")]
    extern "system" {
        fn CopyFileExW(from: *const u16, to: *const u16, callback: Callback, data: *const c_void, cancel: *const i32, flags: u32) -> i32;
    }
    unsafe extern "system" fn heard(size: i64, done: i64, _: i64, _: i64, _: u32, _: u32, _: *mut c_void, _: *mut c_void, data: *const c_void) -> u32 {
        const CONTINUE: u32 = 0;
        const CANCEL: u32 = 1;
        // SAFETY: `data` is the `Heard` below, which outlives the copy.
        let Heard { file, watch } = unsafe { &*data.cast::<Heard>() };
        if watch(file, done.unsigned_abs(), size.unsigned_abs()) { CONTINUE } else { CANCEL }
    }

    let data = Heard { file: from, watch };
    let (source, target) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated UTF-16 strings that, like `data`, outlive the call.
    let done = unsafe { CopyFileExW(source.as_ptr(), target.as_ptr(), heard, (&raw const data).cast(), std::ptr::null(), 0) };
    match done {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(not(windows))]
fn copy(from: &Path, to: &Path, watch: Watch) -> io::Result<()> {
    let size = std::fs::copy(from, to)?;
    match watch(from, size, size) {
        true => Ok(()),
        false => Err(io::Error::from_raw_os_error(STOPPED)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::fs;

    #[test]
    fn copies_a_file_with_its_time_and_never_over_another() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.mkv"), dir.path().join("b.mkv"));
        fs::write(&from, vec![7; 300_000]).unwrap();
        let last = Cell::new((0, 0));
        let watch = |_: &Path, done, size| {
            last.set((done, size));
            true
        };
        assert_eq!(carry(&from, &to, true, &watch).unwrap(), Carried::Copied);
        assert_eq!(last.get(), (300_000, 300_000));
        let time = |path: &Path| modified(&path.metadata().unwrap());
        assert_eq!((fs::read(&to).unwrap().len(), time(&to)), (300_000, time(&from)));
        assert_eq!(carry(&from, &to, true, &watch).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);

        remove_copied(&from, 1, 1).unwrap_err();
        assert!(from.exists());
        remove_copied(&from, 300_000, time(&from)).unwrap();
        assert!(!from.exists());
    }

    #[test]
    fn a_failed_change_leaves_the_file_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp3");
        fs::write(&path, b"old").unwrap();
        let created = path.metadata().unwrap().created().ok();
        change(&path, |part| fs::write(part, b"half").and(Err::<(), _>(io::Error::other("full")))).unwrap_err();
        assert_eq!(fs::read(&path).unwrap(), b"old");
        change(&path, |part| fs::write(part, b"new one")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new one");
        assert_eq!(path.metadata().unwrap().created().ok(), created);
        // Another program wrote to it meanwhile.
        change(&path, |_| fs::write(&path, b"theirs")).unwrap_err();
        assert_eq!(fs::read(&path).unwrap(), b"theirs");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_stopped_copy_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a.mkv");
        fs::write(&from, vec![7; 300_000]).unwrap();
        let stopped = carry(&from, &dir.path().join("b.mkv"), true, &|_, _, _| false).unwrap_err();
        assert!(is_stopped(&stopped));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
