//! Snapshots: what a library was at a check, to tell later what has changed.
//! They are kept beside the settings, by the library's own id.

use super::check::{Checked, ReadFile};
use super::files::{key, name_of};
use super::report::{grouped, Finding, Group, Kind};
use crate::store;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const VERSION: u32 = 1;

/// A library at one moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    version: u32,
    /// The library's own id.
    library: String,
    /// In seconds since 1970. It names the snapshot among those of the library.
    pub taken: u64,
    books: Vec<Book>,
    files: Vec<File>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Book {
    uuid: String,
    title: String,
    authors: Vec<String>,
    /// When its record last changed.
    changed: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct File {
    path: String,
    size: u64,
    hash: String,
    /// The uuid of its book and its format there; a file in no record has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    book: Option<(String, String)>,
}

/// A snapshot of which the books and the files are only counted.
#[derive(Deserialize)]
struct Head {
    version: u32,
    taken: u64,
    books: Vec<IgnoredAny>,
    files: Vec<IgnoredAny>,
}

/// A snapshot as the lists show it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Kept {
    pub taken: u64,
    pub books: usize,
    pub files: usize,
}

impl Snapshot {
    fn of(checked: &Checked, taken: u64) -> Self {
        let records = &checked.records;
        let book = |book: &super::Book| Book {
            uuid: book.uuid.clone(),
            title: book.title.clone(),
            authors: book.authors.clone(),
            changed: book.changed.clone(),
        };
        let file = |file: &ReadFile| File { path: file.path.clone(), size: file.size, hash: file.hash.clone(), book: checked.place(file) };
        Snapshot {
            version: VERSION,
            library: records.library.clone(),
            taken,
            books: records.books.iter().map(book).collect(),
            files: checked.files.iter().map(file).collect(),
        }
    }

    pub fn kept(&self) -> Kept {
        Kept { taken: self.taken, books: self.books.len(), files: self.files.len() }
    }
}

/// The folder with the snapshots of every library.
#[derive(Debug)]
pub struct Snapshots(PathBuf);

impl Snapshots {
    /// Those that go with the settings file `state`.
    pub fn beside(state: &Path) -> Self {
        Snapshots(store::snapshots_folder(state))
    }

    /// Where those of a library are. Its id is from a database that anyone may
    /// have made, and has to be the name of a folder here.
    fn folder(&self, library: &str) -> Option<PathBuf> {
        let is_name = !library.is_empty() && library.chars().all(|one| one.is_ascii_alphanumeric() || one == '-');
        is_name.then(|| self.0.join(library.to_lowercase()))
    }

    /// Those of a library, the oldest first. One that can't be read is left out.
    pub fn of(&self, library: &str) -> Vec<Snapshot> {
        let mut all: Vec<Snapshot> = self.read(library);
        all.retain(|one| one.version == VERSION);
        all.sort_by_key(|one| one.taken);
        all
    }

    /// The same as the lists show them, without all that is in them.
    pub fn kept(&self, library: &str) -> Vec<Kept> {
        let all = self.read::<Head>(library).into_iter().filter(|one| one.version == VERSION);
        let mut all: Vec<_> = all.map(|one| Kept { taken: one.taken, books: one.books.len(), files: one.files.len() }).collect();
        all.sort_by_key(|one| one.taken);
        all
    }

    fn read<T: DeserializeOwned>(&self, library: &str) -> Vec<T> {
        let Some(items) = self.folder(library).and_then(|folder| std::fs::read_dir(folder).ok()) else { return Vec::new() };
        let paths = items.filter_map(|item| Some(item.ok()?.path())).filter(|path| path.extension().is_some_and(|end| end == "json"));
        paths.filter_map(|path| serde_json::from_slice(&std::fs::read(path).ok()?).ok()).collect()
    }

    /// Keeps what the library is now. Only a check that ran to its end knows that.
    pub fn save(&self, checked: &Checked) -> Result<Kept, String> {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        self.save_at(checked, since)
    }

