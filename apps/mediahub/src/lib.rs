mod books;
mod books_cmds;
mod settings;
mod system_cmds;

use media_core::media::MediaType;
use media_core::store::{self, Store};
use settings::AppSettings;
use shell_common::sections::UMBRELLA;
use tauri::Manager;

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn run() {
    shell_common::run(
        // Book Reader has its own app.
        vec![MediaType::Video, MediaType::Music],
        |builder| {
            builder
                .plugin(tauri_plugin_autostart::init(
                    tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                    None,
                ))
                .plugin(plugin_video::init())
                .plugin(plugin_music::init())
                .manage(Store::<AppSettings>::load(store::state_file(UMBRELLA)))
                .invoke_handler(shell_common::section_commands![
                    system_cmds::get_settings,
                    system_cmds::set_tray,
                    system_cmds::set_autostart,
                    books_cmds::breader_status,
                    books_cmds::open_breader,
                    books_cmds::set_breader_path,
                ])
        },
        |app| app.state::<Store<AppSettings>>().read(|s| s.tray),
        tauri::generate_context!(),
    );
}
