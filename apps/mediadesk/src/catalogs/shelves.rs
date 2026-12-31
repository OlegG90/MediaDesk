//! The folders of the catalogs' libraries that can be reached from here: what is
//! in them, and how their services hear that something came in.

use super::service::{service, About};
use super::{ask, find_on, login, open};
use media_core::catalogs::{below, Kind};
use media_core::desk::Desk;
use media_core::media::FileKind;
use media_core::settings::Settings;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::async_runtime::spawn_blocking;
use tokio::time::timeout;

/// How long one library may take to say what it has.
const TIMEOUT: Duration = Duration::from_secs(20);
/// The most that one search answers with.
const MOST_FOUND: usize = 20;

/// Folders that a NAS or Windows keeps for itself.
const SYSTEM: [&str; 8] =
    ["@eaDir", "@Recycle", "@Recently-Snapshot", "#recycle", "#snapshot", "$RECYCLE.BIN", "System Volume Information", "lost+found"];

/// One folder of a library.
#[derive(Debug, Clone)]
pub(crate) struct Shelf {
    /// The catalog's id.
    catalog: String,
    pub(crate) service: &'static About,
    /// The library's name.
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) count: Option<u64>,
    /// What new files it is the main library for.
    pub(crate) main_for: Vec<Kind>,
    /// The folder as the server has it.
    server: String,
    pub(crate) here: PathBuf,
}

/// Something in a library's folder.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Item {
    /// Its path below the library's folder, `/`-separated.
    pub(crate) path: String,
    /// Of a file.
    pub(crate) size: Option<u64>,
}

impl Item {
    pub(crate) fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }
}

/// The folders of all libraries whose place here is known, but those of a
/// service that is turned off.
pub(crate) fn shelves(settings: &Settings) -> Vec<Shelf> {
    let mut shelves = Vec::new();
    for catalog in settings.catalogs_on() {
        let Ok(service) = service(&catalog.service) else { continue };
        for library in &catalog.libraries {
            let this = catalog.library_ref(library);
            let kinds = [Kind::Films, Kind::Series, Kind::Music];
            let main_for: Vec<Kind> = kinds.into_iter().filter(|kind| settings.main_library(*kind).as_ref() == Some(&this)).collect();
            let known = library.folders.iter().filter_map(|folder| Some((folder.server.clone(), folder.here.clone()?)));
            shelves.extend(known.map(|(server, here)| Shelf {
                catalog: catalog.id.clone(),
                service: service.about(),
                name: library.name.clone(),
                kind: library.kind,
                count: library.count,
                main_for: main_for.clone(),
                server,
                here,
            }));
        }
    }
    shelves
}

impl Shelf {
    /// Whether it is still the same folder of the same library.
    pub(crate) fn is(&self, other: &Shelf) -> bool {
        let same = |shelf: &Shelf| (shelf.catalog.clone(), shelf.name.clone(), shelf.kind, shelf.server.clone(), shelf.here.clone());
        same(self) == same(other)
    }

    /// Whether files of this kind have a place here.
    pub(crate) fn takes(&self, kind: FileKind) -> bool {
        kind != FileKind::Book && (self.kind == Kind::Music) == (kind == FileKind::Audio)
    }

    /// The way from this folder to the one at `path`, when that is in it.
    pub(crate) fn way_to(&self, path: &Path) -> Option<Vec<String>> {
        let names = |path: &Path| path.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>();
        let (root, path) = (names(&self.here), names(path));
        let inside = path.len() >= root.len() && root.iter().zip(&path).all(|(a, b)| a.to_lowercase() == b.to_lowercase());
        inside.then(|| path[root.len()..].to_vec())
    }

