//! Commands the window calls: the sources, scanning, and the file list.

use crate::library::{Cache, Entry, EntryInfo, Source, State as SourceState, Status};
use crate::media::MediaType;
use crate::store::{self, Store};
use crate::CmdResult;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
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

/// The in-memory library: a source id → its last scan.
pub(crate) struct Library {
    cache: Mutex<Cache>,
}

impl Library {
    pub(crate) fn load(path: &Path) -> Self {
        Library { cache: Mutex::new(Cache::load(path)) }
    }

    /// Resolves a file key back to its path, or fails when the key is unknown.
    pub(crate) fn resolve(&self, key: &str) -> Result<PathBuf, String> {
        let cache = self.cache.lock().unwrap();
        cache.resolve(key).map(|e| e.path.clone()).ok_or_else(|| "the file is gone".into())
    }

    /// The full entries of one media type, with their paths.
    pub(crate) fn entries_of(&self, media_type: MediaType) -> Vec<Entry> {
        self.cache
            .lock()
            .unwrap()
            .entries
            .values()
            .flat_map(|v| v.iter().filter(|e| e.media_type == media_type).cloned())
            .collect()
    }
}

/// The sources, in the order they were added, with their status.
#[tauri::command]
pub(crate) fn sources(store: State<Store>) -> Vec<Source> {
    store.read(|s| s.sources.clone())
}

/// Adds a folder as a source and scans it once, right away.
#[tauri::command(async)]
pub(crate) async fn add_source(
    store: State<'_, Store>,
    library: State<'_, Library>,
    media_type: MediaType,
    path: String,
) -> CmdResult<Source> {
    let id = store.read(|s| store::next_id(s.sources.iter().map(|x| x.id.as_str()), "source"));
    let mut source = Source {
        id: id.clone(),
        media_type,
        path: PathBuf::from(path),
        status: Status::unknown(),
    };
    store.update(|s| s.sources.push(source.clone()));
    store.save()?;

    let (status, entries) = scan_with_timeout(source.clone()).await;
    source.status = status.clone();
    library.cache.lock().unwrap().apply(&id, status.clone(), entries);
    set_status(&store, &id, status);
    store.save()?;
    save_cache(&library);
    Ok(source)
}

/// Removes a source and its cached entries.
#[tauri::command]
pub(crate) fn remove_source(store: State<Store>, library: State<Library>, id: String) -> CmdResult<()> {
    store.update(|s| s.sources.retain(|src| src.id != id));
    store.save()?;
    library.cache.lock().unwrap().remove(&id);
    save_cache(&library);
    Ok(())
}

/// Rescans every source in parallel, each with its own timeout, and returns the
/// updated list of sources. One source hanging never blocks the others.
#[tauri::command(async)]
pub(crate) async fn rescan(store: State<'_, Store>, library: State<'_, Library>) -> CmdResult<Vec<Source>> {
    let sources = store.read(|s| s.sources.clone());
    let handles: Vec<_> = sources
        .iter()
        .cloned()
        .map(|source| {
            let id = source.id.clone();
            let handle = tauri::async_runtime::spawn(scan_with_timeout(source));
            (id, handle)
        })
        .collect();

    for (id, handle) in handles {
        let (status, entries) = handle.await.map_err(|e| e.to_string())?;
        library.cache.lock().unwrap().apply(&id, status.clone(), entries);
        set_status(&store, &id, status);
    }
    save_cache(&library);
    Ok(store.read(|s| s.sources.clone()))
}

/// The files of one media type, across all its sources (no paths).
#[tauri::command]
pub(crate) fn entries(library: State<Library>, media_type: MediaType) -> Vec<EntryInfo> {
    let mut out: Vec<EntryInfo> = library
        .cache
        .lock()
        .unwrap()
        .entries
        .values()
        .flat_map(|v| v.iter().filter(|e| e.media_type == media_type))
        .map(Entry::info)
        .collect();
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// Scans one source on a blocking thread, with a hard timeout. On timeout the
/// blocking task is abandoned (the OS call may linger, but the scan is done).
async fn scan_with_timeout(source: Source) -> (Status, Vec<Entry>) {
    let handle = tauri::async_runtime::spawn_blocking(move || crate::library::scan_source(&source));
    match timeout(SCAN_TIMEOUT, handle).await {
        Ok(Ok((status, entries))) => (status, entries),
        Ok(Err(_)) => (Status::unavailable("the scan crashed"), Vec::new()),
        Err(_) => (Status::unavailable("the scan timed out"), Vec::new()),
    }
}

/// Starts the background poller: it retries offline sources with backoff, so a
/// network share that comes back is picked up without a manual rescan.
pub(crate) fn start_poller(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut failures: BTreeMap<String, u32> = BTreeMap::new();
        let mut next: BTreeMap<String, Instant> = BTreeMap::new();
        let mut tick = tokio::time::interval(POLL_INTERVAL);
        loop {
            tick.tick().await;
            let now = Instant::now();
            let sources = app.state::<Store>().read(|s| s.sources.clone());
            let due = due_sources(&sources, &next, now);
            // Forget sources that came back or were removed; keep the rest's
            // backoff state so a still-offline source keeps backing off.
            let unavailable: Vec<String> = sources
                .iter()
                .filter(|src| matches!(src.status.state, SourceState::Unavailable))
                .map(|src| src.id.clone())
                .collect();
            failures.retain(|id, _| unavailable.contains(id));
            next.retain(|id, _| unavailable.contains(id));
            for source in due {
                let id = source.id.clone();
                let (status, entries) = scan_with_timeout(source).await;
                app.state::<Library>().cache.lock().unwrap().apply(&id, status.clone(), entries);
                set_status(&app.state::<Store>(), &id, status.clone());
                match status.state {
                    SourceState::Unavailable => {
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
            let _ = app.state::<Store>().save_to(&store::state_file());
            save_cache(&app.state::<Library>());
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
        .filter(|src| matches!(src.status.state, SourceState::Unavailable))
        .filter(|src| next.get(&src.id).is_none_or(|at| *at <= now))
        .cloned()
        .collect()
}

fn set_status(store: &Store, id: &str, status: Status) {
    store.update(|s| {
        if let Some(src) = s.sources.iter_mut().find(|src| src.id == id) {
            src.status = status;
        }
    });
}

fn save_cache(library: &Library) {
    let cache = library.cache.lock().unwrap();
    let path = store::cache_dir(&store::state_file()).join("library.json");
    let _ = cache.save(&path);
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
}
