//! What is in a library's folder.

use super::records::DATABASE;
use crate::library::{is_link_or_system, PART};
use std::io;
use std::path::{Component, Path, PathBuf};

/// What Calibre keeps at the top of a library for itself.
const OWN: [&str; 3] = ["metadata_db_prefs_backup.json", "metadata_pre_restore.db", "full-text-search.db"];
/// The files of a book that aren't the book.
const COVER: [&str; 2] = [COVER_FILE, "metadata.opf"];
/// The cover, as Calibre keeps it beside the book.
pub(super) const COVER_FILE: &str = "cover.jpg";
/// What Calibre lets the user keep with a book.
const DATA: &str = "data";
/// What systems leave in any folder.
const LITTER: [&str; 3] = ["thumbs.db", "desktop.ini", ".ds_store"];
/// Folders that a NAS keeps for itself; those that begin with a dot are left out anyway.
const FOREIGN: [&str; 7] = ["@eadir", "@recycle", "@recently-snapshot", "#recycle", "#snapshot", "$recycle.bin", "lost+found"];
/// What Calibre takes for a book.
const BOOKS: &[&str] = &[
    "azw", "azw1", "azw3", "azw4", "book", "cb7", "cbc", "cbr", "cbz", "chm", "djv", "djvu", "doc", "docm", "docx", "epub", "fb2", "fbz",
    "htm", "html", "htmlz", "iba", "ibook", "ibooks", "imp", "kepub", "kfx", "kpf", "lit", "lrf", "lrx", "markdown", "mbp", "md", "mobi",
    "odt", "oebzip", "oxps", "pdb", "pdf", "pdr", "pml", "pmlz", "pobi", "prc", "ps", "rar", "rb", "rtf", "snb", "tan", "text", "textile",
    "tpz", "txt", "txtz", "updb", "xhtm", "xhtml", "xps", "zbf", "zip",
];

/// What a file in the library is, when no record names it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Nature {
    Book,
    /// A syncing program left it.
    Trace(Trace),
    /// A cover and the like: a folder with nothing more has no book.
    Side,
    /// The user's or another program's.
    Other,
}

/// What syncing leaves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Trace {
    Conflict,
    Unfinished,
    Empty,
}

#[derive(Debug, Clone)]
pub(super) struct OnDisk {
    /// Its path in the library, `/`-separated.
    pub path: String,
    pub size: u64,
}

/// The files and folders of the library, but for those Calibre, a NAS or a
/// syncing program keeps for itself.
#[derive(Debug, Default)]
pub(super) struct Disk {
    pub files: Vec<OnDisk>,
    pub folders: Vec<String>,
    /// What is in a folder and isn't looked into: links, folders that begin with
    /// a dot, and those for what the user keeps with a book.
    pub skipped: Vec<String>,
    /// Folders that can't be listed, with why.
    pub closed: Vec<(String, String)>,
}

/// Lists the library. Fails when its own folder can't be listed. `go_on` is asked
/// before each folder.
pub(super) fn walk(root: &Path, go_on: &dyn Fn() -> bool) -> io::Result<Disk> {
    let mut disk = Disk::default();
    let mut waiting = vec![String::new()];
    while let Some(folder) = waiting.pop() {
        if !go_on() {
            break;
        }
        let is_top = folder.is_empty();
        let items = match std::fs::read_dir(root.join(&folder)).and_then(|items| items.collect::<io::Result<Vec<_>>>()) {
            Ok(items) => items,
            Err(e) if is_top => return Err(e),
            Err(e) => {
                disk.closed.push((folder, e.to_string()));
                continue;
            }
        };
        if !is_top {
            disk.folders.push(folder.clone());
        }
        for item in items {
            let Ok(meta) = item.metadata() else { continue };
            let name = item.file_name().to_string_lossy().into_owned();
            let small = name.to_lowercase();
            let path = if is_top { name } else { format!("{folder}/{name}") };
            if meta.is_dir() {
                if FOREIGN.contains(&small.as_str()) {
                    continue;
                }
                let is_skipped = small.starts_with('.') || (!is_top && small == DATA) || is_link_or_system(&meta);
                if is_skipped { &mut disk.skipped } else { &mut waiting }.push(path);
            } else if !(is_top && is_own(&small)) && !LITTER.contains(&small.as_str()) && !small.ends_with(PART) {
                // A link says its own size, not that of its file, and may be one to a folder.
                if meta.is_symlink() && item.path().is_dir() {
                    disk.skipped.push(path);
                    continue;
                }
                let size = if meta.is_symlink() { item.path().metadata().map_or(0, |meta| meta.len()) } else { meta.len() };
                disk.files.push(OnDisk { path, size });
            }
        }
    }
    Ok(disk)
}

