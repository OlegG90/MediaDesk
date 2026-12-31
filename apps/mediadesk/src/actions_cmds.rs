//! Commands for custom actions: list, add, remove, and run.

use crate::CmdResult;
use media_core::actions::Action;
use media_core::media::FileKind;
use media_core::desk::Desk;
use media_core::store;
use tauri::State;

/// The custom actions, in the order they were added.
#[tauri::command]
pub(crate) fn actions(desk: State<Desk>) -> CmdResult<Vec<Action>> {
    Ok(desk.store.read(|s| s.actions.clone()))
}

/// Adds an action at the end.
#[tauri::command]
pub(crate) fn add_action(
    desk: State<Desk>,
    name: String,
    command: String,
    args: String,
    kinds: Vec<FileKind>,
) -> CmdResult<()> {
    desk.store.change(|s| {
        let id = store::next_id(s.actions.iter().map(|a| a.id.as_str()), "action");
        s.actions.push(Action { id, name, command, args, kinds });
    })
}

/// Removes an action by id.
#[tauri::command]
pub(crate) fn remove_action(desk: State<Desk>, id: String) -> CmdResult<()> {
    desk.store.change(|s| s.actions.retain(|a| a.id != id))
}

/// Runs the action over one file, resolved by key.
#[tauri::command]
pub(crate) fn run_action(desk: State<Desk>, id: String, key: String) -> CmdResult<()> {
    let action = desk.store.read(|s| s.actions.iter().find(|a| a.id == id).cloned());
    let Some(action) = action else { return Err("the action is gone".into()) };
    let path = desk.library.resolve(&key)?;
    media_core::actions::run(&action, &path)
}
