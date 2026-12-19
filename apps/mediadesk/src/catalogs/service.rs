//! Asks a catalog's service for its libraries and for files in them. The key or
//! the password stays here: neither the window nor the model gets it back.

use media_core::catalogs::{below, plain_path, Folder, Kind, Library, Service};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;
use ureq::http::Response;
use ureq::{Agent, Body};

const TIMEOUT: Duration = Duration::from_secs(15);
const MOST_BYTES: u64 = 5 * 1024 * 1024;
/// How many files to ask for, to tell a folder by them.
const FILES: usize = 100;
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
    /// The libraries with films, series or music. Blocks while it waits for the network.
    pub(super) fn libraries(&self) -> Result<Vec<Library>, String> {
        match self.service {
            Service::Jellyfin => jellyfin::libraries(&jellyfin::sign_in(self)),
            Service::Navidrome => navidrome::libraries(&navidrome::sign_in(self)?),
        }
    }

    /// Some of the files in a folder of a library, as paths below the folder.
    /// Blocks while it waits for the network.
    pub(super) fn files(&self, library: &str, folder: &str) -> Result<Vec<PathBuf>, String> {
        match self.service {
            Service::Jellyfin => jellyfin::files(&jellyfin::sign_in(self), library, folder),
            Service::Navidrome => navidrome::files(&navidrome::sign_in(self)?, library, folder),
        }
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
struct Session<'a> {
    login: &'a Login,
    /// The header that signs each question, with its value.
    signed: (&'static str, String),
}

impl Session<'_> {
    /// Reads a path of the service as JSON; `None` when it has nothing there.
    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, String> {
        let (header, value) = &self.signed;
        let request = agent().get(format!("{}{path}", self.login.url)).header("Accept", "application/json");
        read(self.login, request.header(*header, value).query_pairs(query.iter().copied()).call())
    }

    /// The list at a path, which every version of the service has.
    fn list(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<Value>, String> {
        items(self.login, self.get(path, query)?.unwrap_or_default())
    }
}

/// Follows no redirects: the key or password goes only to the address it was given for.
fn agent() -> Agent {
    let config = Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).max_redirects(0);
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
        401 | 403 => {
            return Err(match login.service {
                Service::Jellyfin => "Jellyfin refused the API key".into(),
                Service::Navidrome => "Navidrome refused the name or password".into(),
            })
        }
        404 => return Ok(None),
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
    use super::{below, items, Folder, Kind, Library, Login, PathBuf, Session, Value, FILES};

    pub(super) fn sign_in(login: &Login) -> Session<'_> {
        // The older headers with the key alone are off since Jellyfin 12.
        Session { login, signed: ("Authorization", format!("MediaBrowser Token=\"{}\"", login.secret)) }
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
            folders: folders.map(|server| Folder { server: server.into(), here: None }).collect(),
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
        let query = [
            ("parentId", library),
            ("recursive", "true"),
            ("includeItemTypes", "Movie,Episode,Audio"),
            ("fields", "Path"),
            // The library may have other folders, with more files.
            ("sortBy", "Random"),
            ("limit", &FILES.to_string()),
            ("enableTotalRecordCount", "false"),
            ("enableImages", "false"),
        ];
        let mut found = session.get("/Items", &query)?.unwrap_or_default();
        let found = items(session.login, found["Items"].take())?;
        Ok(found.iter().filter_map(|item| below(folder, item["Path"].as_str()?)).collect())
    }
}

mod navidrome {
    use super::{agent, below, items, json, not_there, plain_path, read, Folder, Kind, Library, Login, PathBuf, Session, FILES};

    /// Signs in for a token. Only an administrator is told where the libraries are.
    pub(super) fn sign_in(login: &Login) -> Result<Session<'_>, String> {
        let who = json!({ "username": login.user, "password": login.secret });
        let request = agent().post(format!("{}/auth/login", login.url)).header("Content-Type", "application/json");
        let answer = read(login, request.send(who.to_string()))?.unwrap_or_default();
        let token = answer["token"].as_str().ok_or_else(|| not_there(login))?;
        if answer["isAdmin"] != true {
            return Err("Navidrome tells only an administrator where its libraries are".into());
        }
        Ok(Session { login, signed: ("X-ND-Authorization", format!("Bearer {token}")) })
    }

    pub(super) fn libraries(session: &Session) -> Result<Vec<Library>, String> {
        let found = session.get("/api/library", &[])?.ok_or("this Navidrome is older than 0.58, the first with libraries")?;
        let libraries = items(session.login, found)?;
        let library = |found: &super::Value| {
            Some(Library {
                id: found["id"].as_u64()?.to_string(),
                name: found["name"].as_str().unwrap_or("Library").into(),
                kind: Kind::Music,
                count: found["totalSongs"].as_u64(),
                folders: vec![Folder { server: found["path"].as_str()?.into(), here: None }],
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
                let _ = reader.get_mut().write_all((head + &body).as_bytes());
                let _ = asked.send(request);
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
        let login = jellyfin(url);

        let libraries = login.libraries().unwrap();
        let read: Vec<_> = libraries.iter().map(|one| (one.id.as_str(), one.kind, one.count, one.folders.len())).collect();
        assert_eq!(read, [("a1", Kind::Films, Some(214), 2), ("c3", Kind::Mixed, Some(214), 0)]);
        assert!(requests.recv().unwrap().contains("MediaBrowser Token=\"k3y\""));
        assert_eq!(login.files("a1", "/media/films").unwrap(), [["Sintel", "a.mkv"].iter().collect::<PathBuf>()]);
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
        let login = navidrome(url);

        let libraries = login.libraries().unwrap();
        assert_eq!((libraries[0].id.as_str(), libraries[0].count, libraries[0].folders[0].server.as_str()), ("1", Some(1874), "/music"));
        assert!(requests.recv().unwrap().contains(r#""password":"pass""#));
        assert!(requests.recv().unwrap().to_lowercase().contains("x-nd-authorization: bearer t0k"));
        let files = login.files("1", "/music").unwrap();
        assert_eq!(files, [["Ost", "Harbour", "01.mp3"].iter().collect::<PathBuf>(), ["Ost", "02.mp3"].iter().collect()]);
    }

    #[test]
    fn says_why_a_service_cannot_be_used() {
        let why = |login: fn(String) -> Login, path, status, body| login(serve(vec![(path, status, body)]).0).libraries().unwrap_err();
        assert_eq!(why(jellyfin, "/Library", 401, json!(null)), "Jellyfin refused the API key");
        assert!(why(jellyfin, "/Library", 302, json!(null)).contains("another address"));
        assert!(why(jellyfin, "/Library", 200, json!({ "else": 1 })).starts_with("there is no Jellyfin at"));
        assert!(why(jellyfin, "/other", 200, json!(null)).starts_with("there is no Jellyfin at"));
        assert_eq!(why(navidrome, "/auth", 401, json!(null)), "Navidrome refused the name or password");
        assert!(why(navidrome, "/auth", 200, json!({ "token": "t", "isAdmin": false })).contains("administrator"));
        assert!(why(navidrome, "/auth", 200, json!({ "token": "t", "isAdmin": true })).contains("0.58"));
        assert!(jellyfin("http://127.0.0.1:1".into()).libraries().unwrap_err().contains("can't be reached"));
    }
}
