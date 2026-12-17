//! Commands for a section's custom actions: list, add, remove, and run.

use crate::CmdResult;
use media_core::actions::Action;
use media_core::media::MediaType;
use media_core::section::Sections;
use media_core::store;
use tauri::State;

/// The section's actions, in the order they were added.
#[tauri::command]
pub(crate) fn actions(sections: State<Sections>, media_type: MediaType) -> CmdResult<Vec<Action>> {
    Ok(sections.get(media_type)?.store.read(|s| s.actions.clone()))
}

#[tauri::command]
pub(crate) fn add_action(
    sections: State<Sections>,
    media_type: MediaType,
    name: String,
    command: String,
    args: String,
) -> CmdResult<()> {
    let store = &sections.get(media_type)?.store;
    store.update(|s| {
        let id = store::next_id(s.actions.iter().map(|a| a.id.as_str()), "action");
        s.actions.push(Action { id, name, command, args });
    });
    store.save()
}

/// Removes an action by id.
#[tauri::command]
pub(crate) fn remove_action(sections: State<Sections>, media_type: MediaType, id: String) -> CmdResult<()> {
    let store = &sections.get(media_type)?.store;
    store.update(|s| s.actions.retain(|a| a.id != id));
    store.save()
}

/// Runs the action over one file, resolved by key.
#[tauri::command]
pub(crate) fn run_action(sections: State<Sections>, media_type: MediaType, id: String, key: String) -> CmdResult<()> {
    let section = sections.get(media_type)?;
    let action = section.store.read(|s| s.actions.iter().find(|a| a.id == id).cloned());
    let Some(action) = action else { return Err("the action is gone".into()) };
    let path = section.library.resolve(&key)?;
    media_core::actions::run(&action, &path)
}