/// Whether the file at the top of a library is Calibre's own, also while SQLite writes to it.
fn is_own(name: &str) -> bool {
    let name = ["-journal", "-wal", "-shm"].into_iter().find_map(|end| name.strip_suffix(end)).unwrap_or(name);
    name == DATABASE || OWN.contains(&name)
}

/// What the file is, as far as its name and size tell.
pub(super) fn nature(file: &OnDisk) -> Nature {
    let name = name_of(&file.path).to_lowercase();
    let extension = name.rsplit_once('.').map(|(_, extension)| extension).unwrap_or_default();
    if name.contains(".sync-conflict-") {
        Nature::Trace(Trace::Conflict)
    } else if name.starts_with(".syncthing.") || name.starts_with("~syncthing~") || ["part", "crdownload"].contains(&extension) {
        Nature::Trace(Trace::Unfinished)
    } else if COVER.contains(&name.as_str()) {
        Nature::Side
    } else if file.size == 0 && !name.starts_with('.') {
        Nature::Trace(Trace::Empty)
    } else if BOOKS.contains(&extension.strip_prefix("original_").unwrap_or(extension)) {
        Nature::Book
    } else {
        Nature::Other
    }
}

/// The path of the file that a trace of syncing stands beside.
pub(super) fn original(path: &str) -> Option<String> {
    const CONFLICT: &str = ".sync-conflict-";
    let name = name_of(path);
    let small = name.to_ascii_lowercase();
    let original = if let Some(at) = small.find(CONFLICT) {
        // `name.sync-conflict-<date>-<time>-<computer>.ext`.
        let rest = &name[at + CONFLICT.len()..];
        format!("{}{}", &name[..at], rest.find('.').map_or("", |end| &rest[end..]))
    } else {
        let start = [".syncthing.", "~syncthing~"].into_iter().find(|start| small.starts_with(start)).map_or(0, str::len);
        let end = [".tmp", ".part", ".crdownload"].into_iter().find(|end| small.ends_with(end)).map_or(0, str::len);
        name.get(start..name.len() - end)?.to_string()
    };
    let is_other = !original.is_empty() && original != name;
    is_other.then(|| path[..path.len() - name.len()].to_string() + &original)
}

/// Whether nothing in the folder is a book or anything else of the user's: only
/// what the check passes over, and folders with no more than that.
pub(super) fn has_no_book(folder: &Path) -> bool {
    let Ok(items) = std::fs::read_dir(folder) else { return false };
    items.into_iter().all(|item| {
        let Ok((item, meta)) = item.and_then(|item| item.metadata().map(|meta| (item, meta))) else { return false };
        let name = item.file_name().to_string_lossy().to_lowercase();
        if !meta.is_dir() {
            return COVER.contains(&name.as_str()) || LITTER.contains(&name.as_str());
        }
        FOREIGN.contains(&name.as_str()) || (!name.starts_with('.') && name != DATA && !is_link_or_system(&meta) && has_no_book(&item.path()))
    })
}

/// The last part of a path in the library.
pub(super) fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

/// The folder a path in the library is in; empty for the library's own.
pub(super) fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Whether the path is the folder, or in it.
pub(super) fn is_within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The path in small letters, for Windows, which doesn't tell them apart.
pub(super) fn key(path: &str) -> String {
    path.to_lowercase()
}

/// Where the path in the library is, or `None` when it would lead out of it:
/// the paths come from a database that anyone may have made.
pub fn below(root: &Path, path: &str) -> Option<PathBuf> {
    let parts = path.split('/').filter(|part| !part.is_empty());
    let mut whole = root.to_path_buf();
    for part in parts {
        let mut components = Path::new(part).components();
        let is_name = matches!((components.next(), components.next()), (Some(Component::Normal(_)), None));
        // `a:b` is a stream of the file `a` to Windows.
        if !is_name || part.contains([':', '\\']) {
            return None;
        }
        whole.push(part);
    }
    Some(whole)
}

