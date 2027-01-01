//! What a Calibre library's own database says: its books and their files.

use crate::tools::stamp;
use rusqlite::{Connection, OpenFlags, Row};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

/// The database, in the library's folder.
pub const DATABASE: &str = "metadata.db";
/// What SQLite keeps beside a database while it writes: without them the copy
/// may be half of a change.
const BESIDE: [&str; 2] = ["-journal", "-wal"];
/// How a journal ends that names another file, by any path, for SQLite to look for.
const NAMES_ANOTHER: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
/// How often the database is copied anew when it changes meanwhile.
const TRIES: usize = 5;

/// A file of a book, as the database names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    /// `EPUB`.
    pub name: String,
    /// Its path in the library, `/`-separated.
    pub path: String,
}

/// A book in the database.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Book {
    /// Stays the same when the library is copied or restored.
    pub uuid: String,
    pub title: String,
    pub authors: Vec<String>,
    /// Its folder in the library, `/`-separated.
    pub folder: String,
    /// When the record last changed, as Calibre writes it.
    pub changed: String,
    pub formats: Vec<Format>,
}

/// What could be read of the database.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Records {
    /// The library's own id; empty when the database has none.
    pub library: String,
    pub books: Vec<Book>,
    /// What SQLite says is wrong with the database, when it isn't whole.
    pub damage: Option<String>,
}

/// The library's own id and how many books it has, without reading them all.
pub fn summary(root: &Path) -> Result<(String, usize), String> {
    with_copy(root, |path| {
        let db = open(path)?;
        let ask = |sql| db.query_row(sql, [], |row| text(row, 0));
        let count = ask("SELECT count(*) FROM books").ok().and_then(|count| count.parse().ok());
        match (ask("SELECT uuid FROM library_id"), count) {
            (Ok(library), Some(count)) => Ok((library, count)),
            // Of a broken one it is what can be read.
            _ => read_copy(path).map(|records| (records.library, records.books.len())),
        }
    })
}

/// Reads the database of the library at `root`, from a copy: SQLite may write
/// to a database that it opens, even only to read it. Fails when it isn't Calibre's.
pub fn read(root: &Path) -> Result<Records, String> {
    with_copy(root, read_copy)
}

/// Reads a copy of a database that a syncing program left.
pub(super) fn read_conflict(path: &Path) -> Result<Records, String> {
    let folder = tempfile::tempdir().map_err(|e| e.to_string())?;
    let near = folder.path().join(DATABASE);
    copy(path, &near).map_err(|e| e.to_string())?;
    read_copy(&near)
}

fn with_copy<T>(root: &Path, read: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let folder = tempfile::tempdir().map_err(|e| format!("there is no place for a copy of {DATABASE}: {e}"))?;
    let copy = folder.path().join(DATABASE);
    copy_whole(&root.join(DATABASE), &copy).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => format!("there is no {DATABASE} in {}, so it isn’t a Calibre library", root.display()),
        _ => format!("{DATABASE} can’t be read: {e}"),
    })?;
    read(&copy)
}

/// Copies the database with what is beside it, all of one moment.
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    let beside = |path: &Path, end: &str| path.with_file_name(format!("{DATABASE}{end}"));
    let state = || [""].into_iter().chain(BESIDE).map(|end| stamp(&beside(from, end)).ok()).collect::<Vec<_>>();
    for attempt in 1.. {
        let before = state();
        copy(from, to)?;
        for end in BESIDE {
            let to = beside(to, end);
            match copy(&beside(from, end), &to) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => drop(std::fs::remove_file(to)),
                copied => copied?,
            }
        }
        // One that never rests is read as it is: SQLite says if that made no sense.
        if state() == before || attempt == TRIES {
            break;
        }
    }
    forget_another(&beside(to, BESIDE[0]))
}

/// Takes from the copied journal its word of another file. The library may be
/// anyone's, and a path such as `\\computer\folder` would have Windows sign in there.
fn forget_another(journal: &Path) -> io::Result<()> {
    let bytes = match std::fs::read(journal) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        read => read?,
    };
    if bytes.ends_with(&NAMES_ANOTHER) {
        // SQLite looks for it only at the very end, and passes over what it doesn't know there.
        File::options().append(true).open(journal)?.write_all(&[0; 8])?;
    }
    Ok(())
}

/// Copies what is in the file, but not that it is only for reading.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    io::copy(&mut File::open(from)?, &mut File::create(to)?).map(drop)
}

/// Opens the copy. Fails when it isn't Calibre's.
fn open(path: &Path) -> Result<Connection, String> {
    let foreign = |e: rusqlite::Error| format!("{DATABASE} can’t be read as Calibre’s: {e}");
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(foreign)?;
    db.prepare("SELECT id, uuid, title, path, last_modified FROM books").map_err(foreign)?;
    db.prepare("SELECT book, format, name FROM data").map_err(foreign)?;
    Ok(db)
}

