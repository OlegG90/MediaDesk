//! The programs MediaHub itself runs: Pi for the agent, and Book Reader, whose
//! library Books shows. Those of a section are in `media_core::programs`.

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
    needed: true,
};

const BREADER: Program = Program {
    id: "breader",
    label: "Book Reader",
    files: &["breader.exe"],
    folders: || beside_this_exe().into_iter().collect(),
    without: "Books uses the library kept for your Windows account.",
    needed: false,
};

const ALL: [Program; 2] = [PI, BREADER];

/// Where Pi's own installer puts it.
fn own_folder() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(r".pi\agent\bin"))
}

fn beside_this_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

fn configured<'a>(settings: &'a mut AppSettings, id: &str) -> &'a mut Option<String> {
    if id == BREADER.id { &mut settings.breader_path } else { &mut settings.pi_path }
}

pub(crate) fn pi(store: &Store<AppSettings>) -> Option<PathBuf> {
    PI.find(store.read(|s| s.pi_path.clone()).as_deref())
}

pub(crate) fn breader(store: &Store<AppSettings>) -> Option<PathBuf> {
    BREADER.find(store.read(|s| s.breader_path.clone()).as_deref())
}

#[tauri::command(async)]
pub(crate) fn app_programs(store: State<Store<AppSettings>>) -> Vec<Found> {
    let mut settings = store.read(AppSettings::clone);
    ALL.iter().map(|program| program.status(configured(&mut settings, program.id).clone())).collect()
}

/// Remembers where a program is; `None` goes back to looking for it.
#[tauri::command(async)]
pub(crate) fn set_app_program(store: State<Store<AppSettings>>, id: String, path: Option<String>) -> CmdResult<()> {
    let program = by_id(&ALL, &id)?;
    path.as_deref().map_or(Ok(()), |path| program.check(path))?;
    store.update(|s| *configured(s, &id) = path);
    store.save()
}
