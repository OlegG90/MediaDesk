//! The virtual library: sources (local and network folders) and the files a
//! scan finds in them. The cache keeps the last good list, so a source that is
//! off the network still shows what it had.

use crate::media::MediaType;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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

/// One file a scan found. `key` is the opaque id the window uses to refer to the
/// file; the backend resolves it back to `path`, which never leaves the core.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub key: String,
    pub path: PathBuf,
    /// The path relative to the source root, `/`-separated ("" for the root).
    pub folder: String,
    pub name: String,
    pub size: u64,
    pub mtime: u64,
    pub media_type: MediaType,
    pub source_id: String,
}

/// The entry as the window sees it: no path.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryInfo {
    pub key: String,
    pub folder: String,
    pub name: String,
    pub size: u64,
    pub mtime: u64,
    pub media_type: MediaType,
    pub source_id: String,
}

impl Entry {
    pub fn info(&self) -> EntryInfo {
        EntryInfo {
            key: self.key.clone(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            size: self.size,
            mtime: self.mtime,
            media_type: self.media_type,
            source_id: self.source_id.clone(),
        }
    }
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
            let rel = rel_path(&path, &source.path);
            let folder = rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            let key = format!("{}:{rel}", source.id);
            out.push(Entry {
                key,
                path,
                folder,
                name,
                size: meta.len(),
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

/// `path` relative to `root`, with `/` separators; falls back to the whole path
/// when it isn't under `root`.
fn rel_path(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().replace('\\', "/"))
}

/// The last scan's results, kept on disk so an unavailable source still shows
/// its files. Versioned: a cache from an older shape is ignored on load.
#[derive(Debug, Serialize, Deserialize)]
pub struct Cache {
    version: u32,
    pub statuses: BTreeMap<String, Status>,
    pub entries: BTreeMap<String, Vec<Entry>>,
}

const CACHE_VERSION: u32 = 2;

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

    /// The entry for `key`, if the last scan found it.
    pub fn resolve(&self, key: &str) -> Option<&Entry> {
        self.entries.values().flatten().find(|e| e.key == key)
    }
}

/// The library in use: the cache behind a lock, and the file it is kept in.
pub struct Library {
    cache: Mutex<Cache>,
    path: PathBuf,
}

impl Library {
    pub fn load(path: PathBuf) -> Self {
        Library { cache: Mutex::new(Cache::load(&path)), path }
    }

    /// Saves the cache. A failure is ignored: the next scan rebuilds it.
    pub fn save(&self) {
        let _ = self.cache.lock().unwrap().save(&self.path);
    }

    /// Resolves a file key back to its path, or fails when the key is unknown.
    pub fn resolve(&self, key: &str) -> Result<PathBuf, String> {
        let cache = self.cache.lock().unwrap();
        cache.resolve(key).map(|e| e.path.clone()).ok_or_else(|| "the file is gone".into())
    }

    /// The full entries of one media type, with their paths.
    pub fn entries_of(&self, media_type: MediaType) -> Vec<Entry> {
        self.collect(media_type, Entry::clone)
    }

    /// The files of one media type as the window sees them, sorted by name.
    pub fn entries(&self, media_type: MediaType) -> Vec<EntryInfo> {
        let mut out = self.collect(media_type, Entry::info);
        out.sort_by_key(|e| e.name.to_lowercase());
        out
    }

    fn collect<T>(&self, media_type: MediaType, f: impl Fn(&Entry) -> T) -> Vec<T> {
        let cache = self.cache.lock().unwrap();
        cache.entries.values().flatten().filter(|e| e.media_type == media_type).map(f).collect()
    }

    pub(crate) fn apply(&self, source_id: &str, status: Status, entries: Vec<Entry>) {
        self.cache.lock().unwrap().apply(source_id, status, entries);
    }

    pub(crate) fn remove(&self, source_id: &str) {
        self.cache.lock().unwrap().remove(source_id);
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
    fn key_and_folder_are_source_relative() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub/b.mkv"), b"b").unwrap();
        let (_, entries) = scan_source(&source(dir.path(), MediaType::Video));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, "s1:sub/b.mkv");
        assert_eq!(entries[0].folder, "sub");
        assert_eq!(entries[0].info().folder, "sub");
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
        assert_eq!(loaded.resolve("s1:a.mp4").map(|e| e.name.as_str()), Some("a.mp4"));
    }

    fn entry(name: &str, source_id: &str) -> Entry {
        Entry {
            key: format!("{source_id}:{name}"),
            path: PathBuf::from(name),
            folder: String::new(),
            name: name.into(),
            size: 1,
            mtime: 0,
            media_type: MediaType::Video,
            source_id: source_id.into(),
        }
    }
}
