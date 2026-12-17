//! Commands for custom actions: list, add, remove, and run.

use crate::CmdResult;
use media_core::actions::Action;
use media_core::library::Library;
use media_core::media::MediaType;
use media_core::store::{self, Store};
use tauri::State;

/// The actions for one media type, in the order they were added.
#[tauri::command]
pub(crate) fn actions(store: State<Store>, media_type: MediaType) -> Vec<Action> {
    store.read(|s| s.actions.iter().filter(|a| a.media_type == media_type).cloned().collect())
}

/// Adds an action for a media type.
#[tauri::command]
pub(crate) fn add_action(
    store: State<Store>,
    media_type: MediaType,
    name: String,
    command: String,
    args: String,
) -> CmdResult<()> {
    let id = store.read(|s| store::next_id(s.actions.iter().map(|a| a.id.as_str()), "action"));
    store.update(|s| s.actions.push(Action { id, name, media_type, command, args }));
    store.save()
}

/// Removes an action by id.
#[tauri::command]
pub(crate) fn remove_action(store: State<Store>, id: String) -> CmdResult<()> {
    store.update(|s| s.actions.retain(|a| a.id != id));
    store.save()
}

/// Runs the action over one file, resolved by key.
#[tauri::command]
pub(crate) fn run_action(store: State<Store>, library: State<Library>, id: String, key: String) -> CmdResult<()> {
    let action = store.read(|s| s.actions.iter().find(|a| a.id == id).cloned());
    let Some(action) = action else { return Err("the action is gone".into()) };
    let path = library.resolve(&key)?;
    media_core::actions::run(&action, &path)
}
