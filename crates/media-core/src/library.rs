//! The virtual library: sources (local and network folders) and the files a
//! scan finds in them. The cache keeps the last good list, so a source that is
//! off the network still shows what it had.

use crate::media::{self, FileKind};
use crate::rename::stem;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::watch;

/// A folder the library watches, local or on the network (UNC).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub path: PathBuf,
    /// What the user calls it, when that isn't the folder's own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Status,
}

/// The source as the window sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    #[serde(flatten)]
    pub source: Source,
    /// The folder is on another computer: a UNC path or a mapped drive.
    pub network: bool,
    /// The folders in it without files, `/`-separated.
    pub empty: Vec<String>,
}

impl Source {
    pub fn info(&self, library: &Library) -> SourceInfo {
        SourceInfo { source: self.clone(), network: is_network(&self.path), empty: library.empty_folders(&self.id) }
    }

    /// Whether this is the folder at `path`; Windows ignores the case.
    pub(crate) fn is_at(&self, path: &Path) -> bool {
        lower(&self.path) == lower(path)
    }
}

/// The path in small letters, for Windows, which doesn't tell them apart.
pub(crate) fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Whether the path leads to another computer: a UNC path or a mapped drive.
pub fn is_network(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    match prefix.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => drive_type(letter) == DRIVE_REMOTE,
        _ => false,
    }
}

/// Whether Windows keeps a Recycle Bin for the path: only disks that stay in the
/// computer have one.
pub fn has_bin(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    matches!(prefix.kind(), Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) if drive_type(letter) == DRIVE_FIXED)
}

const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;

#[cfg(windows)]
fn drive_type(letter: u8) -> u32 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let root = [letter.into(), b':'.into(), b'\\'.into(), 0u16];
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    unsafe { GetDriveTypeW(root.as_ptr()) }
}

#[cfg(not(windows))]
fn drive_type(_letter: u8) -> u32 {
    0
}

/// Whether a source's folder is reachable, and why not.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The network folder wants a name and password.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sign_in: bool,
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
    pub fn available() -> Self {
        Self { state: State::Available, ..Self::default() }
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self { state: State::Unavailable, reason: Some(reason.into()), sign_in: false }
    }

    /// Why the folder at `root` can't be opened.
    fn closed(root: &Path, error: &io::Error) -> Self {
        if is_network(root) && error.raw_os_error().is_some_and(|code| SIGN_IN_ERRORS.contains(&code)) {
            return Self { sign_in: true, ..Self::unavailable("it needs a name and password") };
        }
        Self::unavailable(match error.kind() {
            io::ErrorKind::NotFound if is_network(root) => "the folder does not exist or its computer is off".into(),
            io::ErrorKind::NotFound => "the folder does not exist".into(),
            io::ErrorKind::NotADirectory => "the path is not a folder".into(),
            _ => error.to_string(),
        })
    }
}

/// What Windows answers when a network folder doesn't accept who asks: access
/// denied, a wrong password or name, guests not let in, an account that can't
/// sign in there, and a password that ran out.
const SIGN_IN_ERRORS: &[i32] = &[5, 86, 1272, 1326, 1327, 1330, 1331, 1385, 1907, 2202];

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
    pub source_id: String,
    /// A cache from before kinds lists only videos; Music's get theirs when it is moved.
    #[serde(default)]
    pub kind: FileKind,
}

/// What is read from a file for the list: its codec, and the words of its tags
/// for the search.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Content {
    /// `None` when the file has no codec to show.
    pub codec: Option<String>,
    /// `None` for a file that is of a type without tags.
    #[serde(default)]
    pub words: Option<String>,
}

/// What was read from a file; it holds while the file's size and time do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContentRecord {
    size: u64,
    mtime: u64,
    #[serde(flatten)]
    content: Content,
}

impl ContentRecord {
    fn fits(&self, entry: &Entry) -> bool {
        self.size == entry.size && self.mtime == entry.mtime
    }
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
    pub source_id: String,
    pub kind: FileKind,
    /// Its tags can be read and written.
    pub tags: bool,
    /// `None` until the file has been read, or when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    /// The title, artist and album in its tags, for the search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
}

