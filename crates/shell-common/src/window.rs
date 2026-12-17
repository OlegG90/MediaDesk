//! The app's one window.

use tauri::{AppHandle, WebviewUrl, WebviewWindowBuilder};

pub(crate) const LABEL: &str = "main";

/// Blocks the WebView's native context menu everywhere: it would offer the
/// browser's (Back, Reload, Inspect) and mislead. The page draws its own
/// where it needs one. Edit fields keep theirs: the native cut/copy/paste
/// stays useful.
const NO_CONTEXT_MENU_SCRIPT: &str =
    "document.addEventListener('contextmenu', e => { if (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable]')) return; e.preventDefault(); });";

pub fn open(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title(&app.package_info().name)
        .inner_size(1100.0, 800.0)
        .min_inner_size(400.0, 300.0)
        .initialization_script_for_all_frames(NO_CONTEXT_MENU_SCRIPT)
        .build()
        .map(|_| ())
}
