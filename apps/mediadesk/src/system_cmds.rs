//! System settings: the theme, the tray and autostart toggles.

use crate::CmdResult;
use crate::window;
use media_core::desk::Desk;
use media_core::settings::Theme;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    theme: Option<Theme>,
    tray: bool,
    autostart: bool,
}

/// The theme and the tray come from the store, autostart from the OS.
#[tauri::command]
pub(crate) fn get_settings(app: AppHandle, desk: State<Desk>) -> CmdResult<Settings> {
    Ok(Settings {
        theme: desk.store.read(|s| s.theme),
        tray: desk.store.read(|s| s.tray),
        autostart: app.autolaunch().is_enabled().map_err(|e| e.to_string())?,
    })
}

/// The window's colours; none follows Windows.
#[tauri::command]
pub(crate) fn set_theme(app: AppHandle, desk: State<Desk>, theme: Option<Theme>) -> CmdResult<()> {
    desk.store.change(|s| s.theme = theme)?;
    window::set_theme(&app, theme);
    Ok(())
}

/// Whether closing the window hides the app in the tray.
#[tauri::command]
pub(crate) fn set_tray(desk: State<Desk>, enabled: bool) -> CmdResult<()> {
    desk.store.change(|s| s.tray = enabled)
}

/// Whether the app starts with Windows.
#[tauri::command]
pub(crate) fn set_autostart(app: AppHandle, enabled: bool) -> CmdResult<()> {
    let manager = app.autolaunch();
    let result = if enabled { manager.enable() } else { manager.disable() };
    result.map_err(|e| e.to_string())
}
