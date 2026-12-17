//! One app at a time works with a section's files: two would write over each
//! other's changes. Whoever has the section holds `<app>.lock` beside its
//! settings open; Windows lets go of it when the process ends, however it ends.

use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// An app that has a section, as the others see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    /// The app's name, for the user.
    pub app: String,
    /// What to start with `--quit` to close it.
    pub exe: PathBuf,
}

#[derive(Debug)]
pub enum LockError {
    /// Another app has the section; which one isn't known when it hasn't
    /// written its name yet.
    Held(Option<Holder>),
    Failed(io::Error),
}

/// Holds the section while it lives.
#[derive(Debug)]
pub struct Lock(#[allow(dead_code)] File);

impl Lock {
    pub fn take(path: &Path, me: &Holder) -> Result<Self, LockError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(LockError::Failed)?;
        }
        let mut file = match open_alone(path) {
            Ok(file) => file,
            Err(error) if is_held(&error) => return Err(LockError::Held(holder(path))),
            Err(error) => return Err(LockError::Failed(error)),
        };
        let name = serde_json::to_vec(me).map_err(|e| LockError::Failed(e.into()))?;
        file.set_len(0).and_then(|()| file.write_all(&name)).map_err(LockError::Failed)?;
        Ok(Lock(file))
    }
}

fn holder(path: &Path) -> Option<Holder> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Opens the file for writing; until it is closed others may only read it.
#[cfg(windows)]
fn open_alone(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    OpenOptions::new().write(true).create(true).truncate(false).share_mode(FILE_SHARE_READ).open(path)
}

#[cfg(windows)]
fn is_held(error: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    error.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

#[cfg(not(windows))]
fn open_alone(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create(true).truncate(false).open(path)
}

#[cfg(not(windows))]
fn is_held(_error: &io::Error) -> bool {
    false
}
