//! The file a section's own app was started with, until its window shows it.

use crate::{cli, CmdResult};
use media_core::media::MediaType;
use media_core::scanner::{self, Found};
use media_core::section::Sections;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

/// The file to show, until the window takes it.
pub struct Asked(Mutex<Option<PathBuf>>);

impl Asked {
    pub(crate) fn new(file: Option<PathBuf>) -> Self {
        Asked(Mutex::new(file))
    }
}

/// The app was started again: the window shows the file it was given, if any.
pub(crate) fn again(app: &AppHandle, args: Vec<String>, cwd: &str) {
    let Some(asked) = app.try_state::<Asked>() else { return };
    let Some(file) = cli::file_of(args, Path::new(cwd)) else { return };
    *asked.0.lock().unwrap() = Some(file);
    let _ = app.emit("file-asked", ());
}

/// The file to show, as the window sees it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskedFile {
    name: String,
    /// `listed` gives the key, `elsewhere` the folder to add to have it listed.
    found: &'static str,
    key: Option<String>,
    folder: Option<PathBuf>,
}

/// The file the app was asked to show. Given once, and only when the section is open here.
#[tauri::command(async)]
pub async fn asked_file(
    sections: State<'_, Sections>,
    asked: State<'_, Asked>,
    media_type: MediaType,
) -> CmdResult<Option<AskedFile>> {
    let section = sections.get(media_type)?;
    let Some(path) = asked.0.lock().unwrap().take() else { return Ok(None) };
    let found = scanner::find(section, &path).await;
    // As it is on the disk: keys have the same letters, capital or small, and no `..`.
    let on_disk = match scanner::canonical(path.clone()).await {
        Some(Ok(on_disk)) => scanner::plain(&on_disk),
        _ => path,
    };
    let name = on_disk.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (found, key, folder) = match found {
        Found::Listed(key) => ("listed", Some(key), None),
        Found::Elsewhere => ("elsewhere", None, on_disk.parent().map(Path::to_path_buf)),
        Found::Unlisted => ("unlisted", None, None),
        Found::Unknown => ("unknown", None, None),
    };
    Ok(Some(AskedFile { name, found, key, folder }))
}
