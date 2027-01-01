//! The check of a library: its records against its folder, and every book read.

use super::files::{self, below, folder_of, key, name_of, nature, Disk, Nature, OnDisk};
use super::records::{self, Book, Records, DATABASE};
use super::report::{grouped, Finding, Kind, Report};
use crate::books::{self, BookTags, CheckBooks};
use crate::checks::{Check, Weight};
use crate::library::is_network;
use crate::media::FileKind;
use crate::tools::stamp;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tempfile::TempDir;

/// How much of a file is read at once.
const CHUNK: usize = 1024 * 1024;
/// How many things wrong with one book are named.
const NAMED: usize = 3;

/// How far a check is.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// The books and their files in the records, once they are read.
    pub records: Option<(usize, usize)>,
    /// The files and folders in the library, once they are listed.
    pub disk: Option<(usize, usize)>,
    /// The file that is being read.
    pub reading: String,
    pub read: usize,
    /// How many files are to be read.
    pub files: usize,
    pub bytes: u64,
    pub all_bytes: u64,
    /// All are read, and the library is compared.
    pub comparing: bool,
}

/// A check that runs: how far it is, and the way to stop it.
#[derive(Debug, Default)]
pub struct Job {
    progress: Mutex<Progress>,
    stopped: AtomicBool,
}

impl Job {
    pub fn progress(&self) -> Progress {
        self.progress.lock().unwrap().clone()
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    fn tell(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.progress.lock().unwrap());
    }
}

/// A file of the library that was read to its end.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ReadFile {
    pub path: String,
    pub size: u64,
    /// SHA-256, in hexadecimal.
    pub hash: String,
    /// The place of its book in the records.
    pub book: Option<usize>,
    /// Its format, as the records name it.
    pub format: Option<String>,
}

/// A library as a check found it.
#[derive(Debug)]
pub struct Checked {
    pub report: Report,
    pub(super) records: Records,
    pub(super) files: Vec<ReadFile>,
    /// Every path that had a file, also one that couldn't be read.
    pub(super) here: HashSet<String>,
}

impl Checked {
    /// The library's own id; empty when it has none.
    pub fn library(&self) -> &str {
        &self.records.library
    }
}

/// Compares the library at `root` with its records, and reads every book.
/// Blocks for as long as that takes, and changes nothing. What was found by then
/// is given when it is stopped or the library goes out of reach.
pub fn check(root: &Path, job: &Job) -> Result<Checked, String> {
    let database = root.join(DATABASE);
    let before = stamp(&database).ok();
    let records = records::read(root)?;
    let count = records.books.iter().map(|book| book.formats.len()).sum();
    job.tell(|now| now.records = Some((records.books.len(), count)));
    let disk = files::walk(root, &|| !job.is_stopped()).map_err(|e| format!("{} can’t be read: {e}", root.display()))?;
    job.tell(|now| now.disk = Some((disk.files.len(), disk.folders.len())));

    let mut look = Look::new(root, records, job);
    // A list that was cut short would make everything after it look lost.
    if !job.is_stopped() {
        look.compare(&disk);
        if !look.is_in_reach() {
            // Nothing of it can be told from what is missing.
            return Err(look.broken_off.unwrap_or_default());
        }
        look.read_all();
        job.tell(|now| now.comparing = true);
        look.look_again(before);
    }
    Ok(look.finish(before != stamp(&database).ok()))
}

/// A file to read.
struct ToRead {
    path: String,
    size: u64,
    book: Option<(usize, usize)>,
}

/// What a file turned out to be.
#[derive(Default)]
struct Seen {
    /// What is wrong with it.
    wrong: Vec<String>,
    tags: Option<BookTags>,
    /// The hash of its text alone.
    text: Option<String>,
}

struct Look<'a> {
    root: &'a Path,
    records: Records,
    job: &'a Job,
    to_read: Vec<ToRead>,
    /// The book and the format of each file that isn't there.
    missing: Vec<(usize, usize)>,
    found: Vec<(Kind, Finding)>,
    /// Those that were read, with what came of it.
    read: Vec<(ReadFile, Seen)>,
    /// Files that couldn't be read.
    closed: Vec<(ToRead, String)>,
    broken_off: Option<String>,
}

impl<'a> Look<'a> {
    fn new(root: &'a Path, records: Records, job: &'a Job) -> Self {
        Look {
            root,
            records,
            job,
            to_read: Vec::new(),
            missing: Vec::new(),
            found: Vec::new(),
            read: Vec::new(),
            closed: Vec::new(),
            broken_off: None,
        }
    }

