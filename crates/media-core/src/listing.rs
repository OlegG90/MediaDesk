//! A section's library as a list for other programs (`--print-library`). It
//! only reads what the apps keep, so it works whichever app has the section.

use crate::library::{Cache, Entry, Source, State};
use crate::media::FileKind;
use crate::store::{self, SectionSettings};
use serde::Serialize;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// The library as it was last scanned.
#[derive(Debug, Serialize)]
pub struct Listing {
    folders: Vec<ListedFolder>,
    files: Vec<ListedFile>,
}

/// A folder of the section.
#[derive(Debug, Serialize)]
struct ListedFolder {
    path: PathBuf,
    state: State,
    /// Why it is unavailable.
    reason: Option<String>,
}

/// A file the last scan found.
#[derive(Debug, Serialize)]
struct ListedFile {
    path: PathBuf,
    kind: FileKind,
    /// As ffprobe or the file's tags call it; `None` when it has none or wasn't read yet.
    codec: Option<String>,
    size: u64,
    /// When the file last changed (ms since the Unix epoch).
    modified: u64,
    /// Whether its folder was within reach: the files of one that wasn't are from an earlier scan.
    available: bool,
}

impl Listing {
    /// Reads the library of the section whose settings are in `state`.
    pub fn read(state: &Path) -> Result<Self, String> {
        let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", state.display());
        let settings: SectionSettings = match std::fs::read(state) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| failed(&e))?,
            Err(e) if e.kind() == ErrorKind::NotFound => SectionSettings::default(),
            Err(e) => return Err(failed(&e)),
        };
        let cache = Cache::load(&store::cache_file(state));
        let files = settings.sources.iter().flat_map(|source| {
            let entries = cache.entries.get(&source.id).into_iter().flatten();
            entries.map(|entry| listed(&cache, source, entry))
        });
        let files = files.collect();
        let folders = settings.sources.into_iter().map(|source| ListedFolder {
            path: source.path,
            state: source.status.state,
            reason: source.status.reason,
        });
        Ok(Listing { folders: folders.collect(), files })
    }

    /// The path of every media file, one per line.
    pub fn text(&self) -> String {
        let media = self.files.iter().filter(|file| file.kind == FileKind::Media);
        media.map(|file| file.path.display().to_string()).collect::<Vec<_>>().join("\n")
    }

    /// Everything, as JSON.
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a listing is plain data")
    }
}

/// The entry as the listing gives it.
fn listed(cache: &Cache, source: &Source, entry: &Entry) -> ListedFile {
    ListedFile {
        path: entry.path.clone(),
        kind: entry.kind,
        codec: cache.codec(entry),
        size: entry.size,
        modified: entry.mtime * 1000,
        available: source.status.state == State::Available,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::MediaType;
    use crate::scanner;
    use crate::section::Section;

    #[tokio::test]
    async fn lists_the_files_of_every_folder() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("vdesk.json");
        assert!(Listing::read(&state).unwrap().files.is_empty());

        let films = dir.path().join("films");
        std::fs::create_dir(&films).unwrap();
        for name in ["a.mkv", "a.srt"] {
            std::fs::write(films.join(name), b"123").unwrap();
        }
        let section = Section::load(MediaType::Video, &state);
        scanner::add_source(&section, films.clone()).await.unwrap();
        scanner::add_source(&section, dir.path().join("gone")).await.unwrap();

        let listing = Listing::read(&state).unwrap();
        assert_eq!(listing.text(), films.join("a.mkv").display().to_string());
        let json: serde_json::Value = serde_json::from_str(&listing.json()).unwrap();
        let states: Vec<_> = json["folders"].as_array().unwrap().iter().map(|folder| &folder["state"]).collect();
        assert_eq!(states, ["available", "unavailable"]);
        assert_eq!((&json["files"][1]["kind"], &json["files"][1]["size"]), (&"subtitles".into(), &3.into()));
        assert_eq!(json["files"][1]["available"], true);
    }

    #[test]
    fn settings_that_cannot_be_read_are_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("vdesk.json");
        std::fs::write(&state, b"{").unwrap();
        assert!(Listing::read(&state).is_err());
    }
}
