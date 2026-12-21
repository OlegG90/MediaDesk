//! Commands the window calls: the sources, scanning, and the files.

use crate::CmdResult;
use media_core::library::{EntryInfo, Source, SourceInfo};
use media_core::scanner;
use media_core::desk::Desk;
use tauri::State;

/// The sources, in the order they were added, with their status.
#[tauri::command]
pub(crate) fn sources(desk: State<Desk>) -> CmdResult<Vec<SourceInfo>> {
    Ok(desk.store.read(|s| s.sources.iter().map(|source| source.info(&desk.library)).collect()))
}

/// Adds a folder as a source and scans it once, right away.
#[tauri::command(async)]
pub(crate) async fn add_source(
    desk: State<'_, Desk>,
    path: String,
) -> CmdResult<Source> {
    scanner::add_source(&desk, path.into()).await
}

/// Removes a source and its cached entries.
#[tauri::command]
pub(crate) fn remove_source(desk: State<Desk>, id: String) -> CmdResult<()> {
    scanner::remove_source(&desk, &id)
}

/// Rescans every source.
#[tauri::command(async)]
pub(crate) async fn rescan(desk: State<'_, Desk>) -> CmdResult<()> {
    scanner::rescan(&desk).await
}

/// The library's files, across all sources (no paths).
#[tauri::command]
pub(crate) fn entries(desk: State<Desk>) -> CmdResult<Vec<EntryInfo>> {
    Ok(desk.library.entries())
}
