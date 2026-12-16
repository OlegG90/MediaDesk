//! The virtual library: sources (local and network folders) and the files a
//! scan finds in them. The cache keeps the last good list, so a source that is
//! off the network still shows what it had.

use crate::fingerprint;
use crate::media::MediaType;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// A folder the library watches, local or on the network (UNC).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub media_type: MediaType,
    pub path: PathBuf,
    #[serde(default)]
    pub status: Status,
}

/// Whether a source's folder is reachable, and why not.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Unknown,
    Available,
    Unavailable,
}

impl Status {
    pub fn unknown() -> Self {
        Self::default()
    }

    pub fn available() -> Self {
        Self { state: State::Available, reason: None }
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self { state: State::Unavailable, reason: Some(reason.into()) }
    }
}

/// One file a scan found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub key: String,
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mtime: u64,
    pub media_type: MediaType,
    pub source_id: String,
}

/// Scans one source. The UI calls this on a background thread: a source on a
/// dead network share can block in `read_dir` for a long time, which is fine
/// there but must never touch the UI thread. An error marks the source
/// unavailable with a reason; the last good entries stay in the cache.
pub fn scan_source(source: &Source) -> (Status, Vec<Entry>) {
    match scan_dir(&source.path, source) {
        Ok(mut entries) => {
            entries.sort_by_key(|e| e.name.to_lowercase());
            (Status::available(), entries)
        }
        Err(reason) => (Status::unavailable(reason), Vec::new()),
    }
}

fn scan_dir(root: &Path, source: &Source) -> Result<Vec<Entry>, String> {
    if !root.exists() {
        return Err("the folder does not exist".into());
    }
    if !root.is_dir() {
        return Err("the path is not a folder".into());
    }
    let mut entries = Vec::new();
    walk(root, source, &mut entries)?;
    Ok(entries)
}

fn walk(dir: &Path, source: &Source, out: &mut Vec<Entry>) -> Result<(), String> {
    let read = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for item in read {
        let item = item.map_err(|e| e.to_string())?;
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        if item.file_type().map_err(|e| e.to_string())?.is_dir() {
            walk(&path, source, out)?;
        } else if source.media_type.matches(&name) {
            let meta = item.metadata().map_err(|e| e.to_string())?;
            let size = meta.len();
            out.push(Entry {
                key: fingerprint::of(&path)
                    .unwrap_or_else(|_| format!("{}-{size}", path.display())),
                path,
                name,
                size,
                mtime: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
                media_type: source.media_type,
                source_id: source.id.clone(),
            });
        }
    }
    Ok(())
}

/// The last scan's results, kept on disk so an unavailable source still shows
/// its files. Versioned: a cache from an older shape is ignored on load.
#[derive(Debug, Serialize, Deserialize)]
pub struct Cache {
    version: u32,
    pub statuses: BTreeMap<String, Status>,
    pub entries: BTreeMap<String, Vec<Entry>>,
}

const CACHE_VERSION: u32 = 1;

impl Default for Cache {
    fn default() -> Self {
        Self { version: CACHE_VERSION, statuses: BTreeMap::new(), entries: BTreeMap::new() }
    }
}

impl Cache {
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Cache>(&bytes).ok())
            .filter(|c| c.version == CACHE_VERSION)
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        crate::store::write_atomically(path, &bytes)
    }

    /// Records a source's scan outcome, keeping the old entries when it failed.
    pub fn apply(&mut self, source_id: &str, status: Status, entries: Vec<Entry>) {
        self.statuses.insert(source_id.to_string(), status.clone());
        if matches!(status.state, State::Available) {
            self.entries.insert(source_id.to_string(), entries);
        }
    }

    pub fn remove(&mut self, source_id: &str) {
        self.statuses.remove(source_id);
        self.entries.remove(source_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn source(dir: &Path, media_type: MediaType) -> Source {
        Source { id: "s1".into(), media_type, path: dir.to_path_buf(), status: Status::unknown() }
    }

    #[test]
    fn scan_lists_matching_files_recursively() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("a.mp4"), b"a").unwrap();
        fs::write(dir.path().join("sub/b.mkv"), b"b").unwrap();
        fs::write(dir.path().join("c.txt"), b"c").unwrap();
        let (status, entries) = scan_source(&source(dir.path(), MediaType::Video));
        assert_eq!(status, Status::available());
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["a.mp4", "b.mkv"]);
    }

    #[test]
    fn missing_folder_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone");
        let (status, entries) = scan_source(&source(&gone, MediaType::Music));
        assert!(matches!(status.state, State::Unavailable));
        assert!(entries.is_empty());
    }

    #[test]
    fn cache_keeps_last_entries_on_failure() {
        let mut cache = Cache::default();
        cache.apply("s1", Status::available(), vec![entry("a.mp4", "s1")]);
        cache.apply("s1", Status::unavailable("gone"), vec![]);
        assert_eq!(cache.entries.get("s1").map(Vec::len).unwrap_or(0), 1);
    }

    #[test]
    fn cache_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let mut cache = Cache::default();
        cache.apply("s1", Status::available(), vec![entry("a.mp4", "s1")]);
        cache.save(&path).unwrap();
        let loaded = Cache::load(&path);
        assert_eq!(loaded.entries.get("s1").map(Vec::len).unwrap_or(0), 1);
    }

    fn entry(name: &str, source_id: &str) -> Entry {
        Entry {
            key: format!("{source_id}:{name}"),
            path: PathBuf::from(name),
            name: name.into(),
            size: 1,
            mtime: 0,
            media_type: MediaType::Video,
            source_id: source_id.into(),
        }
    }
}
