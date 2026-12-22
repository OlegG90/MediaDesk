//! Commands to open a file: in its default app, or with another ("Open with"),
//! the last chosen one first.

use crate::open_with::{self, App};
use crate::CmdResult;
use media_core::desk::Desk;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

/// Opens the file with its default system app.
#[tauri::command(async)]
pub(crate) async fn open_file(desk: State<'_, Desk>, key: String) -> CmdResult<()> {
    let path = desk.library.resolve(&key)?;
    run(move || open_with::open_default(&path)).await
}

/// The apps registered for the file; the one last chosen for its extension leads.
#[tauri::command(async)]
pub(crate) async fn apps(
    desk: State<'_, Desk>,
    key: String,
) -> CmdResult<Vec<App>> {
    let path = desk.library.resolve(&key)?;
    let last = desk.store.read(|s| s.last_apps.get(&open_with::extension(&path)).cloned());
    let mut apps = run(move || open_with::apps(&path)).await?;
    // The sort is stable: the others keep Windows' order.
    apps.sort_by_key(|app| Some(&app.name) != last.as_ref());
    Ok(apps)
}

/// Opens the file in the app, and remembers the choice.
#[tauri::command(async)]
pub(crate) async fn open_with(
    desk: State<'_, Desk>,
    key: String,
    app: String,
) -> CmdResult<()> {
    let path = desk.library.resolve(&key)?;
    let extension = open_with::extension(&path);
    let opened = run(move || open_with::open(&path, app)).await?;
    desk.store.change(|s| s.last_apps.insert(extension, opened.name))
}

/// Shows Windows' dialog to choose another app for the file. Windows doesn't
/// say which one it was, so its own order leads from then on.
#[tauri::command(async)]
pub(crate) async fn choose_app(
    desk: State<'_, Desk>,
    key: String,
) -> CmdResult<()> {
    let path = desk.library.resolve(&key)?;
    let extension = open_with::extension(&path);
    if !run(move || open_with::choose(&path)).await? {
        return Ok(());
    }
    desk.store.change(|s| s.last_apps.remove(&extension))
}

/// Opens a page of the web in the browser.
#[tauri::command(async)]
pub(crate) async fn open_page(url: String) -> CmdResult<()> {
    run(move || open_with::open_page(&url)).await
}

/// Runs what waits for Windows on a thread of its own.
async fn run<T: Send + 'static>(f: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    spawn_blocking(f).await.map_err(|e| e.to_string())?
}
