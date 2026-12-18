//! Video operations: metadata, renames by template and opening in a system app.

use crate::names::{self, Given};
use crate::video::VideoInfo;
use crate::{section, CmdResult};
use media_core::library::Entry;
use media_core::rename::{LastPlan, Outcome, Preview, Skipped, Wanted};
use media_core::section::Sections;
use media_core::store::NameTemplates;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use tokio::time::timeout;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// ffprobe results, kept in memory so opening the same file again is instant.
/// Each is kept with the entry it was read for: a changed file is read again.
#[derive(Default)]
pub(crate) struct VideoInfoCache(Mutex<BTreeMap<String, (Entry, VideoInfo)>>);

/// The file's container, codecs and tracks, read with ffprobe on a background
/// thread; the result is cached by file key.
#[tauri::command(async)]
pub(crate) async fn video_info(
    sections: State<'_, Sections>,
    cache: State<'_, VideoInfoCache>,
    key: String,
) -> CmdResult<VideoInfo> {
    let entry = section(&sections)?.library.entry(&key)?;
    if let Some((_, info)) = cache.0.lock().unwrap().get(&key).filter(|(read, _)| *read == entry) {
        return Ok(info.clone());
    }
    let path = entry.path.clone();
    let handle = tauri::async_runtime::spawn_blocking(move || {
        let path = path.to_string_lossy().into_owned();
        crate::video::probe(&path)
    });
    let info = match timeout(PROBE_TIMEOUT, handle).await {
        Ok(Ok(Ok(info))) => info,
        Ok(Ok(Err(message))) => return Err(message),
        Ok(Err(_)) => return Err("the probe crashed".into()),
        Err(_) => return Err("the probe timed out".into()),
    };
    cache.0.lock().unwrap().insert(key, (entry, info.clone()));
    Ok(info)
}

/// The renames last shown, for `rename_apply`.
#[derive(Default)]
pub(crate) struct VideoPlan(LastPlan);

/// The renames the section's templates make for the files. A `title` or `year`
/// given here goes to all of them in place of their own.
#[tauri::command(async)]
pub(crate) async fn rename_preview(
    sections: State<'_, Sections>,
    plan: State<'_, VideoPlan>,
    keys: Vec<String>,
    title: Option<String>,
    year: Option<String>,
) -> CmdResult<Preview> {
    let section = section(&sections)?;
    let templates = section.store.read(|s| s.name_templates.clone()).unwrap_or_default();
    let given = Given { title, year };
    let entries = section.library.within_reach(&keys);
    if entries.is_empty() {
        return Err("the files can't be reached".into());
    }
    let beside = section.library.beside(&entries);
    let wanted = move || {
        let (mut wanted, mut skipped) = (Vec::new(), Vec::new());
        for (entry, beside) in entries.into_iter().zip(beside) {
            match names::new_name(&entry.name, &entry.folder, &templates, &given) {
                Ok(name) => wanted.push(Wanted { entry, name, beside }),
                Err(why) => skipped.push(Skipped { name: entry.name, why }),
            }
        }
        (wanted, skipped)
    };
    plan.0.preview(wanted).await
}

/// Applies the renames of the preview `id` to the files with these keys.
#[tauri::command(async)]
pub(crate) async fn rename_apply(plan: State<'_, VideoPlan>, id: u64, keys: Vec<String>) -> CmdResult<Outcome> {
    plan.0.apply(id, keys, None).await
}

/// The templates Video names its files by.
#[tauri::command]
pub(crate) fn name_templates(sections: State<Sections>) -> CmdResult<NameTemplates> {
    Ok(section(&sections)?.store.read(|s| s.name_templates.clone()).unwrap_or_default())
}

/// Changes the templates; an empty one goes back to the usual.
#[tauri::command(async)]
pub(crate) fn set_name_templates(sections: State<Sections>, film: String, episode: String) -> CmdResult<NameTemplates> {
    let usual = NameTemplates::default();
    let or = |template: String, usual: String| if template.trim().is_empty() { usual } else { template.trim().into() };
    let templates = NameTemplates { film: or(film, usual.film), episode: or(episode, usual.episode) };
    names::check_template(&templates.film, false)?;
    names::check_template(&templates.episode, true)?;
    let section = section(&sections)?;
    section.store.update(|s| s.name_templates = Some(templates.clone()));
    section.store.save()?;
    Ok(templates)
}

/// Opens the file with its default system app.
#[tauri::command]
pub(crate) fn open_file(app: AppHandle, sections: State<Sections>, key: String) -> CmdResult<()> {
    let path = section(&sections)?.library.resolve(&key)?;
    app.opener().open_path(path.to_string_lossy().into_owned(), None::<&str>).map_err(|e| e.to_string())
}
