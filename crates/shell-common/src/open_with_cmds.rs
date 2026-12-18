//! Commands to open a file: in its default app, or with another ("Open with"),
//! the last chosen one first.

use crate::open_with::{self, App};
use crate::CmdResult;
use media_core::media::MediaType;
use media_core::section::Sections;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

/// Opens the file with its default system app.
#[tauri::command(async)]
pub async fn open_file(sections: State<'_, Sections>, media_type: MediaType, key: String) -> CmdResult<()> {
    let path = sections.get(media_type)?.library.resolve(&key)?;
    run(move || open_with::open_default(&path)).await
}

/// The apps registered for the file; the one last chosen for its extension leads.
#[tauri::command(async)]
pub async fn apps(
    sections: State<'_, Sections>,
    media_type: MediaType,
    key: String,
) -> CmdResult<Vec<App>> {
    let section = sections.get(media_type)?;
    let path = section.library.resolve(&key)?;
    let last = section.store.read(|s| s.last_apps.get(&open_with::extension(&path)).cloned());
    let mut apps = run(move || open_with::apps(&path)).await?;
    // The sort is stable: the others keep Windows' order.
    apps.sort_by_key(|app| Some(&app.name) != last.as_ref());
    Ok(apps)
}

/// Opens the file in the app, and remembers the choice.
#[tauri::command(async)]
pub async fn open_with(
    sections: State<'_, Sections>,
    media_type: MediaType,
    key: String,
    app: String,
) -> CmdResult<()> {
    let section = sections.get(media_type)?;
    let path = section.library.resolve(&key)?;
    let extension = open_with::extension(&path);
    let opened = run(move || open_with::open(&path, app)).await?;
    section.store.update(|s| s.last_apps.insert(extension, opened.name));
    section.store.save()
}

/// Shows Windows' dialog to choose another app for the file. Windows doesn't
/// say which one it was, so its own order leads from then on.
#[tauri::command(async)]
pub async fn choose_app(
    sections: State<'_, Sections>,
    media_type: MediaType,
    key: String,
) -> CmdResult<()> {
    let section = sections.get(media_type)?;
    let path = section.library.resolve(&key)?;
    let extension = open_with::extension(&path);
    if !run(move || open_with::choose(&path)).await? {
        return Ok(());
    }
    section.store.update(|s| s.last_apps.remove(&extension));
    section.store.save()
}

async fn run<T: Send + 'static>(f: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    spawn_blocking(f).await.map_err(|e| e.to_string())?
}
