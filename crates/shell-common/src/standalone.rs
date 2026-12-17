//! A section as an app of its own: one window, with its own tray and no
//! autostart.

use crate::CmdResult;
use media_core::media::MediaType;
use media_core::section::Sections;
use tauri::plugin::TauriPlugin;
use tauri::{Context, Manager, State, Wry};

/// Runs the app of one section, which `plugin` adds.
pub fn run(media_type: MediaType, plugin: TauriPlugin<Wry>, context: Context) {
    crate::run(
        vec![media_type],
        |builder| builder.plugin(plugin).invoke_handler(crate::section_commands![get_tray, set_tray]),
        move |app| get_tray(app.state(), media_type).unwrap_or(false),
        |_, _| {},
        context,
    );
}

/// Whether closing the window hides the app in the tray. MediaHub has a
/// setting of its own for that.
#[tauri::command]
pub fn get_tray(sections: State<Sections>, media_type: MediaType) -> CmdResult<bool> {
    Ok(sections.get(media_type)?.store.read(|s| s.tray))
}

#[tauri::command]
pub fn set_tray(sections: State<Sections>, media_type: MediaType, enabled: bool) -> CmdResult<()> {
    let store = &sections.get(media_type)?.store;
    store.update(|s| s.tray = enabled);
    store.save()
}
