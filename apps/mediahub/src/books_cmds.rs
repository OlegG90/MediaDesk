//! Commands for the Books section: opening its library, and finding Book Reader.

use crate::settings::AppSettings;
use crate::{books, CmdResult};
use media_core::store::Store;
use serde::Serialize;
use shell_common::section_cmds::{holder_of, take_over};
use std::path::PathBuf;
use tauri::{AppHandle, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BreaderStatus {
    /// Where Book Reader was found, if it was.
    path: Option<PathBuf>,
    /// The user's own setting, if any.
    configured: Option<String>,
}

/// Opens the Books library, unless another app has it: then returns its name.
#[tauri::command(async)]
pub(crate) fn open_books(app: AppHandle, store: State<Store<AppSettings>>) -> CmdResult<Option<String>> {
    holder_of(books::open(&app, breader(&store)))
}

/// Closes the app that has the Books library, and opens the library here.
#[tauri::command(async)]
pub(crate) async fn take_over_books(app: AppHandle, store: State<'_, Store<AppSettings>>) -> CmdResult<()> {
    let breader = breader(&store);
    take_over(|| books::open(&app, breader.clone())).await
}

/// Where Book Reader is, if it can be found.
#[tauri::command]
pub(crate) fn breader_status(store: State<Store<AppSettings>>) -> BreaderStatus {
    BreaderStatus { path: breader(&store), configured: store.read(|s| s.breader_path.clone()) }
}

fn breader(store: &Store<AppSettings>) -> Option<PathBuf> {
    store.read(|s| books::detect_breader(s.breader_path.as_deref()))
}

/// Remembers where Book Reader lives; `None` clears it.
#[tauri::command]
pub(crate) fn set_breader_path(store: State<Store<AppSettings>>, path: Option<String>) -> CmdResult<()> {
    store.update(|s| s.breader_path = path);
    store.save()
}
