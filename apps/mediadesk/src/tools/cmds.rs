//! Commands for the tools: which some files can have, turning them on and off,
//! and their runs.

use super::{replace, Progress, Replaced, Runs, Task, ALL};
use crate::{window, CmdResult};
use media_core::desk::Desk;
use media_core::scanner;
use media_core::tools::{self, Module, Offer};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::async_runtime::{spawn, spawn_blocking};
use tauri::{AppHandle, Manager, State};

/// The tools for the files that aren't turned off.
#[tauri::command(async)]
pub(crate) fn file_tools(desk: State<Desk>, keys: Vec<String>) -> CmdResult<Vec<Offer>> {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    let mut found = desk.library.entries_of(&keys);
    let files: Vec<_> = keys.iter().filter_map(|key| found.remove(key)).collect();
    Ok(tools::offers(ALL, &files, &off, &|program| desk.find(program)))
}

/// Every tool, with whether it is on.
#[tauri::command(async)]
pub(crate) fn modules(desk: State<Desk>) -> CmdResult<Vec<Module>> {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    Ok(tools::modules(ALL, &off, &|program| desk.find(program)))
}

/// Turns a tool on or off.
#[tauri::command]
pub(crate) fn set_module(desk: State<Desk>, id: String, on: bool) -> CmdResult<()> {
    desk.store.change(|s| {
        s.disabled_modules.retain(|off| *off != id);
        if !on {
            s.disabled_modules.push(id);
        }
    })
}

/// Where what a tool does would go.
#[derive(Serialize)]
pub(crate) struct Room {
    /// The name of a new file beside the first one.
    name: String,
    /// The bytes free there, if Windows tells.
    free: Option<u64>,
    /// The files that can be changed themselves.
    editable: Vec<String>,
    /// The program with which others could be too.
    wanted: Option<&'static str>,
}

/// What the tool would do with these files: the name a new one beside the first
/// would get, the space there, and which of them need no new one.
#[tauri::command(async)]
pub(crate) async fn room_beside(desk: State<'_, Desk>, id: String, keys: Vec<String>) -> CmdResult<Room> {
    let tool = tools::find(ALL, &id, &[])?;
    let file = desk.library.entry(keys.first().ok_or("no file was chosen")?)?;
    let files = desk.library.entries_of(&keys).into_values().filter_map(|file| Some((tool.editor(&file)?, file.key)));
    let (editors, mut editable): (Vec<_>, Vec<_>) = files.unzip();
    // A tool has one editor; it is looked for once, however many files there are.
    let wanted = editors.first().filter(|editor| desk.find(editor).is_none()).map(|editor| editor.label);
    if wanted.is_some() {
        editable.clear();
    }
    let room = move || {
        let extension = file.path.extension().unwrap_or_default().to_string_lossy().into_owned();
        let free = file.path.parent().and_then(tools::free_space);
        Room { name: tools::new_name(&file, &extension), free, editable, wanted }
    };
    spawn_blocking(room).await.map_err(|e| e.to_string())
}

/// A file for a tool, as the window saw it when the user chose.
#[derive(Deserialize)]
pub(crate) struct Chosen {
    key: String,
    size: u64,
    mtime: u64,
    options: Value,
}

/// Starts the tool on the files, after those that wait already.
#[tauri::command(async)]
pub(crate) fn run_tool(app: AppHandle, desk: State<Desk>, runs: State<Runs>, id: String, files: Vec<Chosen>) -> CmdResult<()> {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    let tool = tools::find(ALL, &id, &off)?;
    let known = desk.library.entries_of(&files.iter().map(|file| file.key.clone()).collect::<Vec<_>>());
    let task = |Chosen { key, size, mtime, options }| {
        let file = known.get(&key).cloned().ok_or("the file is gone")?;
        if (file.size, file.mtime) != (size, mtime) {
            return Err(format!("{} has changed in the meantime", file.name));
        }
        Ok(Task { tool, file, options })
    };
    let tasks = files.into_iter().map(task).collect::<CmdResult<Vec<_>>>()?;
    if tasks.is_empty() || !runs.add(tasks) {
        return Ok(());
    }
    spawn_blocking(move || {
        let desk = app.state::<Desk>();
        // The new file shows up while the next one is made.
        let rescan = || {
            let app = app.clone();
            spawn(async move { scanner::rescan(&app.state::<Desk>()).await });
        };
        app.state::<Runs>().work(&|program| desk.find(program), rescan);
    });
    Ok(())
}

/// How far the runs are, or what came of them.
#[tauri::command]
pub(crate) fn tool_progress(runs: State<Runs>) -> Progress {
    runs.progress()
}

/// Stops the runs; new files that are done stay.
#[tauri::command]
pub(crate) fn stop_tools(runs: State<Runs>) {
    runs.stop();
}

/// Forgets what came of the runs: the user has seen it.
#[tauri::command]
pub(crate) fn forget_tools(runs: State<Runs>) {
    runs.forget();
}

/// Deletes the originals of the new files, which get their names.
#[tauri::command(async)]
pub(crate) async fn replace_originals(app: AppHandle, desk: State<'_, Desk>, runs: State<'_, Runs>) -> CmdResult<Replaced> {
    let (made, owner) = (runs.made()?, window::handle(&app));
    let replaced = spawn_blocking(move || replace(made, owner)).await.map_err(|e| e.to_string())??;
    runs.replaced(&replaced.gone);
    scanner::rescan(&desk).await?;
    Ok(replaced)
}
