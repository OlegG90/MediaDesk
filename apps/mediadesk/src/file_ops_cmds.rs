//! Commands that copy or move files and folders to another folder, and
//! delete them. The window names them by key and by folder, never by path.

use crate::file_ops::{self, Operation};
use crate::{dialogs, window, CmdResult};
use media_core::busy::Write;
use media_core::scanner;
use media_core::desk::Desk;
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, State};

/// A file or a folder of the library.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Target {
    File { key: String },
    /// `folder` is below the source, `/`-separated.
    #[serde(rename_all = "camelCase")]
    Folder { source_id: String, folder: String },
}

/// Copies the files and folders into a folder the user picks, starting in the
/// source `to` if one is given. Returns whether everything was copied.
#[tauri::command(async)]
pub(crate) async fn copy_to(
    app: AppHandle,
    desk: State<'_, Desk>,
    targets: Vec<Target>,
    to: Option<String>,
) -> CmdResult<bool> {
    let paths = paths_of(&desk, &targets)?;
    let start = to.map(|id| desk.path_of(&id)).transpose()?;
    let Some(folder) = pick_folder(&app, "Copy to", start).await? else { return Ok(false) };
    run(&app, &desk, Operation::CopyTo(folder), paths).await
}

/// Moves the files and folders into a folder the user picks, starting in the
/// source `to` if one is given. Returns whether everything was moved.
#[tauri::command(async)]
pub(crate) async fn move_to(
    app: AppHandle,
    desk: State<'_, Desk>,
    targets: Vec<Target>,
    to: Option<String>,
) -> CmdResult<bool> {
    let mut paths = paths_of(&desk, &targets)?;
    let start = to.map(|id| desk.path_of(&id)).transpose()?;
    let Some(folder) = pick_folder(&app, "Move to", start).await? else { return Ok(false) };
    // Windows would ask about each file that is there already, which is itself.
    paths.retain(|path| !is_in(path, &folder));
    if paths.is_empty() {
        return Err("Nothing was moved: that is the folder it is in.".into());
    }
    run(&app, &desk, Operation::MoveTo(folder), paths).await
}

/// Whether the folder is the one `path` is directly in, as Windows compares names.
fn is_in(path: &Path, folder: &Path) -> bool {
    let names = |path: &Path| path.components().map(|part| part.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
    path.parent().is_some_and(|parent| names(parent) == names(folder))
}

/// Deletes the files and folders, to the Recycle Bin where the folder has one;
/// Windows asks first. Returns whether everything was deleted.
#[tauri::command(async)]
pub(crate) async fn delete_files(
    app: AppHandle,
    desk: State<'_, Desk>,
    targets: Vec<Target>,
) -> CmdResult<bool> {
    let paths = paths_of(&desk, &targets)?;
    run(&app, &desk, Operation::Delete, paths).await
}

/// Runs the operation off the UI thread, then looks at the folders again.
async fn run(app: &AppHandle, desk: &Desk, operation: Operation, paths: Vec<PathBuf>) -> CmdResult<bool> {
    let owner = window::handle(app);
    let done = tauri::async_runtime::spawn_blocking(move || {
        // An app closed meanwhile waits for the files.
        let _write = Write::start();
        file_ops::run(operation, paths, owner)
    });
    let done = done.await.map_err(|e| e.to_string());
    // Even a stopped copy may have done part of the files.
    let rescanned = scanner::rescan(desk).await;
    let done = done??;
    rescanned?;
    Ok(done)
}

/// The paths the targets stand for.
fn paths_of(desk: &Desk, targets: &[Target]) -> CmdResult<Vec<PathBuf>> {
    let path = |target: &Target| match target {
        Target::File { key } => desk.library.resolve(key),
        Target::Folder { source_id, folder } => {
            let inside = Path::new(folder);
            // A folder below the source, never the source itself; NUL and `:`
            // would make Windows read another path than the one checked.
            let plain = |part: Component| matches!(part, Component::Normal(name) if !name.to_string_lossy().contains(['\0', ':']));
            if folder.is_empty() || !inside.components().all(plain) {
                return Err("not a folder of the library".into());
            }
            Ok(desk.path_of(source_id)?.join(inside))
        }
    };
    targets.iter().map(path).collect()
}

/// Asks for a folder under this title, starting in `start`; `None` when the user cancels.
async fn pick_folder(app: &AppHandle, title: &'static str, start: Option<PathBuf>) -> CmdResult<Option<PathBuf>> {
    let picked = dialogs::ask(app, move |dialog| {
        let dialog = dialog.set_title(title);
        let dialog = if let Some(start) = start { dialog.set_directory(start) } else { dialog };
        dialog.blocking_pick_folder()
    });
    picked.await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_folder_a_file_is_in() {
        let is = |path: &str, folder: &str| is_in(Path::new(path), Path::new(folder));
        assert!(is(r"C:\Videos\a.mkv", r"c:\videos\") && is(r"\\nas\media\a.mkv", r"\\NAS\Media"));
        assert!(!is(r"C:\Videos\Films\a.mkv", r"C:\Videos") && !is(r"C:\Videos\a.mkv", r"D:\Videos"));
    }
}
