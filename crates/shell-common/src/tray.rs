//! The app in the notification area: with the setting on, closing the window
//! hides it behind a tray icon instead, and the app keeps running until Quit.

use crate::window::LABEL;
use media_core::busy;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window};

const TRAY_ID: &str = "main";
/// How often a closing app looks whether its writes are done.
const WRITES_CHECK: Duration = Duration::from_millis(100);

/// Set by Quit, the tray's or another app's: from then on the window closes like any other.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Hides the window in the tray when it is asked to close and the tray setting
/// is `on`; false when the window should close as usual.
pub fn keep_open(window: &Window, on: bool) -> bool {
    if QUITTING.load(Ordering::Relaxed) || !on || window.hide().is_err() {
        return false;
    }
    // Without an icon the window could never come back: then it closes after all.
    show_icon(window.app_handle()).is_ok()
}

/// Puts the closing off while files are being written: the window is out of
/// sight until they are done, then it closes. False when nothing is written.
pub(crate) fn finish_writes(window: &Window) -> bool {
    if !busy::is_writing() {
        return false;
    }
    let _ = window.hide();
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        while busy::is_writing() {
            tokio::time::sleep(WRITES_CHECK).await;
        }
        quit(&app);
    });
    true
}

/// Takes the tray icon away: the window is on screen again.
fn hide_icon(app: &AppHandle) {
    let _ = app.remove_tray_by_id(TRAY_ID);
}

/// Puts the icon in the tray: a click brings the window back, its menu also quits.
fn show_icon(app: &AppHandle) -> tauri::Result<()> {
    if app.tray_by_id(TRAY_ID).is_some() {
        return Ok(());
    }
    let name = &app.package_info().name;
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "show", format!("Show {name}"), true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip(name)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_window(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).map(|_| ())
}

/// Brings the window to the front, also from the tray.
pub(crate) fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    hide_icon(app);
}

/// Closes the window for good; the app ends with it.
pub(crate) fn quit(app: &AppHandle) {
    QUITTING.store(true, Ordering::Relaxed);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.close();
    } else {
        app.exit(0);
    }
}