impl Entry {
    /// The entry with what was read from the file.
    fn info(&self, Content { codec, words }: Content) -> EntryInfo {
        EntryInfo {
            key: self.key.clone(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            size: self.size,
            mtime: self.mtime,
            source_id: self.source_id.clone(),
            kind: self.kind,
            tags: media::has_tags(&self.name),
            codec,
            words,
        }
    }
}

/// What a scan found in a source.
#[derive(Debug, Default)]
pub struct Scan {
    pub entries: Vec<Entry>,
    /// The folders with nothing to list in or below them, as in `Entry::folder`.
    /// All others follow from the entries.
    pub empty: Vec<String>,
}

/// Scans one source. The scanner calls this on a background thread: a source on a
/// dead network share can block in `read_dir` for a long time, which is fine
/// there but must never touch the UI thread. An error marks the source
/// unavailable with a reason; the last good entries stay in the cache.
pub fn scan_source(source: &Source) -> (Status, Scan) {
    let status = try_folder(&source.path);
    if status.state != State::Available {
        return (status, Scan::default());
    }
    let mut scan = Scan::default();
    match walk(&source.path, source, &mut scan) {
        Ok(()) => {
            scan.entries.sort_by_key(|e| e.name.to_lowercase());
            scan.empty.sort();
            (Status::available(), scan)
        }
        Err(reason) => (Status::unavailable(reason), Scan::default()),
    }
}

/// Whether the folder can be opened. Blocks while its computer doesn't answer.
pub fn try_folder(path: &Path) -> Status {
    // Opening it tells more than asking whether it is there.
    match std::fs::read_dir(path) {
        Ok(_) => Status::available(),
        Err(error) => Status::closed(path, &error),
    }
}

/// What the name of a file ends in while the app still writes it. No list shows it.
pub const PART: &str = ".mediadesk-part";

fn walk(dir: &Path, source: &Source, out: &mut Scan) -> Result<(), String> {
    let read = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for item in read {
        let item = item.map_err(|e| e.to_string())?;
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        let file_type = item.file_type().map_err(|e| e.to_string())?;
        if file_type.is_symlink() && path.is_dir() {
            // A link to a folder could lead back here.
            continue;
        }
        if file_type.is_dir() {
            // The recycle bin and the like: not the user's, and often closed to them.
            let meta = item.metadata();
            if meta.as_ref().is_ok_and(is_system) {
                continue;
            }
            let (files, empty) = (out.entries.len(), out.empty.len());
            walk(&path, source, out)?;
            if name.starts_with('.') || meta.is_ok_and(|meta| is_hidden(&meta)) {
                // It shows only for the files in it.
                out.empty.truncate(empty);
            } else if (out.entries.len(), out.empty.len()) == (files, empty) {
                out.empty.push(rel_path(&path, &source.path));
            }
        } else {
            if name.ends_with(PART) {
                continue;
            }
            let kind = FileKind::of(&name);
            let meta = item.metadata().map_err(|e| e.to_string())?;
            if kind == FileKind::Other && (is_hidden(&meta) || name.starts_with('.')) {
                continue;
            }
            let rel = rel_path(&path, &source.path);
            let folder = rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            let key = format!("{}:{rel}", source.id);
            out.entries.push(Entry {
                key,
                path,
                folder,
                name,
                size: meta.len(),
                mtime: modified(&meta),
                source_id: source.id.clone(),
                kind,
            });
        }
    }
    Ok(())
}

/// When the file was last written, in seconds since 1970.
pub(crate) fn modified(meta: &std::fs::Metadata) -> u64 {
    let since = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    since.map_or(0, |d| d.as_secs())
}

/// Whether the file at `path` still has this size and time.
pub(crate) fn is_unchanged(path: &Path, size: u64, mtime: u64) -> std::io::Result<bool> {
    path.symlink_metadata().map(|meta| meta.len() == size && modified(&meta) == mtime)
}

#[cfg(windows)]
fn has_attributes(meta: &std::fs::Metadata, all: u32) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & all == all
}

#[cfg(not(windows))]
fn has_attributes(_meta: &std::fs::Metadata, _all: u32) -> bool {
    false
}

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;

fn is_hidden(meta: &std::fs::Metadata) -> bool {
    has_attributes(meta, HIDDEN)
}

fn is_system(meta: &std::fs::Metadata) -> bool {
    has_attributes(meta, HIDDEN | SYSTEM)
}

/// Whether it is a link, which could lead back to where it is, or a folder like
/// the recycle bin, which isn't the user's.
pub(crate) fn is_link_or_system(meta: &std::fs::Metadata) -> bool {
    meta.is_symlink() || is_system(meta)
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
    /// The folders without files of each source.
    #[serde(default)]
    empty: BTreeMap<String, Vec<String>>,
    /// What was read from the files, by entry key; first it was codecs alone.
    #[serde(default)]
    pub(crate) codecs: BTreeMap<String, ContentRecord>,
}

