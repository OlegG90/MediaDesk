//! The app's settings: the library's sources and the custom actions.

use crate::actions::Action;
use crate::library::Source;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The persisted settings, kept behind a lock so commands can read and update
/// them from any thread.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub tray: bool,
    #[serde(default)]
    pub breader_path: Option<String>,
    /// The name of the app last chosen in "Open with", by file extension.
    #[serde(default)]
    pub last_apps: BTreeMap<String, String>,
}

pub struct Store {
    inner: Mutex<Settings>,
    path: PathBuf,
}

impl Store {
    pub fn load(path: PathBuf) -> Self {
        let inner = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .unwrap_or_default();
        Store { inner: Mutex::new(inner), path }
    }

    pub fn read<R>(&self, f: impl FnOnce(&Settings) -> R) -> R {
        f(&self.inner.lock().unwrap())
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut Settings) -> R) -> R {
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

/// The library cache of `app` lives next to its state file, in `<app>-cache`.
pub fn cache_dir(state: &Path, app: &str) -> PathBuf {
    state.parent().unwrap_or(Path::new(".")).join(format!("{app}-cache"))
}

/// Writes `bytes` to `path` through a temp file, so a crash never leaves a
/// half-written file.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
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
    use crate::media::MediaType;

    #[test]
    fn store_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mediahub.json");
        let store = Store::load(path.clone());
        store.update(|s| {
            s.sources.push(Source {
                id: "s1".into(),
                media_type: MediaType::Video,
                path: "C:/Videos".into(),
                status: Status::unknown(),
            })
        });
        store.save().unwrap();
        let loaded = Store::load(path.clone());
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
