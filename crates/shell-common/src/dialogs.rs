//! System dialogs the window asks for.

use crate::window;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

/// Asks the user for a folder; `None` when they cancel.
#[tauri::command(async)]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    let window = app.get_webview_window(window::LABEL);
    let handle = tauri::async_runtime::spawn_blocking(move || {
        let picked = match &window {
            Some(window) => window.dialog().file().set_parent(window).blocking_pick_folder(),
            None => app.dialog().file().blocking_pick_folder(),
        };
        picked.and_then(|f| f.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
    });
    handle.await.map_err(|e| e.to_string())
}
