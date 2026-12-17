//! Scanning sources into the library: on demand, and in the background to pick
//! up sources that come back online.

use crate::library::{self, Entry, Source, State, Status};
use crate::media::MediaType;
use crate::section::Section;
use crate::store;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use tokio::time::timeout;

/// How long one source may take before it counts as unavailable. A folder on a
/// dead network share can block in `read_dir` for a long time; the timeout
/// abandons the scan so one source never holds the others up.
const SCAN_TIMEOUT: Duration = Duration::from_secs(20);

/// How often the poller wakes to retry offline sources.
const POLL_INTERVAL: Duration = Duration::from_secs(30);
/// The delay before the first retry of a failing source.
const POLL_BASE: Duration = Duration::from_secs(30);
/// The longest a source waits between retries.
const POLL_MAX: Duration = Duration::from_secs(600);

/// Adds a folder as a source and scans it once, right away.
pub async fn add_source(section: &Section, path: PathBuf) -> Result<Source, String> {
    let Section { store, library, media_type } = section;
    let mut source = store.update(|s| {
        if s.sources.iter().any(|src| src.is_at(&path)) {
            return Err("the folder is already in the list".to_string());
        }
        let id = store::next_id(s.sources.iter().map(|x| x.id.as_str()), "source");
        let source = Source { id, path: path.clone(), status: Status::unknown() };
        s.sources.push(source.clone());
        Ok(source)
    })?;
    store.save()?;
    library.notify();

    let (status, entries) = scan_with_timeout(source.clone(), *media_type).await;
    source.status = status.clone();
    record(section, &source, status, entries);
    store.save()?;
    library.save();
    Ok(source)
}

/// Removes a source and its cached entries.
pub fn remove_source(Section { store, library, .. }: &Section, id: &str) -> Result<(), String> {
    store.update(|s| s.sources.retain(|src| src.id != id));
    store.save()?;
    library.remove(id);
    library.save();
    Ok(())
}

/// Rescans every source in parallel, each with its own timeout: one source
/// hanging never blocks the others.
pub async fn rescan(section: &Section) -> Result<(), String> {
    let Section { store, library, media_type } = section;
    let media_type = *media_type;
    let mut scans = JoinSet::new();
    for source in store.read(|s| s.sources.clone()) {
        scans.spawn(async move { (scan_with_timeout(source.clone(), media_type).await, source) });
    }
    while let Some(scan) = scans.join_next().await {
        let ((status, entries), source) = scan.map_err(|e| e.to_string())?;
        record(section, &source, status, entries);
    }
    store.save()?;
    library.save();
    Ok(())
}

/// Where a file is as the section sees it.
#[derive(Debug, PartialEq)]
pub enum Found {
    /// In the library, under this key.
    Listed(String),
    /// In one of the section's folders, but not among the files it lists: hidden ones are left out.
    Unlisted,
    /// In none of the section's folders.
    Elsewhere,
    /// Can't be told: a folder it may be in didn't answer.
    Unknown,
}

/// Looks for the file at `path` in the section. A file newer than the last scan
/// is found too: its folder is then scanned again.
pub async fn find(section: &Section, path: &Path) -> Found {
    let Section { store, library, media_type } = section;
    if let Some(key) = library.key_of(path) {
        return Found::Listed(key);
    }
    let Some(file) = canonical(path.to_path_buf()).await else { return Found::Unknown };
    let Ok(file) = file else { return Found::Elsewhere };
    // The same folder can go by several names: a mapped drive, a share, a link.
    // Each source answers on its own, so a dead share holds up only itself.
    let mut roots = JoinSet::new();
    for source in store.read(|s| s.sources.clone()) {
        roots.spawn(async move { (canonical(source.path.clone()).await, source) });
    }
    let (mut places, mut silent) = (Vec::new(), false);
    while let Some(Ok((root, source))) = roots.join_next().await {
        match root {
            None => silent = true,
            Some(Ok(root)) => {
                if let Ok(inside) = file.strip_prefix(root) {
                    let path = source.path.join(inside);
                    places.push((source, path));
                }
            }
            Some(Err(_)) => {}
        }
    }
    if let Some(key) = places.iter().find_map(|(_, path)| library.key_of(path)) {
        return Found::Listed(key);
    }
    // A file newer than the last scan.
    let mut found = None;
    for (source, path) in &places {
        let (status, entries) = scan_with_timeout(source.clone(), *media_type).await;
        silent |= status.state == State::Unavailable;
        record(section, source, status, entries);
        found = library.key_of(path);
        if found.is_some() {
            break;
        }
    }
    if !places.is_empty() {
        let _ = store.save();
        library.save();
    }
    match (found, silent, places.is_empty()) {
        (Some(key), ..) => Found::Listed(key),
        (None, true, _) => Found::Unknown,
        (None, false, true) => Found::Elsewhere,
        (None, false, false) => Found::Unlisted,
    }
}

