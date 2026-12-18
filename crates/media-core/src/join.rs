//! The move from MediaHub's files to Media Desk's one: the settings of Video,
//! Music and the app itself become one file, with one library beside it. The
//! old files stay as they are, so the old apps can still be used.

use crate::library::Cache;
use crate::media::{has_tags, FileKind};
use crate::programs::PI;
use crate::settings::Settings;
use crate::store;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The settings files of the apps Media Desk replaces.
pub struct Old {
    pub app: PathBuf,
    pub video: PathBuf,
    pub music: PathBuf,
}

/// Puts the old apps' settings, libraries and record for undoing renames
/// together as those of `new`. Does nothing once `new` is there, or when there
/// is nothing old. The settings go last: a move cut short runs again.
///
/// Until it succeeds `new` must not be used: what the user set up would be
/// missing, and saving it would keep the move from ever running.
pub fn join(old: &Old, new: &Path) -> Result<(), String> {
    if new.exists() {
        return Ok(());
    }
    let mut app: Option<Map<String, Value>> = store::read_json(&old.app)?;
    let video: Option<Settings> = store::read_json(&old.video)?;
    let music: Option<Settings> = store::read_json(&old.music)?;
    if app.is_none() && video.is_none() && music.is_none() {
        return Ok(());
    }
    if let Some(dir) = new.parent() {
        std::fs::create_dir_all(dir).map_err(|e| store::failed(dir, e))?;
    }

    let mut cache = cache_of(&old.video)?;
    let music_cache = cache_of(&old.music)?;
    let music = music.unwrap_or_default();
    let mut settings = video.unwrap_or_else(|| Settings { tray: music.tray, ..Settings::default() });
    add_music(&mut settings, &mut cache, music, &music_cache);
    if let Some(Value::String(pi)) = app.as_mut().and_then(|app| app.remove("piPath")) {
        settings.programs.insert(PI.id.into(), pi);
    }
    let cache_file = store::cache_file(new);
    cache.save(&cache_file).map_err(|e| store::failed(&cache_file, e))?;

    let undo = store::undo_file(&old.app);
    if let Some(bytes) = store::read_if_there(&undo)? {
        let undo = store::undo_file(new);
        store::write_atomically(&undo, &bytes).map_err(|e| store::failed(&undo, e))?;
    }

    let Ok(Value::Object(mut all)) = serde_json::to_value(&settings) else {
        return Err(format!("{}: the settings can't be put together", new.display()));
    };
    // The app's own part, the tray among it, says more than a section's.
    all.extend(app.unwrap_or_default());
    let bytes = serde_json::to_vec_pretty(&all).map_err(|e| store::failed(new, e))?;
    // What the app can't read it would take for nothing set up, and write over.
    serde_json::from_slice::<Settings>(&bytes).map_err(|e| store::failed(&old.app, e))?;
    store::write_atomically(new, &bytes).map_err(|e| store::failed(new, e))
}

/// The library cache of an old app; one that can't be read now is an error.
fn cache_of(state: &Path) -> Result<Cache, String> {
    let file = store::cache_file(state);
    store::read_if_there(&file)?;
    Ok(Cache::load(&file))
}

