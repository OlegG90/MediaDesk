//! Asks a catalog's service for its libraries and for files in them. The key or
//! the password stays here: neither the window nor the model gets it back.

use media_core::catalogs::{below, plain_path, Folder, Kind, Library, Service};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;
use ureq::http::Response;
use ureq::{Agent, Body};

const TIMEOUT: Duration = Duration::from_secs(15);
const MOST_BYTES: u64 = 5 * 1024 * 1024;
/// How many files to ask for, to tell a folder by them.
const FILES: usize = 100;
/// How many when none of those is in the folder: the library may have most of
/// its files in another.
const MORE_FILES: usize = 3000;
/// The service the keys are kept under in Windows Credential Manager.
const KEYS: &str = "Media Desk catalog";

/// What a service is asked with. `secret` is a key or a password.
pub(super) struct Login {
    pub(super) service: Service,
    pub(super) url: String,
    pub(super) user: Option<String>,
    pub(super) secret: String,
}

impl Login {
    /// Signs in, for any number of questions. Blocks while it waits for the network.
    pub(super) fn open(self) -> Result<Session, String> {
        let (signed, subsonic) = match self.service {
            Service::Jellyfin => (jellyfin::sign_in(&self), None),
            Service::Navidrome => navidrome::sign_in(&self)?,
        };
        Ok(Session { login: self, signed, subsonic })
    }
}

/// The key or password kept for the service at `url`.
pub(super) fn secret(url: &str) -> Result<String, String> {
    let kept = keyring::Entry::new(KEYS, url).and_then(|entry| entry.get_password());
    kept.map_err(|_| "its key or password isn't kept on this computer".into())
}

/// Keeps the key or password of the service at `url` in Windows Credential Manager.
pub(super) fn keep_secret(url: &str, secret: &str) -> Result<(), String> {
    let kept = keyring::Entry::new(KEYS, url).and_then(|entry| entry.set_password(secret));
    kept.map_err(|e| format!("the key or password can't be kept: {e}"))
}

/// Removes the key or password of the service at `url`, if there is one.
pub(super) fn forget_secret(url: &str) -> Result<(), String> {
    match keyring::Entry::new(KEYS, url).and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("its key or password can't be removed: {e}")),
    }
}

/// A service that can be asked.
pub(super) struct Session {
    pub(super) login: Login,
    /// The header that signs each question, with its value.
    signed: (&'static str, String),
    /// The token and salt for the other way Navidrome is asked.
    subsonic: Option<(String, String)>,
}

impl Session {
    /// The libraries with films, series or music. Blocks while it waits for the network.
    pub(super) fn libraries(&self) -> Result<Vec<Library>, String> {
        match self.login.service {
            Service::Jellyfin => jellyfin::libraries(self),
            Service::Navidrome => navidrome::libraries(self),
        }
    }

    /// Some of the files in a folder of a library, as paths below the folder.
    /// Blocks while it waits for the network.
    pub(super) fn files(&self, library: &str, folder: &str) -> Result<Vec<PathBuf>, String> {
        match self.login.service {
            Service::Jellyfin => jellyfin::files(self, library, folder),
            Service::Navidrome => navidrome::files(self, library, folder),
        }
    }

    /// Where the films and series with a title like this are on the server.
    pub(super) fn titled(&self, query: &str) -> Result<Vec<String>, String> {
        match self.login.service {
            Service::Jellyfin => jellyfin::titled(self, query),
            Service::Navidrome => Ok(Vec::new()),
        }
    }

    /// Has the service look again where files came or went, by the paths it has for them.
    pub(super) fn look_again(&self, paths: BTreeSet<String>) -> Result<(), String> {
        match self.login.service {
            Service::Jellyfin => jellyfin::look_again(self, paths),
            Service::Navidrome => navidrome::look_again(self),
        }
    }

    /// Reads a path of the service as JSON; `None` when it has nothing there.
    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, String> {
        let (header, value) = &self.signed;
        let request = agent().get(format!("{}{path}", self.login.url)).header("Accept", "application/json");
        read(&self.login, request.header(*header, value).query_pairs(query.iter().copied()).call())
    }

