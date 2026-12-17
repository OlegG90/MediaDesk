//! The Video section as a Tauri plugin; the window calls its commands as
//! `plugin:video|<command>`. The app it runs in manages the `Library` the
//! commands read, and registers `tauri-plugin-opener`.

mod commands;
mod video;

use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Manager, Wry};

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn init() -> TauriPlugin<Wry> {
    Builder::new("video")
        .invoke_handler(tauri::generate_handler![
            commands::video_info,
            commands::open_file,
        ])
        .setup(|app, _| {
            app.manage(commands::VideoInfoCache::default());
            Ok(())
        })
        .build()
}