    /// Whether the library still answers; if not, the check can't go on.
    fn is_in_reach(&mut self) -> bool {
        let lost = File::open(self.root.join(DATABASE)).err();
        self.broken_off = lost.map(|e| format!("The library can’t be reached any more: {e}"));
        self.broken_off.is_none()
    }

    /// What is wrong without a look into the files.
    fn compare(&mut self, disk: &Disk) {
        let on_disk: HashMap<_, _> = disk.files.iter().map(|file| (key(&file.path), file)).collect();
        let mut unlisted = Vec::new();
        for (book, record) in self.records.books.iter().enumerate() {
            for (format, one) in record.formats.iter().enumerate() {
                match on_disk.get(&key(&one.path)) {
                    Some(file) => self.to_read.push(ToRead { path: file.path.clone(), size: file.size, book: Some((book, format)) }),
                    None => unlisted.push((book, format)),
                }
            }
        }
        for file in unlisted {
            self.look_for(file);
        }
        for (folder, why) in &disk.closed {
            self.found.push((Kind::Damaged, finding(name_of(folder), folder, format!("The folder can’t be read: {why}"))));
        }
        let named = named(&self.records);
        // The folders above something that isn't only a cover.
        let mut used = HashSet::new();
        let mut covers: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for file in &disk.files {
            let is_named = named.contains(&key(&file.path));
            let nature = if is_named { Nature::Book } else { nature(file) };
            let (name, folder) = (name_of(&file.path), folder_of(&file.path));
            match nature {
                Nature::Side => covers.entry(folder).or_default().push(name),
                _ => used.extend(above(&file.path)),
            }
            match nature {
                Nature::Trace(what) => self.found.push((Kind::Traces, finding(name, &file.path, what))),
                Nature::Book if !is_named => {
                    let OnDisk { path, size } = file.clone();
                    self.to_read.push(ToRead { path, size, book: None });
                }
                _ => {}
            }
        }
        // Nobody knows what is in these.
        let unseen = disk.skipped.iter().chain(disk.closed.iter().map(|(folder, _)| folder));
        used.extend(unseen.flat_map(|folder| above(folder)));
        for book in self.records.books.iter().filter(|book| !book.folder.is_empty()) {
            let folder = key(&book.folder);
            used.extend(above(&folder));
            used.insert(folder);
        }
        let is_empty = |folder: &str| !used.contains(&key(folder));
        // Of folders in each other only the outer one is told of.
        for folder in disk.folders.iter().filter(|one| is_empty(one) && (folder_of(one).is_empty() || !is_empty(folder_of(one)))) {
            let inside = covers.iter().filter(|(one, _)| is_within(one, folder)).flat_map(|(_, names)| names.iter().copied());
            let inside: HashSet<_> = inside.collect();
            let mut inside: Vec<_> = inside.into_iter().collect();
            inside.sort_unstable();
            let text = if inside.is_empty() { "Nothing is in it".into() } else { format!("Only {}", inside.join(", ")) };
            self.found.push((Kind::Empty, finding(name_of(folder), folder, text)));
        }
        // Next to each other on the disk, and in the order the page names them.
        self.to_read.sort_by_key(|file| key(&file.path));
    }

    /// Looks for a file of the records that isn't in the list: it may be in a
    /// folder that is a link, or have come only now.
    fn look_for(&mut self, (book, format): (usize, usize)) {
        let path = self.records.books[book].formats[format].path.clone();
        match below(self.root, &path).map(|path| path.metadata()) {
            Some(Ok(meta)) if meta.is_file() => self.to_read.push(ToRead { path, size: meta.len(), book: Some((book, format)) }),
            Some(Err(e)) if !is_absence(&e) => self.closed.push((ToRead { path, size: 0, book: Some((book, format)) }, e.to_string())),
            _ => self.missing.push((book, format)),
        }
    }

    /// Reads every file, until the check is stopped or the library is gone.
    fn read_all(&mut self) {
        let all_bytes: u64 = self.to_read.iter().map(|file| file.size).sum();
        self.job.tell(|now| {
            now.files += self.to_read.len();
            now.all_bytes += all_bytes;
        });
        // The texts tell something only where a file is in no record.
        let texts = self.to_read.iter().any(|file| file.book.is_none() && is_text(&file.path));
        let reader = Reader::new(self.root, self.job, texts);
        for file in std::mem::take(&mut self.to_read) {
            if self.job.is_stopped() {
                break;
            }
            self.job.tell(|now| now.reading.clone_from(&file.path));
            match reader.read(&file) {
                Ok((size, hash, seen)) => {
                    let format = file.book.map(|(book, format)| self.records.books[book].formats[format].name.clone());
                    self.read.push((ReadFile { path: file.path, size, hash, book: file.book.map(|(book, _)| book), format }, seen));
                }
                Err(_) if self.job.is_stopped() => break,
                Err(why) => {
                    if !self.is_in_reach() {
                        break;
                    }
                    match (why.kind(), file.book) {
                        (io::ErrorKind::NotFound, Some(book)) => self.missing.push(book),
                        (io::ErrorKind::NotFound, None) => {}
                        _ => self.closed.push((file, why.to_string())),
                    }
                }
            }
            self.job.tell(|now| now.read += 1);
        }
    }