/// The path in the library, or the nearest folder above it that is there.
pub fn nearest(root: &Path, path: &str) -> PathBuf {
    let whole = below(root, path).unwrap_or_else(|| root.to_path_buf());
    let found = whole.ancestors().take_while(|one| one.starts_with(root)).find(|one| one.exists());
    found.unwrap_or(root).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_never_leads_out_of_the_library() {
        let root = Path::new("library");
        assert_eq!(below(root, "A/B (1)/c.epub"), Some(root.join("A").join("B (1)").join("c.epub")));
        assert_eq!(below(root, ""), Some(root.into()));
        for path in ["../a", "A/../../b", "A/..", r"A\..\..\b", "C:/a", "a.epub:stream", r"\\other\share/a"] {
            assert_eq!(below(root, path), None, "{path}");
        }
        // It begins at the top, and isn't an absolute one.
        assert_eq!(below(root, "/etc/a"), Some(root.join("etc").join("a")));
    }

    #[test]
    fn finds_the_nearest_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("A")).unwrap();
        std::fs::write(dir.path().join("A").join("b.epub"), "b").unwrap();
        assert_eq!(nearest(dir.path(), "A/b.epub"), dir.path().join("A").join("b.epub"));
        assert_eq!(nearest(dir.path(), "A/Gone (2)/c.epub"), dir.path().join("A"));
        assert_eq!(nearest(dir.path(), "../x"), dir.path());
    }

    #[test]
    fn finds_what_a_trace_stands_beside() {
        for (trace, file) in [
            ("A/c.sync-conflict-20260101-101010-ABCDEFG.epub", Some("A/c.epub")),
            ("A/c.fb2.sync-conflict-20260101-101010-ABCDEFG.zip", Some("A/c.fb2.zip")),
            ("c.sync-conflict-20260101-101010-ABCDEFG", Some("c")),
            ("A/.syncthing.c.epub.tmp", Some("A/c.epub")),
            ("A/~syncthing~c.epub.tmp", Some("A/c.epub")),
            ("A/Ї.epub.part", Some("A/Ї.epub")),
            ("c.epub", None),
            (".part", None),
        ] {
            assert_eq!(original(trace).as_deref(), file, "{trace}");
        }
    }

    #[test]
    fn a_folder_with_anything_of_the_user_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let at = |path: &str| dir.path().join("A").join(path);
        std::fs::create_dir_all(at("B/@eaDir/x")).unwrap();
        for side in ["cover.jpg", "B/Metadata.opf", "B/Thumbs.db", "B/@eaDir/x/y.jpg"] {
            std::fs::write(at(side), "x").unwrap();
        }
        assert!(has_no_book(&at("")) && !has_no_book(&at("none")));
        for other in ["B/a.epub", "B/note", ".hidden"] {
            std::fs::write(at(other), "x").unwrap();
            assert!(!has_no_book(&at("")), "{other}");
            std::fs::remove_file(at(other)).unwrap();
        }
        std::fs::create_dir(at("B/data")).unwrap();
        assert!(!has_no_book(&at("")));
    }

    #[test]
    fn tells_what_a_file_is() {
        let nature = |path: &str, size| nature(&OnDisk { path: path.into(), size });
        assert_eq!(nature("A/B/c.EPUB", 1), Nature::Book);
        assert_eq!(nature("A/B/c.original_epub", 1), Nature::Book);
        assert_eq!(nature("A/B/c.sync-conflict-20260101-101010-ABCDEFG.epub", 1), Nature::Trace(Trace::Conflict));
        for name in [".syncthing.c.epub.tmp", "~syncthing~c.epub.tmp", "c.epub.part", "c.epub.crdownload"] {
            assert_eq!(nature(name, 0), Nature::Trace(Trace::Unfinished), "{name}");
        }
        assert_eq!(nature("A/c.epub", 0), Nature::Trace(Trace::Empty));
        assert_eq!((nature("A/cover.jpg", 0), nature("A/.nomedia", 0), nature("A/notes.xlsx", 1)), (Nature::Side, Nature::Other, Nature::Other));
    }
}
