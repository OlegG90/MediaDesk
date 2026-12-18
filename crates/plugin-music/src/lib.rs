//! The Music section as a Tauri plugin; the window calls its commands as
//! `plugin:music|<command>`. The app it runs in manages the `Sections` the
//! commands read from, and registers `tauri-plugin-opener`.

mod commands;
mod music;

use media_core::codecs;
use media_core::media::MediaType;
use media_core::section::{Section, Sections};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Wry};

pub(crate) type CmdResult<T> = Result<T, String>;

/// This plugin's own section among those of the app.
pub(crate) fn section(sections: &Sections) -> CmdResult<&Section> {
    sections.get(MediaType::Music)
}

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("music")
        .invoke_handler(tauri::generate_handler![
            commands::music_info,
            commands::set_tags,
            commands::rename_preview,
            commands::rename_apply,
            commands::open_file,
        ])
        .setup(|app, _| {
            app.manage(commands::MusicInfoCache::default());
            app.manage(commands::MusicPlan::default());
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(section) = app.state::<Sections>().opened(MediaType::Music).await {
                    codecs::keep_read(&section.library, music::read_codec).await;
                }
            });
            Ok(())
        })
        .build()
}
