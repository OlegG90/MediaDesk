//! Other programs the app runs: where each is, and what doesn't work without it.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// A program the app looks for.
pub struct Program {
    /// Its name in the settings.
    pub id: &'static str,
    pub label: &'static str,
    /// The names of its file, the first one found counts.
    pub files: &'static [&'static str],
    /// The folders it may be in besides those on `PATH` and the app's own.
    pub folders: fn() -> Vec<PathBuf>,
    /// What is off without it, as a sentence.
    pub without: &'static str,
    /// What it does can be done without it too, only not as well.
    pub optional: bool,
}

pub const FFPROBE: Program = Program {
    id: "ffprobe",
    label: "ffprobe (a part of FFmpeg)",
    files: &["ffprobe.exe"],
    folders: Vec::new,
    without: "Codecs and tracks of videos aren't shown.",
    optional: false,
};

pub const FFMPEG: Program = Program {
    id: "ffmpeg",
    label: "ffmpeg (a part of FFmpeg)",
    files: &["ffmpeg.exe"],
    folders: Vec::new,
    without: "Videos can't be converted, and their tracks can't be removed or named.",
    optional: false,
};

/// Changes the names and marks of tracks in a Matroska file itself.
pub const MKVPROPEDIT: Program = Program {
    id: "mkvpropedit",
    label: "MKVToolNix",
    files: &["mkvpropedit.exe"],
    folders: || std::env::var_os("ProgramFiles").map(|folder| PathBuf::from(folder).join("MKVToolNix")).into_iter().collect(),
    without: "With its mkvpropedit, tracks of an MKV are named in the file itself, without a new one.",
    optional: true,
};

/// Runs the agent.
pub const PI: Program = Program {
    id: "pi",
    label: "Pi Coding Agent",
    files: &["pi.exe", "pi.cmd"],
    folders: || pi_folder().into_iter().collect(),
    without: "The agent is off.",
    optional: false,
};

/// Every program the app runs.
pub const ALL: &[Program] = &[FFPROBE, FFMPEG, MKVPROPEDIT, PI];

/// Where Pi's own installer puts it.
fn pi_folder() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(r".pi\agent\bin"))
}

/// A program as the window shows it. It is the user's own, so the path may be seen.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    id: &'static str,
    label: &'static str,
    without: &'static str,
    optional: bool,
    /// Where it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
    /// The path from the settings, also when there is nothing there.
    #[serde(skip_serializing_if = "Option::is_none")]
    configured: Option<String>,
}

impl Program {
    /// Where the program is: at the configured path, which may be its folder,
    /// or else on `PATH`, beside this app, or in one of its own folders.
    pub fn find(&self, configured: Option<&str>) -> Option<PathBuf> {
        configured.and_then(|path| self.at(Path::new(path))).or_else(|| {
            let on_path = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect::<Vec<_>>());
            // A relative folder on PATH means whichever folder the app was started in.
            let on_path = on_path.into_iter().flatten().filter(|folder| folder.is_absolute());
            on_path.chain(beside_this_exe()).chain((self.folders)()).find_map(|folder| self.within(&folder))
        })
    }

    /// The program at a path the user gave.
    fn at(&self, path: &Path) -> Option<PathBuf> {
        if path.is_file() { Some(path.into()) } else { self.within(path) }
    }

    fn within(&self, folder: &Path) -> Option<PathBuf> {
        self.files.iter().map(|name| folder.join(name)).find(|path| path.is_file())
    }

    /// Why the path can't be kept for this program. A file's name may have more
    /// to it, such as `ffprobe-arm64.exe`, but not be another program's.
    pub fn check(&self, path: &str) -> Result<(), String> {
        let found = self.at(Path::new(path)).ok_or_else(|| format!("{} isn't at {path}", self.label))?;
        let name = found.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let stems: Vec<_> = self.files.iter().filter_map(|file| Path::new(file).file_stem()?.to_str()).collect();
        if stems.iter().any(|stem| name.starts_with(stem)) {
            return Ok(());
        }
        Err(format!("{name} isn't {}: choose a file whose name starts with “{}”", self.label, stems[0]))
    }

    pub fn status(&self, configured: Option<String>) -> Found {
        Found {
            id: self.id,
            label: self.label,
            without: self.without,
            optional: self.optional,
            path: self.find(configured.as_deref()),
            configured,
        }
    }
}

fn beside_this_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

/// The program with this id.
pub fn by_id(id: &str) -> Result<&'static Program, String> {
    ALL.iter().find(|program| program.id == id).ok_or_else(|| "there is no such program".into())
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
        assert_eq!((find(&renamed), find(dir.path())), (Some(renamed.clone()), Some(own)));
        assert!(PROBE.check(dir.path().to_str().unwrap()).is_ok());
        assert!(PROBE.check(file("No-Such-Probe-arm64.exe").to_str().unwrap()).is_ok());
        assert!(PROBE.check(renamed.to_str().unwrap()).is_err());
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
