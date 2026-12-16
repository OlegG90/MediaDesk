//! Video operations: metadata and opening in a system app.

use crate::video::VideoInfo;
use crate::CmdResult;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use tokio::time::timeout;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The file's container, codecs and tracks, read with ffprobe on a background thread.
#[tauri::command(async)]
pub(crate) async fn video_info(path: String) -> CmdResult<VideoInfo> {
    let handle = tauri::async_runtime::spawn_blocking(move || crate::video::probe(&path));
    match timeout(PROBE_TIMEOUT, handle).await {
        Ok(Ok(Ok(info))) => Ok(info),
        Ok(Ok(Err(message))) => Err(message),
        Ok(Err(_)) => Err("the probe crashed".into()),
        Err(_) => Err("the probe timed out".into()),
    }
}

/// Opens the file with its default system app.
#[tauri::command]
pub(crate) fn open_file(app: AppHandle, path: String) -> CmdResult<()> {
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}