/// Adds what Music had to what Video had. Both numbered their folders and
/// actions from one, so Music's get numbers of their own.
fn add_music(settings: &mut Settings, cache: &mut Cache, music: Settings, music_cache: &Cache) {
    for mut source in music.sources {
        // A folder in both has Video's list, which has the audio files too.
        if settings.sources.iter().any(|known| known.is_at(&source.path)) {
            continue;
        }
        let id = store::next_id(settings.sources.iter().map(|s| s.id.as_str()), "source");
        cache.adopt(music_cache, &source.id, &id);
        for entry in cache.entries.get_mut(&id).into_iter().flatten() {
            // Music called its own files media, and videos just other files.
            entry.kind = FileKind::of(&entry.name);
            // What it found no codec in, ffprobe may know.
            if !has_tags(&entry.name) {
                cache.codecs.remove(&entry.key);
            }
        }
        source.id = id;
        settings.sources.push(source);
    }
    for mut action in music.actions {
        if settings.actions.iter().any(|known| known.does_same(&action)) {
            continue;
        }
        action.id = store::next_id(settings.actions.iter().map(|a| a.id.as_str()), "action");
        settings.actions.push(action);
    }
    for module in music.disabled_modules {
        if !settings.disabled_modules.contains(&module) {
            settings.disabled_modules.push(module);
        }
    }
    for (id, path) in music.programs {
        settings.programs.entry(id).or_insert(path);
    }
    for (extension, app) in music.last_apps {
        settings.last_apps.entry(extension).or_insert(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::Desk;
    use crate::settings::Dock;

    /// The old apps' files in a folder, and where the new one goes.
    fn files(dir: &Path) -> (Old, PathBuf) {
        let at = |name: &str| dir.join(name);
        (Old { app: at("mediahub.json"), video: at("vdesk.json"), music: at("mdesk.json") }, at("mediadesk.json"))
    }

    fn cache(dir: &Path, app: &str, text: &str) {
        let dir = dir.join(format!("{app}-cache"));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("library.json"), text).unwrap();
    }

    const VIDEO: &str = r#"{
        "sources": [{"id": "source-1", "path": "C:/v"}, {"id": "source-2", "path": "//nas/all"}],
        "actions": [{"id": "action-1", "name": "Tag", "command": "t", "args": "%f"}],
        "lastApps": {"mkv": "VLC"}, "programs": {"ffprobe": "C:/ffprobe.exe"}, "tray": false
    }"#;
    const MUSIC: &str = r#"{
        "sources": [{"id": "source-1", "path": "C:/m"}, {"id": "source-2", "path": "//NAS/All"}],
        "actions": [{"id": "action-1", "name": "Tag", "command": "t", "args": "%f"},
            {"id": "action-2", "name": "Gain", "command": "g", "args": "%f"}],
        "lastApps": {"mkv": "Other", "mp3": "foobar2000"}
    }"#;

    #[test]
    fn everything_set_up_is_in_the_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = files(dir.path());
        std::fs::write(&old.video, VIDEO).unwrap();
        std::fs::write(&old.music, MUSIC).unwrap();
        std::fs::write(&old.app, r#"{"tray": true, "agentDock": "bottom", "agentAccepted": true, "piPath": "C:/pi.exe"}"#).unwrap();
        std::fs::write(dir.path().join("mediahub.undo.json"), "[[]]").unwrap();
        cache(dir.path(), "vdesk", r#"{"version": 2, "statuses": {}, "entries": {"source-1": [{"key": "source-1:a.mkv",
            "path": "C:/v/a.mkv", "folder": "", "name": "a.mkv", "size": 1, "mtime": 2, "sourceId": "source-1"}]}}"#);
        cache(dir.path(), "mdesk", r#"{"version": 2, "statuses": {"source-1": {"state": "unavailable"}},
            "entries": {"source-1": [{"key": "source-1:x/b.mp3", "path": "C:/m/x/b.mp3", "folder": "x", "name": "b.mp3",
            "size": 3, "mtime": 4, "sourceId": "source-1", "kind": "media"}]},
            "codecs": {"source-1:x/b.mp3": {"size": 3, "mtime": 4, "codec": "mp3"}}}"#);

        join(&old, &new).unwrap();

        let desk = Desk::load(&new);
        let settings = desk.store.read(Clone::clone);
        let sources: Vec<_> = settings.sources.iter().map(|s| (s.id.as_str(), s.path.to_str().unwrap())).collect();
        assert_eq!(sources, [("source-1", "C:/v"), ("source-2", "//nas/all"), ("source-3", "C:/m")]);
        let actions: Vec<_> = settings.actions.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();
        assert_eq!(actions, [("action-1", "Tag"), ("action-2", "Gain")]);
        assert_eq!((settings.last_apps["mkv"].as_str(), settings.last_apps["mp3"].as_str()), ("VLC", "foobar2000"));
        assert_eq!((settings.programs["ffprobe"].as_str(), settings.programs["pi"].as_str()), ("C:/ffprobe.exe", "C:/pi.exe"));
        assert!(settings.agent_accepted && settings.agent_dock == Dock::Bottom);
        // The folder out of reach still shows its files, as audio, with what was read of them.
        let entries = desk.library.entries();
        let track = entries.iter().find(|e| e.key == "source-3:x/b.mp3").unwrap();
        assert_eq!((track.source_id.as_str(), track.kind, track.codec.as_deref()), ("source-3", FileKind::Audio, Some("mp3")));
        assert!(entries.iter().any(|e| e.key == "source-1:a.mkv"));

        let all: Value = serde_json::from_slice(&std::fs::read(&new).unwrap()).unwrap();
        assert_eq!((&all["tray"], &all["agentDock"], &all["agentAccepted"]), (&true.into(), &"bottom".into(), &true.into()));
        assert_eq!(std::fs::read_to_string(store::undo_file(&new)).unwrap(), "[[]]");
        assert_eq!(std::fs::read_to_string(&old.video).unwrap(), VIDEO);
        assert_eq!(std::fs::read_to_string(&old.music).unwrap(), MUSIC);
    }

    #[test]
    fn it_runs_once_and_only_when_there_is_something_old() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = files(dir.path());
        join(&old, &new).unwrap();
        assert!(!new.exists());

        std::fs::write(&new, "{}").unwrap();
        std::fs::write(&old.video, VIDEO).unwrap();
        join(&old, &new).unwrap();
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "{}");
    }

    #[test]
    fn a_setting_that_makes_no_sense_stops_the_move() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = files(dir.path());
        std::fs::write(&old.video, VIDEO).unwrap();
        std::fs::write(&old.app, r#"{"agentDock": "left"}"#).unwrap();

        assert!(join(&old, &new).unwrap_err().contains("mediahub.json"));
        assert!(!new.exists());
    }

    #[test]
    fn a_damaged_file_stops_the_move() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = files(dir.path());
        std::fs::write(&old.video, VIDEO).unwrap();
        std::fs::write(&old.music, "{\"sources\": [").unwrap();

        let error = join(&old, &new).unwrap_err();

        assert!(error.contains("mdesk.json"), "{error}");
        assert!(!new.exists());
    }
}