    /// Leaves out what is no longer so: Calibre or a syncing program may have
    /// been at work meanwhile.
    fn look_again(&mut self, before: Option<(u64, u64)>) {
        if self.broken_off.is_some() || self.job.is_stopped() {
            return;
        }
        for file in std::mem::take(&mut self.missing) {
            self.look_for(file);
        }
        if !self.to_read.is_empty() {
            self.read_all();
        }
        let root = self.root;
        let unknown = self.read.iter().filter(|(file, _)| file.book.is_none()).map(|(file, _)| &file.path);
        let paths = self.found.iter().map(|(_, one)| &one.path).chain(unknown);
        let is_gone = |path: &&String| below(root, path).is_none_or(|path| path.symlink_metadata().is_err_and(|e| is_absence(&e)));
        let gone: HashSet<String> = paths.filter(is_gone).cloned().collect();
        // Out of reach everything looks gone.
        if self.broken_off.is_some() || !self.is_in_reach() {
            return;
        }
        self.found.retain(|(_, one)| !gone.contains(&one.path));
        self.read.retain(|(file, _)| file.book.is_some() || !gone.contains(&file.path));
        if stamp(&root.join(DATABASE)).ok() == before {
            return;
        }
        let Ok(now) = records::read(root) else { return };
        let named = named(&now);
        let folders: HashSet<_> = now.books.iter().map(|book| key(&book.folder)).collect();
        self.missing.retain(|&(book, format)| named.contains(&key(&self.records.books[book].formats[format].path)));
        self.read.retain(|(file, _)| file.book.is_some() || !named.contains(&key(&file.path)));
        self.found.retain(|(kind, one)| !named.contains(&key(&one.path)) && !(*kind == Kind::Empty && folders.iter().any(|folder| is_within(folder, &key(&one.path)))));
    }

    fn finish(mut self, changed: bool) -> Checked {
        let stopped = self.job.is_stopped() && self.broken_off.is_none();
        let is_whole = !stopped && self.broken_off.is_none();
        let mut found = std::mem::take(&mut self.found);
        found.extend(self.missing_books());
        found.extend(self.damaged());
        found.extend(self.unknown(is_whole));
        found.extend(self.same());
        found.extend(self.named_otherwise());
        let here = self.read.iter().map(|(file, _)| key(&file.path)).chain(self.closed.iter().map(|(file, _)| key(&file.path))).collect();
        let Look { records, read, broken_off, .. } = self;
        let report = Report {
            books: records.books.len(),
            files: read.len(),
            damage: records.damage.clone(),
            changed,
            stopped,
            broken_off,
            groups: grouped(found),
        };
        Checked { report, records, files: read.into_iter().map(|(file, _)| file).collect(), here }
    }

    /// One finding for each book: it says which of its formats are left.
    fn missing_books(&self) -> Vec<(Kind, Finding)> {
        let mut books = BTreeMap::<usize, Vec<usize>>::new();
        for &(book, format) in &self.missing {
            books.entry(book).or_default().push(format);
        }
        let tell = |(at, gone): (usize, Vec<usize>)| {
            let book = &self.records.books[at];
            let names = |is_gone: bool| {
                let formats = book.formats.iter().enumerate().filter(|(format, _)| gone.contains(format) == is_gone);
                formats.map(|(_, format)| format.name.as_str()).collect::<Vec<_>>()
            };
            let is = |names: &[&str]| format!("{} {}", names.join(", "), if names.len() == 1 { "is" } else { "are" });
            let (gone, left) = (names(true), names(false));
            let no_folder = below(self.root, &book.folder).is_none_or(|folder| !folder.exists());
            let text = match left.as_slice() {
                [] if no_folder => format!("The whole folder is missing, with {}", gone.join(", ")),
                [] => format!("{} missing", is(&gone)),
                left => format!("{} missing, {} there", is(&gone), is(left)),
            };
            let path = if no_folder { &book.folder } else { &book.formats[first_of(book, &gone)].path };
            (Kind::Missing, finding(&book.title, path, text))
        };
        books.into_iter().map(tell).collect()
    }

