//! What every app's shell shares, whichever sections it hosts: the window, the
//! tray, the commands over the sections, the folder picker and "Open with".
//! The app's name comes from `productName` in its Tauri config.

pub mod actions_cmds;
pub mod asked;
mod cli;
mod console;
pub mod dialogs;
mod file_ops;
pub mod file_ops_cmds;
pub mod library_cmds;
pub mod open_with;
pub mod open_with_cmds;
pub mod programs_cmds;
pub mod section_cmds;
pub mod sections;
pub mod standalone;
pub mod tools_cmds;
mod tray;
mod window;

pub use window::{show, LABEL};

use media_core::media::MediaType;
use tauri::{AppHandle, Builder, Context, Manager, Window, WindowEvent, Wry};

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
            $crate::tools_cmds::file_tools,
            $crate::tools_cmds::modules,
            $crate::tools_cmds::set_module,
            $crate::programs_cmds::programs,
            $crate::programs_cmds::set_program,
            $crate::programs_cmds::pick_program,
            $crate::open_with_cmds::apps,
            $crate::open_with_cmds::open_file,
            $crate::open_with_cmds::open_with,
            $crate::open_with_cmds::choose_app,
            $crate::dialogs::pick_folder,
            $crate::file_ops_cmds::copy_to,
            $crate::file_ops_cmds::delete_files,
            $($own)*
        ]
    };
}

/// Runs an app that hosts the sections of `media_types`. `configure` adds what
/// is the app's own; its plugins find the `Sections` in place. `tray_on` says
/// whether closing the window hides it in the tray. `on_window_event` hears the
/// windows' events, a close of the app's own window only when it does close.
pub fn run(
    media_types: Vec<MediaType>,
    configure: impl FnOnce(Builder<Wry>) -> Builder<Wry>,
    tray_on: impl Fn(&AppHandle) -> bool + Send + Sync + 'static,
    on_window_event: impl Fn(&Window, &WindowEvent) + Send + Sync + 'static,
    mut context: Context,
) {
    // A development build may run beside the installed app.
    if cfg!(debug_assertions) {
        context.config_mut().identifier.push_str(".dev");
    }
    let builder = Builder::default()
        // First of the plugins: a second start ends here, and the first one
        // shows its window or quits.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if args.iter().any(|arg| arg == QUIT) {
                tray::quit(app);
            } else {
                asked::again(app, args, &cwd);
                window::show(app, None);
            }
        }))
        .plugin(sections::init(media_types))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init());
    configure(builder)
        .on_window_event(move |window, event| {
            if let (LABEL, WindowEvent::CloseRequested { api, .. }) = (window.label(), event) {
                if tray::keep_open(window, tray_on(window.app_handle())) || tray::finish_writes(window) {
                    return api.prevent_close();
                }
                window::closing();
            }
            on_window_event(window, event);
        })
        .setup(|app| {
            window::open(app.handle(), None)?;
            Ok(())
        })
        .build(context)
        .expect("error while starting the app")
        .run(window::on_run_event);
}
