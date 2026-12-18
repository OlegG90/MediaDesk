//! System dialogs: those the window asks for, and the one shown without it.

use crate::window;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};

/// Asks the user for a folder; `None` when they cancel.
#[tauri::command(async)]
pub(crate) async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    let picked = ask(&app, |dialog| dialog.blocking_pick_folder()).await?;
    Ok(picked.map(|path| path.to_string_lossy().into_owned()))
}

/// Shows a file dialog over the app's window and waits for what is picked.
pub(crate) async fn ask(
    app: &AppHandle,
    show: impl FnOnce(FileDialogBuilder<Wry>) -> Option<FilePath> + Send + 'static,
) -> Result<Option<PathBuf>, String> {
    let window = app.get_webview_window(window::LABEL);
    let app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let dialog = app.dialog().file();
        let dialog = if let Some(window) = &window { dialog.set_parent(window) } else { dialog };
        show(dialog).and_then(|path| path.into_path().ok())
    });
    picked.await.map_err(|e| e.to_string())
}

/// Says why the app can't start, before there is a window to say it in.
pub(crate) fn cannot_start(app: &str, reason: &str) {
    say(app, reason, true);
}

/// Shows `text` in a message box of its own, as an error or not.
pub(crate) fn say(app: &str, text: &str, error: bool) {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK};
        let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
        // SAFETY: both strings outlive the call, which needs no owner window.
        unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(app), MB_OK | icon) };
    }
    #[cfg(not(windows))]
    eprintln!("{app}: {text}");
}
