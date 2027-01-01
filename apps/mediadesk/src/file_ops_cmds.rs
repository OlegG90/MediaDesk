//! Commands that copy or move files and folders to another folder, delete
//! them, and make new folders. The window names them by key and by folder, never by path.

use crate::file_ops::{self, Operation};
use crate::{dialogs, window, CmdResult};
use media_core::busy::Write;
use media_core::{rename, scanner};
use media_core::desk::Desk;
use serde::Deserialize;
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, State};

/// A file or a folder in a source.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Target {
    File { key: String },
    /// `folder` is below the source, `/`-separated.
    #[serde(rename_all = "camelCase")]
    Folder { source_id: String, folder: String },
}

/// Copies the files and folders into the source `to`, or into a folder the user
/// picks when none is given. Returns whether everything was copied.
#[tauri::command(async)]
pub(crate) async fn copy_to(
    app: AppHandle,
    desk: State<'_, Desk>,
    targets: Vec<Target>,
    to: Option<String>,
) -> CmdResult<bool> {
    let paths = paths_of(&desk, &targets)?;
    let Some(folder) = destination(&app, &desk, "Copy to", to).await? else { return Ok(false) };
    run(&app, &desk, Operation::CopyTo(folder), paths).await
}

/// Moves the files and folders into the source `to`, or into a folder the user
/// picks when none is given. Returns whether everything was moved.
#[tauri::command(async)]
pub(crate) async fn move_to(
    app: AppHandle,
    desk: State<'_, Desk>,
    targets: Vec<Target>,
    to: Option<String>,
) -> CmdResult<bool> {
    let mut paths = paths_of(&desk, &targets)?;
    let Some(folder) = destination(&app, &desk, "Move to", to).await? else { return Ok(false) };
    // Windows would ask about each file that is there already, which is itself.
    paths.retain(|path| !is_in(path, &folder));
    if paths.is_empty() {
        return Err("Nothing was moved: everything is in that folder already.".into());
    }
    run(&app, &desk, Operation::MoveTo(folder), paths).await
}

/// Whether the folder is the one `path` is directly in, as Windows compares names.
fn is_in(path: &Path, folder: &Path) -> bool {
    path.parent().is_some_and(|parent| names(parent) == names(folder))
}

/// The names in a path in small letters, the same for one path however it is written.
pub(crate) fn names(path: &Path) -> Vec<String> {
    path.components().map(|part| part.as_os_str().to_string_lossy().to_lowercase()).collect()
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

/// Makes a folder in a source, in its folder `within`, or right in it when that is empty.
#[tauri::command(async)]
pub(crate) async fn create_folder(desk: State<'_, Desk>, source_id: String, within: String, name: String) -> CmdResult<()> {
    let name = name.trim();
    rename::check(name).map_err(|why| why.replace("file name", "folder's name"))?;
    let path = path_in(&desk, &source_id, &within)?.join(name);
    let made = tauri::async_runtime::spawn_blocking(move || std::fs::create_dir(path)).await.map_err(|e| e.to_string())?;
    made.map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => format!("{name} is there already"),
        _ => error.to_string(),
    })?;
    scanner::rescan(&desk).await
}

/// Gives a folder of a source another name, in the folder it is in.
#[tauri::command(async)]
pub(crate) async fn rename_folder(desk: State<'_, Desk>, source_id: String, folder: String, name: String) -> CmdResult<()> {
    let name = name.trim().to_string();
    rename::check(&name).map_err(|why| why.replace("file name", "folder's name"))?;
    let from = folder_path(&desk, &source_id, &folder)?;
    let to = from.with_file_name(&name);
    let renamed = tauri::async_runtime::spawn_blocking(move || {
        // An app closed meanwhile waits for the folder.
        let _write = Write::start();
        // Windows would refuse with an unclear reason; only the letters' case may change.
        if names(&to) != names(&from) && to.exists() {
            return Err(format!("{name} is there already"));
        }
        std::fs::rename(&from, &to).map_err(|error| error.to_string())
    });
    renamed.await.map_err(|e| e.to_string())??;
    scanner::rescan(&desk).await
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

/// The paths the targets stand for, each once: a folder may be added within another.
fn paths_of(desk: &Desk, targets: &[Target]) -> CmdResult<Vec<PathBuf>> {
    let path = |target: &Target| match target {
        Target::File { key } => desk.library.resolve(key),
        Target::Folder { source_id, folder } => folder_path(desk, source_id, folder),
    };
    let mut paths = targets.iter().map(path).collect::<CmdResult<Vec<_>>>()?;
    let mut seen = HashSet::new();
    paths.retain(|path| seen.insert(names(path)));
    Ok(paths)
}

const NOT_A_FOLDER: &str = "not an added folder, nor one in it";

/// The path of a folder in a source, never the source itself.
fn folder_path(desk: &Desk, source_id: &str, folder: &str) -> CmdResult<PathBuf> {
    if folder.is_empty() {
        return Err(NOT_A_FOLDER.into());
    }
    path_in(desk, source_id, folder)
}

/// The path of a folder in a source, or of the source itself when `folder` is empty.
pub(crate) fn path_in(desk: &Desk, source_id: &str, folder: &str) -> CmdResult<PathBuf> {
    let inside = Path::new(folder);
    // NUL and `:` would make Windows read another path than the one checked.
    let plain = |part: Component| matches!(part, Component::Normal(name) if !name.to_string_lossy().contains(['\0', ':']));
    if !inside.components().all(plain) {
        return Err(NOT_A_FOLDER.into());
    }
    Ok(desk.path_of(source_id)?.join(inside))
}

/// The path of the source `to`; without one the user is asked for a folder under
/// this title, and `None` is that they cancelled.
async fn destination(app: &AppHandle, desk: &Desk, title: &'static str, to: Option<String>) -> CmdResult<Option<PathBuf>> {
    match to {
        Some(id) => desk.path_of(&id).map(Some),
        None => dialogs::ask(app, move |dialog| dialog.set_title(title).blocking_pick_folder()).await,
    }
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
