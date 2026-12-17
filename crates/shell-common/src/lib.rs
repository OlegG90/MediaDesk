//! What every app's shell shares, whichever sections it hosts: the window, the
//! tray, the commands over the sections, the folder picker and "Open with".
//! The app's name comes from `productName` in its Tauri config.

pub mod actions_cmds;
pub mod dialogs;
pub mod library_cmds;
pub mod open_with;
pub mod open_with_cmds;
pub mod section_cmds;
pub mod sections;
pub mod standalone;
mod tray;
mod window;

use media_core::media::MediaType;
use tauri::{AppHandle, Builder, Context, Manager, WindowEvent, Wry};

pub(crate) type CmdResult<T> = Result<T, String>;

/// Started with this, an app closes the copy of it that runs, if one does.
pub(crate) const QUIT: &str = "--quit";

/// The handler of the commands every app has, and of the app's own.
#[macro_export]
macro_rules! section_commands {
    ($($own:tt)*) => {
        tauri::generate_handler![
            $crate::section_cmds::open_section,
            $crate::section_cmds::take_over_section,
            $crate::library_cmds::sources,
            $crate::library_cmds::add_source,
            $crate::library_cmds::remove_source,
            $crate::library_cmds::rescan,
            $crate::library_cmds::entries,
            $crate::actions_cmds::actions,
            $crate::actions_cmds::add_action,
            $crate::actions_cmds::remove_action,
            $crate::actions_cmds::run_action,
            $crate::open_with_cmds::apps,
            $crate::open_with_cmds::open_with,
            $crate::open_with_cmds::choose_app,
            $crate::dialogs::pick_folder,
            $($own)*
        ]
    };
}

/// Runs an app that hosts the sections of `media_types`. `configure` adds what
/// is the app's own; its plugins find the `Sections` in place. `tray_on` says
/// whether closing the window hides it in the tray.
pub fn run(
    media_types: Vec<MediaType>,
    configure: impl FnOnce(Builder<Wry>) -> Builder<Wry>,
    tray_on: impl Fn(&AppHandle) -> bool + Send + Sync + 'static,
    mut context: Context,
) {
    // A development build may run beside the installed app.
    if cfg!(debug_assertions) {
        context.config_mut().identifier.push_str(".dev");
    }
    let builder = Builder::default()
        // First of the plugins: a second start ends here, and the first one
        // shows its window or quits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|arg| arg == QUIT) {
                tray::quit(app);
            } else {
                tray::show_window(app);
            }
        }))
        .plugin(sections::init(media_types))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init());
    configure(builder)
        .on_window_event(move |window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if tray::keep_open(window, tray_on(window.app_handle())) || tray::finish_writes(window) {
                    api.prevent_close();
                }
            }
        })
        .setup(|app| {
            window::open(app.handle())?;
            Ok(())
        })
        .run(context)
        .expect("error while running the app");
}
