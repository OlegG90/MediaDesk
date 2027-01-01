//! Catalogs: the services that keep media in libraries, connected so that the
//! app knows which library and folder a file belongs in.

pub(crate) mod calibre;
pub(crate) mod cmds;
mod jellyfin;
mod navidrome;
mod service;
pub(crate) mod shelves;

pub(crate) use service::modules;

use media_core::catalogs::{module, Catalog};
use media_core::desk::Desk;
use media_core::library::State;
use media_core::modules;
use media_core::scanner;
use media_core::store;
use service::{about, service, About, Connection, Login};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::async_runtime::spawn_blocking;
use tokio::time::timeout;

/// A service that was signed in to, for questions off the UI thread.
type Session = Arc<dyn Connection>;

/// How long looking for files in a folder may take.
const LOOK_TIMEOUT: Duration = Duration::from_secs(20);
/// A computer that takes longer to refuse a folder is off, or says nothing.
const SILENCE: Duration = Duration::from_secs(4);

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

/// The catalog `id`, unless its service is turned off.
fn find_on(desk: &Desk, id: &str) -> Result<Catalog, String> {
    let catalog = find(desk, id)?;
    check_on(desk, about(&catalog.service)?)?;
    Ok(catalog)
}

/// Refuses a service that is turned off.
fn check_on(desk: &Desk, about: &About) -> Result<(), String> {
    desk.store.read(|s| modules::check(&module(about.id), about.label, &s.disabled_modules))
}

/// Signs in and keeps the service with its libraries. One that is there already
/// gets the new key or password. Returns its id.
async fn connect(desk: &Desk, login: Login) -> Result<String, String> {
    let session = open(login.clone()).await?;
    let libraries = ask(&session, |session| session.libraries()).await?;
    let Login { service, url, user, secret } = login;
    let service = service.about().id;
    service::keep_secret(&url, &secret)?;
    let mut id = String::new();
    desk.store.change(|s| {
        let place = s.catalogs.iter().position(|one| one.url == url).unwrap_or_else(|| {
            let id = store::next_id(s.catalogs.iter().map(|one| one.id.as_str()), "catalog");
            s.catalogs.push(Catalog { id, service: service.into(), url, user: None, libraries: Vec::new(), books: None });
            s.catalogs.len() - 1
        });
        let catalog = &mut s.catalogs[place];
        (catalog.service, catalog.user) = (service.into(), user);
        catalog.update(libraries);
        id = catalog.id.clone();
    })?;
    Ok(id)
}

/// Reads the libraries again. Returns whether there are folders to look for.
async fn refresh(desk: &Desk, id: &str) -> Result<bool, String> {
    let catalog = find_on(desk, id)?;
    if catalog.books.is_some() {
        return calibre::refresh(desk, &catalog).await.map(|()| false);
    }
    let libraries = ask(&open(login(&catalog)?).await?, |session| session.libraries()).await?;
    let mut wanted = false;
    change(desk, &catalog, |catalog| {
        catalog.update(libraries);
        wanted = !catalog.wanted().is_empty();
    })?;
    Ok(wanted)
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
    let catalog = find(desk, id)?;
    if catalog.books.is_none() {
        service::forget_secret(&catalog.url)?;
    }
    desk.store.change(|s| {
        s.catalogs.retain(|catalog| catalog.id != id);
        // The next catalog may get its id.
        s.main_libraries.retain(|_, main| main.catalog != id);
    })
}

/// What the catalog's service is asked with.
fn login(catalog: &Catalog) -> Result<Login, String> {
    let Catalog { url, user, .. } = catalog;
    Ok(Login { service: service(&catalog.service)?, url: url.clone(), user: user.clone(), secret: service::secret(url)? })
}

/// Signs in off the UI thread.
async fn open(login: Login) -> Result<Session, String> {
    spawn_blocking(move || login.open()).await.map_err(|e| e.to_string())?
}

/// Asks the service off the UI thread.
async fn ask<T: Send + 'static>(
    session: &Session,
    question: impl FnOnce(&dyn Connection) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let session = session.clone();
    spawn_blocking(move || question(&*session)).await.map_err(|e| e.to_string())?
}

/// Some of the files in the server's folder, as paths below it.
async fn files(session: &Session, library: &str, server: &str) -> Result<Vec<PathBuf>, String> {
    let (library, server) = (library.to_string(), server.to_string());
    ask(session, move |session| session.files(&library, &server)).await
}

