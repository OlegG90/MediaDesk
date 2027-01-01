//! What every catalog's service is to the app: a module that describes itself
//! and signs in, and a connection that answers. The app has one of each kind in
//! `ALL`; nothing outside it knows which service it asks. The key or the
//! password stays here: neither the window nor the model gets it back.

use super::calibre;
use super::jellyfin::Jellyfin;
use super::navidrome::Navidrome;
use media_core::catalogs::{address, module, Library};
use media_core::modules::{is_on, Module};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use ureq::http::Response;
use ureq::{Agent, Body};

const TIMEOUT: Duration = Duration::from_secs(15);
const MOST_BYTES: u64 = 5 * 1024 * 1024;
/// How many files to ask for, to tell a folder by them.
pub(super) const FILES: usize = 100;
/// The service the keys are kept under in Windows Credential Manager.
const KEYS: &str = "Media Desk catalog";

/// Every service with a server to sign in to, in the order "Add catalog" has them.
pub(super) const ALL: &[&dyn Service] = &[&Jellyfin, &Navidrome];

/// What a service says of itself.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct About {
    /// As the settings keep it with a catalog.
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    /// What it keeps.
    pub(super) what: &'static str,
    /// Its usual port.
    pub(super) port: u16,
    /// Where its pages begin, as in an address copied from the browser.
    #[serde(skip)]
    pub(super) page: &'static str,
    /// An icon of the window's.
    pub(super) icon: &'static str,
    /// Someone signs in with a name, not a key alone.
    pub(super) has_user: bool,
    /// What the secret is called: a key or a password.
    pub(super) secret: &'static str,
    /// Where that comes from, or whose it has to be.
    pub(super) help: &'static str,
    /// It is a folder, with no server and nobody to sign in: see `calibre`.
    pub(super) is_folder: bool,
    /// Whether it can be asked for titles.
    #[serde(skip)]
    pub(super) knows_titles: bool,
}

/// A service that a catalog can be of.
pub(super) trait Service: Sync {
    fn about(&self) -> &'static About;
    /// The name and the key or password as it takes them, or what is wrong with them.
    fn check(&self, user: &str, secret: &str) -> Result<(Option<String>, String), String>;
    /// Signs in, for any number of questions. Blocks while it waits for the network.
    fn sign_in(&self, login: &Login) -> Result<Arc<dyn Connection>, String>;
}

/// A service that was signed in to. Every question blocks while it waits for
/// the network.
pub(super) trait Connection: Send + Sync {
    /// The libraries with films, series or music.
    fn libraries(&self) -> Result<Vec<Library>, String>;
    /// Some of the files in a folder of a library, as paths below the folder.
    fn files(&self, library: &str, folder: &str) -> Result<Vec<PathBuf>, String>;
    /// Where the films and series with a title like this are on the server.
    fn titled(&self, _query: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    /// Has the service look again where files came or went, by the paths it has for them.
    fn look_again(&self, paths: BTreeSet<String>) -> Result<(), String>;
}

/// What everything that can be a catalog says of itself, in the order "Add catalog" has them.
pub(super) fn abouts() -> impl Iterator<Item = &'static About> {
    ALL.iter().map(|service| service.about()).chain([&calibre::ABOUT])
}

/// What the service with this id says of itself, also one without a server.
pub(super) fn about(id: &str) -> Result<&'static About, String> {
    abouts().find(|about| about.id == id).ok_or_else(|| unknown(id))
}

fn unknown(id: &str) -> String {
    format!("this Media Desk doesn't know the service {id}")
}

/// The service with this id, to sign in to.
pub(super) fn service(id: &str) -> Result<&'static dyn Service, String> {
    let found = ALL.iter().find(|service| service.about().id == id);
    found.copied().ok_or_else(|| unknown(id))
}

/// Every service as a module, for the settings.
pub(crate) fn modules(off: &[String]) -> Vec<Module> {
    let listed = abouts().map(|About { id, label, what, .. }| {
        let id = module(id);
        Module { on: is_on(&id, off), id, label, what, takes: &[], problem: None }
    });
    listed.collect()
}

/// What a service is asked with. `secret` is a key or a password.
#[derive(Clone)]
pub(super) struct Login {
    pub(super) service: &'static dyn Service,
    pub(super) url: String,
    pub(super) user: Option<String>,
    pub(super) secret: String,
}

impl Login {
    /// What the user entered, once it can be right.
    pub(super) fn entered(service: &'static dyn Service, url: &str, user: &str, secret: &str) -> Result<Self, String> {
        let About { label, page, .. } = service.about();
        let url = address(label, page, url)?;
        let (user, secret) = service.check(user, secret)?;
        Ok(Login { service, url, user, secret })
    }