    fn save_at(&self, checked: &Checked, taken: u64) -> Result<Kept, String> {
        if !checked.report.is_whole() {
            return Err("only a check that ran to its end can be kept as a snapshot".into());
        }
        let folder = self.folder(checked.library()).ok_or("the library has no id to keep a snapshot by")?;
        std::fs::create_dir_all(&folder).map_err(|e| store::failed(&folder, e))?;
        let (taken, path) = (taken..).map(|taken| (taken, folder.join(format!("{taken}.json")))).find(|(_, path)| !path.exists()).expect("there is a free second");
        let snapshot = Snapshot::of(checked, taken);
        let bytes = serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?;
        store::write_atomically(&path, &bytes).map_err(|e| store::failed(&path, e))?;
        Ok(snapshot.kept())
    }

    /// Deletes one of a library's snapshots.
    pub fn delete(&self, library: &str, taken: u64) -> Result<(), String> {
        let folder = self.folder(library).ok_or("the snapshot is gone")?;
        let path = folder.join(format!("{taken}.json"));
        std::fs::remove_file(&path).map_err(|e| store::failed(&path, e))?;
        // The folder goes with the last one; until then this fails.
        let _ = std::fs::remove_dir(folder);
        Ok(())
    }
}

impl Checked {
    /// The uuid of the file's book, and its format there.
    fn place(&self, file: &ReadFile) -> Option<(String, String)> {
        let (book, format) = file.book?;
        let book = &self.records.books[book];
        Some((book.uuid.clone(), book.formats[format].name.clone()))
    }

    /// What has changed since the snapshot taken at `since`, with those before it
    /// for what was here once. Nothing when the check didn't run to its end: what
    /// it didn't read would look lost. `zone` is how many minutes the user's clock
    /// is ahead of UTC, for the days.
    pub fn since(&self, snapshots: &[Snapshot], since: u64, zone: i64) -> Vec<Group> {
        let day = |taken: u64| day(taken.saturating_add_signed(zone * 60));
        let Some(at) = snapshots.iter().position(|one| one.taken == since) else { return Vec::new() };
        if !self.report.is_whole() {
            return Vec::new();
        }
        let (then, earlier) = (&snapshots[at], &snapshots[..at]);
        let here: HashSet<&str> = self.files.iter().map(|file| file.hash.as_str()).collect();
        let now: HashMap<_, _> = self.files.iter().map(|file| (key(&file.path), file)).collect();
        let placed: HashMap<_, _> = self.files.iter().filter_map(|file| Some((self.place(file)?, file))).collect();
        let titles: HashMap<_, _> = then.books.iter().map(|book| (book.uuid.as_str(), book)).collect();
        // When each of the contents was last in an earlier snapshot.
        let once: HashMap<_, _> = earlier.iter().flat_map(|one| one.files.iter().map(|old| (old.hash.as_str(), one.taken))).collect();
        let mut found = Vec::new();
        // Those of the library now that stand for one of the snapshot.
        let mut told = HashSet::new();

        let before: HashSet<&str> = then.files.iter().map(|old| old.hash.as_str()).collect();
        for old in &then.files {
            let at_path = now.get(&key(&old.path)).copied();
            // Its contents may be here twice, and one of the two be another now. But
            // two files that only changed places are what they were.
            let is_new = at_path.is_some_and(|file| !before.contains(file.hash.as_str()));
            if here.contains(old.hash.as_str()) && !is_new {
                continue;
            }
            if at_path.is_none() && self.closed.contains(&key(&old.path)) {
                // It is there and can't be read: that is said already.
                continue;
            }
            // Calibre moves a file when it writes a new title into it.
            let found_now = at_path.or_else(|| placed.get(old.book.as_ref()?).copied());
            if let Some(file) = found_now {
                told.insert(file.path.as_str());
                let text = self.change(old, file, &titles, once.get(file.hash.as_str()).map(|taken| day(*taken)));
                found.push((Kind::Changed, Finding { name: name_of(&file.path).into(), path: file.path.clone(), text }));
            } else {
                let size = size(old.size);
                let book = old.book.as_ref().and_then(|(uuid, _)| titles.get(uuid.as_str()));
                let text = book.map_or_else(|| size.clone(), |book| format!("{}, {size}", book.title));
                found.push((Kind::Gone, Finding { name: name_of(&old.path).into(), path: old.path.clone(), text }));
            }
        }

        for file in self.files.iter().filter(|file| !before.contains(file.hash.as_str()) && !told.contains(file.path.as_str())) {
            let (kind, text) = match once.get(file.hash.as_str()) {
                Some(taken) => (Kind::Back, format!("Was here on {}", day(*taken))),
                None => (Kind::New, size(file.size)),
            };
            found.push((kind, Finding { name: name_of(&file.path).into(), path: file.path.clone(), text }));
        }
        grouped(found)
    }

