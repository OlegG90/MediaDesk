//! Commands over media files: what they hold, their tags, and renames by template.

use super::audio::{self, AudioInfo, TagEdit};
use super::names::{self, Given};
use super::video::{self, VideoInfo};
use super::ffprobe;
use crate::CmdResult;
use media_core::busy::Write;
use media_core::desk::Desk;
use media_core::library::Entry;
use media_core::media::{has_tags, FileKind};
use media_core::rename::{LastPlan, Outcome, Preview, Skipped, Wanted};
use media_core::settings::{NameTemplates, Settings};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;
use tauri::async_runtime::spawn_blocking;
use tauri::State;
use tokio::time::timeout;

const TIMEOUT: Duration = Duration::from_secs(10);

/// What a file holds: tracks as ffprobe tells them, or tags and sound.
#[derive(Clone, Serialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub(crate) enum Info {
    Tracks(VideoInfo),
    Tagged(AudioInfo),
}

/// What was read, kept in memory so opening the same file again is instant.
/// Each is kept with the entry it was read for: a changed file is read again.
#[derive(Default)]
pub(crate) struct InfoCache(Mutex<BTreeMap<String, (Entry, Info)>>);

/// The file's tags and sound, or its container, codecs and tracks.
#[tauri::command(async)]
pub(crate) async fn file_details(desk: State<'_, Desk>, cache: State<'_, InfoCache>, key: String) -> CmdResult<Info> {
    let entry = desk.library.entry(&key)?;
    if let Some((_, info)) = cache.0.lock().unwrap().get(&key).filter(|(read, _)| *read == entry) {
        return Ok(info.clone());
    }
    let path = entry.path.clone();
    let info = if has_tags(&entry.name) {
        in_time("the reading", move || audio::probe(&path).map(Info::Tagged)).await?
    } else {
        let ffprobe = ffprobe(&desk)?;
        in_time("the reading", move || video::probe(&ffprobe, &path.to_string_lossy()).map(Info::Tracks)).await?
    };
    cache.0.lock().unwrap().insert(key, (entry, info.clone()));
    Ok(info)
}

/// Writes tag fields to a file; what was read of it before is dropped.
#[tauri::command(async)]
pub(crate) async fn set_tags(desk: State<'_, Desk>, cache: State<'_, InfoCache>, key: String, edit: TagEdit) -> CmdResult<()> {
    let path = desk.library.resolve(&key)?;
    in_time("the writing", move || {
        let _write = Write::start();
        audio::set_tags(&path, &edit)
    })
    .await?;
    cache.0.lock().unwrap().remove(&key);
    Ok(())
}

/// Runs `work` on a background thread; `what` names it when it fails.
async fn in_time<T: Send + 'static>(what: &str, work: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    match timeout(TIMEOUT, spawn_blocking(work)).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(format!("{what} crashed")),
        Err(_) => Err(format!("{what} timed out")),
    }
}

/// The renames the templates make for the files: films and episodes by what
/// their names say, sound files by their tags. A `title` or `year` given here
/// goes to all the videos in place of their own.
#[tauri::command(async)]
pub(crate) async fn rename_preview(
    desk: State<'_, Desk>,
    plan: State<'_, LastPlan>,
    keys: Vec<String>,
    title: Option<String>,
    year: Option<String>,
) -> CmdResult<Preview> {
    let templates = desk.store.read(Settings::templates);
    let given = Given { title, year };
    let entries = desk.library.within_reach(&keys);
    if entries.is_empty() {
        return Err("the files can't be reached".into());
    }
    let beside = desk.library.beside(&entries);
    let wanted = move || {
        let (mut wanted, mut skipped) = (Vec::new(), Vec::new());
        // The sound track of a video named here goes with it, not by its tags.
        let mut along = HashSet::new();
        let (sound, videos): (Vec<_>, Vec<_>) =
            entries.into_iter().zip(beside).partition(|(entry, _)| entry.kind == FileKind::Audio);
        for (entry, beside) in videos.into_iter().chain(sound) {
            if along.contains(&entry.key) {
                continue;
            }
            match new_name(&entry, &templates, &given) {
                Ok(name) => {
                    along.extend(beside.iter().map(|entry| entry.key.clone()));
                    wanted.push(Wanted { entry, name, beside });
                }
                Err(why) => skipped.push(Skipped { name: entry.name, why }),
            }
        }
        (wanted, skipped)
    };
    plan.preview(wanted).await
}

/// The name the templates give the file. Reads a sound file's tags.
fn new_name(entry: &Entry, templates: &NameTemplates, given: &Given) -> CmdResult<String> {
    if entry.kind != FileKind::Audio {
        return names::new_name(&entry.name, &entry.folder, templates, given);
    }
    if !has_tags(&entry.name) {
        return Err("its tags can't be read".into());
    }
    names::track_name(&entry.name, &templates.audio, &audio::probe(&entry.path)?)
}

/// Applies the renames of the preview `id` to the files with these keys.
#[tauri::command(async)]
pub(crate) async fn rename_apply(plan: State<'_, LastPlan>, id: u64, keys: Vec<String>) -> CmdResult<Outcome> {
    plan.apply(id, keys, None).await
}

/// The templates files are named by.
#[tauri::command]
pub(crate) fn name_templates(desk: State<Desk>) -> NameTemplates {
    desk.store.read(Settings::templates)
}

/// Changes the templates; an empty one goes back to the usual.
#[tauri::command(async)]
pub(crate) fn set_name_templates(desk: State<Desk>, templates: NameTemplates) -> CmdResult<NameTemplates> {
    let usual = NameTemplates::default();
    let or = |template: String, usual: String| if template.trim().is_empty() { usual } else { template.trim().into() };
    let templates = NameTemplates {
        film: or(templates.film, usual.film),
        episode: or(templates.episode, usual.episode),
        audio: or(templates.audio, usual.audio),
    };
    names::check_template(&templates.film, false)?;
    names::check_template(&templates.episode, true)?;
    names::check_track_template(&templates.audio)?;
    desk.store.change(|s| s.name_templates = Some(templates.clone()))?;
    Ok(templates)
}
