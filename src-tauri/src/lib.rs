mod actions_cmds;
mod books;
mod books_cmds;
mod library_cmds;
mod open_with_cmds;
mod settings;
mod system_cmds;

use media_core::media::MediaType;
use media_core::section::{self, Sections};
use media_core::split;
use media_core::store::{self, Store};
use settings::AppSettings;
use shell_common::{dialogs, tray, window};
use tauri::Manager;

/// Names the settings file.
const APP_NAME: &str = "mediahub";
/// The sections that keep their own library; Book Reader has its own app.
const SECTIONS: [MediaType; 2] = [MediaType::Video, MediaType::Music];

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn run() {
    let state_file = store::state_file(APP_NAME);
    // MediaHub once kept the sections' folders and actions itself.
    let own_files = SECTIONS.map(|media_type| (media_type, section::state_file(media_type)));
    if let Err(error) = split::split(&state_file, &own_files) {
        let reason = format!(
            "The settings of Video and Music could not be moved to their own files. Nothing is lost: \
             the next start tries again.\n\n{error}"
        );
        dialogs::cannot_start("MediaHub", &reason);
        return;
    }
    shell_common::builder()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(plugin_video::init())
        .plugin(plugin_music::init())
        .manage(Sections::load(&SECTIONS))
        .manage(Store::<AppSettings>::load(state_file))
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
            books_cmds::open_breader,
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
                let tray_on = window.state::<Store<AppSettings>>().read(|s| s.tray);
                if tray::keep_open(window, tray_on) {
                    api.prevent_close();
                }
            }
        })
        .setup(|app| {
            for media_type in SECTIONS {
                library_cmds::start_notifier(app.handle().clone(), media_type);
                library_cmds::start_poller(app.handle().clone(), media_type);
            }
            window::open(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running MediaHub");
}