/// Whether the folder has any of the files: some may have been moved since the
/// service looked. Fails when the folder is too slow to tell.
async fn compare(folder: &Path, files: &[PathBuf]) -> Result<Match, String> {
    if files.is_empty() {
        return Ok(Match::Unknown);
    }
    let paths: Vec<PathBuf> = files.iter().map(|file| folder.join(file)).collect();
    let any = spawn_blocking(move || paths.iter().any(|file| file.exists()));
    match timeout(LOOK_TIMEOUT, any).await {
        Ok(Ok(true)) => Ok(Match::Same),
        Ok(Ok(false)) => Ok(Match::Other),
        _ => Err(format!("{} did not answer in time.", folder.display())),
    }
}

/// Where the server's folder is here, and whether its files say so. Without
/// them it is the likeliest place that opens, or that asks for a name first, or
/// the one the service names. `silent` has the computers that didn't answer.
async fn locate(
    session: &Session,
    catalog: &Catalog,
    library: &str,
    server: &str,
    silent: &mut HashSet<String>,
) -> Result<Option<(PathBuf, bool)>, String> {
    let files = files(session, library, server).await?;
    let mut likely = None;
    for guess in catalog.guesses(server) {
        let computer = computer_of(&guess);
        if silent.contains(&computer) {
            continue;
        }
        let asked = Instant::now();
        let status = scanner::probe(guess.clone()).await;
        if status.state == State::Available {
            match compare(&guess, &files).await {
                Ok(Match::Same) => return Ok(Some((guess, true))),
                Ok(Match::Unknown) => return Ok(Some((guess, false))),
                Ok(Match::Other) | Err(_) => {}
            }
        } else if status.sign_in {
            likely = likely.or(Some((guess, false)));
        } else if asked.elapsed() > SILENCE {
            silent.insert(computer);
        }
    }
    // Another computer isn't tried before the user agrees to it.
    Ok(likely.or_else(|| server.starts_with(r"\\").then(|| (server.into(), false))))
}

/// The computer, without the share, or the drive of a path.
fn computer_of(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.trim_start_matches('\\').split('\\').next().unwrap_or_default().to_lowercase()
}

/// Looks for the folders it hasn't looked for yet, and keeps those that their
/// files tell for sure. A folder that can't be looked for is left for the next
/// time, and the others are still looked for.
async fn locate_all(desk: &Desk, id: &str) -> Result<(), String> {
    let catalog = find_on(desk, id)?;
    let wanted = catalog.wanted();
    if wanted.is_empty() {
        return Ok(());
    }
    let session = open(login(&catalog)?).await?;
    let (mut silent, mut failed) = (HashSet::new(), None);
    for (library, server) in wanted {
        // Those found so far help with the next.
        let so_far = find_on(desk, id)?;
        match locate(&session, &so_far, library, server, &mut silent).await {
            Ok(found) => change(desk, &catalog, |catalog| {
                let Some(folder) = catalog.folder(library, server) else { return };
                folder.looked = true;
                // The user may have shown where it is meanwhile.
                if let (None, Some((here, true))) = (&folder.here, found) {
                    folder.here = Some(here);
                }
            })?,
            Err(why) => failed = failed.or(Some(why)),
        }
    }
    failed.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tells_a_folder_by_its_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.mkv"), b"a").unwrap();
        let files = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(compare(dir.path(), &files(&["gone.mkv", "a.mkv"])).await, Ok(Match::Same));
        assert_eq!(compare(dir.path(), &files(&["gone.mkv"])).await, Ok(Match::Other));
        assert_eq!(compare(dir.path(), &[]).await, Ok(Match::Unknown));
    }

    #[test]
    fn a_late_answer_leaves_another_catalog_with_the_same_id_alone() {
        let dir = tempfile::tempdir().unwrap();
        let desk = Desk::load(&dir.path().join("mediadesk.json"));
        let catalog = |url: &str| Catalog { id: "catalog-1".into(), service: "jellyfin".into(), url: url.into(), user: None, libraries: vec![], books: None };
        desk.store.update(|s| s.catalogs.push(catalog("http://new")));
        let mut called = Vec::new();
        for url in ["http://old", "http://new"] {
            change(&desk, &catalog(url), |one| called.push(one.url.clone())).unwrap();
        }
        assert_eq!(called, ["http://new"]);
    }
}
