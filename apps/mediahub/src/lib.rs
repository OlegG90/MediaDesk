mod books;
mod books_cmds;
mod settings;
mod system_cmds;

use media_core::media::MediaType;
use media_core::store::{self, Store};
use settings::AppSettings;
use shell_common::sections::UMBRELLA;
use tauri::ipc::Invoke;
use tauri::Manager;

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn run() {
    shell_common::run(
        // Books has a library of its own, opened by `books_cmds`.
        vec![MediaType::Video, MediaType::Music],
        |builder| {
            builder
                .plugin(tauri_plugin_autostart::init(
                    tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                    None,
                ))
                .plugin(plugin_video::init())
                .plugin(plugin_music::init())
                .plugin(plugin_books::init())
                .manage(Store::<AppSettings>::load(store::state_file(UMBRELLA)))
                .invoke_handler(only_main(shell_common::section_commands![
                    system_cmds::get_settings,
                    system_cmds::set_tray,
                    system_cmds::set_autostart,
                    books_cmds::breader_status,
                    books_cmds::open_books,
                    books_cmds::take_over_books,
                    books_cmds::set_breader_path,
                ]))
        },
        |app| app.state::<Store<AppSettings>>().read(|s| s.tray),
        plugin_books::on_window_event,
        tauri::generate_context!(),
    );
}

/// Keeps MediaHub's own commands, which run programs among others, to its own
/// window: the books' windows show files from anywhere.
fn only_main(handler: impl Fn(Invoke) -> bool + Send + Sync + 'static) -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        if invoke.message.webview_ref().label() == shell_common::LABEL {
            return handler(invoke);
        }
        invoke.resolver.reject("This window can't do that.");
        true
    }
}
