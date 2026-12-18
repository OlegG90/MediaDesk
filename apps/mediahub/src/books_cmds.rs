//! Commands for the Books section: opening its library.

use crate::settings::AppSettings;
use crate::programs::breader;
use crate::{books, CmdResult};
use media_core::store::Store;
use shell_common::section_cmds::{holder_of, take_over};
use tauri::{AppHandle, State};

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
