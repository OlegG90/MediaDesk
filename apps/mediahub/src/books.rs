//! The Books section: Book Reader's plugin, with the library of the
//! `breader.exe` it finds.

use media_core::lock::{Holder, LockError};
use plugin_books::{Host, Taken};
use shell_common::{show, LABEL};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Opens Book Reader's library here, with the settings and books of the
/// Book Reader found, or of the Windows account when there is none.
pub fn open(app: &AppHandle, breader: Option<PathBuf>) -> Result<(), LockError> {
    let host = Host {
        window: LABEL,
        page: "books.html",
        reader_dir: breader.and_then(|exe| exe.parent().map(Path::to_path_buf)),
        show: |app| show(app, Some("books:books")),
    };
    plugin_books::start_in(app, host)
        .map_err(|Taken(holder)| LockError::Held(holder.map(|h| Holder { app: h.app, exe: h.exe })))
}
