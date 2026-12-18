//! Music operations: tag metadata, template renames and opening in a system app.

use crate::music::{MusicInfo, TagEdit};
use crate::{section, CmdResult};
use media_core::busy::Write;
use media_core::library::Entry;
use media_core::rename::{LastPlan, Outcome, Preview, Skipped, Wanted};
use media_core::section::Sections;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use tokio::time::timeout;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Tag reads, kept in memory so opening the same file again is instant.
/// Each is kept with the entry it was read for: a changed file is read again.
#[derive(Default)]
pub(crate) struct MusicInfoCache(Mutex<BTreeMap<String, (Entry, MusicInfo)>>);

/// The file's tags and encoding, read with lofty on a background thread; the
/// result is cached by file key.
#[tauri::command(async)]
pub(crate) async fn music_info(
    sections: State<'_, Sections>,
    cache: State<'_, MusicInfoCache>,
    key: String,
) -> CmdResult<MusicInfo> {
    let entry = section(&sections)?.library.entry(&key)?;
    if let Some((_, info)) = cache.0.lock().unwrap().get(&key).filter(|(read, _)| *read == entry) {
        return Ok(info.clone());
    }
    let path = entry.path.clone();
    let handle = tauri::async_runtime::spawn_blocking(move || crate::music::probe(&path));
    let info = match timeout(PROBE_TIMEOUT, handle).await {
        Ok(Ok(Ok(info))) => info,
        Ok(Ok(Err(message))) => return Err(message),
        Ok(Err(_)) => return Err("the probe crashed".into()),
        Err(_) => return Err("the probe timed out".into()),
    };
    cache.0.lock().unwrap().insert(key, (entry, info.clone()));
    Ok(info)
}

/// Writes tag fields to a file; the cached read for that key is dropped.
#[tauri::command(async)]
pub(crate) async fn set_tags(
    sections: State<'_, Sections>,
    cache: State<'_, MusicInfoCache>,
    key: String,
    edit: TagEdit,
) -> CmdResult<()> {
    let path = section(&sections)?.library.resolve(&key)?;
    let handle = tauri::async_runtime::spawn_blocking(move || {
        let _write = Write::start();
        crate::music::set_tags(&path, &edit)
    });
    match timeout(PROBE_TIMEOUT, handle).await {
        Ok(Ok(Ok(()))) => {
            cache.0.lock().unwrap().remove(&key);
            Ok(())
        }
        Ok(Ok(Err(message))) => Err(message),
        Ok(Err(_)) => Err("the write crashed".into()),
        Err(_) => Err("the write timed out".into()),
    }
}

/// The renames last shown, for `rename_apply`.
#[derive(Default)]
pub(crate) struct MusicPlan(LastPlan);

/// The renames a template would make for the library's music files.
#[tauri::command(async)]
pub(crate) async fn rename_preview(
    sections: State<'_, Sections>,
    plan: State<'_, MusicPlan>,
    template: String,
) -> CmdResult<Preview> {
    let entries = section(&sections)?.library.media_within_reach();
    let wanted = move || {
        let (mut wanted, mut skipped) = (Vec::new(), Vec::new());
        for entry in entries {
            match crate::music::rename_name(&entry.path, &template) {
                Ok(name) => wanted.push(Wanted { entry, name, beside: Vec::new() }),
                Err(why) => skipped.push(Skipped { name: entry.name, why }),
            }
        }
        (wanted, skipped)
    };
    plan.0.preview(wanted).await
}

/// Applies the renames of the preview `id` to the files with these keys.
#[tauri::command(async)]
pub(crate) async fn rename_apply(plan: State<'_, MusicPlan>, id: u64, keys: Vec<String>) -> CmdResult<Outcome> {
    plan.0.apply(id, keys, None).await
}

/// Opens the file with its default system app.
#[tauri::command]
pub(crate) fn open_file(app: AppHandle, sections: State<Sections>, key: String) -> CmdResult<()> {
    let path = section(&sections)?.library.resolve(&key)?;
    app.opener().open_path(path.to_string_lossy().into_owned(), None::<&str>).map_err(|e| e.to_string())
}
