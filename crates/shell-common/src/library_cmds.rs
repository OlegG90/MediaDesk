//! Commands the window calls: a section's sources, scanning, and its files.

use crate::CmdResult;
use media_core::library::{EntryInfo, Source, SourceInfo};
use media_core::media::MediaType;
use media_core::scanner;
use media_core::section::Sections;
use tauri::State;

/// The section's sources, in the order they were added, with their status.
#[tauri::command]
pub fn sources(sections: State<Sections>, media_type: MediaType) -> CmdResult<Vec<SourceInfo>> {
    Ok(sections.get(media_type)?.store.read(|s| s.sources.iter().map(Source::info).collect()))
}

/// Adds a folder as a source and scans it once, right away.
#[tauri::command(async)]
pub async fn add_source(
    sections: State<'_, Sections>,
    media_type: MediaType,
    path: String,
) -> CmdResult<Source> {
    scanner::add_source(sections.get(media_type)?, path.into()).await
}

/// Removes a source and its cached entries.
#[tauri::command]
pub fn remove_source(sections: State<Sections>, media_type: MediaType, id: String) -> CmdResult<()> {
    scanner::remove_source(sections.get(media_type)?, &id)
}

/// Rescans every source of the section.
#[tauri::command(async)]
pub async fn rescan(sections: State<'_, Sections>, media_type: MediaType) -> CmdResult<()> {
    scanner::rescan(sections.get(media_type)?).await
}

/// The section's files, across all its sources (no paths).
#[tauri::command]
pub fn entries(sections: State<Sections>, media_type: MediaType) -> CmdResult<Vec<EntryInfo>> {
    Ok(sections.get(media_type)?.library.entries())
}
