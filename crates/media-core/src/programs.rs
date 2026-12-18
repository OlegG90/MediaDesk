//! Other programs the apps run, such as ffprobe: where each is, and what
//! doesn't work without it.

use crate::media::MediaType;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// A program an app looks for.
pub struct Program {
    /// Its name in the settings.
    pub id: &'static str,
    pub label: &'static str,
    /// The names of its file, the first one found counts.
    pub files: &'static [&'static str],
    /// The folders it may be in besides those on `PATH`.
    pub folders: fn() -> Vec<PathBuf>,
    /// What is different without it, as a sentence.
    pub without: &'static str,
    /// Whether the app says so at the start when it is missing.
    pub needed: bool,
}

pub const FFPROBE: Program = Program {
    id: "ffprobe",
    label: "ffprobe (a part of FFmpeg)",
    files: &["ffprobe.exe"],
    folders: Vec::new,
    without: "Codecs and tracks of videos aren't shown.",
    needed: true,
};

/// The programs a section runs. Music reads its files itself.
pub fn of(media_type: MediaType) -> &'static [Program] {
    match media_type {
        MediaType::Video => &[FFPROBE],
        MediaType::Music => &[],
    }
}

/// A program as the window shows it. It is the user's own, so the path may be seen.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    id: &'static str,
    label: &'static str,
    without: &'static str,
    needed: bool,
    /// Where it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
    /// The path from the settings, also when there is nothing there.
    #[serde(skip_serializing_if = "Option::is_none")]
    configured: Option<String>,
}

impl Program {
    /// Where the program is: at the configured path, which may be its folder,
    /// or else on `PATH` or in one of its own folders.
    pub fn find(&self, configured: Option<&str>) -> Option<PathBuf> {
        configured.and_then(|path| self.at(Path::new(path))).or_else(|| {
            let on_path = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect::<Vec<_>>());
            // A relative folder on PATH means whichever folder the app was started in.
            let folders = on_path.into_iter().flatten().filter(|folder| folder.is_absolute()).chain((self.folders)());
            folders.into_iter().find_map(|folder| self.within(&folder))
        })
    }

    /// The program at a path the user gave. A file may have any name, as a
    /// portable one often does.
    fn at(&self, path: &Path) -> Option<PathBuf> {
        if path.is_file() { Some(path.into()) } else { self.within(path) }
    }

    fn within(&self, folder: &Path) -> Option<PathBuf> {
        self.files.iter().map(|name| folder.join(name)).find(|path| path.is_file())
    }

    /// Why the path can't be kept for this program.
    pub fn check(&self, path: &str) -> Result<(), String> {
        let found = self.at(Path::new(path));
        found.map(|_| ()).ok_or_else(|| format!("{} isn't at {path}", self.label))
    }

    pub fn status(&self, configured: Option<String>) -> Found {
        Found {
            id: self.id,
            label: self.label,
            without: self.without,
            needed: self.needed,
            path: self.find(configured.as_deref()),
            configured,
        }
    }
}

/// The program with this id.
pub fn by_id<'a>(programs: &'a [Program], id: &str) -> Result<&'a Program, String> {
    programs.iter().find(|program| program.id == id).ok_or_else(|| "there is no such program".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const PROBE: Program = Program { files: &["no-such-probe.exe", "no-such-probe.cmd"], ..FFPROBE };

    #[test]
    fn finds_a_program_by_its_file_or_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = dir.path().join(name);
            fs::write(&path, b"x").unwrap();
            path
        };
        let (renamed, own) = (file("probe-arm64.exe"), file("no-such-probe.cmd"));
        let find = |path: &Path| PROBE.find(Some(path.to_str().unwrap()));
        assert_eq!((find(&renamed), find(dir.path())), (Some(renamed), Some(own)));
        assert!(PROBE.check(dir.path().to_str().unwrap()).is_ok());
    }

    #[test]
    fn looks_in_its_own_folders_when_the_configured_one_is_gone() {
        fn temp() -> Vec<PathBuf> {
            vec![std::env::temp_dir()]
        }
        let file = tempfile::Builder::new().prefix("probe").suffix(".exe").tempfile().unwrap();
        let name: &'static str = file.path().file_name().unwrap().to_str().unwrap().to_string().leak();
        let program = Program { files: Vec::leak(vec![name]), folders: temp, ..FFPROBE };
        let gone = r"C:\no\such\folder";
        assert_eq!(program.find(Some(gone)), Some(file.path().into()));
        assert!(program.check(gone).is_err());
        let status = PROBE.status(Some(gone.into()));
        assert_eq!((status.path, status.configured.as_deref()), (None, Some(gone)));
    }
}