    fn damaged(&self) -> Vec<(Kind, Finding)> {
        let in_books = self.read.iter().filter(|(file, _)| file.book.is_some());
        let empty = |(file, _): &&(ReadFile, Seen)| file.size == 0;
        let mut found: Vec<_> = in_books.clone().filter(empty).map(|(file, _)| (file.path.as_str(), "The file is empty".to_string())).collect();
        found.extend(in_books.filter(|(file, seen)| file.size > 0 && !seen.wrong.is_empty()).map(|(file, seen)| (file.path.as_str(), seen.what())));
        found.extend(self.closed.iter().map(|(file, why)| (file.path.as_str(), format!("It can’t be read: {why}"))));
        found.into_iter().map(|(path, text)| (Kind::Damaged, finding(name_of(path), path, text))).collect()
    }

    /// The files that no record names, with whether their books have them anyway.
    fn unknown(&self, is_whole: bool) -> Vec<(Kind, Finding)> {
        let (known, unknown): (Vec<_>, Vec<_>) = self.read.iter().partition(|(file, _)| file.book.is_some());
        let mut hashes = HashMap::new();
        let mut texts = HashMap::new();
        for (file, seen) in known {
            hashes.entry(&file.hash).or_insert(file);
            if let Some(text) = &seen.text {
                texts.entry(text).or_insert(file);
            }
        }
        let mut others = HashMap::<_, Vec<_>>::new();
        for (file, _) in &unknown {
            others.entry(&file.hash).or_default().push(&file.path);
        }
        let tell = |(file, seen): &(ReadFile, Seen)| {
            let other = || others[&file.hash].iter().find(|path| **path != &file.path);
            let text = if let Some(same) = hashes.get(&file.hash) {
                format!("The same file as {}", name_of(&same.path))
            } else if let Some(same) = seen.text.as_ref().and_then(|text| texts.get(text)) {
                format!("The same text as {}", name_of(&same.path))
            } else if !is_whole {
                "Not compared with all the books".into()
            } else if let Some(other) = other() {
                format!("In no book; the same file is at {other}")
            } else {
                "The only copy here".into()
            };
            let text = if seen.wrong.is_empty() { text } else { format!("{text}. It is damaged: {}", seen.what()) };
            (Kind::Unknown, finding(name_of(&file.path), &file.path, text))
        };
        unknown.iter().copied().map(tell).collect()
    }

    /// The files that more than one book has.
    fn same(&self) -> Vec<(Kind, Finding)> {
        let mut books = BTreeMap::<&str, BTreeMap<usize, &ReadFile>>::new();
        for (file, _) in self.read.iter().filter(|(file, _)| file.size > 0) {
            if let Some(book) = file.book {
                books.entry(&file.hash).or_default().entry(book).or_insert(file);
            }
        }
        let tell = |books: BTreeMap<usize, &ReadFile>| {
            let title = |book: &usize| self.records.books[*book].title.as_str();
            let (first, file) = books.first_key_value()?;
            let others: Vec<_> = books.keys().skip(1).map(|book| format!("{} ({})", title(book), folder_of(&books[book].path))).collect();
            (books.len() > 1).then(|| (Kind::Same, finding(title(first), &file.path, format!("Also in {}", others.join("; ")))))
        };
        books.into_values().filter_map(tell).collect()
    }

    fn named_otherwise(&self) -> Vec<(Kind, Finding)> {
        let tell = |(file, seen): &(ReadFile, Seen)| {
            let (book, tags) = (&self.records.books[file.book?], seen.tags.as_ref()?);
            // A file that says nothing doesn't say otherwise.
            let title = !tags.title.is_empty() && plain(&tags.title) != plain(&book.title);
            let authors = !tags.authors.is_empty() && people(&tags.authors) != people(&book.authors);
            let said: Vec<_> = [
                title.then(|| format!("the title “{}”", tags.title)),
                authors.then(|| format!("{} “{}”", if tags.authors.len() == 1 { "the author" } else { "the authors" }, tags.authors.join(", "))),
            ]
            .into_iter()
            .flatten()
            .collect();
            (!said.is_empty()).then(|| (Kind::Named, finding(&book.title, &file.path, format!("In the file: {}", said.join(" and ")))))
        };
        self.read.iter().filter_map(tell).collect()
    }
}

impl Seen {
    /// What is wrong, in words.
    fn what(&self) -> String {
        let mut text = self.wrong.iter().take(NAMED).map(String::as_str).collect::<Vec<_>>().join("; ");
        if self.wrong.len() > NAMED {
            text.push_str(&format!("; and {} more", self.wrong.len() - NAMED));
        }
        text
    }
}

