//! The move from one settings file for everything to one per section. MediaHub
//! used to keep every source and action in its own file; each now goes to the
//! section it belongs to, and what it kept for books, which Book Reader looks
//! after itself, goes away.

use crate::actions::Action;
use crate::library::{Cache, Source};
use crate::media::MediaType;
use crate::store::{self, SectionSettings, Store};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::fmt::Display;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// What the shared file held for the sections.
const MOVED: [&str; 3] = ["sources", "actions", "lastApps"];

/// Moves the sections' part of `shared` to their own files, with what its cache
/// knows of their folders. Does nothing when there is none. A copy of the old
/// file stays beside it.
///
/// The old part goes last, and what a section has already is left alone, so a
/// move cut short can run again. Until it succeeds the sections must not be
/// used: they would lack what is still in `shared`.
pub fn split(shared: &Path, sections: &[(MediaType, PathBuf)]) -> Result<(), String> {
    let Some(bytes) = read_if_there(shared)? else { return Ok(()) };
    let Ok(mut all) = serde_json::from_slice::<Map<String, Value>>(&bytes) else { return Ok(()) };
    if !MOVED.iter().any(|key| all.contains_key(*key)) {
        return Ok(());
    }
    let copy = shared.with_extension("before-split.json");
    if !copy.exists() {
        store::write_atomically(&copy, &bytes).map_err(|e| failed(&copy, e))?;
    }

    let shared_cache = store::cache_file(shared);
    read_if_there(&shared_cache)?;
    let cache = Cache::load(&shared_cache);
    for (media_type, state) in sections {
        move_section(&all, &cache, *media_type, state)?;
    }

    for key in MOVED {
        all.remove(key);
    }
    let rest = serde_json::to_vec_pretty(&all).map_err(|e| failed(shared, e))?;
    store::write_atomically(shared, &rest).map_err(|e| failed(shared, e))?;
    // The sections have their own by now; a leftover would only take up room.
    let _ = std::fs::remove_file(&shared_cache);
    if let Some(dir) = shared_cache.parent() {
        let _ = std::fs::remove_dir(dir);
    }
    Ok(())
}

/// The file's bytes, `None` when there is no such file. A file that is there
/// but can't be read must not pass for an empty one, to be written over.
fn read_if_there(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(failed(path, error)),
    }
}

fn failed(path: &Path, error: impl Display) -> String {
    format!("{}: {error}", path.display())
}

fn move_section(
    all: &Map<String, Value>,
    shared_cache: &Cache,
    media_type: MediaType,
    state: &Path,
) -> Result<(), String> {
    if let Some(bytes) = read_if_there(state)? {
        serde_json::from_slice::<SectionSettings>(&bytes).map_err(|e| failed(state, e))?;
    }
    let sources: Vec<Source> = items_of(all, "sources", media_type);
    let actions: Vec<Action> = items_of(all, "actions", media_type);
    let cache_file = store::cache_file(state);
    let mut cache = Cache::load(&cache_file);
    let store = Store::<SectionSettings>::load(state.to_path_buf());
    store.update(|settings| {
        for mut source in sources {
            if settings.sources.iter().any(|known| known.is_at(&source.path)) {
                continue;
            }
            if settings.sources.iter().any(|known| known.id == source.id) {
                // Its files are keyed by the old id: the next scan lists them.
                source.id = store::next_id(settings.sources.iter().map(|s| s.id.as_str()), "source");
            } else {
                cache.adopt(shared_cache, &source.id);
            }
            settings.sources.push(source);
        }
        for mut action in actions {
            let is_same = |known: &Action| {
                (&known.name, &known.command, &known.args) == (&action.name, &action.command, &action.args)
            };
            if settings.actions.iter().any(is_same) {
                continue;
            }
            if settings.actions.iter().any(|known| known.id == action.id) {
                action.id = store::next_id(settings.actions.iter().map(|a| a.id.as_str()), "action");
            }
            settings.actions.push(action);
        }
        // Kept by extension, which doesn't tell whose they are.
        let last_apps = all.get("lastApps").and_then(Value::as_object).into_iter().flatten();
        for (extension, app) in last_apps {
            if let Some(app) = app.as_str() {
                settings.last_apps.entry(extension.clone()).or_insert_with(|| app.into());
            }
        }
    });
    cache.save(&cache_file).map_err(|e| failed(&cache_file, e))?;
    store.save().map_err(|e| failed(state, e))
}

