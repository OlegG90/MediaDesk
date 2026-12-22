//! The app's own window.

use crate::tray;
use media_core::desk::Desk;
use media_core::settings::Theme;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub(crate) const LABEL: &str = "main";

/// Blocks the WebView's native context menu everywhere: it would offer the
/// browser's (Back, Reload, Inspect) and mislead. The page draws its own
/// where it needs one. Edit fields keep theirs: the native cut/copy/paste
/// stays useful.
const NO_CONTEXT_MENU_SCRIPT: &str =
    "document.addEventListener('contextmenu', e => { if (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable]')) return; e.preventDefault(); });";

pub(crate) fn open(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title(&app.package_info().name)
        .inner_size(1100.0, 800.0)
        .min_inner_size(400.0, 300.0)
        .theme(in_tauri(app.try_state::<Desk>().and_then(|desk| desk.store.read(|s| s.theme))))
        .initialization_script_for_all_frames(NO_CONTEXT_MENU_SCRIPT)
        .build()
        .map(|_| ())
}

/// A theme of the settings in Tauri's terms; none follows Windows.
fn in_tauri(theme: Option<Theme>) -> Option<tauri::Theme> {
    theme.map(|theme| match theme {
        Theme::Light => tauri::Theme::Light,
        Theme::Dark => tauri::Theme::Dark,
    })
}

/// Gives the window, its title bar and its page the colours of `theme`.
pub(crate) fn set_theme(app: &AppHandle, theme: Option<Theme>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_theme(in_tauri(theme));
    }
}

/// The window's handle, for the dialogs Windows shows over it.
pub(crate) fn handle(app: &AppHandle) -> Option<isize> {
    let window = app.get_webview_window(LABEL)?;
    window.hwnd().ok().map(|hwnd| hwnd.0 as isize)
}

/// Where the window is between a close and its end: its page may still save,
/// or files are being written, for seconds after it went out of sight.
enum Phase {
    Open,
    Closing,
    /// Asked for while it was closing: it opens again once it is gone.
    Reopening,
}

static PHASE: Mutex<Phase> = Mutex::new(Phase::Open);

/// The window is on its way out.
pub(crate) fn closing() {
    let mut phase = PHASE.lock().unwrap();
    if matches!(*phase, Phase::Open) {
        *phase = Phase::Closing;
    }
}

/// Brings the window to the front, also from the tray.
pub(crate) fn show(app: &AppHandle) {
    {
        let mut phase = PHASE.lock().unwrap();
        if !matches!(*phase, Phase::Open) {
            *phase = Phase::Reopening;
            return;
        }
    }
    let Some(window) = app.get_webview_window(LABEL) else {
        let _ = open(app);
        return;
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    tray::hide_icon(app);
}

/// Opens the window again when it was asked for while it closed; the app runs
/// on meanwhile, even without a window.
pub(crate) fn on_run_event(app: &AppHandle, event: RunEvent) {
    match event {
        RunEvent::WindowEvent { label, event: WindowEvent::Destroyed, .. } if label == LABEL => {
            let mut phase = PHASE.lock().unwrap();
            if !matches!(*phase, Phase::Reopening) {
                *phase = Phase::Open;
                return;
            }
            let app = app.clone();
            tray::forget_quit();
            // Not here: building a window in an event handler would wait for itself.
            tauri::async_runtime::spawn(async move {
                let opened = open(&app);
                *PHASE.lock().unwrap() = Phase::Open;
                if opened.is_err() && app.webview_windows().is_empty() {
                    app.exit(1);
                }
            });
        }
        RunEvent::ExitRequested { api, code: None, .. } if matches!(*PHASE.lock().unwrap(), Phase::Reopening) => {
            api.prevent_exit();
        }
        _ => {}
    }
}
