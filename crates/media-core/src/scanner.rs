//! Scanning sources into the library: on demand, and in the background to pick
//! up sources that come back online.

use crate::library::{self, Entry, Library, Source, State, Status};
use crate::media::MediaType;
use crate::store::{self, Store};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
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
pub async fn add_source(
    store: &Store,
    library: &Library,
    media_type: MediaType,
    path: PathBuf,
) -> Result<Source, String> {
    let id = store.read(|s| store::next_id(s.sources.iter().map(|x| x.id.as_str()), "source"));
    let mut source = Source { id, media_type, path, status: Status::unknown() };
    store.update(|s| s.sources.push(source.clone()));
    store.save()?;

    let (status, entries) = scan_with_timeout(source.clone()).await;
    source.status = status.clone();
    record(store, library, &source.id, status, entries);
    store.save()?;
    library.save();
    Ok(source)
}

/// Removes a source and its cached entries.
pub fn remove_source(store: &Store, library: &Library, id: &str) -> Result<(), String> {
    store.update(|s| s.sources.retain(|src| src.id != id));
    store.save()?;
    library.remove(id);
    library.save();
    Ok(())
}

/// Rescans every source in parallel, each with its own timeout, and returns the
/// updated list of sources. One source hanging never blocks the others.
pub async fn rescan(store: &Store, library: &Library) -> Result<Vec<Source>, String> {
    let sources = store.read(|s| s.sources.clone());
    let handles: Vec<_> = sources
        .into_iter()
        .map(|source| (source.id.clone(), tokio::spawn(scan_with_timeout(source))))
        .collect();

    for (id, handle) in handles {
        let (status, entries) = handle.await.map_err(|e| e.to_string())?;
        record(store, library, &id, status, entries);
    }
    library.save();
    Ok(store.read(|s| s.sources.clone()))
}

/// Retries offline sources with backoff, forever, so a network share that comes
/// back is picked up without a manual rescan. Run it as a background task.
pub async fn poll(store: &Store, library: &Library) {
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
            let (status, entries) = scan_with_timeout(source).await;
            let state = status.state;
            record(store, library, &id, status, entries);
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

/// Records a scan's outcome in the library and on the source itself.
fn record(store: &Store, library: &Library, id: &str, status: Status, entries: Vec<Entry>) {
    library.apply(id, status.clone(), entries);
    store.update(|s| {
        if let Some(src) = s.sources.iter_mut().find(|src| src.id == id) {
            src.status = status;
        }
    });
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
            media_type: MediaType::Video,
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

    /// The library and settings survive a reload after a source is added,
    /// rescanned and removed.
    #[tokio::test]
    async fn add_rescan_and_remove_a_source() {
        let media = tempfile::tempdir().unwrap();
        std::fs::write(media.path().join("a.mp4"), b"a").unwrap();
        let app = tempfile::tempdir().unwrap();
        let (settings, cache) = (app.path().join("app.json"), app.path().join("cache/library.json"));
        let store = Store::load(settings.clone());
        let library = Library::load(cache.clone());

        let source = add_source(&store, &library, MediaType::Video, media.path().into()).await.unwrap();
        assert_eq!(source.id, "source-1");
        assert_eq!(source.status, Status::available());
        assert_eq!(Library::load(cache.clone()).entries(MediaType::Video).len(), 1);
        assert_eq!(Store::load(settings.clone()).read(|s| s.sources.clone()), vec![source]);

        std::fs::write(media.path().join("b.mp4"), b"b").unwrap();
        rescan(&store, &library).await.unwrap();
        assert_eq!(library.entries(MediaType::Video).len(), 2);

        remove_source(&store, &library, "source-1").unwrap();
        assert!(Library::load(cache).entries(MediaType::Video).is_empty());
        assert!(Store::load(settings).read(|s| s.sources.is_empty()));
    }
}
