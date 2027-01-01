//! Jellyfin: films, series and music, asked with an API key.

use super::service::{About, Client, Connection, Login, Service, FILES};
use media_core::catalogs::{below, Folder, Kind, Library};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

const ABOUT: About = About {
    id: "jellyfin",
    label: "Jellyfin",
    what: "Films, series and music",
    port: 8096,
    page: "/web",
    icon: "video",
    has_user: false,
    secret: "API key",
    help: "Made in Jellyfin: Dashboard, API Keys. Such a key can read where the libraries’ folders are.",
    is_folder: false,
    knows_titles: true,
};

/// How many files to ask for when none of the first `FILES` is in the folder:
/// the library may have most of its files in another.
const MORE_FILES: usize = 3000;

pub(super) struct Jellyfin;

impl Service for Jellyfin {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn check(&self, _user: &str, secret: &str) -> Result<(Option<String>, String), String> {
        match secret.trim() {
            "" => Err("Jellyfin needs an API key.".into()),
            // It goes into a header: nothing may end it there.
            key if key.chars().all(|c| c.is_ascii_alphanumeric()) => Ok((None, key.into())),
            _ => Err("An API key of Jellyfin has only letters and digits.".into()),
        }
    }

    fn sign_in(&self, login: &Login) -> Result<Arc<dyn Connection>, String> {
        // The older headers with the key alone are off since Jellyfin 12.
        let key = format!("MediaBrowser Token=\"{}\"", login.secret);
        Ok(Arc::new(Server(Client::new(login).signed("Authorization", key))))
    }
}

struct Server(Client);

impl Connection for Server {
    fn libraries(&self) -> Result<Vec<Library>, String> {
        let found = self.0.items(self.0.get("/Library/VirtualFolders", &[])?)?;
        Ok(found.iter().filter_map(|found| self.library(found)).collect())
    }

    fn files(&self, library: &str, folder: &str) -> Result<Vec<PathBuf>, String> {
        let mut found = Vec::new();
        for limit in [FILES, MORE_FILES] {
            let items = self.some_files(library, limit)?;
            found = items.iter().filter_map(|item| below(folder, item["Path"].as_str()?)).collect();
            if !found.is_empty() || items.len() < limit {
                break;
            }
        }
        Ok(found)
    }

    fn titled(&self, query: &str) -> Result<Vec<String>, String> {
        let query = [
            ("searchTerm", query),
            ("recursive", "true"),
            ("includeItemTypes", "Movie,Series"),
            ("fields", "Path"),
            ("limit", "10"),
            ("enableImages", "false"),
            ("enableUserData", "false"),
        ];
        let found = self.found(&query)?;
        Ok(found.iter().filter_map(|item| item["Path"].as_str().map(str::to_string)).collect())
    }

    fn look_again(&self, paths: BTreeSet<String>) -> Result<(), String> {
        let updates: Vec<Value> = paths.into_iter().map(|path| json!({ "Path": path, "UpdateType": "Modified" })).collect();
        self.0.post("/Library/Media/Updated", &json!({ "Updates": updates })).map(|_| ())
    }
}

impl Server {
    /// The library, if it is one of those that files are put into.
    fn library(&self, found: &Value) -> Option<Library> {
        let kind = match found["CollectionType"].as_str() {
            Some("movies") => Kind::Films,
            Some("tvshows") => Kind::Series,
            Some("music") => Kind::Music,
            Some("mixed") | None => Kind::Mixed,
            Some(_) => return None,
        };
        let id = found["ItemId"].as_str()?;
        let folders = found["Locations"].as_array()?.iter().filter_map(Value::as_str);
        Some(Library {
            id: id.into(),
            name: found["Name"].as_str().unwrap_or("Library").into(),
            kind,
            count: self.count(id, kind),
            folders: folders.map(Folder::new).collect(),
        })
    }

    /// How much a library has. It is only shown, so a failure is no matter.
    fn count(&self, library: &str, kind: Kind) -> Option<u64> {
        let items = match kind {
            Kind::Films => "Movie",
            Kind::Series => "Series",
            Kind::Music => "Audio",
            Kind::Mixed => "Movie,Series",
        };
        let query = [("parentId", library), ("recursive", "true"), ("includeItemTypes", items), ("limit", "0")];
        self.0.get("/Items", &query).ok()??["TotalRecordCount"].as_u64()
    }