    /// The path as the server has it, when it is in this folder.
    fn on_server(&self, path: &Path) -> Option<String> {
        let separator = if self.server.contains('\\') { r"\" } else { "/" };
        let way = self.way_to(path)?;
        Some(format!("{}{separator}{}", self.server.trim_end_matches(['/', '\\']), way.join(separator)))
    }

    /// The folders and media files in the folder `inside`, by name. Blocks.
    fn items(&self, inside: &str) -> std::io::Result<Vec<Item>> {
        let mut items = Vec::new();
        for item in std::fs::read_dir(self.here.join(inside))? {
            // One that can't be read doesn't hide the rest.
            let Ok(item) = item else { continue };
            let Ok(meta) = item.metadata() else { continue };
            let name = item.file_name().to_string_lossy().into_owned();
            let is_folder = meta.is_dir();
            if SYSTEM.contains(&name.as_str()) || !(is_folder || FileKind::of(&name).plays()) {
                continue;
            }
            let path = if inside.is_empty() { name } else { format!("{inside}/{name}") };
            let size = (!is_folder).then_some(meta.len());
            items.push(Item { path, size });
        }
        items.sort_by_key(|item| item.path.to_lowercase());
        Ok(items)
    }

    /// What is in the folder `inside`, off the UI thread.
    pub(crate) async fn list(&self, inside: &str) -> Result<Vec<Item>, String> {
        let (shelf, inside) = (self.clone(), inside.to_string());
        self.read(move || shelf.items(&inside)).await
    }

    /// A few files as they are laid out, each from another part of the list.
    pub(crate) async fn samples(&self) -> Result<Vec<Item>, String> {
        let shelf = self.clone();
        let samples = move || {
            let items = shelf.items("")?;
            let some = [1, 3].into_iter().filter_map(|part| items.get(items.len() * part / 4).cloned());
            Ok(some.map(|item| shelf.deepest(item)).collect())
        };
        self.read(samples).await
    }

    /// The first file in the folder, or in the first folder of it.
    fn deepest(&self, mut item: Item) -> Item {
        for _ in 0..4 {
            if item.size.is_some() {
                break;
            }
            let Some(first) = self.items(&item.path).ok().and_then(|items| items.into_iter().next()) else { break };
            item = first;
        }
        item
    }

    /// The folders and files whose names have all the words. Artists may be
    /// below another folder, so music not found is looked for one folder deeper.
    async fn named(&self, words: &[String]) -> Result<Vec<Item>, String> {
        let (shelf, words) = (self.clone(), words.to_vec());
        let named = move || {
            let (mut found, rest): (Vec<Item>, Vec<Item>) = shelf.items("")?.into_iter().partition(|item| has_words(&item.path, &words));
            if found.is_empty() && shelf.kind == Kind::Music {
                for folder in rest.iter().filter(|item| item.size.is_none()) {
                    let deeper = shelf.items(&folder.path).unwrap_or_default().into_iter();
                    found.extend(deeper.filter(|item| has_words(item.name(), &words)));
                }
            }
            Ok(found)
        };
        self.read(named).await
    }

    async fn read<T: Send + 'static>(&self, work: impl FnOnce() -> std::io::Result<T> + Send + 'static) -> Result<T, String> {
        match timeout(TIMEOUT, spawn_blocking(work)).await {
            Ok(Ok(read)) => read.map_err(|e| format!("{} can't be read: {e}", self.name)),
            _ => Err(format!("{} did not answer in time", self.name)),
        }
    }
}

/// The words of a name in small letters, without what is between them.
fn words(text: &str) -> Vec<String> {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect()
}

fn has_words(name: &str, wanted: &[String]) -> bool {
    let there = words(name);
    !wanted.is_empty() && wanted.iter().all(|word| there.contains(word))
}

/// Looks for a title or an artist in these folders, by the names in them and
/// by what the services call them. Returns each with its folder's number in
/// `shelves`, and what couldn't be asked.
pub(crate) async fn search(desk: &Desk, shelves: &[Shelf], query: &str, kind: Option<Kind>) -> (Vec<(usize, Item)>, Vec<String>) {
    let query_words = words(query);
    let wanted: Vec<(usize, &Shelf)> =
        shelves.iter().enumerate().filter(|(_, shelf)| kind.is_none_or(|kind| shelf.kind.takes(kind))).collect();
    let knowing = wanted.iter().filter(|(_, shelf)| shelf.service.knows_titles);
    let services: BTreeMap<&str, &str> = knowing.map(|(_, shelf)| (shelf.catalog.as_str(), shelf.service.label)).collect();
    let by_name = async {
        let named = |(number, shelf): &(usize, &Shelf)| {
            let (number, shelf, words) = (*number, (*shelf).clone(), query_words.clone());
            tokio::spawn(async move { (number, shelf.named(&words).await) })
        };
        let asked: Vec<_> = wanted.iter().map(named).collect();
        let mut found = Vec::new();
        for named in asked {
            found.extend(named.await.ok());
        }
        found
    };
    let by_title = async {
        let mut found = Vec::new();
        for (catalog, label) in services {
            found.push((catalog, label, titled(desk, catalog, query).await));
        }
        found
    };
    let (by_name, by_title) = tokio::join!(by_name, by_title);
    let (mut found, mut failed) = (Vec::new(), Vec::new());
    for (number, items) in by_name {
        match items {
            Ok(items) => found.extend(items.into_iter().map(|item| (number, item))),
            Err(why) => failed.push(why),
        }
    }
    for (catalog, label, paths) in by_title {
        let paths = paths.unwrap_or_else(|_| {
            // Why has the server's address, which is not for the model.
            failed.push(format!("{label} could not be asked"));
            Vec::new()
        });
        for path in paths {
            let of_catalog = wanted.iter().filter(|(_, shelf)| shelf.catalog == catalog);
            let place = of_catalog.into_iter().find_map(|(number, shelf)| Some((*number, below(&shelf.server, &path)?)));
            let Some((number, inside)) = place else { continue };
            let item = Item { path: inside.to_string_lossy().replace('\\', "/"), size: None };
            // It may be a file in a folder that was found by its name.
            let is_known = |(at, one): &(usize, Item)| *at == number && (item.path == one.path || item.path.starts_with(&format!("{}/", one.path)));
            if !found.iter().any(is_known) {
                found.push((number, item));
            }
        }
    }
    found.truncate(MOST_FOUND);
    (found, failed)
}

