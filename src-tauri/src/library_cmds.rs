//! Commands the window calls: the sources, scanning, and the file list.

use crate::library::{Cache, Entry, Source, Status};
use crate::media::MediaType;
use crate::store::{self, Store};
use crate::CmdResult;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

/// The in-memory library: a source id → its last scan.
pub(crate) struct Library {
    cache: Mutex<Cache>,
}

impl Library {
    pub(crate) fn load(path: &Path) -> Self {
        Library { cache: Mutex::new(Cache::load(path)) }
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
    let id = store.read(|s| new_id(&s.sources));
    let mut source = Source {
        id: id.clone(),
        media_type,
        path: PathBuf::from(path),
        status: Status::unknown(),
    };
    store.update(|s| s.sources.push(source.clone()));
    save_store(&store)?;

    let (status, entries) = scan_background(source.clone()).await;
    source.status = status.clone();
    library.cache.lock().unwrap().apply(&id, status.clone(), entries);
    set_status(&store, &id, status);
    save_store(&store)?;
    save_cache(&library);
    Ok(source)
}

/// Removes a source and its cached entries.
#[tauri::command]
pub(crate) fn remove_source(store: State<Store>, library: State<Library>, id: String) -> CmdResult<()> {
    store.update(|s| s.sources.retain(|src| src.id != id));
    save_store(&store)?;
    library.cache.lock().unwrap().remove(&id);
    save_cache(&library);
    Ok(())
}

/// Rescans every source and returns the updated list of sources.
#[tauri::command(async)]
pub(crate) async fn rescan(store: State<'_, Store>, library: State<'_, Library>) -> CmdResult<Vec<Source>> {
    let sources = store.read(|s| s.sources.clone());
    for source in &sources {
        let (status, entries) = scan_background(source.clone()).await;
        library.cache.lock().unwrap().apply(&source.id, status.clone(), entries);
        set_status(&store, &source.id, status);
    }
    save_store(&store)?;
    save_cache(&library);
    Ok(store.read(|s| s.sources.clone()))
}

/// The files of one media type, across all its sources.
#[tauri::command]
pub(crate) fn entries(library: State<Library>, media_type: MediaType) -> Vec<Entry> {
    let mut out: Vec<Entry> = library
        .cache
        .lock()
        .unwrap()
        .entries
        .values()
        .flat_map(|v| v.iter().filter(|e| e.media_type == media_type).cloned())
        .collect();
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

async fn scan_background(source: Source) -> (Status, Vec<Entry>) {
    tauri::async_runtime::spawn_blocking(move || crate::library::scan_source(&source))
        .await
        .unwrap_or((Status::unavailable("the scan crashed"), Vec::new()))
}

fn set_status(store: &Store, id: &str, status: Status) {
    store.update(|s| {
        if let Some(src) = s.sources.iter_mut().find(|src| src.id == id) {
            src.status = status;
        }
    });
}

fn new_id(sources: &[Source]) -> String {
    let max = sources
        .iter()
        .filter_map(|s| s.id.strip_prefix("source-")?.parse::<usize>().ok())
        .max()
        .unwrap_or(0);
    format!("source-{}", max + 1)
}

fn save_store(store: &Store) -> Result<(), String> {
    store.save_to(&store::state_file()).map_err(|e| e.to_string())
}

fn save_cache(library: &Library) {
    let cache = library.cache.lock().unwrap();
    let path = store::cache_dir(&store::state_file()).join("library.json");
    let _ = cache.save(&path);
}