    /// Any of the library's files: it may have more in one folder than in the others.
    fn some_files(&self, library: &str, limit: usize) -> Result<Vec<Value>, String> {
        self.found(&[
            ("parentId", library),
            ("recursive", "true"),
            ("includeItemTypes", "Movie,Episode,Audio"),
            ("fields", "Path"),
            ("sortBy", "Random"),
            ("limit", &limit.to_string()),
            ("enableTotalRecordCount", "false"),
            ("enableImages", "false"),
            ("enableUserData", "false"),
        ])
    }

    /// The items that a search answers with.
    fn found(&self, query: &[(&str, &str)]) -> Result<Vec<Value>, String> {
        let found = self.0.get("/Items", query)?;
        self.0.items(found.and_then(|mut found| found.get_mut("Items").map(Value::take)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::service::fake::{ask, serve, why};
    use super::*;

    fn jellyfin(url: String) -> Login {
        Login { service: &Jellyfin, url, user: None, secret: "k3y".into() }
    }

    #[test]
    fn reads_the_libraries() {
        let found = json!([
            { "Name": "Films", "CollectionType": "movies", "ItemId": "a1", "Locations": ["/media/films", "/media/old"] },
            { "Name": "Books", "CollectionType": "books", "ItemId": "b2", "Locations": ["/media/books"] },
            { "Name": "All", "ItemId": "c3", "Locations": [] },
        ]);
        let items = json!({ "Items": [{ "Path": "/media/films/Sintel/a.mkv" }, { "Path": "/media/old/b.mkv" }, {}], "TotalRecordCount": 214 });
        let (url, requests) = serve(vec![("/Library/VirtualFolders", 200, found), ("/Items", 200, items)]);
        let session = jellyfin(url).open().unwrap();

        let libraries = session.libraries().unwrap();
        let read: Vec<_> = libraries.iter().map(|one| (one.id.as_str(), one.kind, one.count, one.folders.len())).collect();
        assert_eq!(read, [("a1", Kind::Films, Some(214), 2), ("c3", Kind::Mixed, Some(214), 0)]);
        assert!(requests.recv().unwrap().contains("MediaBrowser Token=\"k3y\""));
        assert_eq!(session.files("a1", "/media/films").unwrap(), [["Sintel", "a.mkv"].iter().collect::<PathBuf>()]);
    }

    #[test]
    fn has_it_look_again() {
        let (url, requests) = serve(vec![("/Library/Media/Updated", 204, json!(null))]);
        jellyfin(url).open().unwrap().look_again(["/media/a.mkv".to_string()].into()).unwrap();
        assert!(requests.recv().unwrap().contains(r#"{"Updates":[{"Path":"/media/a.mkv","UpdateType":"Modified"}]}"#));
    }

    #[test]
    fn says_why_it_cannot_be_used() {
        assert_eq!(why(jellyfin, "/Library", 401, json!(null)), "Jellyfin refused the API key");
        assert!(why(jellyfin, "/Library", 429, json!(null)).contains("too many"));
        assert!(why(jellyfin, "/Library", 302, json!(null)).contains("another address"));
        assert!(why(jellyfin, "/Library", 200, json!({ "else": 1 })).starts_with("there is no Jellyfin at"));
        assert!(why(jellyfin, "/other", 200, json!(null)).starts_with("there is no Jellyfin at"));
        assert!(ask(jellyfin("http://127.0.0.1:1".into())).contains("can't be reached"));
    }

    #[test]
    fn asks_for_more_files_when_none_is_in_the_folder() {
        let files = |names: &[&str]| json!({ "Items": names.iter().map(|name| json!({ "Path": name })).collect::<Vec<_>>() });
        let many = files(&["/a/1.mkv"; FILES]);
        let (url, requests) = serve(vec![("/Items?parentId=few", 200, files(&["/a/1.mkv"])), ("/Items", 200, many)]);
        let session = jellyfin(url).open().unwrap();
        let asked = || requests.try_iter().count();
        assert_eq!((session.files("few", "/a").unwrap().len(), asked()), (1, 1));
        assert_eq!((session.files("few", "/b").unwrap().len(), asked()), (0, 1));
        assert_eq!((session.files("many", "/b").unwrap().len(), asked()), (0, 2));
    }
}
