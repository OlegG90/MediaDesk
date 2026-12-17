//! Video operations: metadata and opening in a system app.

use crate::video::VideoInfo;
use crate::{section, CmdResult};
use media_core::library::Entry;
use media_core::section::Sections;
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

/// Opens the file with its default system app.
#[tauri::command]
pub(crate) fn open_file(app: AppHandle, sections: State<Sections>, key: String) -> CmdResult<()> {
    let path = section(&sections)?.library.resolve(&key)?;
    app.opener().open_path(path.to_string_lossy().into_owned(), None::<&str>).map_err(|e| e.to_string())
}
