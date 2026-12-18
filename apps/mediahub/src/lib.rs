mod agent;
mod programs;
mod settings;
mod system_cmds;

use agent::Agent;
use media_core::media::MediaType;
use media_core::store::{self, Store};
use settings::AppSettings;
use shell_common::sections::UMBRELLA;
use tauri::{Manager, Window, WindowEvent};

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn run() {
    shell_common::run(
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
                .manage(Agent::new())
                .invoke_handler(shell_common::section_commands![
                    system_cmds::get_settings,
                    system_cmds::set_tray,
                    system_cmds::set_autostart,
                    programs::app_programs,
                    programs::set_app_program,
                    agent::cmds::agent_open,
                    agent::cmds::agent_close,
                    agent::cmds::agent_set_model,
                    agent::cmds::agent_prompt,
                    agent::cmds::agent_abort,
                    agent::cmds::agent_new,
                    agent::cmds::agent_apply,
                    agent::cmds::agent_undo,
                    agent::cmds::agent_settings,
                    agent::cmds::set_agent_dock,
                    agent::cmds::accept_agent,
                    agent::cmds::lookup_sources,
                    agent::cmds::add_lookup_source,
                    agent::cmds::remove_lookup_source,
                    agent::cmds::set_lookup_key,
                ])
        },
        |app| app.state::<Store<AppSettings>>().read(|s| s.tray),
        on_window_event,
        tauri::generate_context!(),
    );
}

/// The agent's chat ends with the window it is in.
fn on_window_event(window: &Window, event: &WindowEvent) {
    if let (shell_common::LABEL, WindowEvent::Destroyed) = (window.label(), event) {
        let app = window.app_handle().clone();
        tauri::async_runtime::spawn(async move { app.state::<Agent>().stop().await });
    }
}
