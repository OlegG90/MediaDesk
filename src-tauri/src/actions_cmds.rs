//! Commands for custom actions: list, add, remove, and run.

use crate::actions::Action;
use crate::library_cmds::Library;
use crate::media::MediaType;
use crate::store::{self, Store};
use crate::CmdResult;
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
    let id = store.read(|s| new_id(&s.actions));
    store.update(|s| s.actions.push(Action { id, name, media_type, command, args }));
    save(&store)
}

/// Removes an action by id.
#[tauri::command]
pub(crate) fn remove_action(store: State<Store>, id: String) -> CmdResult<()> {
    store.update(|s| s.actions.retain(|a| a.id != id));
    save(&store)
}

/// Runs the action over one file, resolved by key.
#[tauri::command]
pub(crate) fn run_action(store: State<Store>, library: State<Library>, id: String, key: String) -> CmdResult<()> {
    let action = store.read(|s| s.actions.iter().find(|a| a.id == id).cloned());
    let Some(action) = action else { return Err("the action is gone".into()) };
    let path = library.resolve(&key)?;
    crate::actions::run(&action, &path)
}

fn new_id(actions: &[Action]) -> String {
    let max = actions
        .iter()
        .filter_map(|a| a.id.strip_prefix("action-")?.parse::<usize>().ok())
        .max()
        .unwrap_or(0);
    format!("action-{}", max + 1)
}

fn save(store: &Store) -> Result<(), String> {
    store.save_to(&store::state_file()).map_err(|e| e.to_string())
}
