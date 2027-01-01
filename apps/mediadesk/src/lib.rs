//! Media Desk: one window over the media files in the folders the user added.

mod actions_cmds;
mod agent;
mod arrange;
mod asked;
mod books;
mod catalogs;
mod child;
mod cli;
mod console;
mod dialogs;
mod file_ops;
mod file_ops_cmds;
mod folder_icon;
mod library_cmds;
mod media;
mod modules;
mod network;
mod network_cmds;
mod open_with;
mod open_with_cmds;
mod programs_cmds;
mod system_cmds;
mod tools;
mod tray;
mod upkeep;
mod window;

use asked::Asked;
use media_core::desk::Desk;
use media_core::rename::LastPlan;
use tauri::{Builder, Manager, Window, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use window::LABEL;

pub(crate) type CmdResult<T> = Result<T, String>;

/// The exe's name, which the settings file has too.
pub(crate) const APP: &str = "mediadesk";

/// Started with this, the app closes the copy of it that runs, if one does.
pub(crate) const QUIT: &str = "--quit";

/// Runs the app, or does what its command line asks for instead.
pub fn run() {
    let mut context = tauri::generate_context!();
    let file = cli::start(context.package_info());
    // A development build may run beside the installed app.
    if cfg!(debug_assertions) {
        context.config_mut().identifier.push_str(".dev");
    }
    Builder::default()
        // First of the plugins: a second start ends here, and the first one
        // shows its window or quits.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if args.iter().any(|arg| arg == QUIT) {
                tray::quit(app);
            } else {
                asked::again(app, args, &cwd);
                window::show(app);
            }
        }))
        .plugin(upkeep::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .manage(Asked::new(file))
        .manage(media::cmds::InfoCache::default())
        .manage(LastPlan::default())
        .manage(tools::Runs::default())
        .manage(catalogs::calibre::LibraryCheck::default())
        .on_window_event(on_window_event)
        .setup(|app| {
            window::open(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_cmds::sources,
            library_cmds::add_source,
            library_cmds::remove_source,
            library_cmds::rescan,
            library_cmds::entries,
            network_cmds::add_network_folder,
            network_cmds::sign_in,
            catalogs::cmds::catalogs,
            catalogs::cmds::connect_catalog,
            catalogs::cmds::refresh_catalog,
            catalogs::cmds::remove_catalog,
            catalogs::cmds::locate_folders,
            catalogs::cmds::suggest_folder,
            catalogs::cmds::place_folder,
            catalogs::cmds::set_main_library,
            catalogs::cmds::new_folders,
            catalogs::cmds::set_new_folders,
            catalogs::calibre::add_calibre,
            catalogs::calibre::snapshots,
            catalogs::calibre::delete_snapshot,
            catalogs::calibre::check_library,
            catalogs::calibre::library_check,
            catalogs::calibre::stop_library_check,
            catalogs::calibre::library_report,
            catalogs::calibre::fix_library,
            catalogs::calibre::ignore_finding,
            catalogs::calibre::save_snapshot,
            catalogs::calibre::save_findings,
            catalogs::calibre::show_in_library,
            asked::asked_file,
            actions_cmds::actions,
            actions_cmds::add_action,
            actions_cmds::remove_action,
            actions_cmds::run_action,
            modules::modules,
            modules::set_module,
            tools::cmds::file_tools,
            tools::cmds::room_beside,
            tools::cmds::run_tool,
            tools::cmds::tool_progress,
            tools::cmds::stop_tools,
            tools::cmds::forget_tools,
            tools::cmds::replace_originals,
            programs_cmds::programs,
            programs_cmds::set_program,
            programs_cmds::pick_program,
            open_with_cmds::apps,
            open_with_cmds::open_file,
            open_with_cmds::open_with,
            open_with_cmds::choose_app,
            open_with_cmds::open_page,
            dialogs::pick_folder,
            file_ops_cmds::copy_to,
            file_ops_cmds::create_folder,
            file_ops_cmds::rename_folder,
            arrange::arrange_preview,
            arrange::arrange_apply,
            arrange::arrange_undo,
            file_ops_cmds::move_to,
            file_ops_cmds::delete_files,
            media::cmds::file_details,
            media::cmds::set_tags,
            books::set_book_tags,
            books::check_book,
            books::repair_books,
            media::cmds::rename_preview,
            media::cmds::rename_apply,
            media::cmds::name_templates,
            media::cmds::set_name_templates,
            media::cmds::sample_names,
            system_cmds::get_settings,
            system_cmds::set_tray,
            system_cmds::set_autostart,
            system_cmds::set_theme,
            folder_icon::folder_icon,
            agent::cmds::agent_open,
            agent::cmds::agent_set_model,
            agent::cmds::keep_agent_model,
            agent::cmds::agent_prompt,
            agent::cmds::agent_abort,
            agent::cmds::agent_new,
            agent::cmds::agent_apply,
            agent::cmds::agent_undo,
            agent::cmds::place_change,
            agent::cmds::place_apply,
            agent::cmds::place_stop,
            agent::cmds::agent_settings,
            agent::cmds::accept_agent,
            agent::cmds::lookup_databases,
            agent::cmds::add_lookup_database,
            agent::cmds::remove_lookup_database,
            agent::cmds::set_lookup_key,
            agent::web::has_web_search_key,
            agent::web::set_web_search_key,
        ])
        .build(context)
        .expect("error while starting the app")
        .run(window::on_run_event);
}

/// Closing the window hides it in the tray while the setting is on, asks before
/// it stops a tool, and waits for files being written. The agent's chat ends with the window it is in.
fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label() != LABEL {
        return;
    }
    let app = window.app_handle();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            let tray_on = app.state::<Desk>().store.read(|s| s.tray);
            if tray::keep_open(window, tray_on) || tray::ask_about_tools(window) || tray::finish_writes(window) {
                return api.prevent_close();
            }
            window::closing();
        }
        WindowEvent::Destroyed => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { app.state::<agent::Agent>().stop().await });
        }
        _ => {}
    }
}
