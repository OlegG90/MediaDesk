//! Commands for the programs a section runs: where they are, and choosing
//! another place.

use crate::{dialogs, CmdResult};
use media_core::media::MediaType;
use media_core::programs::{self, Found};
use media_core::section::Sections;
use tauri::{AppHandle, State};

/// The section's programs and where they were found.
#[tauri::command(async)]
pub fn programs(sections: State<Sections>, media_type: MediaType) -> CmdResult<Vec<Found>> {
    let chosen = sections.get(media_type)?.store.read(|s| s.programs.clone());
    Ok(programs::of(media_type).iter().map(|program| program.status(chosen.get(program.id).cloned())).collect())
}

/// Remembers where a program is; `None` goes back to looking for it.
#[tauri::command(async)]
pub fn set_program(sections: State<Sections>, media_type: MediaType, id: String, path: Option<String>) -> CmdResult<()> {
    let program = programs::by_id(programs::of(media_type), &id)?;
    path.as_deref().map_or(Ok(()), |path| program.check(path))?;
    let store = &sections.get(media_type)?.store;
    store.update(|s| match path {
        Some(path) => s.programs.insert(id, path),
        None => s.programs.remove(&id),
    });
    store.save()
}

/// Asks the user for a program's file; `None` when they cancel.
#[tauri::command(async)]
pub async fn pick_program(app: AppHandle, label: String) -> CmdResult<Option<String>> {
    let picked = dialogs::ask(&app, move |dialog| {
        let dialog = dialog.set_title(format!("Choose {label}"));
        dialog.add_filter("Programs", &["exe", "cmd"]).blocking_pick_file()
    });
    Ok(picked.await?.map(|path| path.to_string_lossy().into_owned()))
}
