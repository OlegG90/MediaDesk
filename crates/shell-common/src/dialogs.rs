//! System dialogs: those the window asks for, and the one shown without it.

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
