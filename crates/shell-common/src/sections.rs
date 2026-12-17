//! The sections a shell hosts: loading their state, and what runs beside them.

use crate::dialogs;
use media_core::media::MediaType;
use media_core::scanner;
use media_core::section::{self, Sections};
use media_core::split;
use media_core::store;
use std::time::Duration;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Emitter, Manager, Wry};

/// Names MediaHub's settings file, which once held every section's as well.
pub const UMBRELLA: &str = "mediahub";

/// The least time between two `library-changed` events, so a scan or a run of
/// codecs doesn't redraw the window for every file.
const NOTIFY_INTERVAL: Duration = Duration::from_secs(1);

/// Loads the sections and keeps them up to date. A plugin, so that it runs
/// after the single-instance guard and before the sections' own plugins.
pub(crate) fn init(media_types: Vec<MediaType>) -> TauriPlugin<Wry> {
    Builder::new("sections")
        .setup(move |app, _| {
            if let Err(reason) = split_old_settings() {
                // Running on would show the sections without their folders.
                dialogs::cannot_start(&app.package_info().name, &reason);
                std::process::exit(1);
            }
            app.manage(Sections::load(&media_types));
            for media_type in media_types {
                start_notifier(app.clone(), media_type);
                start_poller(app.clone(), media_type);
            }
            Ok(())
        })
        .build()
}

/// Whichever app starts first moves what MediaHub's old settings file still holds.
fn split_old_settings() -> Result<(), String> {
    let own_files = [MediaType::Video, MediaType::Music].map(|media| (media, section::state_file(media)));
    split::split(&store::state_file(UMBRELLA), &own_files).map_err(|error| {
        format!(
            "The settings of Video and Music could not be moved to their own files. Nothing is lost: \
             the next start tries again.\n\n{error}"
        )
    })
}

/// Tells the window when a section's library changed, whoever changed it.
fn start_notifier(app: AppHandle, media_type: MediaType) {
    tauri::async_runtime::spawn(async move {
        let sections = app.state::<Sections>();
        let Ok(section) = sections.get(media_type) else { return };
        let mut changes = section.library.changes();
        while changes.changed().await.is_ok() {
            let _ = app.emit("library-changed", media_type);
            tokio::time::sleep(NOTIFY_INTERVAL).await;
        }
    });
}

/// Starts the background poller that retries a section's offline sources.
fn start_poller(app: AppHandle, media_type: MediaType) {
    tauri::async_runtime::spawn(async move {
        if let Ok(section) = app.state::<Sections>().get(media_type) {
            scanner::poll(section).await;
        }
    });
}
