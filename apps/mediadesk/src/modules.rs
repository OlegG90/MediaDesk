//! The modules of the app, all that System > Modules lists.

use crate::agent::web;
use crate::{arrange, books, catalogs, media, tools, CmdResult};
use media_core::desk::Desk;
use media_core::modules::Module;
use serde::Serialize;
use tauri::State;

/// The modules, by what they are for.
#[derive(Serialize)]
pub(crate) struct Modules {
    files: Vec<Module>,
    agent: Vec<Module>,
    catalogs: Vec<Module>,
}

/// Every module, with whether it is on.
#[tauri::command(async)]
pub(crate) fn modules(desk: State<Desk>) -> Modules {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    let mut files = vec![media::edit_tags(&off)];
    files.extend(books::modules(&off));
    files.push(arrange::module(&off));
    files.extend(media_core::tools::modules(tools::ALL, &off, &|program| desk.find(program)));
    Modules { files, agent: vec![web::module(&off)], catalogs: catalogs::modules(&off) }
}

/// Turns a module on or off.
#[tauri::command]
pub(crate) fn set_module(desk: State<Desk>, id: String, on: bool) -> CmdResult<()> {
    desk.store.change(|s| {
        s.disabled_modules.retain(|off| *off != id);
        if !on {
            s.disabled_modules.push(id);
        }
    })
}
