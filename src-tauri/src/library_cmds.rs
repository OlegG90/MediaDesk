//! Commands the window calls: a section's sources, scanning, and its files.

use crate::CmdResult;
use media_core::library::{EntryInfo, Source, SourceInfo};
use media_core::media::MediaType;
use media_core::scanner;
use media_core::section::Sections;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

/// The least time between two `library-changed` events, so a scan or a run of
/// codecs doesn't redraw the window for every file.
const NOTIFY_INTERVAL: Duration = Duration::from_secs(1);

/// The section's sources, in the order they were added, with their status.
#[tauri::command]
pub(crate) fn sources(sections: State<Sections>, media_type: MediaType) -> CmdResult<Vec<SourceInfo>> {
    Ok(sections.get(media_type)?.store.read(|s| s.sources.iter().map(Source::info).collect()))
}

/// Adds a folder as a source and scans it once, right away.
#[tauri::command(async)]
pub(crate) async fn add_source(
    sections: State<'_, Sections>,
    media_type: MediaType,
    path: String,
) -> CmdResult<Source> {
    scanner::add_source(sections.get(media_type)?, path.into()).await
}

/// Removes a source and its cached entries.
#[tauri::command]
pub(crate) fn remove_source(sections: State<Sections>, media_type: MediaType, id: String) -> CmdResult<()> {
    scanner::remove_source(sections.get(media_type)?, &id)
}

/// Rescans every source of the section.
#[tauri::command(async)]
pub(crate) async fn rescan(sections: State<'_, Sections>, media_type: MediaType) -> CmdResult<()> {
    scanner::rescan(sections.get(media_type)?).await
}

/// The section's files, across all its sources (no paths).
#[tauri::command]
pub(crate) fn entries(sections: State<Sections>, media_type: MediaType) -> CmdResult<Vec<EntryInfo>> {
    Ok(sections.get(media_type)?.library.entries())
}

/// Tells the window when a section's library changed, whoever changed it.
pub(crate) fn start_notifier(app: AppHandle, media_type: MediaType) {
    tauri::async_runtime::spawn(async move {
        let sections = app.state::<Sections>();
        let Ok(section) = sections.get(media_type) else { return };
        let mut changes = section.library.changes();
        while changes.changed().await.is_ok() {
            let _ = app.emit("library-changed", media_type);
            tokio::time::sleep(NOTIFY_INTERVAL).await;
        }
    });
}

/// Starts the background poller that retries a section's offline sources.
pub(crate) fn start_poller(app: AppHandle, media_type: MediaType) {
    tauri::async_runtime::spawn(async move {
        if let Ok(section) = app.state::<Sections>().get(media_type) {
            scanner::poll(section).await;
        }
    });
}
