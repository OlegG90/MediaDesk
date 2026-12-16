//! System settings: the tray and autostart toggles.

use crate::store::Store;
use crate::CmdResult;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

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
