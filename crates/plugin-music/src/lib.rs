//! The Music section as a Tauri plugin; the window calls its commands as
//! `plugin:music|<command>`. The app it runs in manages the `Library` the
//! commands read, and registers `tauri-plugin-opener`.

mod commands;
mod music;

use media_core::codecs;
use media_core::library::Library;
use media_core::media::MediaType;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Wry};

pub(crate) type CmdResult<T> = Result<T, String>;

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
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                codecs::keep_read(&app.state::<Library>(), MediaType::Music, music::read_codec).await;
            });
            Ok(())
        })
        .build()
}