/// The items of one list that belong to a section; one that can't be read is
/// left out, as the copy still has it.
fn items_of<T: DeserializeOwned>(all: &Map<String, Value>, key: &str, media_type: MediaType) -> Vec<T> {
    let items = all.get(key).and_then(Value::as_array).into_iter().flatten();
    items
        .filter(|item| item.get("mediaType").is_some_and(|value| *value == serde_json::json!(media_type)))
        .filter_map(|item| T::deserialize(item).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::section::Section;

    const SHARED: &str = r#"{
        "sources": [
            {"id": "source-1", "mediaType": "video", "path": "C:/v", "status": {"state": "unavailable", "reason": "gone"}},
            {"id": "source-2", "mediaType": "music", "path": "C:/m", "status": {"state": "available"}},
            {"id": "source-3", "mediaType": "books", "path": "C:/b", "status": {"state": "available"}}
        ],
        "actions": [{"id": "action-1", "name": "Tag", "mediaType": "music", "command": "t", "args": "%f"}],
        "tray": true,
        "breaderPath": "C:/breader.exe"
    }"#;

    const CACHE: &str = r#"{
        "version": 2,
        "statuses": {"source-1": {"state": "unavailable", "reason": "gone"}},
        "entries": {"source-1": [{"key": "source-1:a.mkv", "path": "C:/v/a.mkv", "folder": "", "name": "a.mkv",
            "size": 1, "mtime": 2, "mediaType": "video", "sourceId": "source-1"}]},
        "codecs": {"source-1:a.mkv": {"size": 1, "mtime": 2, "codec": "hevc"}, "source-2:b.mp3": {"size": 1, "mtime": 2, "codec": null}}
    }"#;

    #[test]
    fn each_section_gets_its_own_part() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, cache) = (dir.path().join("app.json"), dir.path().join("app-cache/library.json"));
        std::fs::write(&shared, SHARED).unwrap();
        std::fs::create_dir(cache.parent().unwrap()).unwrap();
        std::fs::write(&cache, CACHE).unwrap();
        let state = |media: MediaType| dir.path().join(format!("{}.json", media.app_name()));
        let sections = [MediaType::Video, MediaType::Music].map(|media| (media, state(media)));

        split(&shared, &sections).unwrap();

        let video = Section::load(MediaType::Video, &state(MediaType::Video));
        assert_eq!(video.store.read(|s| s.sources.iter().map(|s| s.id.clone()).collect::<Vec<_>>()), ["source-1"]);
        assert!(video.store.read(|s| s.actions.is_empty()));
        // The folder is out of reach, so only the cache knows its files.
        assert_eq!(video.library.entries()[0].codec.as_deref(), Some("hevc"));
        let music = Section::load(MediaType::Music, &state(MediaType::Music));
        assert_eq!(music.store.read(|s| (s.sources.len(), s.actions[0].name.clone())), (1, "Tag".into()));

        let left: Value = serde_json::from_slice(&std::fs::read(&shared).unwrap()).unwrap();
        assert_eq!(left, serde_json::json!({"tray": true, "breaderPath": "C:/breader.exe"}));
        assert_eq!(std::fs::read_to_string(dir.path().join("app.before-split.json")).unwrap(), SHARED);
        assert!(!cache.parent().unwrap().exists());
    }

    #[test]
    fn a_move_cut_short_runs_again_without_doubles() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("app.json");
        let state = dir.path().join("mdesk.json");
        let sections = [(MediaType::Music, state.clone())];
        // The section already has a folder of its own under the same id.
        std::fs::write(&state, r#"{"sources": [{"id": "source-2", "path": "D:/own"}]}"#).unwrap();
        std::fs::write(&shared, SHARED).unwrap();
        split(&shared, &sections).unwrap();
        let after = std::fs::read(&state).unwrap();
        std::fs::write(&shared, SHARED).unwrap();
        split(&shared, &sections).unwrap();

        assert_eq!(std::fs::read(&state).unwrap(), after);
        let settings: SectionSettings = serde_json::from_slice(&after).unwrap();
        let sources: Vec<_> = settings.sources.iter().map(|s| (s.id.as_str(), s.path.to_str().unwrap())).collect();
        assert_eq!(sources, [("source-2", "D:/own"), ("source-3", "C:/m")]);
        assert_eq!(settings.actions.len(), 1);
    }

    #[test]
    fn a_damaged_file_stops_the_move_and_stays_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let (shared, state) = (dir.path().join("app.json"), dir.path().join("mdesk.json"));
        std::fs::write(&shared, SHARED).unwrap();
        std::fs::write(&state, "{\"sources\": [").unwrap();

        let error = split(&shared, &[(MediaType::Music, state.clone())]).unwrap_err();

        assert!(error.contains("mdesk.json"), "{error}");
        assert_eq!(std::fs::read_to_string(&state).unwrap(), "{\"sources\": [");
        assert_eq!(std::fs::read_to_string(&shared).unwrap(), SHARED);
    }
}
