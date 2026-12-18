//! Commands for the programs the app runs: where they are, and choosing
//! another place.

use crate::{dialogs, CmdResult};
use media_core::programs::{self, Found};
use media_core::desk::Desk;
use tauri::{AppHandle, State};

/// The programs and where they were found.
#[tauri::command(async)]
pub(crate) fn programs(desk: State<Desk>) -> CmdResult<Vec<Found>> {
    let chosen = desk.store.read(|s| s.programs.clone());
    Ok(programs::ALL.iter().map(|program| program.status(chosen.get(program.id).cloned())).collect())
}

/// Remembers where a program is; `None` goes back to looking for it.
#[tauri::command(async)]
pub(crate) fn set_program(desk: State<Desk>, id: String, path: Option<String>) -> CmdResult<()> {
    let program = programs::by_id(&id)?;
    path.as_deref().map_or(Ok(()), |path| program.check(path))?;
    desk.store.update(|s| match path {
        Some(path) => s.programs.insert(id, path),
        None => s.programs.remove(&id),
    });
    desk.store.save()
}

/// Asks the user for a program's file; `None` when they cancel.
#[tauri::command(async)]
pub(crate) async fn pick_program(app: AppHandle, label: String) -> CmdResult<Option<String>> {
    let picked = dialogs::ask(&app, move |dialog| {
        let dialog = dialog.set_title(format!("Choose {label}"));
        dialog.add_filter("Programs", &["exe", "cmd"]).blocking_pick_file()
    });
    Ok(picked.await?.map(|path| path.to_string_lossy().into_owned()))
}