const CACHE_VERSION: u32 = 2;

impl Default for Cache {
    fn default() -> Self {
        Self {
            version: CACHE_VERSION,
            statuses: BTreeMap::new(),
            entries: BTreeMap::new(),
            empty: BTreeMap::new(),
            codecs: BTreeMap::new(),
        }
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
    /// Returns whether anything changed.
    pub fn apply(&mut self, source_id: &str, status: Status, Scan { entries, empty }: Scan) -> bool {
        let available = matches!(status.state, State::Available);
        let mut changed = self.statuses.insert(source_id.to_string(), status.clone()) != Some(status);
        if available {
            let keys: HashSet<&str> = entries.iter().map(|e| e.key.as_str()).collect();
            self.codecs.retain(|key, _| !is_key_of(key, source_id) || keys.contains(key.as_str()));
            drop(keys);
            changed |= self.entries.get(source_id) != Some(&entries);
            self.entries.insert(source_id.to_string(), entries);
            changed |= self.empty.get(source_id) != Some(&empty);
            self.empty.insert(source_id.to_string(), empty);
        }
        changed
    }

    /// Takes over what another cache has about the source `theirs`, which is `ours` here.
    pub(crate) fn adopt(&mut self, other: &Cache, theirs: &str, ours: &str) {
        let key_here = |key: &str| format!("{ours}{}", &key[theirs.len()..]);
        if let Some(status) = other.statuses.get(theirs) {
            self.statuses.insert(ours.into(), status.clone());
        }
        if let Some(entries) = other.entries.get(theirs) {
            let entries = entries.iter().filter(|entry| is_key_of(&entry.key, theirs)).cloned();
            let entries = entries.map(|entry| Entry { key: key_here(&entry.key), source_id: ours.into(), ..entry });
            self.entries.insert(ours.into(), entries.collect());
        }
        if let Some(empty) = other.empty.get(theirs) {
            self.empty.insert(ours.into(), empty.clone());
        }
        let codecs = other.codecs.iter().filter(|(key, _)| is_key_of(key, theirs));
        self.codecs.extend(codecs.map(|(key, record)| (key_here(key), record.clone())));
    }

    pub fn remove(&mut self, source_id: &str) {
        self.statuses.remove(source_id);
        self.entries.remove(source_id);
        self.empty.remove(source_id);
        self.codecs.retain(|key, _| !is_key_of(key, source_id));
    }

    fn is_within_reach(&self, entry: &Entry) -> bool {
        self.statuses.get(&entry.source_id).is_some_and(|status| status.state == State::Available)
    }

    /// The entry's codec, when it is known and there is one.
    pub(crate) fn codec(&self, entry: &Entry) -> Option<String> {
        self.content_record(entry)?.content.codec.clone()
    }

    /// What was read from the entry's file, if that was since the file last changed.
    fn content_record(&self, entry: &Entry) -> Option<&ContentRecord> {
        self.codecs.get(&entry.key).filter(|record| record.fits(entry))
    }

    /// Whether the file was read; a cache from before the tags' words lacks them.
    fn is_read(&self, entry: &Entry) -> bool {
        self.content_record(entry).is_some_and(|record| record.content.words.is_some() || !media::has_tags(&entry.name))
    }

    /// Records what was read, unless the file is gone or changed since it was read.
    fn set_content(&mut self, entry: &Entry, content: Content) -> bool {
        let current = self.entries.get(&entry.source_id).is_some_and(|entries| entries.contains(entry));
        if current {
            self.codecs.insert(entry.key.clone(), ContentRecord { size: entry.size, mtime: entry.mtime, content });
        }
        current
    }

    /// The entry for `key`, if the last scan found it.
    pub fn resolve(&self, key: &str) -> Option<&Entry> {
        self.entries.values().flatten().find(|e| e.key == key)
    }
}

/// Whether a file name is `stem` and, after a dot, something more.
fn carries_name(name: &str, stem: &str) -> bool {
    let (Some(start), Some(rest)) = (name.get(..stem.len()), name.get(stem.len()..)) else { return false };
    rest.starts_with('.') && start.to_lowercase() == stem.to_lowercase()
}

/// Whether an entry key belongs to a source.
fn is_key_of(key: &str, source_id: &str) -> bool {
    key.strip_prefix(source_id).is_some_and(|rest| rest.starts_with(':'))
}

/// The library in use: the cache behind a lock, and the file it is kept in.
pub struct Library {
    cache: Mutex<Cache>,
    path: PathBuf,
    /// Counts the changes, for whoever shows the library.
    revision: watch::Sender<u64>,
    /// The revision the file on disk has.
    saved: AtomicU64,
    /// Wakes after every scan, changes or not, for whoever reads the files.
    scans: watch::Sender<()>,
}

impl Library {
    pub fn load(path: PathBuf) -> Self {
        Library { cache: Mutex::new(Cache::load(&path)), path, revision: watch::Sender::new(0), saved: AtomicU64::new(0), scans: watch::Sender::new(()) }
    }

