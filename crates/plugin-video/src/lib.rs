//! The Video section as a Tauri plugin; the window calls its commands as
//! `plugin:video|<command>`. The app it runs in manages the `Sections` the
//! commands read from.

mod commands;
mod names;
mod video;

use media_core::codecs;
use media_core::media::MediaType;
use media_core::programs::FFPROBE;
use media_core::section::{Section, Sections};
use std::path::{Path, PathBuf};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Wry};

pub(crate) type CmdResult<T> = Result<T, String>;

/// This plugin's own section among those of the app.
pub(crate) fn section(sections: &Sections) -> CmdResult<&Section> {
    sections.get(MediaType::Video)
}

/// Where ffprobe is, as chosen in the settings or found.
pub(crate) fn ffprobe(sections: &Sections) -> CmdResult<PathBuf> {
    let chosen = section(sections)?.store.read(|s| s.programs.get(FFPROBE.id).cloned());
    let found = FFPROBE.find(chosen.as_deref());
    found.ok_or_else(|| "ffprobe, a part of FFmpeg, wasn't found: it can be chosen in the settings, under Programs".into())
}

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("video")
        .invoke_handler(tauri::generate_handler![
            commands::video_info,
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
                    let own = app.clone();
                    let read = move |path: &Path| video::read_codec(&ffprobe(&own.state::<Sections>())?, path);
                    codecs::keep_read(&section.library, read).await;
                }
            });
            Ok(())
        })
        .build()
}