    /// How a file that has other contents now differs from what it was.
    fn change(&self, old: &File, file: &ReadFile, then: &HashMap<&str, &Book>, once: Option<String>) -> String {
        let record = file.book.and_then(|(book, _)| {
            let book = &self.records.books[book];
            Some(then.get(book.uuid.as_str())?.changed != book.changed)
        });
        let mut text = match record {
            Some(true) => "The file and its record",
            Some(false) => "The file, not its record",
            None => "The file",
        }
        .to_string();
        if let Some(day) = once {
            text.push_str(&format!("; as it was on {day}"));
        }
        if key(&old.path) != key(&file.path) {
            text.push_str(&format!("; it was at {}", old.path));
        }
        text
    }
}

/// `1.2 MB`.
fn size(bytes: u64) -> String {
    let (mut size, mut unit) = (bytes as f64, "bytes");
    for next in ["KB", "MB", "GB"] {
        if size < 1024.0 {
            break;
        }
        (size, unit) = (size / 1024.0, next);
    }
    if unit == "bytes" { format!("{bytes} bytes") } else { format!("{size:.1} {unit}") }
}

/// The day of a moment, as `20 September 2026`.
fn day(taken: u64) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    // The days since 1 March of year 0, by eras of 400 years: a leap day is then a year's last.
    let days = (taken / 86_400) as i64 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (date, month) = (day - (153 * month + 2) / 5 + 1, (month + 2) % 12);
    format!("{date} {} {}", MONTHS[month as usize], era * 400 + year + i64::from(month < 2))
}

#[cfg(test)]
mod tests {
    use super::super::check::{check, Job};
    use super::super::sample::Sample;
    use super::*;
    use tempfile::{tempdir, TempDir};

    /// A library, and the snapshots made of it.
    struct Shelf(Sample, Snapshots, TempDir);

    impl Shelf {
        fn new() -> Self {
            let dir = tempdir().unwrap();
            Shelf(Sample::whole(), Snapshots::beside(&dir.path().join("mediadesk.json")), dir)
        }

        fn check(&self) -> Checked {
            check(self.0.root(), &Job::default()).unwrap()
        }

        fn keep(&self, taken: u64) {
            self.1.save_at(&self.check(), taken).unwrap();
        }

        /// What has changed since the snapshot, each as `kind name: text`.
        fn since(&self, taken: u64) -> Vec<String> {
            let groups = self.check().since(&self.1.of(Sample::ID), taken, 0);
            groups.iter().flat_map(|group| group.findings.iter().map(|one| format!("{:?} {}: {}", group.kind, one.name, one.text))).collect()
        }
    }

    const DAY: u64 = 86_400;

    #[test]
    fn keeps_and_deletes_snapshots() {
        let kept = Shelf::new();
        assert_eq!(kept.1.of(Sample::ID), []);
        for taken in [200, 100, 200] {
            kept.keep(taken);
        }
        let all = kept.1.of(Sample::ID);
        assert_eq!(all.iter().map(|one| one.taken).collect::<Vec<_>>(), [100, 200, 201]);
        assert_eq!(all[0].kept(), super::Kept { taken: 100, books: 3, files: 4 });
        assert_eq!(kept.1.kept(Sample::ID), all.iter().map(Snapshot::kept).collect::<Vec<_>>());
        assert!(kept.2.path().join("mediadesk-snapshots").join(Sample::ID).join("100.json").exists());
        for taken in [100, 200, 201] {
            kept.1.delete(Sample::ID, taken).unwrap();
        }
        assert!(kept.1.delete(Sample::ID, 100).is_err());
        assert!(!kept.2.path().join("mediadesk-snapshots").join(Sample::ID).exists());
        // The id is a name, and no way to another folder.
        assert!(kept.1.of("../..").is_empty() && kept.1.delete("..", 1).is_err() && kept.1.folder("").is_none());
    }

    #[test]
    fn a_check_that_was_stopped_is_no_snapshot() {
        let kept = Shelf::new();
        kept.keep(DAY);
        let job = Job::default();
        job.stop();
        let checked = check(kept.0.root(), &job).unwrap();
        assert!(kept.1.save(&checked).is_err());
        assert_eq!(checked.since(&kept.1.of(Sample::ID), DAY, 0), []);
    }

