//! The Books section: Book Reader's plugin, with the library of the
//! `breader.exe` it finds.

use media_core::lock::{Holder, LockError};
use plugin_books::{Host, Taken};
use shell_common::{show, LABEL};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Finds `breader.exe`: the configured path first, then next to this exe.
pub fn detect_breader(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = configured {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
        let exe = p.join("breader.exe");
        if exe.is_file() {
            return Some(exe);
        }
    }
    let own = std::env::current_exe().ok()?;
    let candidate = own.parent()?.join("breader.exe");
    candidate.is_file().then_some(candidate)
}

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

#[cfg(test)]
mod tests {
    use super::detect_breader;
    use std::fs;

    #[test]
    fn finds_the_configured_exe() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("breader.exe");
        fs::write(&exe, b"x").unwrap();
        assert_eq!(detect_breader(Some(exe.to_str().unwrap())), Some(exe));
    }

    #[test]
    fn finds_breader_in_a_configured_folder() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("breader.exe");
        fs::write(&exe, b"x").unwrap();
        assert_eq!(detect_breader(Some(dir.path().to_str().unwrap())), Some(exe));
    }

    #[test]
    fn missing_configuration_falls_back_to_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no-breader.exe");
        assert_eq!(detect_breader(Some(missing.to_str().unwrap())), None);
    }
}
