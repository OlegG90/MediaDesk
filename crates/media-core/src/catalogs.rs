//! Catalogs: the services, such as Jellyfin, that keep media in libraries, with
//! where each library's folders are on the server and as this computer sees them.

use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

/// The id of the module that the service `id` is.
pub fn module(id: &str) -> String {
    format!("catalog:{id}")
}

/// A connected service. Its key or password is in Windows Credential Manager,
/// under its address.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub id: String,
    /// The id of its service, such as `jellyfin`.
    pub service: String,
    pub url: String,
    /// Who signs in, where a key alone doesn't do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// As the service last listed them.
    pub libraries: Vec<Library>,
    /// Of a Calibre library, which is a folder: `url` has its path, and there
    /// is neither a server nor libraries in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub books: Option<Books>,
}

/// What was last read of a Calibre library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Books {
    /// The library's own id, which stays when it is moved.
    pub library: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Library {
    /// The service's own id.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// How many films, series or tracks it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    pub folders: Vec<Folder>,
}

/// What a library is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Films,
    Series,
    Music,
    /// Films and series together.
    Mixed,
}

impl Kind {
    /// Whether a library of this kind is a place for files of the `other`.
    pub fn takes(self, other: Kind) -> bool {
        self == other || (self == Kind::Mixed && other != Kind::Music)
    }
}

/// A folder of a library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    /// Its path as the server has it.
    pub server: String,
    /// The same folder as this computer sees it, once that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<PathBuf>,
    /// The app has looked for it here already.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looked: bool,
}

impl Folder {
    /// One of the server's, of which nothing more is known.
    pub fn new(server: &str) -> Self {
        Self { server: server.into(), here: None, looked: false }
    }
}

/// Names one library of one catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryRef {
    pub catalog: String,
    pub library: String,
}

impl Catalog {
    /// Whether it is a service, with libraries to put files in, and not a folder of Calibre's.
    pub fn is_service(&self) -> bool {
        self.books.is_none()
    }

    /// The id of its service's module.
    pub fn module(&self) -> String {
        module(&self.service)
    }

    pub fn library_ref(&self, library: &Library) -> LibraryRef {
        LibraryRef { catalog: self.id.clone(), library: library.id.clone() }
    }

    /// Takes the libraries as the service lists them now, with what is known of
    /// their folders here.
    pub fn update(&mut self, mut libraries: Vec<Library>) {
        for library in &mut libraries {
            for folder in &mut library.folders {
                if let Some(before) = self.folder(&library.id, &folder.server) {
                    *folder = before.clone();
                }
            }
        }
        self.libraries = libraries;
    }

    /// The folders still to be looked for here, each with its library's id.
    pub fn wanted(&self) -> Vec<(&str, &str)> {
        let folders = self.libraries.iter().flat_map(|library| library.folders.iter().map(|folder| (library.id.as_str(), folder)));
        let wanted = folders.filter(|(_, folder)| folder.here.is_none() && !folder.looked);
        wanted.map(|(library, folder)| (library, folder.server.as_str())).collect()
    }

    /// A folder, unless the library no longer has it.
    pub fn folder(&mut self, library: &str, server: &str) -> Option<&mut Folder> {
        let library = self.libraries.iter_mut().find(|one| one.id == library)?;
        library.folders.iter_mut().find(|folder| folder.server == server)
    }

