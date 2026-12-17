//! The app's own window.

use crate::tray;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "main";

/// Blocks the WebView's native context menu everywhere: it would offer the
/// browser's (Back, Reload, Inspect) and mislead. The page draws its own
/// where it needs one. Edit fields keep theirs: the native cut/copy/paste
/// stays useful.
const NO_CONTEXT_MENU_SCRIPT: &str =
    "document.addEventListener('contextmenu', e => { if (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable]')) return; e.preventDefault(); });";

/// Opens the window, at `page` if one is given.
pub(crate) fn open(app: &AppHandle, page: Option<&str>) -> tauri::Result<()> {
    let url = page.map_or_else(WebviewUrl::default, |page| WebviewUrl::App(format!("index.html#{page}").into()));
    WebviewWindowBuilder::new(app, LABEL, url)
        .title(&app.package_info().name)
        .inner_size(1100.0, 800.0)
        .min_inner_size(400.0, 300.0)
        .initialization_script_for_all_frames(NO_CONTEXT_MENU_SCRIPT)
        .build()
        .map(|_| ())
}

/// Where the window is between a close and its end: its page may still save,
/// or files are being written, for seconds after it went out of sight.
enum Phase {
    Open,
    Closing,
    /// Asked for while it was closing: it opens again, at a page if one is
    /// given, once it is gone.
    Reopening(Option<String>),
}

static PHASE: Mutex<Phase> = Mutex::new(Phase::Open);

/// The window is on its way out.
pub(crate) fn closing() {
    let mut phase = PHASE.lock().unwrap();
    if matches!(*phase, Phase::Open) {
        *phase = Phase::Closing;
    }
}

/// Brings the window to the front, also from the tray, and to `page` if one is
/// given. Opens it again if it was closed while another window kept the app running.
pub fn show(app: &AppHandle, page: Option<&str>) {
    {
        let mut phase = PHASE.lock().unwrap();
        if !matches!(*phase, Phase::Open) {
            *phase = Phase::Reopening(page.map(str::to_string));
            return;
        }
    }
    let Some(window) = app.get_webview_window(LABEL) else {
        let _ = open(app, page);
        return;
    };
    if let Some(page) = page {
        let _ = app.emit_to(LABEL, "show-page", page);
    }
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
            let Phase::Reopening(page) = &*phase else {
                *phase = Phase::Open;
                return;
            };
            let (app, page) = (app.clone(), page.clone());
            tray::forget_quit();
            // Not here: building a window in an event handler would wait for itself.
            tauri::async_runtime::spawn(async move {
                let opened = open(&app, page.as_deref());
                *PHASE.lock().unwrap() = Phase::Open;
                if opened.is_err() && app.webview_windows().is_empty() {
                    app.exit(1);
                }
            });
        }
        RunEvent::ExitRequested { api, code: None, .. } if matches!(*PHASE.lock().unwrap(), Phase::Reopening(_)) => {
            api.prevent_exit();
        }
        _ => {}
    }
}
