//! The program MediaHub itself runs: Pi, for the agent. Those of a section are in `media_core::programs`.

use crate::settings::AppSettings;
use crate::CmdResult;
use media_core::programs::{by_id, Found, Program};
use media_core::store::Store;
use std::path::PathBuf;
use tauri::State;

const PI: Program = Program {
    id: "pi",
    label: "Pi Coding Agent",
    files: &["pi.exe", "pi.cmd"],
    folders: || own_folder().into_iter().collect(),
    without: "The agent is off.",
};

/// Where Pi's own installer puts it.
fn own_folder() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(r".pi\agent\bin"))
}

pub(crate) fn pi(store: &Store<AppSettings>) -> Option<PathBuf> {
    PI.find(store.read(|s| s.pi_path.clone()).as_deref())
}

#[tauri::command(async)]
pub(crate) fn app_programs(store: State<Store<AppSettings>>) -> Vec<Found> {
    vec![PI.status(store.read(|s| s.pi_path.clone()))]
}

/// Remembers where a program is; `None` goes back to looking for it.
#[tauri::command(async)]
pub(crate) fn set_app_program(store: State<Store<AppSettings>>, id: String, path: Option<String>) -> CmdResult<()> {
    let program = by_id(&[PI], &id)?;
    path.as_deref().map_or(Ok(()), |path| program.check(path))?;
    store.update(|s| s.pi_path = path);
    store.save()
}
