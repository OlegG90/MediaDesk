//! Navidrome: music, asked with the name and password of an administrator.

use super::service::{About, Client, Connection, Login, Service, FILES};
use media_core::catalogs::{below, plain_path, Folder, Kind, Library};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

const ABOUT: About = About {
    id: "navidrome",
    label: "Navidrome",
    what: "Music",
    port: 4533,
    page: "/app",
    icon: "music",
    has_user: true,
    secret: "Password",
    help: "It has to be an administrator: Navidrome tells nobody else where its folders are.",
    is_folder: false,
    knows_titles: false,
};

pub(super) struct Navidrome;

impl Service for Navidrome {
    fn about(&self) -> &'static About {
        &ABOUT
    }

    fn check(&self, user: &str, secret: &str) -> Result<(Option<String>, String), String> {
        match user.trim() {
            user if user.is_empty() || secret.is_empty() => Err("Navidrome needs a name and password.".into()),
            user => Ok((Some(user.into()), secret.into())),
        }
    }

    /// Signs in for a token. Only an administrator is told where the libraries are.
    fn sign_in(&self, login: &Login) -> Result<Arc<dyn Connection>, String> {
        let client = Client::new(login);
        let who = json!({ "username": login.user, "password": login.secret });
        let answer = client.post("/auth/login", &who)?.unwrap_or_default();
        let token = answer["token"].as_str().ok_or_else(|| client.not_there())?;
        if answer["isAdmin"] != true {
            return Err("Navidrome tells only an administrator where its libraries are".into());
        }
        let text = |field: &str| answer[field].as_str().map(str::to_string);
        Ok(Arc::new(Server {
            signed: client.clone().signed("X-ND-Authorization", format!("Bearer {token}")),
            client,
            user: login.user.clone().unwrap_or_default(),
            subsonic: text("subsonicToken").zip(text("subsonicSalt")),
        }))
    }
}

struct Server {
    signed: Client,
    /// Without the token, for the other way Navidrome is asked: Subsonic's.
    client: Client,
    user: String,
    /// The token and salt for that way.
    subsonic: Option<(String, String)>,
}

impl Connection for Server {
    fn libraries(&self) -> Result<Vec<Library>, String> {
        let found = self.signed.get("/api/library", &[])?;
        let found = found.ok_or("this Navidrome is older than 0.58, the first with libraries")?;
        let library = |found: &Value| {
            Some(Library {
                id: found["id"].as_u64()?.to_string(),
                name: found["name"].as_str().unwrap_or("Library").into(),
                kind: Kind::Music,
                count: found["totalSongs"].as_u64(),
                folders: vec![Folder::new(found["path"].as_str()?)],
            })
        };
        Ok(self.signed.items(Some(found))?.iter().filter_map(library).collect())
    }

    fn files(&self, library: &str, folder: &str) -> Result<Vec<PathBuf>, String> {
        let query = [("library_id", library), ("missing", "false"), ("_start", "0"), ("_end", &FILES.to_string())];
        let songs = self.signed.items(self.signed.get("/api/song", &query)?)?;
        // A path is below the library's folder already, or a whole one.
        let path = |path: &str| below(folder, path).or_else(|| plain_path(path));
        Ok(songs.iter().filter_map(|song| path(song["path"].as_str()?)).collect())
    }

    /// Starts a scan, which looks only at what has changed.
    fn look_again(&self, _paths: BTreeSet<String>) -> Result<(), String> {
        let (token, salt) = self.subsonic.as_ref().ok_or("it gave no token for that")?;
        let query = [("u", self.user.as_str()), ("t", token), ("s", salt), ("v", "1.16.1"), ("c", "MediaDesk"), ("f", "json")];
        let answer = self.client.get("/rest/startScan", &query)?.unwrap_or_default();
        match &answer["subsonic-response"] {
            started if started["status"] == "ok" => Ok(()),
            refused => Err(refused["error"]["message"].as_str().unwrap_or("it didn't start a scan").into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::service::fake::{serve, why};
    use super::*;

    fn navidrome(url: String) -> Login {
        Login { service: &Navidrome, url, user: Some("admin".into()), secret: "pass".into() }
    }

    #[test]
    fn signs_in_first() {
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
    fn has_it_look_again() {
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
    fn says_why_it_cannot_be_used() {
        assert_eq!(why(navidrome, "/auth", 401, json!(null)), "Navidrome refused the name or password");
        assert!(why(navidrome, "/auth", 200, json!({ "token": "t", "isAdmin": false })).contains("administrator"));
        assert!(why(navidrome, "/auth", 200, json!({ "token": "t", "isAdmin": true })).contains("0.58"));
    }
}