    /// The list at a path, which every version of the service has.
    fn list(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<Value>, String> {
        items(&self.login, self.get(path, query)?.unwrap_or_default())
    }
}

/// Uses no proxy and follows no redirects: the key or password goes only to the
/// address it was given for.
fn agent() -> Agent {
    let config = Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).max_redirects(0).proxy(None);
    config.build().into()
}

/// The JSON of an answer; `None` when there is nothing at that address.
fn read(login: &Login, answer: Result<Response<Body>, ureq::Error>) -> Result<Option<Value>, String> {
    let name = login.service.name();
    let mut response = answer.map_err(|e| match e {
        ureq::Error::Timeout(_) => format!("{name} did not answer in time"),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => format!("{name}'s certificate isn't trusted"),
        _ => format!("{name} can't be reached at {}", login.url),
    })?;
    match response.status().as_u16() {
        200 => {}
        204 => return Ok(None),
        401 | 403 => {
            return Err(match login.service {
                Service::Jellyfin => "Jellyfin refused the API key".into(),
                Service::Navidrome => "Navidrome refused the name or password".into(),
            })
        }
        404 => return Ok(None),
        429 => return Err(format!("{name} gets too many requests; try again later")),
        status @ 300..=399 => return Err(format!("{name} sends to another address ({status}); enter that one")),
        status => return Err(format!("{name} answered with the error {status}")),
    }
    let body = response.body_mut().with_config().limit(MOST_BYTES).read_to_vec();
    let json = body.ok().and_then(|body| serde_json::from_slice(&body).ok());
    json.map(Some).ok_or_else(|| not_there(login))
}

/// What answers isn't the service.
fn not_there(login: &Login) -> String {
    format!("there is no {} at {}", login.service.name(), login.url)
}

fn items(login: &Login, list: Value) -> Result<Vec<Value>, String> {
    match list {
        Value::Array(items) => Ok(items),
        _ => Err(not_there(login)),
    }
}

mod jellyfin {
    use super::{agent, below, items, json, read, BTreeSet, Folder, Kind, Library, Login, PathBuf, Session, Value, FILES, MORE_FILES};

    /// The header that signs each question.
    pub(super) fn sign_in(login: &Login) -> (&'static str, String) {
        // The older headers with the key alone are off since Jellyfin 12.
        ("Authorization", format!("MediaBrowser Token=\"{}\"", login.secret))
    }

    pub(super) fn libraries(session: &Session) -> Result<Vec<Library>, String> {
        let found = session.list("/Library/VirtualFolders", &[])?;
        Ok(found.iter().filter_map(|found| library(session, found)).collect())
    }

    /// The library, if it is one of those that files are put into.
    fn library(session: &Session, found: &Value) -> Option<Library> {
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
            count: count(session, id, kind),
            folders: folders.map(Folder::new).collect(),
        })
    }

    /// How much a library has. It is only shown, so a failure is no matter.
    fn count(session: &Session, library: &str, kind: Kind) -> Option<u64> {
        let items = match kind {
            Kind::Films => "Movie",
            Kind::Series => "Series",
            Kind::Music => "Audio",
            Kind::Mixed => "Movie,Series",
        };
        let query = [("parentId", library), ("recursive", "true"), ("includeItemTypes", items), ("limit", "0")];
        session.get("/Items", &query).ok()??["TotalRecordCount"].as_u64()
    }

    pub(super) fn files(session: &Session, library: &str, folder: &str) -> Result<Vec<PathBuf>, String> {
        let mut found = Vec::new();
        for limit in [FILES, MORE_FILES] {
            let items = some_files(session, library, limit)?;
            found = items.iter().filter_map(|item| below(folder, item["Path"].as_str()?)).collect();
            if !found.is_empty() || items.len() < limit {
                break;
            }
        }
        Ok(found)
    }

    pub(super) fn titled(session: &Session, query: &str) -> Result<Vec<String>, String> {
        let query = [
            ("searchTerm", query),
            ("recursive", "true"),
            ("includeItemTypes", "Movie,Series"),
            ("fields", "Path"),
            ("limit", "10"),
            ("enableImages", "false"),
            ("enableUserData", "false"),
        ];
        let mut found = session.get("/Items", &query)?.unwrap_or_default();
        let found = items(&session.login, found["Items"].take())?;
        Ok(found.iter().filter_map(|item| item["Path"].as_str().map(str::to_string)).collect())
    }

    pub(super) fn look_again(session: &Session, paths: BTreeSet<String>) -> Result<(), String> {
        let updates: Vec<Value> = paths.into_iter().map(|path| json!({ "Path": path, "UpdateType": "Modified" })).collect();
        let (header, value) = &session.signed;
        let request = agent().post(format!("{}/Library/Media/Updated", session.login.url)).header(*header, value);
        let request = request.header("Content-Type", "application/json");
        read(&session.login, request.send(json!({ "Updates": updates }).to_string())).map(|_| ())
    }

    /// Any of the library's files: it may have more in one folder than in the others.
    fn some_files(session: &Session, library: &str, limit: usize) -> Result<Vec<Value>, String> {
        let query = [
            ("parentId", library),
            ("recursive", "true"),
            ("includeItemTypes", "Movie,Episode,Audio"),
            ("fields", "Path"),
            ("sortBy", "Random"),
            ("limit", &limit.to_string()),
            ("enableTotalRecordCount", "false"),
            ("enableImages", "false"),
            ("enableUserData", "false"),
        ];
        let mut found = session.get("/Items", &query)?.unwrap_or_default();
        items(&session.login, found["Items"].take())
    }
}

