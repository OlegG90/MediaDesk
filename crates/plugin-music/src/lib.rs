//! The Music section as a Tauri plugin; the window calls its commands as
//! `plugin:music|<command>`. The app it runs in manages the `Library` the
//! commands read, and registers `tauri-plugin-opener`.

mod commands;
mod music;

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
            Ok(())
        })
        .build()
}
