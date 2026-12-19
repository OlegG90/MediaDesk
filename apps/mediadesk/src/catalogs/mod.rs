//! Catalogs: the services that keep media in libraries, connected so that the
//! app knows which library and folder a file belongs in.

pub(crate) mod cmds;
mod service;

use media_core::catalogs::Catalog;
use media_core::desk::Desk;
use media_core::library::State;
use media_core::scanner;
use media_core::store;
use service::Login;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::async_runtime::spawn_blocking;
use tokio::time::timeout;

/// How long looking for files in a folder may take.
const LOOK_TIMEOUT: Duration = Duration::from_secs(20);

/// Whether a folder here is one of the server's, told by the server's files.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Match {
    Same,
    Other,
    /// The server has no files there to tell by.
    Unknown,
}

/// The catalog `id`.
fn find(desk: &Desk, id: &str) -> Result<Catalog, String> {
    let found = desk.store.read(|s| s.catalogs.iter().find(|catalog| catalog.id == id).cloned());
    found.ok_or_else(|| "the catalog is gone".into())
}

/// Signs in and keeps the service with its libraries. One that is there already
/// gets the new key or password. Returns its id.
async fn connect(desk: &Desk, login: Login) -> Result<String, String> {
    let (libraries, Login { service, url, user, secret }) = ask(login, |login| Ok((login.libraries()?, login))).await?;
    service::keep_secret(&url, &secret)?;
    let mut id = String::new();
    desk.store.change(|s| {
        let place = s.catalogs.iter().position(|one| one.url == url).unwrap_or_else(|| {
            let id = store::next_id(s.catalogs.iter().map(|one| one.id.as_str()), "catalog");
            s.catalogs.push(Catalog { id, service, url, user: None, libraries: Vec::new() });
            s.catalogs.len() - 1
        });
        let catalog = &mut s.catalogs[place];
        (catalog.service, catalog.user) = (service, user);
        catalog.update(libraries);
        id = catalog.id.clone();
    })?;
    Ok(id)
}

/// Reads the libraries again. Returns whether there are new folders among them.
async fn refresh(desk: &Desk, id: &str) -> Result<bool, String> {
    let catalog = find(desk, id)?;
    let libraries = ask(login(&catalog)?, |login| login.libraries()).await?;
    let mut new = false;
    change(desk, &catalog, |catalog| new = catalog.update(libraries))?;
    Ok(new)
}

/// Changes the catalog, unless it was removed in the meantime: its id may
/// already be another's.
fn change(desk: &Desk, before: &Catalog, f: impl FnOnce(&mut Catalog)) -> Result<(), String> {
    desk.store.change(|s| {
        let same = s.catalogs.iter_mut().find(|one| one.id == before.id && one.url == before.url);
        if let Some(catalog) = same {
            f(catalog);
        }
    })
}

/// Removes the catalog with its key or password.
fn remove(desk: &Desk, id: &str) -> Result<(), String> {
    service::forget_secret(&find(desk, id)?.url)?;
    desk.store.change(|s| s.catalogs.retain(|catalog| catalog.id != id))
}

/// What the catalog's service is asked with.
fn login(catalog: &Catalog) -> Result<Login, String> {
    let Catalog { service, url, user, .. } = catalog;
    Ok(Login { service: *service, url: url.clone(), user: user.clone(), secret: service::secret(url)? })
}

/// Asks the service off the UI thread.
async fn ask<T: Send + 'static>(
    login: Login,
    question: impl FnOnce(Login) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    spawn_blocking(move || question(login)).await.map_err(|e| e.to_string())?
}

/// Some of the files in the server's folder, as paths below it.
async fn files(catalog: &Catalog, library: &str, server: &str) -> Result<Vec<PathBuf>, String> {
    let (library, server) = (library.to_string(), server.to_string());
    ask(login(catalog)?, move |login| login.files(&library, &server)).await
}

/// Whether the folder has any of the files: some may have been moved since the
/// service looked.
async fn compare(folder: &Path, files: &[PathBuf]) -> Match {
    if files.is_empty() {
        return Match::Unknown;
    }
    let files: Vec<PathBuf> = files.iter().map(|file| folder.join(file)).collect();
    let any = spawn_blocking(move || files.iter().any(|file| file.exists()));
    match timeout(LOOK_TIMEOUT, any).await {
        Ok(Ok(true)) => Match::Same,
        _ => Match::Other,
    }
}

/// Where the server's folder is here, and whether its files say so. Without
/// them it is the likeliest place that opens, or that asks for a name first.
async fn locate(catalog: &Catalog, library: &str, server: &str) -> Result<Option<(PathBuf, bool)>, String> {
    let files = files(catalog, library, server).await?;
    let mut likely = None;
    for guess in catalog.guesses(server) {
        let status = scanner::probe(guess.clone()).await;
        if status.state == State::Available {
            match compare(&guess, &files).await {
                Match::Same => return Ok(Some((guess, true))),
                Match::Unknown => return Ok(Some((guess, false))),
                Match::Other => {}
            }
        } else if status.sign_in && likely.is_none() {
            likely = Some((guess, false));
        }
    }
    Ok(likely)
}

/// Looks for the folders whose places aren't known, and keeps those that their
/// files tell for sure.
async fn locate_all(desk: &Desk, id: &str) -> Result<(), String> {
    let catalog = find(desk, id)?;
    for library in &catalog.libraries {
        for folder in library.folders.iter().filter(|folder| folder.here.is_none()) {
            // Those found so far help with the next.
            let so_far = find(desk, id)?;
            if let Some((here, true)) = locate(&so_far, &library.id, &folder.server).await? {
                change(desk, &catalog, |catalog| catalog.place(&library.id, &folder.server, here))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_core::catalogs::Service;

    #[tokio::test]
    async fn tells_a_folder_by_its_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.mkv"), b"a").unwrap();
        let files = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(compare(dir.path(), &files(&["gone.mkv", "a.mkv"])).await, Match::Same);
        assert_eq!(compare(dir.path(), &files(&["gone.mkv"])).await, Match::Other);
        assert_eq!(compare(dir.path(), &[]).await, Match::Unknown);
    }

    #[test]
    fn a_late_answer_leaves_another_catalog_with_the_same_id_alone() {
        let dir = tempfile::tempdir().unwrap();
        let desk = Desk::load(&dir.path().join("mediadesk.json"));
        let catalog = |url: &str| Catalog { id: "catalog-1".into(), service: Service::Jellyfin, url: url.into(), user: None, libraries: vec![] };
        desk.store.update(|s| s.catalogs.push(catalog("http://new")));
        let mut called = Vec::new();
        for url in ["http://old", "http://new"] {
            change(&desk, &catalog(url), |one| called.push(one.url.clone())).unwrap();
        }
        assert_eq!(called, ["http://new"]);
    }
}
