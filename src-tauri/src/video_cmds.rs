//! Video operations: metadata and opening in a system app.

use crate::library_cmds::Library;
use crate::video::VideoInfo;
use crate::CmdResult;
use std::time::Duration;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use tokio::time::timeout;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The file's container, codecs and tracks, read with ffprobe on a background thread.
#[tauri::command(async)]
pub(crate) async fn video_info(library: State<'_, Library>, key: String) -> CmdResult<VideoInfo> {
    let path = library.resolve(&key)?;
    let handle = tauri::async_runtime::spawn_blocking(move || {
        let path = path.to_string_lossy().into_owned();
        crate::video::probe(&path)
    });
    match timeout(PROBE_TIMEOUT, handle).await {
        Ok(Ok(Ok(info))) => Ok(info),
        Ok(Ok(Err(message))) => Err(message),
        Ok(Err(_)) => Err("the probe crashed".into()),
        Err(_) => Err("the probe timed out".into()),
    }
}

/// Opens the file with its default system app.
#[tauri::command]
pub(crate) fn open_file(app: AppHandle, library: State<Library>, key: String) -> CmdResult<()> {
    let path = library.resolve(&key)?;
    app.opener().open_path(path.to_string_lossy().into_owned(), None::<&str>).map_err(|e| e.to_string())
}
