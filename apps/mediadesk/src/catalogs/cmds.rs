//! Commands of the Catalogs page.

use super::service::Login;
use super::Match;
use crate::{network_cmds, CmdResult};
use media_core::catalogs::{address, Catalog, Kind, LibraryRef, Service};
use media_core::desk::Desk;
use media_core::placing;
use media_core::settings::{FolderTemplates, Settings};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use tauri::{AppHandle, State};

/// What the page shows.
#[derive(Serialize)]
pub(crate) struct Catalogs {
    catalogs: Vec<Catalog>,
    /// The library for what is new, of each kind that has one.
    main: BTreeMap<Kind, LibraryRef>,
}

/// The catalogs with their libraries, as last read.
#[tauri::command]
pub(crate) fn catalogs(desk: State<Desk>) -> CmdResult<Catalogs> {
    let kinds = [Kind::Films, Kind::Series, Kind::Music];
    Ok(desk.store.read(|s| Catalogs {
        catalogs: s.catalogs.clone(),
        main: kinds.into_iter().filter_map(|kind| Some((kind, s.main_library(kind)?))).collect(),
    }))
}

/// Connects a service, or gives one that is connected another key or password.
/// Returns its id.
#[tauri::command(async)]
pub(crate) async fn connect_catalog(
    desk: State<'_, Desk>,
    service: Service,
    url: String,
    user: String,
    secret: String,
) -> CmdResult<String> {
    let url = address(service, &url)?;
    let (user, secret) = match service {
        // The key goes into a header: nothing may end it there.
        Service::Jellyfin => match secret.trim() {
            "" => return Err("Jellyfin needs an API key.".into()),
            key if key.chars().all(|c| c.is_ascii_alphanumeric()) => (None, key.to_string()),
            _ => return Err("An API key of Jellyfin has only letters and digits.".into()),
        },
        Service::Navidrome => match user.trim() {
            user if user.is_empty() || secret.is_empty() => return Err("Navidrome needs a name and password.".into()),
            user => (Some(user.to_string()), secret),
        },
    };
    super::connect(&desk, Login { service, url, user, secret }).await
}

/// Reads the catalog's libraries again. Returns whether there are folders to look for.
#[tauri::command(async)]
pub(crate) async fn refresh_catalog(desk: State<'_, Desk>, id: String) -> CmdResult<bool> {
    super::refresh(&desk, &id).await
}

/// Removes the catalog from the list, with its key or password.
#[tauri::command(async)]
pub(crate) async fn remove_catalog(desk: State<'_, Desk>, id: String) -> CmdResult<()> {
    super::remove(&desk, &id)
}

/// Looks for the catalog's folders as this computer sees them.
#[tauri::command(async)]
pub(crate) async fn locate_folders(desk: State<'_, Desk>, id: String) -> CmdResult<()> {
    super::locate_all(&desk, &id).await
}

/// Where a folder of the server may be here, if there is a likely place.
#[tauri::command(async)]
pub(crate) async fn suggest_folder(
    desk: State<'_, Desk>,
    id: String,
    library: String,
    server: String,
) -> CmdResult<Option<String>> {
    let catalog = super::find(&desk, &id)?;
    let session = super::open(super::login(&catalog)?).await?;
    let found = super::locate(&session, &catalog, &library, &server, &mut HashSet::new()).await?;
    Ok(found.map(|(here, _)| here.to_string_lossy().into_owned()))
}

/// Keeps where a folder of the server is here, after a look at its files.
/// Returns false when the user cancels the sign-in it needs.
#[tauri::command(async)]
pub(crate) async fn place_folder(
    app: AppHandle,
    desk: State<'_, Desk>,
    id: String,
    library: String,
    server: String,
    path: String,
) -> CmdResult<bool> {
    let catalog = super::find(&desk, &id)?;
    let here = network_cmds::path_at(&path).ok_or(r"Enter a whole address, like \\computer\folder.")?;
    if !network_cmds::open(&app, &here).await? {
        return Ok(false);
    }
    let session = super::open(super::login(&catalog)?).await?;
    let files = super::files(&session, &library, &server).await?;
    if super::compare(&here, &files).await? == Match::Other {
        let name = catalog.service.name();
        return Err(format!("It isn't the same folder: {name}'s files in {server} aren't in {}.", here.display()));
    }
    super::change(&desk, &catalog, |catalog| {
        if let Some(folder) = catalog.folder(&library, &server) {
            folder.here = Some(here);
        }
    })?;
    Ok(true)
}

/// Chooses the library for what is new, of one kind.
#[tauri::command(async)]
pub(crate) async fn set_main_library(desk: State<'_, Desk>, kind: Kind, library: LibraryRef) -> CmdResult<()> {
    desk.store.change(|s| s.main_libraries.insert(kind, library))
}

/// The templates new folders are named by, with what each makes of made-up media.
#[derive(Serialize)]
pub(crate) struct NewFolders {
    templates: FolderTemplates,
    samples: BTreeMap<&'static str, Result<String, String>>,
}

/// What each of the templates makes, or why it can't be used.
fn samples(FolderTemplates { films, series, music }: &FolderTemplates) -> BTreeMap<&'static str, Result<String, String>> {
    let film = [("n", "Sintel"), ("y", "2010")];
    let episode = [("n", "Caminandes"), ("y", "2013"), ("s", "01")];
    let track = [("artist", "Pavlo Ost"), ("album", "Harbour")];
    [("films", placing::sample(films, &film)), ("series", placing::sample(series, &episode)), ("music", placing::sample(music, &track))].into()
}

/// The templates with the usual ones for the empty.
fn filled(FolderTemplates { films, series, music }: FolderTemplates) -> FolderTemplates {
    let usual = FolderTemplates::default();
    let or = |template: String, usual: String| if template.trim().is_empty() { usual } else { template.trim().into() };
    FolderTemplates { films: or(films, usual.films), series: or(series, usual.series), music: or(music, usual.music) }
}

/// The templates given, or those in the settings, with their samples.
#[tauri::command]
pub(crate) fn new_folders(desk: State<Desk>, templates: Option<FolderTemplates>) -> NewFolders {
    let templates = templates.map_or_else(|| desk.store.read(Settings::folder_templates), filled);
    NewFolders { samples: samples(&templates), templates }
}

/// Keeps the templates; an empty one goes back to the usual.
#[tauri::command(async)]
pub(crate) async fn set_new_folders(desk: State<'_, Desk>, templates: FolderTemplates) -> CmdResult<()> {
    let templates = filled(templates);
    for sample in samples(&templates).into_values() {
        sample?;
    }
    desk.store.change(|s| s.folder_templates = Some(templates))
}
