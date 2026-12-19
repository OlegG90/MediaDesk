//! Scanning sources into the library: on demand, and in the background to pick
//! up sources that come back online.

use crate::library::{self, Entry, Source, State, Status};
use crate::desk::Desk;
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

/// Adds a folder to Media and scans it once, right away. One that was kept out
/// of Media is shown there.
pub async fn add_source(desk: &Desk, path: PathBuf) -> Result<Source, String> {
    let hidden = desk.store.read(|s| s.sources.iter().find(|src| src.hidden && src.is_at(&path)).map(|src| src.id.clone()));
    match hidden {
        Some(id) => set_hidden(desk, &id, false).await,
        None => add(desk, Source { path, ..Source::default() }).await,
    }
}

/// Adds the folder as it is given, but for its id, and scans it once, right away.
pub async fn add(desk: &Desk, mut source: Source) -> Result<Source, String> {
    let Desk { store, library } = desk;
    store.update(|s| {
        if s.sources.iter().any(|src| src.is_at(&source.path)) {
            return Err("the folder is already in the list".to_string());
        }
        source.id = store::next_id(s.sources.iter().map(|x| x.id.as_str()), "source");
        s.sources.push(source.clone());
        Ok(())
    })?;
    store.save()?;
    library.notify();
    scan(desk, source).await
}

/// Keeps a folder out of Media, or shows it there and scans it.
pub async fn set_hidden(desk: &Desk, id: &str, hidden: bool) -> Result<Source, String> {
    let Desk { store, library } = desk;
    let source = store.update(|s| {
        let source = s.sources.iter_mut().find(|src| src.id == id)?;
        source.hidden = hidden;
        Some(source.clone())
    });
    let source = source.ok_or("the folder is gone")?;
    // Its files leave the list at once, or come with the scan.
    library.remove(id);
    store.save()?;
    scan(desk, source).await
}

/// Scans one source and keeps what came of it.
async fn scan(desk: &Desk, mut source: Source) -> Result<Source, String> {
    let (status, entries) = scan_with_timeout(source.clone()).await;
    source.status = status.clone();
    record(desk, &source, status, entries);
    desk.store.save()?;
    desk.library.save();
    Ok(source)
}

/// Whether the folder at `path` can be opened.
pub async fn probe(path: PathBuf) -> Status {
    scan_with_timeout(Source { path, hidden: true, ..Source::default() }).await.0
}

/// Removes a source and its cached entries.
pub fn remove_source(Desk { store, library }: &Desk, id: &str) -> Result<(), String> {
    store.change(|s| s.sources.retain(|src| src.id != id))?;
    library.remove(id);
    library.save();
    Ok(())
}

/// Rescans every source in parallel, each with its own timeout: one source
/// hanging never blocks the others.
pub async fn rescan(desk: &Desk) -> Result<(), String> {
    let Desk { store, library } = desk;
    let mut scans = JoinSet::new();
    for source in store.read(|s| s.sources.clone()) {
        scans.spawn(async move { (scan_with_timeout(source.clone()).await, source) });
    }
    while let Some(scan) = scans.join_next().await {
        let ((status, entries), source) = scan.map_err(|e| e.to_string())?;
        record(desk, &source, status, entries);
    }
    store.save()?;
    library.save();
    Ok(())
}

/// Where a file is as the library sees it.
#[derive(Debug, PartialEq)]
pub enum Found {
    /// In the library, under this key.
    Listed(String),
    /// In one of the added folders, but not among the files it lists: hidden ones are left out.
    Unlisted,
    /// In none of the added folders.
    Elsewhere,
    /// Can't be told: a folder it may be in didn't answer.
    Unknown,
}

