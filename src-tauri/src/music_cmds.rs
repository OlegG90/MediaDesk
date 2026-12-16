//! Music operations: tag metadata.

use crate::library_cmds::Library;
use crate::music::{MusicInfo, TagEdit};
use crate::CmdResult;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::State;
use tokio::time::timeout;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Tag reads, kept in memory so opening the same file again is instant.
#[derive(Default)]
pub(crate) struct MusicInfoCache(Mutex<BTreeMap<String, MusicInfo>>);

/// The file's tags and encoding, read with lofty on a background thread; the
/// result is cached by file key.
#[tauri::command(async)]
pub(crate) async fn music_info(
    library: State<'_, Library>,
    cache: State<'_, MusicInfoCache>,
    key: String,
) -> CmdResult<MusicInfo> {
    if let Some(info) = cache.0.lock().unwrap().get(&key) {
        return Ok(info.clone());
    }
    let path = library.resolve(&key)?;
    let handle = tauri::async_runtime::spawn_blocking(move || crate::music::probe(&path));
    let info = match timeout(PROBE_TIMEOUT, handle).await {
        Ok(Ok(Ok(info))) => info,
        Ok(Ok(Err(message))) => return Err(message),
        Ok(Err(_)) => return Err("the probe crashed".into()),
        Err(_) => return Err("the probe timed out".into()),
    };
    cache.0.lock().unwrap().insert(key, info.clone());
    Ok(info)
}

/// Writes tag fields to a file; the cached read for that key is dropped.
#[tauri::command(async)]
pub(crate) async fn set_tags(
    library: State<'_, Library>,
    cache: State<'_, MusicInfoCache>,
    key: String,
    edit: TagEdit,
) -> CmdResult<()> {
    let path = library.resolve(&key)?;
    let handle = tauri::async_runtime::spawn_blocking(move || crate::music::set_tags(&path, &edit));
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
