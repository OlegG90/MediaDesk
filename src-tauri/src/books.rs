//! Book Reader integration: finding `breader.exe` and opening a book in it.

use std::path::{Path, PathBuf};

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

/// Opens a book in Book Reader; its single-instance plugin deep-links into the
/// running app instead of starting a second one.
pub fn open(breader: &Path, book: &Path) -> Result<(), String> {
    std::process::Command::new(breader)
        .arg(book)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", breader.display()))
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
