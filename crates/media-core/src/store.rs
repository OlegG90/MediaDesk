//! Values kept in JSON files, such as the settings, and where those files are.

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fmt::Display;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The persisted settings, kept behind a lock so commands can read and update
/// them from any thread.
pub struct Store<T> {
    inner: Mutex<T>,
    path: PathBuf,
}

impl<T: Default + Serialize + DeserializeOwned> Store<T> {
    pub fn load(path: PathBuf) -> Self {
        let inner = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<T>(&bytes).ok())
            .unwrap_or_default();
        Store { inner: Mutex::new(inner), path }
    }

    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.inner.lock().unwrap())
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.inner.lock().unwrap())
    }

    /// Changes the value and saves it.
    pub fn change<R>(&self, f: impl FnOnce(&mut T) -> R) -> Result<(), String> {
        self.update(f);
        self.save()
    }

    /// Saves to the file it was loaded from, mapping the I/O error to a sentence.
    pub fn save(&self) -> Result<(), String> {
        self.write().map_err(|e| e.to_string())
    }

    fn write(&self) -> io::Result<()> {
        let guard = self.inner.lock().unwrap();
        let bytes = serde_json::to_vec_pretty(&*guard).map_err(io::Error::other)?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        write_atomically(&self.path, &bytes)
    }
}

/// The next `"<prefix>-N"` id after the largest N among the given ids.
pub fn next_id<'a>(ids: impl Iterator<Item = &'a str>, prefix: &str) -> String {
    let needle = format!("{prefix}-");
    let max = ids.filter_map(|id| id.strip_prefix(&needle)?.parse::<usize>().ok()).max().unwrap_or(0);
    format!("{needle}{}", max + 1)
}

/// The folder for the data of an app started from a checkout's `target`.
const DEV_DATA: &str = ".dev-data";

/// The folder the app keeps its data in when it can.
fn own_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent().map(data_folder)
}

/// The folder for the data of an exe in `dir`: the same one. For a build folder
/// of a checkout, such as `target/debug`, it is `.dev-data/debug` at the
/// checkout's root, so that `npm run clean` doesn't take the data with the build.
fn data_folder(dir: &Path) -> PathBuf {
    let targets = dir.ancestors().filter(|folder| folder.file_name().is_some_and(|name| name == "target"));
    for target in targets {
        let Some(root) = target.parent().filter(|root| root.join("Cargo.toml").is_file()) else { continue };
        if let Ok(build) = dir.strip_prefix(target) {
            return root.join(DEV_DATA).join(build);
        }
    }
    dir.to_path_buf()
}

/// Where the settings file of `app` lives: `<app>.json` in its own folder when
/// that is writable (portable mode), otherwise in `%APPDATA%\<app>`.
pub fn state_file(app: &str) -> PathBuf {
    let file_name = format!("{app}.json");
    let own = own_folder();
    let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
    match (own, app_data) {
        (Some(dir), _) if is_writable(&dir, app) => dir.join(file_name),
        (_, Some(app_data)) => app_data.join(app).join(file_name),
        (Some(dir), None) => dir.join(file_name),
        (None, None) => PathBuf::from(file_name),
    }
}

/// Where the settings file of `app` is, if there is one, without writing
/// anything to find out: in the app's own folder first, then in `%APPDATA%\<app>`.
pub fn existing_state_file(app: &str) -> PathBuf {
    let file_name = format!("{app}.json");
    let own = own_folder().map(|dir| dir.join(&file_name));
    let app_data = std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(app).join(&file_name));
    match (own, app_data) {
        (Some(own), _) if own.exists() => own,
        (_, Some(app_data)) => app_data,
        (own, None) => own.unwrap_or_else(|| file_name.into()),
    }
}

/// The library cache that goes with a settings file: `<app>-cache` beside it.
pub(crate) fn cache_file(state: &Path) -> PathBuf {
    folder_beside(state, "cache").join("library.json")
}

/// Where the snapshots of Calibre libraries are kept: `<app>-snapshots` beside the settings file.
pub(crate) fn snapshots_folder(state: &Path) -> PathBuf {
    folder_beside(state, "snapshots")
}

/// The folder `<app>-<what>` beside the settings file.
fn folder_beside(state: &Path, what: &str) -> PathBuf {
    let app = state.file_stem().unwrap_or_default().to_string_lossy();
    state.with_file_name(format!("{app}-{what}"))
}

/// Where the renames that can be undone are kept, beside the settings file.
pub fn undo_file(state: &Path) -> PathBuf {
    state.with_extension("undo.json")
}

/// Writes `bytes` to `path` through a temp file, so a crash never leaves a
/// half-written file.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// The file's bytes, `None` when there is no such file. A file that is there
/// but can't be read must not pass for an empty one, to be written over.
pub(crate) fn read_if_there(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed(path, error)),
    }
}

/// The file's content, `None` when there is no such file. One that makes no
/// sense is an error too.
pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let Some(bytes) = read_if_there(path)? else { return Ok(None) };
    serde_json::from_slice(&bytes).map(Some).map_err(|e| failed(path, e))
}

/// An error with the file it is about.
pub(crate) fn failed(path: &Path, error: impl Display) -> String {
    format!("{}: {error}", path.display())
}

fn is_writable(dir: &Path, app: &str) -> bool {
    // The exe's folder is there; `.dev-data` isn't at the first start.
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".{app}-probe-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Source;
    use crate::settings::Settings;

    #[test]
    fn store_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mediadesk.json");
        let store = Store::<Settings>::load(path.clone());
        store.update(|s| {
            s.sources.push(Source {
                id: "s1".into(),
                path: "C:/Videos".into(),
                ..Source::default()
            })
        });
        store.save().unwrap();
        let loaded = Store::<Settings>::load(path.clone());
        assert_eq!(loaded.read(|s| s.sources.len()), 1);
    }

    #[test]
    fn only_a_build_folder_of_a_checkout_keeps_its_data_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let debug = root.join("target").join("debug");
        let cross = root.join("target").join("x86_64-pc-windows-msvc").join("release");
        // A folder that is only called `target`.
        assert_eq!(data_folder(&debug), debug);
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        // Each build has its own: a debug one may run beside a release one.
        let dev = root.join(DEV_DATA);
        assert_eq!(data_folder(&debug), dev.join("debug"));
        assert_eq!(data_folder(&cross), dev.join("x86_64-pc-windows-msvc").join("release"));
        // An exe copied elsewhere is portable, in the checkout too.
        assert_eq!(data_folder(root), root);
        assert_eq!(data_folder(&root.join("tools")), root.join("tools"));
    }

    #[test]
    fn write_atomically_leaves_no_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mediadesk.json");
        write_atomically(&path, b"{}").unwrap();
        assert!(path.exists());
        assert!(!path.with_extension("tmp").exists());
    }
}
