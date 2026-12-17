//! Commands for the Books section: detect Book Reader and open books in it.

use crate::CmdResult;
use media_core::library::Library;
use media_core::store::Store;
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BreaderStatus {
    found: bool,
    /// Where Book Reader was found (resolved).
    path: Option<String>,
    /// The user's own setting, if any.
    configured: Option<String>,
}

/// Where Book Reader is, if it can be found.
#[tauri::command]
pub(crate) fn breader_status(store: State<Store>) -> BreaderStatus {
    let (configured, path) = store.read(|s| {
        let configured = s.breader_path.clone();
        let path = crate::books::detect_breader(s.breader_path.as_deref());
        (configured, path)
    });
    BreaderStatus {
        found: path.is_some(),
        path: path.map(|p| p.to_string_lossy().into_owned()),
        configured,
    }
}

/// Opens a book in Book Reader, resolved by key.
#[tauri::command]
pub(crate) fn open_book(library: State<Library>, store: State<Store>, key: String) -> CmdResult<()> {
    let path = library.resolve(&key)?;
    let breader = store.read(|s| crate::books::detect_breader(s.breader_path.as_deref()));
    let Some(breader) = breader else {
        return Err("Book Reader is not installed".into());
    };
    crate::books::open(&breader, &path)
}

/// Remembers where Book Reader lives; `None` clears it.
#[tauri::command]
pub(crate) fn set_breader_path(store: State<Store>, path: Option<String>) -> CmdResult<()> {
    store.update(|s| s.breader_path = path);
    store.save()
}
