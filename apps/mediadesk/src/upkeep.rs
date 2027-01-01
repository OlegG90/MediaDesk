//! Gets the library ready, and keeps it up to date beside the window.

use crate::agent::Agent;
use crate::arrange::Arranging;
use crate::{dialogs, media, APP, QUIT};
use media_core::calibre::Snapshots;
use media_core::desk::Desk;
use media_core::join::{self, Old};
use media_core::{codecs, scanner, split, store};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::async_runtime::spawn;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Emitter, Manager, Wry};

/// The least time between two `library-changed` events, so a scan or a run of
/// codecs doesn't redraw the window for every file.
const NOTIFY_INTERVAL: Duration = Duration::from_secs(1);

/// Loads the library. A plugin, so that it runs after the single-instance guard
/// and before the window.
pub(crate) fn init() -> TauriPlugin<Wry> {
    Builder::new("upkeep")
        .setup(|app, _| {
            if std::env::args().any(|arg| arg == QUIT) {
                // The app to close isn't running: the guard would have told it.
                std::process::exit(0);
            }
            let state = store::state_file(APP);
            if let Err(reason) = move_old_settings(&state) {
                // Running on would show the library without its folders.
                dialogs::cannot_start(&app.package_info().name, &reason);
                std::process::exit(1);
            }
            app.manage(Desk::load(&state));
            app.manage(Snapshots::beside(&state));
            app.manage(Agent::new(store::undo_file(&state)));
            app.manage(Arranging::new(state.with_extension("arrange.json")));
            spawn(notify(app.clone()));
            let poller = app.clone();
            spawn(async move { scanner::poll(&poller.state::<Desk>()).await });
            let reader = app.clone();
            spawn(async move {
                let own = reader.clone();
                let read = move |path: &Path| media::read_content(&own.state::<Desk>(), path);
                codecs::keep_read(&reader.state::<Desk>().library, read).await;
            });
            Ok(())
        })
        .build()
}

/// The first start takes over what MediaHub, VDesk and MDesk kept, when their
/// files are where its own would be or in their folders in `%APPDATA%`.
fn move_old_settings(state: &Path) -> Result<(), String> {
    if state.exists() {
        return Ok(());
    }
    let app = store::existing_state_file("mediahub");
    let part = |name: &str| -> PathBuf {
        let own = store::existing_state_file(name);
        if own.exists() { own } else { app.with_file_name(format!("{name}.json")) }
    };
    let (video, music) = (part("vdesk"), part("mdesk"));
    let sections = [("video", video.clone()), ("music", music.clone())];
    split::split(&app, &sections).and_then(|()| join::join(&Old { app, video, music }, state)).map_err(|error| {
        format!(
            "The settings of MediaHub could not be taken over. Nothing is lost: the next start tries again.\n\n{error}"
        )
    })
}

/// Tells the window when the library changed, whoever changed it.
async fn notify(app: AppHandle) {
    let mut changes = app.state::<Desk>().library.changes();
    while changes.changed().await.is_ok() {
        let _ = app.emit("library-changed", ());
        tokio::time::sleep(NOTIFY_INTERVAL).await;
    }
}