/// The path with links and `..` resolved; `None` when it didn't answer in time.
pub async fn canonical(path: PathBuf) -> Option<std::io::Result<PathBuf>> {
    let resolved = tokio::task::spawn_blocking(move || path.canonicalize());
    timeout(SCAN_TIMEOUT, resolved).await.ok()?.ok()
}

/// The path as people write it: without the `\\?\` that `canonical` puts in front.
pub fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => format!(r"\\{share}").into(),
        (None, Some(local)) => local.into(),
        (None, None) => path.to_path_buf(),
    }
}

/// Retries offline sources with backoff, forever, so a network share that comes
/// back is picked up without a manual rescan. Run it as a background task.
pub async fn poll(section: &Section) {
    let Section { store, library, media_type } = section;
    let mut failures: BTreeMap<String, u32> = BTreeMap::new();
    let mut next: BTreeMap<String, Instant> = BTreeMap::new();
    let mut tick = tokio::time::interval(POLL_INTERVAL);
    loop {
        tick.tick().await;
        let now = Instant::now();
        let sources = store.read(|s| s.sources.clone());
        let due = due_sources(&sources, &next, now);
        // Forget sources that came back or were removed; keep the rest's
        // backoff state so a still-offline source keeps backing off.
        let unavailable: Vec<String> = sources
            .iter()
            .filter(|src| matches!(src.status.state, State::Unavailable))
            .map(|src| src.id.clone())
            .collect();
        failures.retain(|id, _| unavailable.contains(id));
        next.retain(|id, _| unavailable.contains(id));
        for source in due {
            let id = source.id.clone();
            let (status, entries) = scan_with_timeout(source.clone(), *media_type).await;
            let state = status.state;
            record(section, &source, status, entries);
            match state {
                State::Unavailable => {
                    let n = failures.entry(id.clone()).or_insert(0);
                    *n = n.saturating_add(1);
                    next.insert(id, now + backoff(*n));
                }
                _ => {
                    failures.remove(&id);
                    next.remove(&id);
                }
            }
        }
        let _ = store.save();
        library.save();
    }
}

/// Scans one source on a blocking thread, with a hard timeout. On timeout the
/// blocking task is abandoned (the OS call may linger, but the scan is done).
async fn scan_with_timeout(source: Source, media_type: MediaType) -> (Status, Vec<Entry>) {
    let handle = tokio::task::spawn_blocking(move || library::scan_source(&source, media_type));
    match timeout(SCAN_TIMEOUT, handle).await {
        Ok(Ok((status, entries))) => (status, entries),
        Ok(Err(_)) => (Status::unavailable("the scan crashed"), Vec::new()),
        Err(_) => (Status::unavailable("the scan timed out"), Vec::new()),
    }
}

/// Records a scan's outcome on the source itself and in the library, unless
/// the source was removed while it was being scanned. Its id may then already
/// be another folder's.
fn record(Section { store, library, .. }: &Section, scanned: &Source, status: Status, entries: Vec<Entry>) {
    let is_same = |src: &Source| src.id == scanned.id && src.path == scanned.path;
    let before = store.update(|s| {
        let source = s.sources.iter_mut().find(|src| is_same(src))?;
        Some(std::mem::replace(&mut source.status, status.clone()))
    });
    let Some(before) = before else { return };
    let changed = before != status;
    library.apply(&scanned.id, status, entries);
    if changed {
        library.notify();
    }
}

/// The delay before retrying a source that has failed `failures` times in a row.
fn backoff(failures: u32) -> Duration {
    let shift = failures.saturating_sub(1).min(5);
    (POLL_BASE * 2u32.pow(shift)).min(POLL_MAX)
}

