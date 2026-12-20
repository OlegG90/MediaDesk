//! The app in the notification area: with the setting on, closing the window
//! hides it behind a tray icon instead, and the app keeps running until Quit.

use crate::tools::Runs;
use crate::window;
use media_core::busy;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const TRAY_ID: &str = "main";
/// How often a closing app looks whether its writes are done.
const WRITES_CHECK: Duration = Duration::from_millis(100);

/// Set by Quit, the tray's or `--quit` of a second start: from then on the window closes like any other.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Hides the window in the tray when it is asked to close and the tray setting
/// is `on`; false when the window should close as usual.
pub(crate) fn keep_open(window: &Window, on: bool) -> bool {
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
    window::closing();
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        while busy::is_writing() {
            tokio::time::sleep(WRITES_CHECK).await;
        }
        let _ = window.close();
    });
    true
}

/// A tool may run for long: asks whether to stop it, and closes the window only
/// then. False when none runs, or the user has stopped it.
pub(crate) fn ask_about_tools(window: &Window) -> bool {
    static ASKING: AtomicBool = AtomicBool::new(false);
    let app = window.app_handle().clone();
    if !app.state::<Runs>().goes_on() {
        return false;
    }
    // Quit in the tray: the question needs its window.
    window::show(&app);
    if ASKING.swap(true, Ordering::Relaxed) {
        return true;
    }
    let question = app.dialog().message("Files are still being worked on. Closing the app stops that; what is done stays, and the files that wait are left alone.");
    let question = question
        .title(&app.package_info().name)
        .parent(window)
        .buttons(MessageDialogButtons::OkCancelCustom("Stop and close".into(), "Keep running".into()));
    let window = window.clone();
    question.show(move |stop| {
        ASKING.store(false, Ordering::Relaxed);
        if stop {
            app.state::<Runs>().stop();
            let _ = window.close();
        } else {
            forget_quit();
        }
    });
    true
}

/// Takes the tray icon away: the window is on screen again.
pub(crate) fn hide_icon(app: &AppHandle) {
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
            "show" => window::show(app),
            "quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                window::show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).map(|_| ())
}

/// The window opened again after Quit: the tray setting holds for it.
pub(crate) fn forget_quit() {
    QUITTING.store(false, Ordering::Relaxed);
}

/// Closes every window for good; the app ends with the last one.
pub(crate) fn quit(app: &AppHandle) {
    QUITTING.store(true, Ordering::Relaxed);
    let windows = app.webview_windows();
    if windows.is_empty() {
        app.exit(0);
    }
    for window in windows.values() {
        let _ = window.close();
    }
}