    /// Signs in to the service. Blocks while it waits for the network.
    pub(super) fn open(&self) -> Result<Arc<dyn Connection>, String> {
        self.service.sign_in(self)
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

/// Asks a service over HTTP and says in the same words, whichever it is, why
/// it can't be asked.
#[derive(Clone)]
pub(super) struct Client {
    about: &'static About,
    url: String,
    /// The header that signs each question, with its value.
    signed: Option<(&'static str, String)>,
}

impl Client {
    pub(super) fn new(login: &Login) -> Self {
        Client { about: login.service.about(), url: login.url.clone(), signed: None }
    }

    /// The same service, with a header that signs each question.
    pub(super) fn signed(self, header: &'static str, value: String) -> Self {
        Client { signed: Some((header, value)), ..self }
    }

    /// Reads a path of the service as JSON; `None` when it has nothing there.
    pub(super) fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, String> {
        let mut request = agent().get(format!("{}{path}", self.url)).header("Accept", "application/json");
        if let Some((header, value)) = &self.signed {
            request = request.header(*header, value);
        }
        self.read(request.query_pairs(query.iter().copied()).call())
    }

    /// Sends JSON to a path of the service, and reads the answer as `get` does.
    pub(super) fn post(&self, path: &str, body: &Value) -> Result<Option<Value>, String> {
        let mut request = agent().post(format!("{}{path}", self.url)).header("Content-Type", "application/json");
        if let Some((header, value)) = &self.signed {
            request = request.header(*header, value);
        }
        self.read(request.send(body.to_string()))
    }

    /// The JSON of an answer; `None` when there is nothing at that address.
    fn read(&self, answer: Result<Response<Body>, ureq::Error>) -> Result<Option<Value>, String> {
        let About { label: name, has_user, secret, .. } = self.about;
        let mut response = answer.map_err(|e| match e {
            ureq::Error::Timeout(_) => format!("{name} did not answer in time"),
            ureq::Error::Tls(_) | ureq::Error::Rustls(_) => format!("{name}'s certificate isn't trusted"),
            _ => format!("{name} can't be reached at {}", self.url),
        })?;
        match response.status().as_u16() {
            200 => {}
            204 | 404 => return Ok(None),
            401 | 403 => return Err(format!("{name} refused the {}", if *has_user { "name or password" } else { secret })),
            429 => return Err(format!("{name} gets too many requests; try again later")),
            status @ 300..=399 => return Err(format!("{name} sends to another address ({status}); enter that one")),
            status => return Err(format!("{name} answered with the error {status}")),
        }
        let body = response.body_mut().with_config().limit(MOST_BYTES).read_to_vec();
        let json = body.ok().and_then(|body| serde_json::from_slice(&body).ok());
        json.map(Some).ok_or_else(|| self.not_there())
    }

    /// What answers isn't the service.
    pub(super) fn not_there(&self) -> String {
        format!("there is no {} at {}", self.about.label, self.url)
    }

    /// The items of a list that every version of the service has.
    pub(super) fn items(&self, list: Option<Value>) -> Result<Vec<Value>, String> {
        match list {
            Some(Value::Array(items)) => Ok(items),
            _ => Err(self.not_there()),
        }
    }
}

/// Uses no proxy and follows no redirects: the key or password goes only to the
/// address it was given for.
fn agent() -> Agent {
    let config = Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false).max_redirects(0).proxy(None);
    config.build().into()
}

/// A server for the tests of the services.
#[cfg(test)]
pub(super) mod fake {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{channel, Receiver};

    /// A server on this computer that gives each path its answer, and tells what it was asked.
    pub(crate) fn serve(answers: Vec<(&'static str, u16, Value)>) -> (String, Receiver<String>) {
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

    /// Why the service can't be used, when the server answers at `path` like this.
    pub(crate) fn why(login: fn(String) -> Login, path: &'static str, status: u16, body: Value) -> String {
        ask(login(serve(vec![(path, status, body)]).0))
    }

    /// Why the libraries can't be read.
    pub(crate) fn ask(login: Login) -> String {
        login.open().and_then(|session| session.libraries()).unwrap_err()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_services_are_modules_with_ids_of_their_own() {
        let ids: BTreeSet<_> = abouts().map(|about| about.id).collect();
        assert_eq!(ids.len(), abouts().count());
        let listed = modules(&["catalog:jellyfin".into()]);
        let on: Vec<_> = listed.iter().map(|one| (one.id.as_str(), one.on)).collect();
        assert_eq!(on, [("catalog:jellyfin", false), ("catalog:navidrome", true), ("catalog:calibre", true)]);
        assert!(service("jellyfin").is_ok() && service("other").is_err());
        // Nobody signs in to a folder.
        assert!(about("calibre").is_ok() && service("calibre").is_err());
    }

    #[test]
    fn takes_what_the_user_entered_when_it_can_be_right() {
        let enter = |id: &str, user: &str, secret: &str| Login::entered(service(id).unwrap(), "nas", user, secret);
        let taken = |login: Login| (login.url, login.user, login.secret);
        assert_eq!(enter("jellyfin", "me", " k3y ").map(taken), Ok(("http://nas".into(), None, "k3y".into())));
        assert_eq!(enter("navidrome", " me ", " pass").map(taken), Ok(("http://nas".into(), Some("me".into()), " pass".into())));
        assert!(enter("jellyfin", "", " ").is_err() && enter("jellyfin", "", "a\"b").is_err());
        assert!(enter("navidrome", "", "pass").is_err() && enter("navidrome", "me", "").is_err());
    }
}
