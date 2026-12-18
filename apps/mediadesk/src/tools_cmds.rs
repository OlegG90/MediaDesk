//! Commands for the tools: which a file can have, and turning them on
//! and off.

use crate::CmdResult;
use media_core::desk::Desk;
use media_core::tools::{self, Module, Offer};
use tauri::State;

/// The tools for a file that aren't turned off.
#[tauri::command(async)]
pub(crate) fn file_tools(desk: State<Desk>, key: String) -> CmdResult<Vec<Offer>> {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    Ok(tools::offers(tools::ALL, &desk.library.entry(&key)?, &off))
}

/// Every tool, with whether it is on.
#[tauri::command(async)]
pub(crate) fn modules(desk: State<Desk>) -> CmdResult<Vec<Module>> {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    Ok(tools::modules(tools::ALL, &off))
}

/// Turns a tool on or off.
#[tauri::command]
pub(crate) fn set_module(desk: State<Desk>, id: String, on: bool) -> CmdResult<()> {
    desk.store.update(|s| {
        s.disabled_modules.retain(|off| *off != id);
        if !on {
            s.disabled_modules.push(id);
        }
    });
    desk.store.save()
}
