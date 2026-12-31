//! Commands over media files: what they hold, their tags, and renames by template.

use super::audio::{self, AudioInfo};
use super::names::{self, Given};
use super::video::{self, VideoInfo};
use super::{check_edit_tags, ffprobe};
use crate::CmdResult;
use media_core::books::{self, BookInfo};
use media_core::busy::Write;
use media_core::desk::Desk;
use media_core::library::Entry;
use media_core::media::{has_tags, FileKind};
use media_core::rename::{LastPlan, Outcome, Preview, Skipped, Wanted};
use media_core::settings::{NameTemplates, Settings};
use media_core::tags::{self, TagEdit};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Mutex;
use std::time::Duration;
use tauri::async_runtime::spawn_blocking;
use tauri::State;
use tokio::time::timeout;

const TIMEOUT: Duration = Duration::from_secs(10);
/// Tags are written into a copy of the whole file.
pub(crate) const TO_WRITE: Duration = Duration::from_secs(120);

/// What a file holds: tracks as ffprobe tells them, tags and sound, or the tags of a book.
#[derive(Clone, Serialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub(crate) enum Info {
    Tracks(VideoInfo),
    Tagged(AudioInfo),
    Book(BookInfo),
}

/// What was read, kept in memory so opening the same file again is instant.
/// Each is kept with the entry it was read for: a changed file is read again.
#[derive(Default)]
pub(crate) struct InfoCache(Mutex<BTreeMap<String, (Entry, Info)>>);

impl InfoCache {
    /// Drops what was read of a file that has changed.
    pub(crate) fn forget(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

/// The file's tags and sound, its container, codecs and tracks, or the tags of a book.
#[tauri::command(async)]
pub(crate) async fn file_details(desk: State<'_, Desk>, cache: State<'_, InfoCache>, key: String) -> CmdResult<Info> {
    let entry = desk.library.entry(&key)?;
    if let Some((_, info)) = cache.0.lock().unwrap().get(&key).filter(|(read, _)| *read == entry) {
        return Ok(info.clone());
    }
    let path = entry.path.clone();
    let info = if has_tags(&entry.name) {
        in_time("the reading", move || audio::probe(&path).map(Info::Tagged)).await?
    } else if entry.kind == FileKind::Book {
        in_time("the reading", move || books::read(&path).map(Info::Book)).await?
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
    check_edit_tags(&desk)?;
    let path = desk.library.resolve(&key)?;
    within(TO_WRITE, "the writing", move || {
        let _write = Write::start();
        tags::set_tags(&path, &edit)
    })
    .await?;
    cache.forget(&key);
    Ok(())
}

/// Runs a reading on a background thread; `what` names it when it fails.
async fn in_time<T: Send + 'static>(what: &str, work: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    within(TIMEOUT, what, work).await
}

pub(crate) async fn within<T: Send + 'static>(time: Duration, what: &str, work: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    match timeout(time, spawn_blocking(work)).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(format!("{what} crashed")),
        Err(_) => Err(format!("{what} timed out")),
    }
}

/// The files that share a template.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Group {
    Film,
    Episode,
    Audio,
}

impl Group {
    /// The group of a video or a sound file.
    fn of(entry: &Entry) -> Self {
        if entry.kind == FileKind::Audio {
            Group::Audio
        } else if names::is_episode(&entry.name) {
            Group::Episode
        } else {
            Group::Film
        }
    }
}

/// The renames a preview shows, with the groups of files in it and the
/// templates they were named by.
#[derive(Serialize)]
pub(crate) struct Shown {
    #[serde(flatten)]
    preview: Preview,
    groups: BTreeSet<Group>,
    templates: NameTemplates,
}

/// The renames the templates make for the files: films and episodes by what
/// their names say, sound files by their tags. A `title` or `year` given here
/// goes to all the videos in place of their own, and `templates` are used in
/// place of those in the settings, except the empty ones.
#[tauri::command(async)]
pub(crate) async fn rename_preview(
    desk: State<'_, Desk>,
    plan: State<'_, LastPlan>,
    keys: Vec<String>,
    title: Option<String>,
    year: Option<String>,
    templates: Option<NameTemplates>,
) -> CmdResult<Shown> {
    let usual = desk.store.read(Settings::templates);
    let templates = match templates {
        Some(templates) => usable(templates, usual)?,
        None => usual,
    };
    let given = Given { title, year };
    let entries = desk.library.within_reach(&keys);
    if entries.is_empty() {
        return Err("the files can't be reached".into());
    }
    let groups = entries.iter().map(Group::of).collect::<BTreeSet<_>>();
    let beside = desk.library.beside(&entries);
    let used = templates.clone();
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
                    wanted.push(Wanted { entry, name, tags: None, beside });
                }
                Err(why) => skipped.push(Skipped { name: entry.name, why }),
            }
        }
        (wanted, skipped)
    };
    Ok(Shown { preview: plan.preview(wanted).await?, groups, templates: used })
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
    plan.apply(id, keys).await
}

/// The templates files are named by.
#[tauri::command]
pub(crate) fn name_templates(desk: State<Desk>) -> NameTemplates {
    desk.store.read(Settings::templates)
}

/// Changes the templates; an empty one goes back to the usual.
#[tauri::command(async)]
pub(crate) fn set_name_templates(desk: State<Desk>, templates: NameTemplates) -> CmdResult<NameTemplates> {
    let templates = usable(templates, NameTemplates::default())?;
    desk.store.change(|s| s.name_templates = Some(templates.clone()))?;
    Ok(templates)
}

/// The templates with the `usual` ones for the empty, if all of them can be used.
fn usable(templates: NameTemplates, usual: NameTemplates) -> CmdResult<NameTemplates> {
    let templates = filled(templates, usual);
    for (_, template, sample) in samples(&templates) {
        sample.map_err(|why| format!("{template}: {why}"))?;
    }
    Ok(templates)
}

/// Each group's template, with a made-up file's name by it or why it can't be used.
fn samples(NameTemplates { film, episode, audio }: &NameTemplates) -> [(&'static str, &str, CmdResult<String>); 3] {
    [
        ("film", film, names::sample(film, false)),
        ("episode", episode, names::sample(episode, true)),
        ("audio", audio, names::track_sample(audio)),
    ]
}

/// The templates with the `usual` ones for the empty.
fn filled(templates: NameTemplates, usual: NameTemplates) -> NameTemplates {
    let or = |template: String, usual: String| if template.trim().is_empty() { usual } else { template.trim().into() };
    NameTemplates {
        film: or(templates.film, usual.film),
        episode: or(templates.episode, usual.episode),
        audio: or(templates.audio, usual.audio),
    }
}

/// A made-up file's name by a template, or why the template can't be used.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Sample {
    Name(String),
    Problem(String),
}

/// What the templates make of a made-up film, episode and sound file.
#[tauri::command]
pub(crate) fn sample_names(templates: NameTemplates) -> BTreeMap<&'static str, Sample> {
    let templates = filled(templates, NameTemplates::default());
    samples(&templates).into_iter().map(|(group, _, sample)| (group, sample.map_or_else(Sample::Problem, Sample::Name))).collect()
}