/// Looks for the file at `path` in the library. A file newer than the last scan
/// is found too: its folder is then scanned again.
pub async fn find(desk: &Desk, path: &Path) -> Found {
    let Desk { store, library } = desk;
    if let Some(key) = library.key_of(path) {
        return Found::Listed(key);
    }
    let Some(file) = canonical(path.to_path_buf()).await else { return Found::Unknown };
    let Ok(file) = file else { return Found::Elsewhere };
    // The same folder can go by several names: a mapped drive, a share, a link.
    // Each source answers on its own, so a dead share holds up only itself.
    let mut roots = JoinSet::new();
    for source in store.read(|s| s.sources.iter().filter(|src| !src.hidden).cloned().collect::<Vec<_>>()) {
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
        let (status, entries) = scan_with_timeout(source.clone()).await;
        silent |= status.state == State::Unavailable;
        record(desk, source, status, entries);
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
pub async fn poll(desk: &Desk) {
    let Desk { store, library } = desk;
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
        if due.is_empty() {
            continue;
        }
        for source in due {
            let id = source.id.clone();
            let (status, entries) = scan_with_timeout(source.clone()).await;
            let state = status.state;
            record(desk, &source, status, entries);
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
async fn scan_with_timeout(source: Source) -> (Status, Vec<Entry>) {
    let handle = tokio::task::spawn_blocking(move || library::scan_source(&source));
    match timeout(SCAN_TIMEOUT, handle).await {
        Ok(Ok((status, entries))) => (status, entries),
        Ok(Err(_)) => (Status::unavailable("the scan crashed"), Vec::new()),
        Err(_) => (Status::unavailable("the scan timed out"), Vec::new()),
    }
}

/// Records a scan's outcome on the source itself and in the library, unless
/// the source was removed, hidden or shown while it was being scanned. Its id
/// may then already be another folder's.
fn record(Desk { store, library }: &Desk, scanned: &Source, status: Status, entries: Vec<Entry>) {
    let is_same = |src: &Source| src.id == scanned.id && src.path == scanned.path && src.hidden == scanned.hidden;
    let before = store.update(|s| {
        let source = s.sources.iter_mut().find(|src| is_same(src))?;
        // While the settings are held, so that the source isn't removed or hidden in between.
        library.apply(&scanned.id, status.clone(), entries);
        Some(std::mem::replace(&mut source.status, status.clone()))
    });
    if before.is_some_and(|before| before != status) {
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
            ..Source::default()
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
        let desk = Desk::load(&app.path().join("mediadesk.json"));
        let old = add_source(&desk, dir.path().join("old")).await.unwrap();
        remove_source(&desk, &old.id).unwrap();
        let new = add_source(&desk, dir.path().into()).await.unwrap();
        assert_eq!(new.id, old.id);

        record(&desk, &old, Status::unavailable("gone"), Vec::new());
        assert_eq!(desk.store.read(|s| s.sources[0].status.clone()), Status::available());
    }

    #[tokio::test]
    async fn a_folder_goes_out_of_media_and_back() {
        let dir = tempfile::tempdir().unwrap();
        let films = dir.path().join("Films");
        std::fs::create_dir(&films).unwrap();
        std::fs::write(films.join("a.mkv"), b"a").unwrap();
        let desk = Desk::load(&dir.path().join("mediadesk.json"));
        let source = add(&desk, Source { path: films.clone(), hidden: true, ..Source::default() }).await.unwrap();
        assert_eq!((source.status, desk.library.entries().len()), (Status::available(), 0));
        assert_eq!(find(&desk, &films.join("a.mkv")).await, Found::Elsewhere);

        // Added in Media, it is shown there under its old id.
        let shown = add_source(&desk, films.clone()).await.unwrap();
        assert_eq!((shown.id.as_str(), shown.hidden, desk.library.entries().len()), (source.id.as_str(), false, 1));
        // A scan from before doesn't bring its files back.
        let late = library::scan_source(&shown);
        set_hidden(&desk, &source.id, true).await.unwrap();
        record(&desk, &shown, late.0, late.1);
        assert!(desk.library.entries().is_empty());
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
        let desk = Desk::load(&dir.path().join("mediadesk.json"));
        add_source(&desk, films.clone()).await.unwrap();
        let listed = |key: &str| Found::Listed(key.into());

        assert_eq!(find(&desk, &films.join("a.mkv")).await, listed("source-1:a.mkv"));
        assert_eq!(find(&desk, &films.join("new").join("..").join("a.mkv")).await, listed("source-1:a.mkv"));
        // Newer than the scan.
        std::fs::write(films.join("new").join("b.mkv"), b"b").unwrap();
        assert_eq!(find(&desk, &films.join("new").join("b.mkv")).await, listed("source-1:new/b.mkv"));

        std::fs::write(films.join(".hidden"), b"").unwrap();
        assert_eq!(find(&desk, &films.join(".hidden")).await, Found::Unlisted);
        std::fs::write(dir.path().join("c.mkv"), b"c").unwrap();
        assert_eq!(find(&desk, &dir.path().join("c.mkv")).await, Found::Elsewhere);
    }

    /// The library and settings survive a reload after a source is added,
    /// rescanned and removed.
    #[tokio::test]
    async fn add_rescan_and_remove_a_source() {
        let media = tempfile::tempdir().unwrap();
        std::fs::write(media.path().join("a.mp4"), b"a").unwrap();
        let app = tempfile::tempdir().unwrap();
        let state = app.path().join("mediadesk.json");
        let load = || Desk::load(&state);
        let desk = load();

        let source = add_source(&desk, media.path().into()).await.unwrap();
        assert_eq!(source.id, "source-1");
        assert!(add_source(&desk, media.path().into()).await.is_err());
        assert_eq!(source.status, Status::available());
        assert_eq!(load().library.entries().len(), 1);
        assert_eq!(load().store.read(|s| s.sources.clone()), vec![source]);

        std::fs::write(media.path().join("b.mp4"), b"b").unwrap();
        rescan(&desk).await.unwrap();
        assert_eq!(desk.library.entries().len(), 2);

        remove_source(&desk, "source-1").unwrap();
        assert!(load().library.entries().is_empty());
        assert!(load().store.read(|s| s.sources.is_empty()));
    }
}
