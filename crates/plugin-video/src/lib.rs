//! The Video section as a Tauri plugin; the window calls its commands as
//! `plugin:video|<command>`. The app it runs in manages the `Sections` the
//! commands read from, and registers `tauri-plugin-opener`.

mod commands;
mod names;
mod video;

use media_core::codecs;
use media_core::media::MediaType;
use media_core::section::{Section, Sections};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Wry};

pub(crate) type CmdResult<T> = Result<T, String>;

/// This plugin's own section among those of the app.
pub(crate) fn section(sections: &Sections) -> CmdResult<&Section> {
    sections.get(MediaType::Video)
}

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("video")
        .invoke_handler(tauri::generate_handler![
            commands::video_info,
            commands::open_file,
            commands::rename_preview,
            commands::rename_apply,
            commands::name_templates,
            commands::set_name_templates,
        ])
        .setup(|app, _| {
            app.manage(commands::VideoInfoCache::default());
            app.manage(commands::VideoPlan::default());
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(section) = app.state::<Sections>().opened(MediaType::Video).await {
                    codecs::keep_read(&section.library, video::read_codec).await;
                }
            });
            Ok(())
        })
        .build()
}
