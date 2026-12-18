//! Settings kept in a JSON file, and those of a section: its sources, its
//! custom actions and the apps last used.

use crate::actions::Action;
use crate::library::Source;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Display;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What a section keeps of its own, whichever shell it runs in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionSettings {
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// The ids of the modules turned off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_modules: Vec<String>,
    /// Where the programs are that the user chose, by their ids.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub programs: BTreeMap<String, String>,
    /// The name of the app last chosen in "Open with", by file extension.
    #[serde(default)]
    pub last_apps: BTreeMap<String, String>,
    /// Closing the window of the section's own app hides it in the tray.
    #[serde(default)]
    pub tray: bool,
    /// How Video names files; the usual way until it is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_templates: Option<NameTemplates>,
}

/// The templates Video names its files by, without the extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NameTemplates {
    pub film: String,
    pub episode: String,
}

/// The names Jellyfin and Plex understand.
impl Default for NameTemplates {
    fn default() -> Self {
        NameTemplates { film: "{n}.({y})".into(), episode: "{n}.{s00e00}.[{t}]".into() }
    }
}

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

/// Where the settings file of `app` lives: `<app>.json` next to the exe when
/// that folder is writable (portable mode), otherwise in `%APPDATA%\<app>`.
pub fn state_file(app: &str) -> PathBuf {
    let file_name = format!("{app}.json");
    let exe = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
    match (exe, app_data) {
        (Some(dir), _) if is_writable(&dir, app) => dir.join(file_name),
        (_, Some(app_data)) => app_data.join(app).join(file_name),
        (Some(dir), None) => dir.join(file_name),
        (None, None) => PathBuf::from(file_name),
    }
}

/// Where the settings file of `app` is, if there is one, without writing
/// anything to find out: beside the exe first, then in `%APPDATA%\<app>`.
pub fn existing_state_file(app: &str) -> PathBuf {
    let file_name = format!("{app}.json");
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(&file_name)));
    let app_data = std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(app).join(&file_name));
    match (beside, app_data) {
        (Some(beside), _) if beside.exists() => beside,
        (_, Some(app_data)) => app_data,
        (beside, None) => beside.unwrap_or_else(|| file_name.into()),
    }
}

/// The library cache that goes with a settings file: `<app>-cache` beside it.
pub(crate) fn cache_file(state: &Path) -> PathBuf {
    let app = state.file_stem().unwrap_or_default().to_string_lossy();
    state.with_file_name(format!("{app}-cache")).join("library.json")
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

/// An error with the file it is about.
pub(crate) fn failed(path: &Path, error: impl Display) -> String {
    format!("{}: {error}", path.display())
}

fn is_writable(dir: &Path, app: &str) -> bool {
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
    use crate::library::Status;

    #[test]
    fn store_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mediahub.json");
        let store = Store::<SectionSettings>::load(path.clone());
        store.update(|s| {
            s.sources.push(Source {
                id: "s1".into(),
                path: "C:/Videos".into(),
                status: Status::unknown(),
            })
        });
        store.save().unwrap();
        let loaded = Store::<SectionSettings>::load(path.clone());
        assert_eq!(loaded.read(|s| s.sources.len()), 1);
    }

    #[test]
    fn write_atomically_leaves_no_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mediahub.json");
        write_atomically(&path, b"{}").unwrap();
        assert!(path.exists());
        assert!(!path.with_extension("tmp").exists());
    }
}