fn read_copy(path: &Path) -> Result<Records, String> {
    let db = open(path)?;

    let mut damage = damage_of(&db);
    let mut all = |sql: &str, take: &mut dyn FnMut(&Row) -> rusqlite::Result<()>| {
        // What is before the broken part is still worth having.
        if let Err(e) = each(&db, sql, take) {
            damage.get_or_insert_with(|| e.to_string());
        }
    };
    let (mut books, mut places) = (Vec::new(), HashMap::new());
    all("SELECT id, uuid, title, path, last_modified FROM books ORDER BY id", &mut |row| {
        places.insert(row.get::<_, i64>(0)?, books.len());
        books.push(Book { uuid: text(row, 1)?, title: text(row, 2)?, folder: text(row, 3)?, changed: text(row, 4)?, ..Book::default() });
        Ok(())
    });
    all("SELECT link.book, authors.name FROM books_authors_link AS link JOIN authors ON authors.id = link.author ORDER BY link.id", &mut |row| {
        if let Some(&at) = places.get(&row.get(0)?) {
            // A name with a comma is kept with a bar in its place.
            books[at].authors.push(text(row, 1)?.replace('|', ","));
        }
        Ok(())
    });
    all("SELECT book, format, name FROM data ORDER BY book, format", &mut |row| {
        if let Some(&at) = places.get(&row.get(0)?) {
            let (format, name) = (text(row, 1)?, text(row, 2)?);
            let path = format!("{}/{name}.{}", books[at].folder, format.to_lowercase());
            books[at].formats.push(Format { name: format.to_uppercase(), path });
        }
        Ok(())
    });
    let mut library = String::new();
    all("SELECT uuid FROM library_id", &mut |row| {
        library = text(row, 0)?;
        Ok(())
    });
    Ok(Records { library, books, damage })
}

/// What SQLite's own check says, or `None` when the database is whole.
fn damage_of(db: &Connection) -> Option<String> {
    let mut said = Vec::new();
    let checked = each(db, "PRAGMA integrity_check(3)", &mut |row| {
        said.push(text(row, 0)?);
        Ok(())
    });
    said.extend(checked.err().map(|e| e.to_string()));
    (said != ["ok"]).then(|| said.join("; "))
}

fn each(db: &Connection, sql: &str, take: &mut dyn FnMut(&Row) -> rusqlite::Result<()>) -> rusqlite::Result<()> {
    let mut statement = db.prepare(sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        take(row)?;
    }
    Ok(())
}

/// The text in a column, also when it is empty or not quite UTF-8.
fn text(row: &Row, at: usize) -> rusqlite::Result<String> {
    use rusqlite::types::ValueRef;
    Ok(match row.get_ref(at)? {
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        ValueRef::Null => String::new(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => number.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::sample::Sample;
    use super::*;

    #[test]
    fn reads_the_books_and_their_files() {
        let library = Sample::whole();
        let records = read(library.root()).unwrap();
        assert_eq!((records.library.as_str(), &records.damage), (Sample::ID, &None));
        assert_eq!(summary(library.root()).unwrap(), (Sample::ID.to_string(), records.books.len()));
        let book = &records.books[0];
        assert_eq!((book.title.as_str(), book.folder.as_str()), ("River Stones", "Marko Made-Up/River Stones (1)"));
        // The bar in a name stands for a comma.
        assert_eq!(book.authors, ["Marko Made-Up", "Sample, Jr."]);
        let formats: Vec<_> = book.formats.iter().map(|one| (one.name.as_str(), one.path.as_str())).collect();
        let path = "Marko Made-Up/River Stones (1)/River Stones - Marko Made-Up";
        assert_eq!(formats, [("EPUB", format!("{path}.epub").as_str()), ("MOBI", format!("{path}.mobi").as_str())]);
    }

    #[test]
    fn refuses_what_is_not_a_library() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(dir.path()).unwrap_err().contains("isn’t a Calibre library"));
        for bytes in [&b""[..], b"not a database, but long enough to look at"] {
            std::fs::write(dir.path().join(DATABASE), bytes).unwrap();
            assert!(read(dir.path()).unwrap_err().contains("Calibre’s"), "{bytes:?}");
            assert!(summary(dir.path()).unwrap_err().contains("Calibre’s"), "{bytes:?}");
        }
    }

    #[test]
    fn goes_on_with_what_can_be_read_of_a_broken_database() {
        let library = Sample::whole();
        for number in 10..400 {
            library.record(number, &format!("Made-Up {number}"), &["Nobody"], &["EPUB"]);
        }
        let path = library.root().join(DATABASE);
        let mut bytes = std::fs::read(&path).unwrap();
        // All the last third, so that some table is hit and not only free space.
        let from = bytes.len() * 2 / 3;
        bytes[from..].fill(0x55);
        std::fs::write(&path, bytes).unwrap();
        let records = read(library.root()).unwrap();
        assert!(records.damage.is_some());
        assert!(!records.books.is_empty());
    }

    #[test]
    fn a_change_that_waits_in_the_log_is_read_too() {
        let library = Sample::whole();
        let db = library.open();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        db.execute("UPDATE books SET title = 'Changed' WHERE id = 1", []).unwrap();
        assert!(library.root().join("metadata.db-wal").exists());
        assert_eq!(read(library.root()).unwrap().books[0].title, "Changed");
    }

    #[test]
    fn a_journal_sends_to_no_other_file() {
        let library = Sample::whole();
        let journal = library.root().join("metadata.db-journal");
        let (copies, whole) = (tempfile::tempdir().unwrap(), [b"a journal that names another".as_slice(), &NAMES_ANOTHER].concat());
        std::fs::write(&journal, &whole).unwrap();
        copy_whole(&library.root().join(DATABASE), &copies.path().join(DATABASE)).unwrap();
        let copied = std::fs::read(copies.path().join("metadata.db-journal")).unwrap();
        assert!(copied.starts_with(&whole) && !copied.ends_with(&NAMES_ANOTHER));
        // The library's own isn't touched.
        assert_eq!(std::fs::read(&journal).unwrap(), whole);
        assert_eq!(read(library.root()).unwrap().books.len(), 3);
    }
}