    #[test]
    fn a_file_that_only_moved_has_not_changed() {
        let kept = Shelf::new();
        kept.keep(DAY);
        assert_eq!(kept.since(DAY), Vec::<String>::new());
        let library = &kept.0;
        let (folder, file) = (library.folder(3), library.file(3, "pdf"));
        library.rename(&file, &format!("{folder}/Old Maps.pdf"));
        library.open().execute("UPDATE data SET name = 'Old Maps' WHERE book = 3", []).unwrap();
        assert_eq!(kept.since(DAY), Vec::<String>::new());
    }

    #[test]
    fn tells_what_changed() {
        let kept = Shelf::new();
        kept.keep(DAY);
        let library = &kept.0;
        library.write(&library.file(3, "pdf"), "other contents");
        library.write(&library.file(1, "mobi"), "other contents, by Calibre");
        library.open().execute("UPDATE books SET last_modified = 'now' WHERE id = 1", []).unwrap();
        library.remove(&library.file(2, "fb2"));
        library.write("loose.txt", "new");
        assert_eq!(
            kept.since(DAY),
            [
                "Gone Степова зоря - Олена Вигадана.fb2: Степова зоря, 1.0 KB",
                "Changed Old Maps - J. Doe.pdf: The file, not its record",
                "Changed River Stones - Marko Made-Up.mobi: The file and its record",
                "New loose.txt: 3 bytes",
            ]
        );
    }

    #[test]
    fn a_change_is_told_also_when_the_old_contents_are_elsewhere() {
        let kept = Shelf::new();
        kept.keep(DAY);
        let library = &kept.0;
        let pdf = library.file(3, "pdf");
        library.copy(&pdf, "copy.pdf");
        library.write(&pdf, "overwritten");
        assert_eq!(kept.since(DAY), ["Changed Old Maps - J. Doe.pdf: The file, not its record"]);
    }

    #[test]
    fn a_book_that_got_another_title_and_other_tags_is_not_gone() {
        let kept = Shelf::new();
        kept.keep(DAY);
        let library = &kept.0;
        let old = library.file(3, "pdf");
        library.open().execute_batch("UPDATE books SET path = 'J. Doe/Maps (3)', last_modified = 'now' WHERE id = 3").unwrap();
        library.rename(&old, &library.file(3, "pdf"));
        library.write(&library.file(3, "pdf"), "with other tags");
        assert_eq!(
            kept.since(DAY),
            ["Changed Old Maps - J. Doe.pdf: The file and its record; it was at J. Doe/Old Maps (3)/Old Maps - J. Doe.pdf"]
        );
    }

    #[test]
    fn tells_what_came_back() {
        let kept = Shelf::new();
        let library = &kept.0;
        let (pdf, mobi) = (library.file(3, "pdf"), library.file(1, "mobi"));
        kept.keep(DAY);
        library.rename(&pdf, "aside");
        library.write(&mobi, "newer");
        // Nothing of it is in the library: a file it doesn't know would be one of the snapshot.
        let aside = std::fs::read_to_string(library.place("aside")).unwrap();
        library.remove("aside");
        kept.keep(DAY * 31);
        library.write(&pdf, &aside);
        library.write(&mobi, "a made-up MOBI");
        assert_eq!(
            kept.since(DAY * 31),
            [
                "Back Old Maps - J. Doe.pdf: Was here on 2 January 1970",
                "Changed River Stones - Marko Made-Up.mobi: The file, not its record; as it was on 2 January 1970",
            ]
        );
        // Against the first one nothing is different.
        assert_eq!(kept.since(DAY), Vec::<String>::new());
        assert_eq!(kept.since(5), Vec::<String>::new());
    }

    #[test]
    fn says_a_day_and_a_size() {
        for (seconds, text) in [(0, "1 January 1970"), (951_782_400, "29 February 2000"), (1_798_761_599, "31 December 2026"), (1_798_761_600, "1 January 2027")] {
            assert_eq!(day(seconds), text);
        }
        assert_eq!([size(5), size(1536), size(3 << 30)], ["5 bytes", "1.5 KB", "3.0 GB"]);
    }
}
