//! What every app's shell shares, whichever sections it hosts: the window, the
//! tray and the folder picker. The app's name comes from `productName` in its
//! Tauri config.

pub mod dialogs;
pub mod tray;
pub mod window;

/// A Tauri builder with the plugins the shell and the sections rely on.
pub fn builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default().plugin(tauri_plugin_opener::init()).plugin(tauri_plugin_dialog::init())
}