    /// Follows the library: the receiver wakes after every change.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.revision.subscribe()
    }

    pub(crate) fn scans(&self) -> watch::Receiver<()> {
        self.scans.subscribe()
    }

    /// Saves the cache if it changed. A failure is ignored: what is lost is
    /// read from the folders again.
    pub fn save(&self) {
        let revision = *self.revision.borrow();
        if revision == self.saved.load(Ordering::Relaxed) {
            return;
        }
        if self.cache.lock().unwrap().save(&self.path).is_ok() {
            self.saved.store(revision, Ordering::Relaxed);
        }
    }

    /// The file behind a key as the last scan found it, or an error when the
    /// key is unknown.
    pub fn entry(&self, key: &str) -> Result<Entry, String> {
        self.cache.lock().unwrap().resolve(key).cloned().ok_or_else(|| "the file is gone".into())
    }

    /// The key of the file at `path`, if the last scan found it there.
    pub(crate) fn key_of(&self, path: &Path) -> Option<String> {
        let path = lower(path);
        self.collect(|_, entry| (lower(&entry.path) == path).then(|| entry.key.clone())).pop()
    }

    /// Resolves a file key back to its path, or fails when the key is unknown.
    pub fn resolve(&self, key: &str) -> Result<PathBuf, String> {
        self.entry(key).map(|e| e.path)
    }

    /// The entries with these keys, by key; those that are gone are left out.
    pub fn entries_of(&self, keys: &[String]) -> HashMap<String, Entry> {
        let keys: HashSet<&str> = keys.iter().map(String::as_str).collect();
        let wanted = self.collect(|_, entry| keys.contains(entry.key.as_str()).then(|| (entry.key.clone(), entry.clone())));
        wanted.into_iter().collect()
    }

    /// The files in a folder of a source and in the folders within it, if the
    /// source is within reach. `folder` is `/`-separated; empty is the source.
    pub fn inside(&self, source_id: &str, folder: &str) -> Vec<Entry> {
        let is_in = |entry: &Entry| {
            folder.is_empty() || entry.folder == folder || entry.folder.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
        };
        self.collect(|cache, entry| (entry.source_id == source_id && is_in(entry) && cache.is_within_reach(entry)).then(|| entry.clone()))
    }

    /// The entries with these keys that are in the sources within reach.
    pub fn within_reach(&self, keys: &[String]) -> Vec<Entry> {
        let keys: HashSet<&str> = keys.iter().map(String::as_str).collect();
        self.collect(|cache, entry| {
            (keys.contains(entry.key.as_str()) && cache.is_within_reach(entry)).then(|| entry.clone())
        })
    }

    /// For each of these files, the separate sound tracks and subtitles beside
    /// it that carry its name, when it is a video: `Film.ukr.srt` for
    /// `Film.mkv`. One that fits several videos goes to the longest name.
    pub fn beside(&self, files: &[Entry]) -> Vec<Vec<Entry>> {
        let all = self.collect(|_, entry| (!matches!(entry.kind, FileKind::Book | FileKind::Other)).then(|| entry.clone()));
        let mut videos: HashMap<(&str, &str), Vec<&Entry>> = HashMap::new();
        for entry in all.iter().filter(|entry| entry.kind == FileKind::Video) {
            videos.entry((&entry.source_id, &entry.folder)).or_default().push(entry);
        }
        let mut found: HashMap<&str, Vec<Entry>> = HashMap::new();
        for entry in all.iter().filter(|entry| entry.kind != FileKind::Video) {
            let near = videos.get(&(entry.source_id.as_str(), entry.folder.as_str())).into_iter().flatten();
            let owner = near.filter(|file| carries_name(&entry.name, stem(&file.name))).max_by_key(|file| stem(&file.name).len());
            if let Some(owner) = owner {
                found.entry(&owner.key).or_default().push(entry.clone());
            }
        }
        files.iter().map(|file| found.remove(file.key.as_str()).unwrap_or_default()).collect()
    }

