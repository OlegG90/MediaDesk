//! Made-up libraries for the tests.

use super::records::DATABASE;
use crate::books::sample as books;
use rusqlite::{params, Connection};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tempfile::{tempdir, TempDir};

/// The contents and the time of every file, by its path.
pub type State = BTreeMap<String, (Vec<u8>, Option<SystemTime>)>;

/// A library in a folder of its own, gone with it.
pub struct Sample(TempDir);

impl Sample {
    pub const ID: &str = "00000000-aaaa-4bbb-8ccc-000000000001";

    /// A library with no books.
    pub fn empty() -> Self {
        let sample = Sample(tempdir().unwrap());
        // What is read of Calibre's own tables, and some of what isn't.
        sample.open().execute_batch(
            "CREATE TABLE books (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL DEFAULT 'Unknown' COLLATE NOCASE,
                 path TEXT NOT NULL DEFAULT '', uuid TEXT, has_cover BOOL DEFAULT 0, last_modified TIMESTAMP NOT NULL DEFAULT '2000-01-01 00:00:00+00:00');
             CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT NOT NULL COLLATE NOCASE, UNIQUE(name));
             CREATE TABLE books_authors_link (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, author INTEGER NOT NULL, UNIQUE(book, author));
             CREATE TABLE data (id INTEGER PRIMARY KEY, book INTEGER NOT NULL, format TEXT NOT NULL COLLATE NOCASE,
                 uncompressed_size INTEGER NOT NULL, name TEXT NOT NULL, UNIQUE(book, format));
             CREATE TABLE library_id (id INTEGER PRIMARY KEY, uuid TEXT NOT NULL, UNIQUE(uuid));",
        ).unwrap();
        sample.open().execute("INSERT INTO library_id (uuid) VALUES (?)", [Self::ID]).unwrap();
        sample
    }

    /// Three books with nothing wrong, and what Calibre keeps beside them.
    pub fn whole() -> Self {
        let sample = Sample::empty();
        sample.record(1, "River Stones", &["Marko Made-Up", "Sample| Jr."], &["EPUB", "MOBI"]);
        sample.record(2, "Степова зоря", &["Олена Вигадана"], &["FB2"]);
        sample.record(3, "Old Maps", &["J. Doe"], &["PDF"]);
        sample.epub(&sample.file(1, "epub"), "River stones!", "SAMPLE, Marko Made-Up, Jr.", "river");
        sample.write(&sample.file(1, "mobi"), "a made-up MOBI");
        sample.fb2(&sample.file(2, "fb2"), "Степова зоря", "Олена Вигадана", "степ");
        sample.write(&sample.file(3, "pdf"), "a made-up PDF");
        for folder in [1, 2, 3].map(|book| sample.folder(book)) {
            sample.write(&format!("{folder}/cover.jpg"), "a cover");
            sample.write(&format!("{folder}/metadata.opf"), "the record again");
        }
        sample.write(&format!("{}/data/my notes.epub", sample.folder(1)), "the user's");
        for own in ["metadata_db_prefs_backup.json", "metadata_pre_restore.db", "full-text-search.db", ".caltrash/b/1/x.epub", ".calnotes/notes.db", "@eaDir/x.epub"] {
            sample.write(own, "Calibre's own");
        }
        sample
    }

    pub fn root(&self) -> &Path {
        self.0.path()
    }

    pub fn open(&self) -> Connection {
        Connection::open(self.root().join(DATABASE)).unwrap()
    }

    /// Adds the record of a book, and none of its files.
    pub fn record(&self, id: i64, title: &str, authors: &[&str], formats: &[&str]) {
        let db = self.open();
        let author = authors[0].replace('|', ",");
        let folder = format!("{author}/{title} ({id})");
        let uuid = format!("book-{id}");
        db.execute("INSERT INTO books (id, title, path, uuid) VALUES (?, ?, ?, ?)", params![id, title, folder, uuid]).unwrap();
        for name in authors {
            db.execute("INSERT OR IGNORE INTO authors (name) VALUES (?)", [name]).unwrap();
            db.execute("INSERT INTO books_authors_link (book, author) SELECT ?, id FROM authors WHERE name = ?", params![id, name]).unwrap();
        }
        for format in formats {
            let name = format!("{title} - {author}");
            db.execute("INSERT INTO data (book, format, uncompressed_size, name) VALUES (?, ?, 1, ?)", params![id, format, name]).unwrap();
        }
    }

    /// The folder of a book, as its record has it.
    pub fn folder(&self, id: i64) -> String {
        self.open().query_row("SELECT path FROM books WHERE id = ?", [id], |row| row.get(0)).unwrap()
    }

    /// The path of a book's file, as its record has it.
    pub fn file(&self, id: i64, format: &str) -> String {
        let name: String = self.open().query_row("SELECT name FROM data WHERE book = ? AND format = ?", params![id, format], |row| row.get(0)).unwrap();
        format!("{}/{name}.{format}", self.folder(id))
    }

    pub fn place(&self, path: &str) -> PathBuf {
        self.root().join(path)
    }

    pub fn write(&self, path: &str, text: &str) {
        let path = self.place(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// An EPUB of its own text: `word` is what it says.
    pub fn epub(&self, path: &str, title: &str, author: &str, word: &str) {
        self.write(path, "");
        books::epub(&self.place(path), title, author, &words(word));
    }

    pub fn fb2(&self, path: &str, title: &str, author: &str, word: &str) {
        self.write(path, &books::fb2(title, author, &words(word)));
    }

    pub fn copy(&self, from: &str, to: &str) {
        self.write(to, "");
        std::fs::copy(self.place(from), self.place(to)).unwrap();
    }

    pub fn rename(&self, from: &str, to: &str) {
        std::fs::create_dir_all(self.place(to).parent().unwrap()).unwrap();
        std::fs::rename(self.place(from), self.place(to)).unwrap();
    }

    /// The contents and the time of everything in it, by its path.
    pub fn state(&self) -> State {
        let (mut all, mut waiting) = (BTreeMap::new(), vec![self.root().to_path_buf()]);
        while let Some(path) = waiting.pop() {
            let meta = path.metadata().unwrap();
            let name = path.strip_prefix(self.root()).unwrap().to_string_lossy().replace('\\', "/");
            if meta.is_dir() {
                waiting.extend(std::fs::read_dir(&path).unwrap().map(|item| item.unwrap().path()));
                continue;
            }
            all.insert(name, (std::fs::read(&path).unwrap(), meta.modified().ok()));
        }
        all
    }

    pub fn remove(&self, path: &str) {
        std::fs::remove_file(self.place(path)).unwrap();
    }
}

/// Enough words to tell a book by.
fn words(word: &str) -> String {
    (1..60).map(|number| format!("{word} {number}")).collect::<Vec<_>>().join(", ")
}
