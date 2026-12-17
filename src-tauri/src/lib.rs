mod actions_cmds;
mod books;
mod books_cmds;
mod library_cmds;
mod open_with_cmds;
mod system_cmds;

use media_core::library::Library;
use media_core::store::{self, Store};
use shell_common::{dialogs, tray, window};
use tauri::Manager;

/// Names the settings file and the library cache.
const APP_NAME: &str = "mediahub";

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn run() {
    let state_file = store::state_file(APP_NAME);
    let cache_file = store::cache_dir(&state_file, APP_NAME).join("library.json");
    shell_common::builder()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(plugin_video::init())
        .plugin(plugin_music::init())
        .manage(Library::load(cache_file))
        .manage(Store::load(state_file))
        .invoke_handler(tauri::generate_handler![
            library_cmds::sources,
            library_cmds::add_source,
            library_cmds::remove_source,
            library_cmds::rescan,
            library_cmds::entries,
            system_cmds::get_settings,
            system_cmds::set_tray,
            system_cmds::set_autostart,
            dialogs::pick_folder,
            books_cmds::breader_status,
            books_cmds::open_book,
            books_cmds::set_breader_path,
            open_with_cmds::apps,
            open_with_cmds::open_with,
            open_with_cmds::choose_app,
            actions_cmds::actions,
            actions_cmds::add_action,
            actions_cmds::remove_action,
            actions_cmds::run_action,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let tray_on = window.state::<Store>().read(|s| s.tray);
                if tray::keep_open(window, tray_on) {
                    api.prevent_close();
                }
            }
        })
        .setup(|app| {
            library_cmds::start_notifier(app.handle().clone());
            library_cmds::start_poller(app.handle().clone());
            window::open(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running MediaHub");
}