/// The sources to retry this tick: unavailable and past their next-retry time.
fn due_sources(sources: &[Source], next: &BTreeMap<String, Instant>, now: Instant) -> Vec<Source> {
    sources
        .iter()
        .filter(|src| matches!(src.status.state, State::Unavailable))
        .filter(|src| next.get(&src.id).is_none_or(|at| *at <= now))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff(1), Duration::from_secs(30));
        assert_eq!(backoff(2), Duration::from_secs(60));
        assert_eq!(backoff(3), Duration::from_secs(120));
        assert_eq!(backoff(7), Duration::from_secs(600));
    }

    #[test]
    fn due_sources_skips_not_yet_due() {
        let source = Source {
            id: "s1".into(),
            path: PathBuf::from("C:/v"),
            status: Status::unavailable("gone"),
        };
        let now = Instant::now();
        let mut next = BTreeMap::new();
        next.insert("s1".into(), now + Duration::from_secs(60));
        assert!(due_sources(std::slice::from_ref(&source), &next, now).is_empty());
        next.insert("s1".into(), now);
        assert_eq!(due_sources(std::slice::from_ref(&source), &next, now).len(), 1);
    }

    #[tokio::test]
    async fn a_late_scan_leaves_a_folder_with_the_same_id_alone() {
        let dir = tempfile::tempdir().unwrap();
        let app = tempfile::tempdir().unwrap();
        let section = Section::load(MediaType::Video, &app.path().join("vdesk.json"));
        let old = add_source(&section, dir.path().join("old")).await.unwrap();
        remove_source(&section, &old.id).unwrap();
        let new = add_source(&section, dir.path().into()).await.unwrap();
        assert_eq!(new.id, old.id);

        record(&section, &old, Status::unavailable("gone"), Vec::new());
        assert_eq!(section.store.read(|s| s.sources[0].status.clone()), Status::available());
    }

    #[test]
    fn plain_paths_lose_the_long_path_prefix() {
        assert_eq!(plain(Path::new(r"\\?\C:\Films")), Path::new(r"C:\Films"));
        assert_eq!(plain(Path::new(r"\\?\UNC\nas\films")), Path::new(r"\\nas\films"));
        assert_eq!(plain(Path::new(r"D:\x")), Path::new(r"D:\x"));
    }

    #[tokio::test]
    async fn finds_a_file_by_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let films = dir.path().join("Films");
        std::fs::create_dir_all(films.join("new")).unwrap();
        std::fs::write(films.join("a.mkv"), b"a").unwrap();
        let section = Section::load(MediaType::Video, &dir.path().join("vdesk.json"));
        add_source(&section, films.clone()).await.unwrap();
        let listed = |key: &str| Found::Listed(key.into());

        assert_eq!(find(&section, &films.join("a.mkv")).await, listed("source-1:a.mkv"));
        assert_eq!(find(&section, &films.join("new").join("..").join("a.mkv")).await, listed("source-1:a.mkv"));
        // Newer than the scan.
        std::fs::write(films.join("new").join("b.mkv"), b"b").unwrap();
        assert_eq!(find(&section, &films.join("new").join("b.mkv")).await, listed("source-1:new/b.mkv"));

        std::fs::write(films.join(".hidden"), b"").unwrap();
        assert_eq!(find(&section, &films.join(".hidden")).await, Found::Unlisted);
        std::fs::write(dir.path().join("c.mkv"), b"c").unwrap();
        assert_eq!(find(&section, &dir.path().join("c.mkv")).await, Found::Elsewhere);
    }

    /// The library and settings survive a reload after a source is added,
    /// rescanned and removed.
    #[tokio::test]
    async fn add_rescan_and_remove_a_source() {
        let media = tempfile::tempdir().unwrap();
        std::fs::write(media.path().join("a.mp4"), b"a").unwrap();
        let app = tempfile::tempdir().unwrap();
        let state = app.path().join("vdesk.json");
        let load = || Section::load(MediaType::Video, &state);
        let section = load();

        let source = add_source(&section, media.path().into()).await.unwrap();
        assert_eq!(source.id, "source-1");
        assert!(add_source(&section, media.path().into()).await.is_err());
        assert_eq!(source.status, Status::available());
        assert_eq!(load().library.entries().len(), 1);
        assert_eq!(load().store.read(|s| s.sources.clone()), vec![source]);

        std::fs::write(media.path().join("b.mp4"), b"b").unwrap();
        rescan(&section).await.unwrap();
        assert_eq!(section.library.entries().len(), 2);

        remove_source(&section, "source-1").unwrap();
        assert!(load().library.entries().is_empty());
        assert!(load().store.read(|s| s.sources.is_empty()));
    }
}