    /// The files as the window sees them.
    pub fn entries(&self) -> Vec<EntryInfo> {
        self.collect(|cache, entry| {
            Some(entry.info(cache.content_record(entry).map(|record| record.content.clone()).unwrap_or_default()))
        })
    }

    /// The folders of the source that the last scan found without files.
    pub fn empty_folders(&self, source_id: &str) -> Vec<String> {
        self.cache.lock().unwrap().empty.get(source_id).cloned().unwrap_or_default()
    }

    /// The files that are still to be read, in the sources within reach.
    pub(crate) fn unread(&self) -> Vec<Entry> {
        self.collect(|cache, entry| {
            (entry.kind.plays() && cache.is_within_reach(entry) && !cache.is_read(entry)).then(|| entry.clone())
        })
    }

    fn collect<T>(&self, f: impl Fn(&Cache, &Entry) -> Option<T>) -> Vec<T> {
        let cache = self.cache.lock().unwrap();
        cache.entries.values().flatten().filter_map(|e| f(&cache, e)).collect()
    }

    pub(crate) fn apply(&self, source_id: &str, status: Status, scan: Scan) {
        let changed = self.cache.lock().unwrap().apply(source_id, status, scan);
        if changed {
            self.notify();
        }
        self.scans.send_replace(());
    }

    pub(crate) fn remove(&self, source_id: &str) {
        self.cache.lock().unwrap().remove(source_id);
        self.notify();
    }

    pub(crate) fn set_content(&self, entry: &Entry, content: Content) {
        let changed = self.cache.lock().unwrap().set_content(entry, content);
        if changed {
            self.notify();
        }
    }