/// Where the service has films and series with this title.
async fn titled(desk: &Desk, catalog: &str, query: &str) -> Result<Vec<String>, String> {
    let session = open(login(&find_on(desk, catalog)?)?).await?;
    let query = query.to_string();
    ask(&session, move |session| session.titled(&query)).await
}

/// Tells the services whose libraries these files came into or left to look
/// there again. Returns what went wrong.
pub(crate) async fn touched(desk: &Desk, files: &[PathBuf]) -> Vec<String> {
    let shelves = desk.store.read(shelves);
    let mut paths: BTreeMap<&str, (&About, BTreeSet<String>)> = BTreeMap::new();
    for shelf in &shelves {
        let inside: BTreeSet<String> = files.iter().filter_map(|file| shelf.on_server(file)).collect();
        if !inside.is_empty() {
            paths.entry(&shelf.catalog).or_insert((shelf.service, BTreeSet::new())).1.extend(inside);
        }
    }
    let mut failed = Vec::new();
    for (catalog, (service, paths)) in paths {
        let told = async {
            let session = open(login(&find_on(desk, catalog)?)?).await?;
            ask(&session, move |session| session.look_again(paths)).await
        };
        if let Err(why) = told.await {
            failed.push(format!("{} will see the change only at its next scan: {why}", service.label));
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf(kind: Kind, server: &str, here: &Path) -> Shelf {
        let (catalog, name) = ("catalog-1".into(), "Library".into());
        Shelf { catalog, service: service("jellyfin").unwrap().about(), name, kind, count: None, main_for: vec![], server: server.into(), here: here.into() }
    }

    fn filled(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"1234").unwrap();
        }
        dir
    }

    #[tokio::test]
    async fn finds_folders_by_words() {
        let dir = filled(&["Show.(2013)/Season 01/a.mkv", "The Other Show/b.mkv", "Film.(2010).mkv", "Show notes.txt", "@eaDir/Show/c.mkv"]);
        let shelf = shelf(Kind::Series, "/media", dir.path());
        let named = |query: &str| {
            let (shelf, words) = (shelf.clone(), words(query));
            async move { shelf.named(&words).await.unwrap().into_iter().map(|item| item.path).collect::<Vec<_>>() }
        };
        assert_eq!(named("show").await, ["Show.(2013)", "The Other Show"]);
        assert_eq!(named("SHOW 2013").await, ["Show.(2013)"]);
        assert_eq!(named("film").await, ["Film.(2010).mkv"]);
        assert!(named("sho").await.is_empty() && named("…").await.is_empty());
        assert_eq!(shelf.list("Show.(2013)/Season 01").await.unwrap(), [Item { path: "Show.(2013)/Season 01/a.mkv".into(), size: Some(4) }]);
        let samples = shelf.samples().await.unwrap();
        assert!(samples.iter().all(|item| item.size.is_some()), "{samples:?}");
    }

    #[tokio::test]
    async fn finds_an_artist_below_a_genre() {
        let dir = filled(&["Folk/Pavlo Ost/Harbour/1.mp3"]);
        let found = shelf(Kind::Music, "/music", dir.path()).named(&words("pavlo ost")).await.unwrap();
        assert_eq!(found, [Item { path: "Folk/Pavlo Ost".into(), size: None }]);
    }

    #[test]
    fn knows_where_the_server_has_a_file() {
        let shelf = shelf(Kind::Films, "/media/films/", Path::new(r"\\nas\media\films"));
        let on_server = |path: &str| shelf.on_server(Path::new(path));
        assert_eq!(on_server(r"\\NAS\Media\Films\New (2020)\a.mkv").as_deref(), Some("/media/films/New (2020)/a.mkv"));
        assert_eq!(on_server(r"\\nas\media\films2\a.mkv"), None);
        assert_eq!(on_server(r"\\other\media\films\a.mkv"), None);
        assert_eq!(shelf.way_to(Path::new(r"\\nas\media\films")), Some(vec![]));
        assert!(shelf.takes(FileKind::Video) && !shelf.takes(FileKind::Audio) && !shelf.takes(FileKind::Book));
    }
}