/// Reads files for the check.
struct Reader<'a> {
    root: &'a Path,
    job: &'a Job,
    /// The texts of the books are wanted too.
    texts: bool,
    /// Where a book from the network is put to be looked into: its parts are
    /// then read from here, and not over the network for a second time.
    near: Option<TempDir>,
}

impl<'a> Reader<'a> {
    fn new(root: &'a Path, job: &'a Job, texts: bool) -> Self {
        let near = is_network(root).then(tempfile::tempdir).and_then(Result::ok);
        Reader { root, job, texts, near }
    }

    /// The size and the hash of the file, and what is in it if that can be told.
    fn read(&self, file: &ToRead) -> io::Result<(u64, String, Seen)> {
        let path = below(self.root, &file.path).ok_or(io::ErrorKind::NotFound)?;
        let is_text = is_text(&file.path);
        let near = self.near.as_ref().filter(|_| is_text).map(|folder| folder.path().join("book"));
        let (size, hash, is_near) = self.hash(&path, near.as_deref())?;
        let seen = if is_text && size > 0 { self.look_into(near.filter(|_| is_near).unwrap_or(path), &file.path) } else { Seen::default() };
        Ok((size, hash, seen))
    }

    /// Reads the whole file. A copy goes to `near`, and the answer says whether it
    /// is there: without room for it the book is looked into where it is.
    fn hash(&self, path: &Path, near: Option<&Path>) -> io::Result<(u64, String, bool)> {
        let mut file = File::open(path)?;
        let mut copy = near.and_then(|path| File::create(path).ok());
        let (mut hash, mut size, mut chunk) = (Sha256::new(), 0, vec![0; CHUNK]);
        loop {
            if self.job.is_stopped() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let count = file.read(&mut chunk)?;
            if count == 0 {
                break;
            }
            hash.update(&chunk[..count]);
            copy = copy.filter(|mut copy| copy.write_all(&chunk[..count]).is_ok());
            size += count as u64;
            self.job.tell(|now| now.bytes += count as u64);
        }
        Ok((size, hex(&hash.finalize()), copy.is_some()))
    }