    /// Counts a change, here or in the sources' own status.
    pub(crate) fn notify(&self) {
        self.revision.send_modify(|n| *n = n.wrapping_add(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn h264() -> Content {
        Content { codec: Some("h264".into()), words: None }
    }

    fn files<const N: usize>(entries: [Entry; N]) -> Scan {
        Scan { entries: entries.into(), empty: Vec::new() }
    }

    fn source(dir: &Path) -> Source {
        Source { id: "s1".into(), path: dir.to_path_buf(), ..Source::default() }
    }

    #[test]
    fn scan_lists_files_recursively_with_their_kinds() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("a.mp4"), b"a").unwrap();
        fs::write(dir.path().join("sub/b.mkv"), b"b").unwrap();
        fs::write(dir.path().join("c.txt"), b"c").unwrap();
        let (status, scan) = scan_source(&source(dir.path()));
        assert_eq!(status, Status::available());
        let kinds: Vec<_> = scan.entries.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(kinds, vec![("a.mp4", FileKind::Video), ("b.mkv", FileKind::Video), ("c.txt", FileKind::Other)]);
    }

    #[test]
    fn key_and_folder_are_source_relative() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub/b.mkv"), b"b").unwrap();
        let (_, Scan { entries, .. }) = scan_source(&source(dir.path()));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, "s1:sub/b.mkv");
        assert_eq!(entries[0].folder, "sub");
        assert_eq!(entries[0].info(Content::default()).folder, "sub");
    }

    #[test]
    fn folders_without_files_are_listed_apart() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["full/none", "outer/inner", ".git/refs", "hidden"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        fs::write(dir.path().join("full/a.mkv"), b"a").unwrap();
        fs::write(dir.path().join("hidden/.nothing"), b"").unwrap();
        let (status, scan) = scan_source(&source(dir.path()));
        assert_eq!(scan.empty, ["full/none", "hidden", "outer/inner"]);
        let mut cache = Cache::default();
        assert!(cache.apply("s1", status.clone(), scan));
        fs::create_dir(dir.path().join("new")).unwrap();
        assert!(cache.apply("s1", status, scan_source(&source(dir.path())).1));
        assert_eq!(cache.empty["s1"].len(), 4);
    }

    #[test]
    fn missing_folder_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone");
        let (status, scan) = scan_source(&source(&gone));
        assert!(matches!(status.state, State::Unavailable));
        assert!(scan.entries.is_empty());
    }

    #[test]
    fn only_a_network_folder_asks_to_sign_in() {
        let (share, denied) = (Path::new(r"\\nas\films"), io::Error::from_raw_os_error(5));
        assert!(Status::closed(share, &denied).sign_in);
        assert!(!Status::closed(Path::new(r"C:\films"), &denied).sign_in);
        assert!(!Status::closed(share, &io::Error::from_raw_os_error(53)).sign_in);
    }

    #[test]
    fn cache_keeps_last_entries_on_failure() {
        let mut cache = Cache::default();
        cache.apply("s1", Status::available(), files([entry("a.mp4", "s1")]));
        cache.apply("s1", Status::unavailable("gone"), Scan::default());
        assert_eq!(cache.entries.get("s1").map(Vec::len).unwrap_or(0), 1);
    }

    #[test]
    fn cache_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        let mut cache = Cache::default();
        cache.apply("s1", Status::available(), files([entry("a.mp4", "s1")]));
        cache.save(&path).unwrap();
        let loaded = Cache::load(&path);
        assert_eq!(loaded.entries.get("s1").map(Vec::len).unwrap_or(0), 1);
        assert_eq!(loaded.resolve("s1:a.mp4").map(|e| e.name.as_str()), Some("a.mp4"));
    }

    #[test]
    fn a_codec_holds_until_the_file_changes() {
        let mut cache = Cache::default();
        let file = entry("a.mp4", "s1");
        cache.apply("s1", Status::available(), files([file.clone()]));
        cache.apply("s10", Status::available(), files([entry("b.mp4", "s10")]));
        assert!(cache.set_content(&file, h264()));
        assert!(cache.set_content(&entry("b.mp4", "s10"), Content::default()));

        assert!(!cache.apply("s1", Status::available(), files([file.clone()])));
        assert_eq!(cache.codec(&file).as_deref(), Some("h264"));
        cache.apply("s1", Status::unavailable("gone"), Scan::default());
        assert!(cache.codec(&file).is_some());

        let grown = Entry { size: 2, ..file.clone() };
        assert!(cache.apply("s1", Status::available(), files([grown.clone()])));
        assert!(cache.codec(&grown).is_none());
        assert!(!cache.set_content(&file, h264()));

        cache.remove("s1");
        assert_eq!(cache.codecs.keys().collect::<Vec<_>>(), vec!["s10:b.mp4"]);
    }

    #[test]
    fn finds_what_carries_a_files_name() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["Film.mkv", "Film.2.mkv", "film.srt", "Film.2.ukr.ac3", "Filmed.srt", "Film.txt"] {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        let library = Library::load(dir.path().join("cache/library.json"));
        let (status, scan) = scan_source(&source(dir.path()));
        library.apply("s1", status, scan);
        let films = [library.entry("s1:Film.mkv").unwrap(), library.entry("s1:Film.2.mkv").unwrap()];
        let names = |beside: &Vec<Entry>| beside.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        let beside = library.beside(&films);
        assert_eq!(names(&beside[0]), ["film.srt"]);
        assert_eq!(names(&beside[1]), ["Film.2.ukr.ac3"]);
    }

    #[test]
    fn loads_a_cache_from_before_codecs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        fs::write(&path, r#"{"version":2,"statuses":{"s1":{"state":"available"}},"entries":{"s1":[]}}"#).unwrap();
        assert!(Cache::load(&path).statuses.contains_key("s1"));
    }

    #[cfg(windows)]
    #[test]
    fn a_share_is_a_network_folder() {
        assert!(is_network(Path::new(r"\\nas\films")));
        assert!(!is_network(Path::new(r"C:\films")));
    }

    fn entry(name: &str, source_id: &str) -> Entry {
        Entry {
            key: format!("{source_id}:{name}"),
            path: PathBuf::from(name),
            folder: String::new(),
            name: name.into(),
            size: 1,
            mtime: 0,
            source_id: source_id.into(),
            kind: FileKind::Video,
        }
    }

    #[test]
    fn a_record_without_the_words_of_the_tags_is_read_again() {
        let mut cache = Cache::default();
        let (song, film) = (entry("a.mp3", "s1"), entry("b.mkv", "s1"));
        cache.apply("s1", Status::available(), files([song.clone(), film.clone()]));
        for file in [&song, &film] {
            let old = format!(r#"{{"size": {}, "mtime": {}, "codec": "x"}}"#, file.size, file.mtime);
            cache.codecs.insert(file.key.clone(), serde_json::from_str(&old).unwrap());
        }
        assert!(!cache.is_read(&song) && cache.is_read(&film));
        assert_eq!(cache.codec(&song).as_deref(), Some("x"));
        cache.set_content(&song, Content { codec: None, words: Some(String::new()) });
        assert!(cache.is_read(&song));
    }
}
