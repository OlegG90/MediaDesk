//! Commands for "Open with": the apps for a file, the last chosen one first.

use crate::CmdResult;
use media_core::library::Library;
use media_core::store::Store;
use shell_common::open_with::{self, App};
use tauri::async_runtime::spawn_blocking;
use tauri::State;

/// The apps registered for the file; the one last chosen for its extension leads.
#[tauri::command(async)]
pub(crate) async fn apps(store: State<'_, Store>, library: State<'_, Library>, key: String) -> CmdResult<Vec<App>> {
    let path = library.resolve(&key)?;
    let last = store.read(|s| s.last_apps.get(&open_with::extension(&path)).cloned());
    let mut apps = run(move || open_with::apps(&path)).await?;
    // The sort is stable: the others keep Windows' order.
    apps.sort_by_key(|app| Some(&app.name) != last.as_ref());
    Ok(apps)
}

/// Opens the file in the app, and remembers the choice.
#[tauri::command(async)]
pub(crate) async fn open_with(
    store: State<'_, Store>,
    library: State<'_, Library>,
    key: String,
    app: String,
) -> CmdResult<()> {
    let path = library.resolve(&key)?;
    let extension = open_with::extension(&path);
    let opened = run(move || open_with::open(&path, app)).await?;
    store.update(|s| s.last_apps.insert(extension, opened.name));
    store.save()
}

/// Shows Windows' dialog to choose another app for the file. Windows doesn't
/// say which one it was, so its own order leads from then on.
#[tauri::command(async)]
pub(crate) async fn choose_app(store: State<'_, Store>, library: State<'_, Library>, key: String) -> CmdResult<()> {
    let path = library.resolve(&key)?;
    let extension = open_with::extension(&path);
    if !run(move || open_with::choose(&path)).await? {
        return Ok(());
    }
    store.update(|s| s.last_apps.remove(&extension));
    store.save()
}

async fn run<T: Send + 'static>(f: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    spawn_blocking(f).await.map_err(|e| e.to_string())?
}
