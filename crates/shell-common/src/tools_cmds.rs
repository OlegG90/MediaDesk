//! Commands for a section's tools: which a file can have, and turning them on
//! and off.

use crate::CmdResult;
use media_core::media::MediaType;
use media_core::section::Sections;
use media_core::tools::{self, Module, Offer};
use tauri::State;

/// The tools for a file that aren't turned off.
#[tauri::command(async)]
pub fn file_tools(sections: State<Sections>, media_type: MediaType, key: String) -> CmdResult<Vec<Offer>> {
    let section = sections.get(media_type)?;
    let off = section.store.read(|s| s.disabled_modules.clone());
    Ok(tools::offers(tools::of(media_type), &section.library.entry(&key)?, &off))
}

/// Every tool of the section, with whether it is on.
#[tauri::command(async)]
pub fn modules(sections: State<Sections>, media_type: MediaType) -> CmdResult<Vec<Module>> {
    let off = sections.get(media_type)?.store.read(|s| s.disabled_modules.clone());
    Ok(tools::modules(tools::of(media_type), &off))
}

/// Turns a tool on or off.
#[tauri::command]
pub fn set_module(sections: State<Sections>, media_type: MediaType, id: String, on: bool) -> CmdResult<()> {
    let store = &sections.get(media_type)?.store;
    store.update(|s| {
        s.disabled_modules.retain(|off| *off != id);
        if !on {
            s.disabled_modules.push(id);
        }
    });
    store.save()
}
