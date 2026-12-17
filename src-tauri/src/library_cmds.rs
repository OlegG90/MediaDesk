//! Commands the window calls: the sources, scanning, and the file list.

use crate::CmdResult;
use media_core::library::{EntryInfo, Library, Source};
use media_core::media::MediaType;
use media_core::scanner;
use media_core::store::Store;
use tauri::{AppHandle, Manager, State};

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
    scanner::add_source(&store, &library, media_type, path.into()).await
}

/// Removes a source and its cached entries.
#[tauri::command]
pub(crate) fn remove_source(store: State<Store>, library: State<Library>, id: String) -> CmdResult<()> {
    scanner::remove_source(&store, &library, &id)
}

/// Rescans every source and returns the updated list of sources.
#[tauri::command(async)]
pub(crate) async fn rescan(store: State<'_, Store>, library: State<'_, Library>) -> CmdResult<Vec<Source>> {
    scanner::rescan(&store, &library).await
}

/// The files of one media type, across all its sources (no paths).
#[tauri::command]
pub(crate) fn entries(library: State<Library>, media_type: MediaType) -> Vec<EntryInfo> {
    library.entries(media_type)
}

/// Starts the background poller that retries offline sources.
pub(crate) fn start_poller(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        scanner::poll(&app.state::<Store>(), &app.state::<Library>()).await;
    });
}