mod navidrome {
    use super::{agent, below, items, json, not_there, plain_path, read, Folder, Kind, Library, Login, PathBuf, Session, Value, FILES};

    /// The header that signs each question, and the token and salt for Subsonic's way.
    type Signed = ((&'static str, String), Option<(String, String)>);

    /// Signs in for a token, and returns the header with it. Only an administrator
    /// is told where the libraries are.
    pub(super) fn sign_in(login: &Login) -> Result<Signed, String> {
        let who = json!({ "username": login.user, "password": login.secret });
        let request = agent().post(format!("{}/auth/login", login.url)).header("Content-Type", "application/json");
        let answer = read(login, request.send(who.to_string()))?.unwrap_or_default();
        let token = answer["token"].as_str().ok_or_else(|| not_there(login))?;
        if answer["isAdmin"] != true {
            return Err("Navidrome tells only an administrator where its libraries are".into());
        }
        let text = |field: &str| answer[field].as_str().map(str::to_string);
        let subsonic = text("subsonicToken").zip(text("subsonicSalt"));
        Ok((("X-ND-Authorization", format!("Bearer {token}")), subsonic))
    }

    /// Starts a scan, which looks only at what has changed. It is asked for in
    /// the other way Navidrome has, with the token that goes with that.
    pub(super) fn look_again(session: &Session) -> Result<(), String> {
        let login = &session.login;
        let (token, salt) = session.subsonic.as_ref().ok_or("it gave no token for that")?;
        let query = [
            ("u", login.user.as_deref().unwrap_or_default()),
            ("t", token),
            ("s", salt),
            ("v", "1.16.1"),
            ("c", "MediaDesk"),
            ("f", "json"),
        ];
        let request = agent().get(format!("{}/rest/startScan", login.url)).query_pairs(query);
        let answer = read(login, request.call())?.unwrap_or_default();
        match &answer["subsonic-response"] {
            started if started["status"] == "ok" => Ok(()),
            refused => Err(refused["error"]["message"].as_str().unwrap_or("it didn't start a scan").into()),
        }
    }

    pub(super) fn libraries(session: &Session) -> Result<Vec<Library>, String> {
        let found = session.get("/api/library", &[])?.ok_or("this Navidrome is older than 0.58, the first with libraries")?;
        let libraries = items(&session.login, found)?;
        let library = |found: &Value| {
            Some(Library {
                id: found["id"].as_u64()?.to_string(),
                name: found["name"].as_str().unwrap_or("Library").into(),
                kind: Kind::Music,
                count: found["totalSongs"].as_u64(),
                folders: vec![Folder::new(found["path"].as_str()?)],
            })
        };
        Ok(libraries.iter().filter_map(library).collect())
    }

    pub(super) fn files(session: &Session, library: &str, folder: &str) -> Result<Vec<PathBuf>, String> {
        let query = [("library_id", library), ("missing", "false"), ("_start", "0"), ("_end", &FILES.to_string())];
        let songs = session.list("/api/song", &query)?;
        // A path is below the library's folder already, or a whole one.
        let path = |path: &str| below(folder, path).or_else(|| plain_path(path));
        Ok(songs.iter().filter_map(|song| path(song["path"].as_str()?)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{channel, Receiver};

    /// A server on this computer that gives each path its answer, and tells what it was asked.
    fn serve(answers: Vec<(&'static str, u16, Value)>) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (asked, requests) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") && reader.read_line(&mut request).unwrap_or(0) > 0 {}
                let length = request.to_lowercase().split_once("content-length: ").and_then(|(_, rest)| rest.lines().next()?.parse().ok());
                let mut body = vec![0; length.unwrap_or(0)];
                reader.read_exact(&mut body).unwrap();
                request.push_str(&String::from_utf8(body).unwrap());
                let path = request.split(' ').nth(1).unwrap_or_default().to_string();
                let answer = answers.iter().find(|(start, ..)| path.starts_with(start));
                let (status, body) = answer.map_or((404, String::new()), |(_, status, body)| (*status, body.to_string()));
                let head = format!("HTTP/1.1 {status} x\r\nLocation: /else\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = asked.send(request);
                let _ = reader.get_mut().write_all((head + &body).as_bytes());
            }
        });
        (url, requests)
    }

    fn jellyfin(url: String) -> Login {
        Login { service: Service::Jellyfin, url, user: None, secret: "k3y".into() }
    }

    fn navidrome(url: String) -> Login {
        Login { service: Service::Navidrome, url, user: Some("admin".into()), secret: "pass".into() }
    }

    #[test]
    fn reads_the_libraries_of_jellyfin() {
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
    fn signs_in_to_navidrome_first() {
        let library = json!([{ "id": 1, "name": "Music", "path": "/music", "totalSongs": 1874 }]);
        let songs = json!([{ "path": "Ost/Harbour/01.mp3" }, { "path": "/music/Ost/02.mp3" }, { "path": "../03.mp3" }]);
        let (url, requests) = serve(vec![
            ("/auth/login", 200, json!({ "token": "t0k", "isAdmin": true })),
            ("/api/library", 200, library),
            ("/api/song", 200, songs),
        ]);
        let session = navidrome(url).open().unwrap();

        let libraries = session.libraries().unwrap();
        assert_eq!((libraries[0].id.as_str(), libraries[0].count, libraries[0].folders[0].server.as_str()), ("1", Some(1874), "/music"));
        assert!(requests.recv().unwrap().contains(r#""password":"pass""#));
        assert!(requests.recv().unwrap().to_lowercase().contains("x-nd-authorization: bearer t0k"));
        let files = session.files("1", "/music").unwrap();
        assert_eq!(files, [["Ost", "Harbour", "01.mp3"].iter().collect::<PathBuf>(), ["Ost", "02.mp3"].iter().collect()]);
    }

    #[test]
    fn has_the_services_look_again() {
        let (url, requests) = serve(vec![("/Library/Media/Updated", 204, json!(null))]);
        jellyfin(url).open().unwrap().look_again(["/media/a.mkv".to_string()].into()).unwrap();
        assert!(requests.recv().unwrap().contains(r#"{"Updates":[{"Path":"/media/a.mkv","UpdateType":"Modified"}]}"#));

        let who = json!({ "token": "t0k", "isAdmin": true, "subsonicToken": "ab", "subsonicSalt": "cd" });
        let scan = json!({ "subsonic-response": { "status": "ok" } });
        let (url, requests) = serve(vec![("/auth/login", 200, who.clone()), ("/rest/startScan?u=admin&t=ab&s=cd", 200, scan)]);
        navidrome(url).open().unwrap().look_again(BTreeSet::new()).unwrap();
        assert_eq!(requests.try_iter().count(), 2);
        let refused = json!({ "subsonic-response": { "status": "failed", "error": { "message": "no" } } });
        let (url, _) = serve(vec![("/auth/login", 200, who), ("/rest/startScan", 200, refused)]);
        assert_eq!(navidrome(url).open().unwrap().look_again(BTreeSet::new()).unwrap_err(), "no");
    }

    #[test]
    fn says_why_a_service_cannot_be_used() {
        let ask = |login: Login| login.open().and_then(|session| session.libraries()).unwrap_err();
        let why = |login: fn(String) -> Login, path, status, body| ask(login(serve(vec![(path, status, body)]).0));
        assert_eq!(why(jellyfin, "/Library", 401, json!(null)), "Jellyfin refused the API key");
        assert!(why(jellyfin, "/Library", 429, json!(null)).contains("too many"));
        assert!(why(jellyfin, "/Library", 302, json!(null)).contains("another address"));
        assert!(why(jellyfin, "/Library", 200, json!({ "else": 1 })).starts_with("there is no Jellyfin at"));
        assert!(why(jellyfin, "/other", 200, json!(null)).starts_with("there is no Jellyfin at"));
        assert_eq!(why(navidrome, "/auth", 401, json!(null)), "Navidrome refused the name or password");
        assert!(why(navidrome, "/auth", 200, json!({ "token": "t", "isAdmin": false })).contains("administrator"));
        assert!(why(navidrome, "/auth", 200, json!({ "token": "t", "isAdmin": true })).contains("0.58"));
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
