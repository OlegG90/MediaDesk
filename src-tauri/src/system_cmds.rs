//! System settings and dialogs: the tray and autostart toggles, folder picking.

use crate::store::Store;
use crate::CmdResult;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    tray: bool,
    autostart: bool,
}

/// The two toggles: tray comes from the store, autostart from the OS.
#[tauri::command]
pub(crate) fn get_settings(app: AppHandle, store: State<Store>) -> CmdResult<Settings> {
    Ok(Settings {
        tray: store.read(|s| s.tray),
        autostart: app.autolaunch().is_enabled().map_err(|e| e.to_string())?,
    })
}

#[tauri::command]
pub(crate) fn set_tray(store: State<Store>, enabled: bool) -> CmdResult<()> {
    store.update(|s| s.tray = enabled);
    store.save_to(&crate::store::state_file()).map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) fn set_autostart(app: AppHandle, enabled: bool) -> CmdResult<()> {
    let manager = app.autolaunch();
    let result = if enabled { manager.enable() } else { manager.disable() };
    result.map_err(|e| e.to_string())
}

/// Asks the user for a folder; `None` when they cancel.
#[tauri::command(async)]
pub(crate) async fn pick_folder(app: AppHandle) -> CmdResult<Option<String>> {
    let window = app.get_webview_window("main");
    let handle = tauri::async_runtime::spawn_blocking(move || {
        let picked = match &window {
            Some(window) => window.dialog().file().set_parent(window).blocking_pick_folder(),
            None => app.dialog().file().blocking_pick_folder(),
        };
        picked.and_then(|f| f.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
    });
    handle.await.map_err(|e| e.to_string())
}
