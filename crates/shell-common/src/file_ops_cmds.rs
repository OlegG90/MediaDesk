//! Commands that copy a section's files and folders to another folder, and
//! delete them. The window names them by key and by folder, never by path.

use crate::file_ops::{self, Operation};
use crate::{window, CmdResult};
use media_core::busy::Write;
use media_core::media::MediaType;
use media_core::scanner;
use media_core::section::{Section, Sections};
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

/// A file or a folder of the section.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    File { key: String },
    /// `folder` is below the source, `/`-separated.
    #[serde(rename_all = "camelCase")]
    Folder { source_id: String, folder: String },
}

/// Copies the files and folders into a folder the user picks, starting in the
/// source `to` if one is given. Returns whether everything was copied.
#[tauri::command(async)]
pub async fn copy_to(
    app: AppHandle,
    sections: State<'_, Sections>,
    media_type: MediaType,
    targets: Vec<Target>,
    to: Option<String>,
) -> CmdResult<bool> {
    let section = sections.get(media_type)?;
    let paths = paths_of(section, &targets)?;
    let start = to.map(|id| source_path(section, &id)).transpose()?;
    let Some(folder) = pick_folder(&app, start).await? else { return Ok(false) };
    run(&app, section, Operation::CopyTo(folder), paths).await
}

/// Deletes the files and folders, to the Recycle Bin where the folder has one;
/// Windows asks first. Returns whether everything was deleted.
#[tauri::command(async)]
pub async fn delete_files(
    app: AppHandle,
    sections: State<'_, Sections>,
    media_type: MediaType,
    targets: Vec<Target>,
) -> CmdResult<bool> {
    let section = sections.get(media_type)?;
    let paths = paths_of(section, &targets)?;
    run(&app, section, Operation::Delete, paths).await
}

/// Runs the operation off the UI thread, then looks at the folders again.
async fn run(app: &AppHandle, section: &Section, operation: Operation, paths: Vec<PathBuf>) -> CmdResult<bool> {
    let owner = app.get_webview_window(window::LABEL).and_then(|window| window.hwnd().ok()).map(|hwnd| hwnd.0 as isize);
    let done = tauri::async_runtime::spawn_blocking(move || {
        // An app closed meanwhile waits for the files.
        let _write = Write::start();
        file_ops::run(operation, paths, owner)
    });
    let done = done.await.map_err(|e| e.to_string());
    // Even a stopped copy may have done part of the files.
    let rescanned = scanner::rescan(section).await;
    let done = done??;
    rescanned?;
    Ok(done)
}

/// The paths the targets stand for.
fn paths_of(section: &Section, targets: &[Target]) -> CmdResult<Vec<PathBuf>> {
    let path = |target: &Target| match target {
        Target::File { key } => section.library.resolve(key),
        Target::Folder { source_id, folder } => {
            let inside = Path::new(folder);
            // A folder below the source, never the source itself; NUL and `:`
            // would make Windows read another path than the one checked.
            let plain = |part: Component| matches!(part, Component::Normal(name) if !name.to_string_lossy().contains(['\0', ':']));
            if folder.is_empty() || !inside.components().all(plain) {
                return Err("not a folder of the section".into());
            }
            Ok(source_path(section, source_id)?.join(inside))
        }
    };
    targets.iter().map(path).collect()
}

/// The path of the section's folder `id`.
fn source_path(section: &Section, id: &str) -> CmdResult<PathBuf> {
    let path = section.store.read(|s| s.sources.iter().find(|source| source.id == id).map(|source| source.path.clone()));
    path.ok_or_else(|| "the folder is gone".into())
}

/// Asks for the folder to copy to, starting in `start`; `None` when the user cancels.
async fn pick_folder(app: &AppHandle, start: Option<PathBuf>) -> CmdResult<Option<PathBuf>> {
    let window = app.get_webview_window(window::LABEL);
    let app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app.dialog().file().set_title("Copy to");
        if let Some(window) = &window {
            dialog = dialog.set_parent(window);
        }
        if let Some(start) = start {
            dialog = dialog.set_directory(start);
        }
        dialog.blocking_pick_folder().and_then(|folder| folder.into_path().ok())
    });
    picked.await.map_err(|e| e.to_string())
}