    /// `name` tells the type of the book at `path`.
    fn look_into(&self, path: PathBuf, name: &str) -> Seen {
        let wrong = match CheckBooks.check(&path, name) {
            Ok(checked) => {
                let errors = checked.findings.into_iter().filter(|one| one.weight == Weight::Error);
                errors.map(|one| format!("{} ({})", one.text, one.place)).collect()
            }
            Err(why) => vec![format!("It can’t be read: {why}")],
        };
        let text = self.texts.then(|| books::letters(&path, name)).flatten().map(|text| hex(&Sha256::digest(text.as_bytes())));
        Seen { wrong, tags: books::read_as_named(&path, name).ok().map(|info| info.tags), text }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn finding(name: &str, path: &str, text: impl Into<String>) -> Finding {
    Finding { name: name.into(), path: path.into(), text: text.into() }
}

/// Whether it is a book that can be looked into.
fn is_text(path: &str) -> bool {
    FileKind::of(path) == FileKind::Book
}

/// The paths of the files that the records name.
fn named(records: &Records) -> HashSet<String> {
    records.books.iter().flat_map(|book| &book.formats).map(|format| key(&format.path)).collect()
}

/// The place of the first of the formats with these names.
fn first_of(book: &Book, names: &[&str]) -> usize {
    book.formats.iter().position(|format| names.contains(&format.name.as_str())).unwrap_or_default()
}

/// Whether the error says that nothing is there, and not that it can't be had.
fn is_absence(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

/// The folders the path is in, the library's own left out, all in small letters.
fn above(path: &str) -> impl Iterator<Item = String> {
    let path = key(path);
    let ends: Vec<_> = path.match_indices('/').map(|(at, _)| at).collect();
    ends.into_iter().map(move |end| path[..end].to_string())
}

/// Whether the path is the folder, or in it.
fn is_within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The letters and figures alone, in small letters.
fn plain(text: &str) -> String {
    text.chars().filter(|one| one.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The names of all the people, whatever the order of their parts and however
/// they are divided.
fn people(names: &[String]) -> String {
    let mut parts: Vec<_> = names.iter().flat_map(|name| name.split(|one: char| !one.is_alphanumeric())).map(plain).collect();
    parts.sort_unstable();
    parts.concat()
}

#[cfg(test)]
mod tests {
    use super::super::sample::Sample;
    use super::*;

    fn checked(library: &Sample) -> Checked {
        let checked = check(library.root(), &Job::default()).unwrap();
        assert!(checked.report.is_whole() && !checked.report.changed);
        checked
    }

    /// The findings of a group, each as `name: text`.
    fn found(report: &Report, kind: Kind) -> Vec<String> {
        let groups = report.groups.iter().filter(|group| group.kind == kind);
        groups.flat_map(|group| &group.findings).map(|one| format!("{}: {}", one.name, one.text)).collect()
    }

    /// The findings of the group, which has to be the only one.
    fn only(library: &Sample, kind: Kind) -> Vec<String> {
        let report = checked(library).report;
        let kinds: Vec<_> = report.groups.iter().map(|group| group.kind).collect();
        assert_eq!(kinds, [kind], "{report:#?}");
        found(&report, kind)
    }

    /// The hash and the time of everything in the library.
    fn state(library: &Sample) -> Vec<(PathBuf, String, Option<std::time::SystemTime>)> {
        let (mut all, mut waiting) = (Vec::new(), vec![library.root().to_path_buf()]);
        while let Some(path) = waiting.pop() {
            let meta = path.metadata().unwrap();
            let hash = if meta.is_dir() {
                waiting.extend(std::fs::read_dir(&path).unwrap().map(|item| item.unwrap().path()));
                String::new()
            } else {
                hex(&Sha256::digest(std::fs::read(&path).unwrap()))
            };
            all.push((path, hash, meta.modified().ok()));
        }
        all.sort();
        all
    }

    #[test]
    fn nothing_is_found_in_a_whole_library_and_nothing_is_changed() {
        let library = Sample::whole();
        // Also when SQLite would have something to finish in it.
        let db = library.open();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        db.execute("UPDATE books SET last_modified = 'later' WHERE id = 1", []).unwrap();
        let before = state(&library);
        let job = Job::default();
        let report = check(library.root(), &job).unwrap().report;
        assert_eq!(report, Report { books: 3, files: 4, damage: None, changed: false, stopped: false, broken_off: None, groups: vec![] });
        assert_eq!(state(&library), before);
        let progress = job.progress();
        assert_eq!((progress.records, progress.read, progress.files), (Some((3, 4)), 4, 4));
        assert_eq!(progress.bytes, progress.all_bytes);
    }

    #[test]
    fn a_library_with_everything_wrong_is_left_as_it_was() {
        let library = Sample::whole();
        library.remove(&library.file(1, "mobi"));
        library.write(&library.file(3, "pdf"), "");
        library.copy(&library.file(1, "epub"), "Nobody/Extra.epub");
        library.write("Nobody/Left (9)/cover.jpg", "a cover");
        library.write("Nobody/a.epub.part", "half");
        let before = state(&library);
        let report = checked(&library).report;
        let kinds: Vec<_> = report.groups.iter().map(|group| group.kind).collect();
        assert_eq!(kinds, [Kind::Missing, Kind::Damaged, Kind::Unknown, Kind::Empty, Kind::Traces]);
        assert_eq!(state(&library), before);
    }

    #[test]
    fn finds_the_books_without_a_file() {
        let library = Sample::whole();
        library.remove(&library.file(1, "mobi"));
        assert_eq!(only(&library, Kind::Missing), ["River Stones: MOBI is missing, EPUB is there"]);
        library.remove(&library.file(1, "epub"));
        assert_eq!(only(&library, Kind::Missing), ["River Stones: EPUB, MOBI are missing"]);
        std::fs::remove_dir_all(library.place(&library.folder(3))).unwrap();
        let report = checked(&library).report;
        assert_eq!(found(&report, Kind::Missing), ["Old Maps: The whole folder is missing, with PDF", "River Stones: EPUB, MOBI are missing"]);
        // What was the folder's is empty now.
        assert_eq!(found(&report, Kind::Empty), Vec::<String>::new());
    }

    #[test]
    fn the_number_of_a_folder_proves_nothing() {
        let library = Sample::whole();
        library.rename(&library.folder(3), "J. Doe/Another Name (3)");
        let report = checked(&library).report;
        assert_eq!(found(&report, Kind::Missing).len(), 1);
        assert_eq!(found(&report, Kind::Unknown), ["Old Maps - J. Doe.pdf: The only copy here"]);
    }

    #[test]
    fn letters_of_another_size_are_the_same_path() {
        let library = Sample::whole();
        let path = library.file(3, "pdf");
        library.rename(&path, &path.replace("Old Maps - J. Doe.pdf", "old maps - j. doe.PDF"));
        // Where the disk tells them apart, the file is looked for as it was listed.
        assert_eq!(checked(&library).report.groups, []);
    }

    #[test]
    fn finds_damaged_books() {
        let library = Sample::whole();
        library.write(&library.file(3, "pdf"), "");
        let path = library.place(&library.file(1, "epub"));
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
        let text = only(&library, Kind::Damaged);
        assert_eq!(text[0], "Old Maps - J. Doe.pdf: The file is empty");
        assert!(text[1].starts_with("River Stones - Marko Made-Up.epub: The file can’t be read ("), "{text:?}");
        assert_eq!(text.len(), 2);
    }

    #[test]
    fn what_a_book_only_lacks_is_not_damage() {
        let library = Sample::whole();
        let path = library.place(&library.file(2, "fb2"));
        let text = std::fs::read_to_string(&path).unwrap();
        // Check books warns of that, and a failed copy doesn't look like it.
        std::fs::write(&path, text.replace("<lang>uk</lang>", "")).unwrap();
        assert_eq!(checked(&library).report.groups, []);
    }

    #[test]
    fn says_what_the_files_in_no_record_are() {
        let library = Sample::whole();
        library.copy(&library.file(3, "pdf"), &format!("{}/copy.pdf", library.folder(2)));
        // The same words in another format and with another title.
        library.epub("Nobody/Steppe (77)/steppe.epub", "Steppe", "Nobody", "степ");
        library.epub("Nobody/Other (78)/other.epub", "Other", "Nobody", "other");
        library.copy("Nobody/Other (78)/other.epub", "Nobody/Other (79)/other too.epub");
        library.write("loose.txt", "at the top");
        library.write("Nobody/Other (78)/notes.xlsx", "not a book");
        assert_eq!(
            only(&library, Kind::Unknown),
            [
                "loose.txt: The only copy here",
                "other.epub: In no book; the same file is at Nobody/Other (79)/other too.epub",
                "other too.epub: In no book; the same file is at Nobody/Other (78)/other.epub",
                "steppe.epub: The same text as Степова зоря - Олена Вигадана.fb2",
                "copy.pdf: The same file as Old Maps - J. Doe.pdf",
            ]
        );
    }

    #[test]
    fn finds_folders_without_a_book() {
        let library = Sample::whole();
        std::fs::create_dir_all(library.place("J. Doe/Gone (40)")).unwrap();
        library.write("Nobody/Left (41)/cover.jpg", "a cover");
        library.write("Nobody/Left (41)/metadata.opf", "a record");
        library.write("Nobody/Left (42)/Thumbs.db", "Windows");
        // Not empty: the user has something there.
        library.write("Someone/Kept (43)/picture.png", "a picture");
        library.write("Someone/Kept (44)/data/picture.png", "a picture");
        assert_eq!(only(&library, Kind::Empty), ["Gone (40): Nothing is in it", "Nobody: Only cover.jpg, metadata.opf"]);
    }

    #[test]
    fn finds_what_syncing_left() {
        let library = Sample::whole();
        library.write("metadata.sync-conflict-20261208-101500-ABCDEFG.db", "another");
        let folder = library.folder(1);
        library.write(&format!("{folder}/.syncthing.River.epub.tmp"), "half");
        library.write(&format!("{folder}/empty.epub"), "");
        // In no group but this one.
        library.copy(&library.file(1, "epub"), &format!("{folder}/River.sync-conflict-20261208-101500-ABCDEFG.epub"));
        assert_eq!(only(&library, Kind::Traces).len(), 4);
    }

    #[test]
    fn finds_one_file_in_several_books() {
        let library = Sample::whole();
        library.record(4, "Old Maps, again", &["J. Doe"], &["PDF"]);
        library.copy(&library.file(3, "pdf"), &library.file(4, "pdf"));
        assert_eq!(only(&library, Kind::Same), ["Old Maps: Also in Old Maps, again (J. Doe/Old Maps, again (4))"]);
    }

    #[test]
    fn finds_another_title_or_author() {
        let library = Sample::whole();
        library.epub(&library.file(1, "epub"), "River Sand", "Marko Made-Up &amp; Jr. Sample", "river");
        library.fb2(&library.file(2, "fb2"), "СТЕПОВА  ЗОРЯ", "Unknown", "степ");
        assert_eq!(
            only(&library, Kind::Named),
            ["River Stones: In the file: the title “River Sand”", "Степова зоря: In the file: the author “Unknown”"]
        );
    }

    #[test]
    fn a_record_that_leads_out_of_the_library_is_not_followed() {
        let library = Sample::whole();
        library.record(5, "Out", &["Nobody"], &["TXT"]);
        library.open().execute("UPDATE books SET path = '../out' WHERE id = 5", []).unwrap();
        assert_eq!(only(&library, Kind::Missing), ["Out: The whole folder is missing, with TXT"]);
    }

    #[test]
    fn says_what_was_found_before_it_was_stopped() {
        let library = Sample::whole();
        library.remove(&library.file(1, "mobi"));
        library.write("loose.txt", "at the top");
        let job = Job::default();
        let records = records::read(library.root()).unwrap();
        let disk = files::walk(library.root(), &|| true).unwrap();
        let mut look = Look::new(library.root(), records, &job);
        look.compare(&disk);
        // As if only this one had been read by then.
        look.to_read.retain(|file| file.path == "loose.txt");
        look.read_all();
        job.stop();
        let report = look.finish(false).report;
        assert!(report.stopped && !report.is_whole());
        assert_eq!(found(&report, Kind::Missing).len(), 1);
        assert_eq!(found(&report, Kind::Unknown), ["loose.txt: Not compared with all the books"]);
        // Stopped before anything was known.
        assert_eq!(check(library.root(), &job).unwrap().report.groups, []);
    }

    #[test]
    fn leaves_out_what_has_been_put_right_meanwhile() {
        let library = Sample::whole();
        let pdf = library.file(3, "pdf");
        library.rename(&pdf, "aside");
        library.write("J. Doe/New (6)/New - J. Doe.pdf", "added while it was checked");
        let job = Job::default();
        let before = stamp(&library.place(DATABASE)).ok();
        let records = records::read(library.root()).unwrap();
        let mut look = Look::new(library.root(), records, &job);
        look.compare(&files::walk(library.root(), &|| true).unwrap());
        look.read_all();
        assert_eq!((look.missing.len(), look.read.iter().filter(|(file, _)| file.book.is_none()).count()), (1, 1));
        library.rename("aside", &pdf);
        library.record(6, "New", &["J. Doe"], &["PDF"]);
        let other = before.map(|(size, time)| (size, time + 1));
        look.look_again(other);
        assert_eq!(look.finish(true).report.groups, []);
    }

    #[test]
    fn reads_a_file_that_came_only_while_it_was_checked() {
        let library = Sample::whole();
        let pdf = library.file(3, "pdf");
        library.rename(&pdf, "aside");
        let job = Job::default();
        let mut look = Look::new(library.root(), records::read(library.root()).unwrap(), &job);
        look.compare(&files::walk(library.root(), &|| true).unwrap());
        look.read_all();
        library.rename("aside", &pdf);
        look.look_again(stamp(&library.place(DATABASE)).ok());
        let checked = look.finish(false);
        assert_eq!((checked.report.files, checked.report.groups), (4, vec![]));
    }

    #[test]
    fn says_which_folder_was_not_looked_into() {
        let library = Sample::whole();
        let mut disk = files::walk(library.root(), &|| true).unwrap();
        // As if one couldn't be listed, with a book that no record names.
        disk.closed.push(("Nobody/Closed (9)".into(), "no".into()));
        disk.folders.push("Nobody".into());
        disk.files.retain(|file| !file.path.starts_with("J. Doe/"));
        std::fs::create_dir_all(library.place("Nobody/Closed (9)")).unwrap();
        let job = Job::default();
        let mut look = Look::new(library.root(), records::read(library.root()).unwrap(), &job);
        look.compare(&disk);
        look.read_all();
        look.look_again(stamp(&library.place(DATABASE)).ok());
        let report = look.finish(false).report;
        assert_eq!(found(&report, Kind::Damaged), ["Closed (9): The folder can’t be read: no"]);
        // A book of the records is found by its name all the same.
        assert_eq!((report.files, report.groups.len()), (4, 1));
    }

    #[test]
    fn stops_when_the_library_is_gone() {
        let library = Sample::whole();
        let job = Job::default();
        let records = records::read(library.root()).unwrap();
        let mut look = Look::new(library.root(), records, &job);
        look.compare(&files::walk(library.root(), &|| true).unwrap());
        library.rename(DATABASE, "elsewhere");
        for (book, format) in [(1, "epub"), (1, "mobi"), (2, "fb2"), (3, "pdf")] {
            library.remove(&library_file(&library, book, format));
        }
        look.read_all();
        let report = look.finish(false).report;
        assert!(report.broken_off.is_some() && !report.is_whole() && !report.stopped);
        assert_eq!(report.groups, []);
    }

    /// The same as `Sample::file`, while the database is elsewhere.
    fn library_file(library: &Sample, book: i64, format: &str) -> String {
        library.rename("elsewhere", DATABASE);
        let path = library.file(book, format);
        library.rename(DATABASE, "elsewhere");
        path
    }
}