    /// Where the server's folder may be as this computer sees it, the likeliest
    /// first: beside the folders already known, where the server itself has it
    /// when that makes sense here, and in the shares its computer may have.
    /// They are tried without asking, and Windows may sign in to a computer it
    /// tries, so they never lead to one that only the service names, nor to one
    /// on the internet.
    pub fn guesses(&self, server: &str) -> Vec<PathBuf> {
        let known = self.libraries.iter().flat_map(|library| &library.folders);
        let known = known.filter_map(|folder| beside(&folder.server, folder.here.as_deref()?, server));
        let host = host_of(&self.url);
        let is_here = ["localhost", "127.0.0.1", "[::1]"].contains(&host);
        let parts = parts(server);
        let is_share = server.starts_with(r"\\");
        let is_its_own = is_share && is_near(host) && parts.first().is_some_and(|one| one.eq_ignore_ascii_case(host));
        let as_it_is = is_its_own || (is_here && server.as_bytes().get(1) == Some(&b':'));
        let has_shares = !is_here && !is_share && is_near(host);
        let shares = (0..parts.len()).filter(|_| has_shares).map(|i| format!(r"\\{host}\{}", parts[i..].join(r"\")));
        let mut guesses: Vec<PathBuf> = Vec::new();
        for guess in known.chain(as_it_is.then(|| server.into())).chain(shares) {
            let guess = PathBuf::from(guess);
            if !guesses.contains(&guess) {
                guesses.push(guess);
            }
        }
        guesses
    }
}

/// The folders of a path, the server's or one here.
fn parts(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).filter(|part| !part.is_empty()).collect()
}

/// Where `wanted` is here, as far as one pair of the same folder tells: with
/// `/media/films` in `\\nas\media\films`, `/media/series` is in `\\nas\media\series`.
fn beside(server: &str, here: &Path, wanted: &str) -> Option<String> {
    let here = here.to_string_lossy();
    let (mut server, mut here_parts, wanted) = (parts(server), parts(&here), parts(wanted));
    // What both end in is below the place that has two names. The computer or the drive stays.
    while here_parts.len() > 1 && server.last().zip(here_parts.last()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)) {
        server.pop();
        here_parts.pop();
    }
    let below = wanted.strip_prefix(server.as_slice())?;
    let start = if here.starts_with(r"\\") { r"\\" } else { "" };
    let path = [here_parts.as_slice(), below].concat().join(r"\");
    // `Z:` alone would be the folder last used on that drive.
    Some(if path.ends_with(':') { format!(r"{path}\") } else { format!("{start}{path}") })
}

/// The part of a file's path on the server that is below the `folder`; `None`
/// when it isn't in it, or when the rest isn't plain names.
pub fn below(folder: &str, file: &str) -> Option<PathBuf> {
    let rest = file.strip_prefix(folder.trim_end_matches(['/', '\\']))?;
    rest.starts_with(['/', '\\']).then(|| plain_path(rest)).flatten()
}

/// A path made of plain names only: none leads out of the folder it is joined to.
pub fn plain_path(path: &str) -> Option<PathBuf> {
    let parts = parts(path);
    let is_plain = |part: &&str| *part != ".." && *part != "." && !part.contains([':', '\0']);
    (!parts.is_empty() && parts.iter().all(is_plain)).then(|| parts.iter().collect())
}

/// The address of the service `name` as people write or copy it, without the
/// `page` its own pages begin at.
pub fn address(name: &str, page: &str, text: &str) -> Result<String, String> {
    let wrong = || format!("{name} has an address like http://computer:port.");
    let text = text.trim();
    let text = text.split(['#', '?']).next().unwrap_or_default();
    let (scheme, rest) = text.split_once("://").unwrap_or(("http", text));
    let scheme = scheme.to_ascii_lowercase();
    let rest = rest.trim_end_matches('/').trim_end_matches("/index.html");
    let rest = rest.strip_suffix(page).unwrap_or(rest);
    let is_address = !host_of(rest).is_empty() && !rest.contains(|c: char| c.is_whitespace() || c == '@' || c == '\\');
    if !["http", "https"].contains(&scheme.as_str()) || !is_address {
        return Err(wrong());
    }
    // Names of computers are the same in any case; paths aren't.
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    Ok(format!("{scheme}://{}{path}", host.to_ascii_lowercase()))
}

/// Whether the computer is of a home or office network, as its name tells.
fn is_near(host: &str) -> bool {
    match host.parse::<Ipv4Addr>() {
        Ok(ip) => ip.is_private() || ip.is_link_local(),
        // An IPv6 address, in brackets, can't be in the path of a share.
        Err(_) => !host.contains(['.', '[']) || [".local", ".lan", ".home", ".home.arpa", ".internal"].iter().any(|end| host.ends_with(end)),
    }
}

/// The computer in an address.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split('/').next().unwrap_or_default();
    // The colons of an IPv6 address are within its brackets.
    let port = host.rfind(':').filter(|at| !host[*at..].contains(']'));
    port.map_or(host, |at| &host[..at])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(server: &str, here: Option<&str>) -> Folder {
        Folder { here: here.map(Into::into), ..Folder::new(server) }
    }

    fn library(id: &str, folders: Vec<Folder>) -> Library {
        Library { id: id.into(), name: id.into(), kind: Kind::Films, count: None, folders }
    }

    fn catalog(url: &str, libraries: Vec<Library>) -> Catalog {
        Catalog { id: "catalog-1".into(), service: "jellyfin".into(), url: url.into(), user: None, libraries, books: None }
    }

    #[test]
    fn takes_addresses_as_people_write_them() {
        for text in ["nas:8096", "http://NAS:8096", " http://nas:8096/ ", "http://nas:8096/web/#/home.html", "HTTP://nas:8096/web/index.html#!/home"] {
            assert_eq!(address("Jellyfin", "/web", text).as_deref(), Ok("http://nas:8096"), "{text}");
        }
        assert_eq!(address("Navidrome", "/app", "https://nas/music/app/#/album").as_deref(), Ok("https://nas/music"));
        assert_eq!(address("Navidrome", "/app", "Nas/Music").as_deref(), Ok("http://nas/Music"));
        for text in ["", "http://", "ftp://nas", r"\\nas\films", "http://me:secret@nas", "my nas"] {
            assert!(address("Jellyfin", "/web", text).is_err(), "{text}");
        }
    }

    #[test]
    fn guesses_a_folder_from_the_others() {
        let known = |server: &str, here: &str| catalog("http://nas:8096", vec![library("a", vec![folder(server, Some(here))])]);
        let first = |server: &str, here: &str, wanted: &str| known(server, here).guesses(wanted)[0].to_string_lossy().into_owned();
        assert_eq!(first("/media/films", r"\\Nas\Media\Films", "/media/series"), r"\\Nas\media\series");
        assert_eq!(first("/data/media/films", r"\\Nas\media\films", "/data/music"), r"\\Nas\music");
        assert_eq!(first("/media/films", r"Z:\Films", "/media/series"), r"Z:\series");
        assert_eq!(first("/media/films", r"Z:\Films", "/media"), r"Z:\");
        assert_eq!(first("/mnt/a", r"\\other\films", "/mnt/a/new"), r"\\other\films\new");
        // It says nothing of a folder elsewhere.
        assert_eq!(first("/mnt/a", r"\\other\films", "/mnt/b"), r"\\nas\mnt\b");
    }

    #[test]
    fn guesses_a_folder_in_the_shares_of_its_computer() {
        let guesses = |url: &str, server: &str| catalog(url, vec![]).guesses(server);
        let paths = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(guesses("http://nas:8096", "/media/films/"), paths(&[r"\\nas\media\films", r"\\nas\films"]));
        assert_eq!(guesses("http://192.168.1.5:8096", "/films"), paths(&[r"\\192.168.1.5\films"]));
        assert_eq!(guesses("http://localhost:8096", r"D:\Films"), paths(&[r"D:\Films"]));
        assert_eq!(guesses("http://nas:8096", r"\\NAS\films"), paths(&[r"\\NAS\films"]));
        // Nothing is tried on a computer that only the service names, or on the internet.
        assert!(guesses("http://nas:8096", r"\\store\films").is_empty());
        for url in ["https://films.example.com", "http://8.8.8.8", "https://[fe80::1]:8096"] {
            assert!(guesses(url, "/films").is_empty(), "{url}");
        }
        assert!(guesses("http://localhost:8096", "/films").is_empty());
    }

    #[test]
    fn keeps_the_places_of_the_folders_it_still_has() {
        let (films, series) = (folder("/films", Some(r"\\nas\films")), folder("/series", Some(r"\\nas\series")));
        let mut catalog = catalog("http://nas", vec![library("a", vec![films.clone()]), library("b", vec![series])]);
        catalog.update(vec![library("a", vec![folder("/films", None)])]);
        assert_eq!(catalog.libraries, vec![library("a", vec![films.clone()])]);
        assert!(catalog.wanted().is_empty());

        catalog.update(vec![library("a", vec![folder("/films", None), folder("/new", None)])]);
        assert_eq!(catalog.wanted(), [("a", "/new")]);
        catalog.folder("a", "/new").unwrap().looked = true;
        assert!(catalog.wanted().is_empty());
        assert!(catalog.folder("a", "/gone").is_none());
    }

    #[test]
    fn a_file_of_the_server_stays_in_its_folder() {
        assert_eq!(below("/media/films/", "/media/films/Sintel/a.mkv"), Some(["Sintel", "a.mkv"].iter().collect()));
        assert_eq!(below(r"D:\Films", r"D:\Films\a.mkv"), Some("a.mkv".into()));
        for file in ["/media/films2/a.mkv", "/media/films", "/media/films/../../a", "/media/films/C:/a", "/else/a.mkv"] {
            assert_eq!(below("/media/films", file), None, "{file}");
        }
    }
}
