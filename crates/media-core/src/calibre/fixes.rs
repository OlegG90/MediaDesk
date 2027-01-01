//! What is done about the findings of a check, for those the user ticked. Only
//! files are changed, never the database.

use super::check::{Checked, Job};
use super::files::{below, folder_of, has_no_book, key, COVER_FILE};
use super::records::{self, Book, Records, DATABASE};
use super::report::{grouped, Case, Finding, Fix, Kind, Stamp};
use crate::books::{self, BookEdit, GapKind, Mend};
use crate::carry::{change_after, TakeAway};
use crate::checks::{self, Remedy};
use crate::tools::stamp;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

/// What came of a fix.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fixed {
    pub kind: Kind,
    pub fix: Fix,
    /// How many were fixed.
    pub done: usize,
    /// Those that were left as they were, or failed.
    pub left: Vec<Left>,
    pub stopped: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Left {
    pub name: String,
    pub path: String,
    pub why: String,
}

/// The records as they are now, read again only when they have changed.
struct Now {
    was: Option<Stamp>,
    records: Records,
}

impl Checked {
    /// Fixes the findings of a group at these paths, one after the other, and
    /// looks at their files again. What a fix takes away goes to `bin`; without
    /// one it is gone for good. Blocks for as long as that takes.
    pub fn fix(&mut self, kind: Kind, fix: Fix, paths: &[String], job: &Job, bin: Option<TakeAway>) -> Result<Fixed, String> {
        if !self.report.is_sure() {
            return Err("only what a check to the end of a whole library has found can be fixed".into());
        }
        let paths: HashSet<_> = paths.iter().collect();
        let findings = self.report.groups.iter().filter(|group| group.kind == kind).flat_map(|group| group.findings());
        let chosen: Vec<Finding> = findings.filter(|one| one.case.fix() == Some(fix) && paths.contains(&one.path)).cloned().collect();
        let mut fixed = Fixed { kind, fix, done: 0, left: Vec::new(), stopped: false };
        job.tell(|now| now.files = chosen.len());
        // The files that are no longer what they were.
        let mut touched = HashSet::new();
        let mut now = Now { was: None, records: Records::default() };
        for finding in chosen {
            if job.is_stopped() {
                fixed.stopped = true;
                break;
            }
            job.tell(|now| now.reading.clone_from(&finding.path));
            match self.fix_one(&finding, fix, &mut now, bin) {
                Ok(()) => {
                    touched.insert(key(&finding.path));
                    fixed.done += 1;
                    match fix {
                        Fix::Delete => self.all.forget(&finding.path),
                        _ => self.all.read_again(&finding.path),
                    }
                }
                Err(why) => fixed.left.push(Left { name: finding.name, path: finding.path, why }),
            }
            job.tell(|now| now.read += 1);
        }
        self.all.look_at_traces(&job.again(), Some(&touched));
        self.report.files = self.files().count();
        self.report.groups = grouped(self.all.findings(true));
        Ok(fixed)
    }

    fn fix_one(&self, finding: &Finding, fix: Fix, now: &mut Now, bin: Option<TakeAway>) -> Result<(), String> {
        let root = &self.all.root;
        now.refresh(root)?;
        let path = below(root, &finding.path).ok_or("it isn’t in the library")?;
        if finding.case == Case::NoBook {
            return delete_folder(&path, &finding.path, &now.records, bin);
        }
        let as_it_was = |path: &Path, was: Option<Stamp>| was.is_some() && stamp(path).ok() == was;
        if !as_it_was(&path, finding.was) {
            return Err("it has changed since the check".into());
        }
        match fix {
            Fix::Delete => {
                if now.records.books.iter().flat_map(|book| &book.formats).any(|format| key(&format.path) == key(&finding.path)) {
                    return Err("Calibre has it among its books by now".into());
                }
                if let Some((twin, was)) = &finding.twin {
                    if !below(root, twin).is_some_and(|path| as_it_was(&path, Some(*was))) {
                        return Err(format!("the other one, {twin}, isn’t there as it was any more"));
                    }
                }
                take(&path, bin).map_err(|e| e.to_string())
            }
            Fix::Tags => {
                let book = self.record_of(finding, &now.records).ok_or("its record has changed since the check")?;
                let some = |text: &String| Some(text.clone()).filter(|text| !text.trim().is_empty());
                let authors = Some(book.authors.clone()).filter(|all| !all.is_empty());
                let edit = BookEdit { title: some(&book.title), authors, ..BookEdit::default() };
                let before = books::look(&path, &finding.path)?.checked.findings;
                let written = books::write_with(&path, edit, |work| {
                    let work = |part: &Path| {
                        work(part)?;
                        let after = books::look(part, &finding.path).map_err(io::Error::other)?.checked.findings;
                        nothing_new(&before, &after).map_err(io::Error::other)
                    };
                    change_after(&path, work, bin)
                })?;
                if written { Ok(()) } else { Err("there was nothing to write".into()) }
            }
            Fix::Repair | Fix::Cover | Fix::Gaps => self.mend(finding, fix, &path, bin),
        }
    }

    /// The book of the finding in the records now, if it says what it said then.
    fn record_of<'a>(&self, finding: &Finding, now: &'a Records) -> Option<&'a Book> {
        let has_file = |book: &&Book| book.formats.iter().any(|format| key(&format.path) == key(&finding.path));
        let then = self.all.records.books.iter().find(has_file)?;
        now.books.iter().find(has_file).filter(|book| (&book.uuid, &book.title, &book.authors) == (&then.uuid, &then.title, &then.authors))
    }

    fn mend(&self, finding: &Finding, fix: Fix, path: &Path, bin: Option<TakeAway>) -> Result<(), String> {
        let like = &finding.path;
        // One that Calibre has is put in, and not taken out.
        let cover = !self.all.has_cover(like);
        let how = match fix {
            Fix::Cover => {
                let cover = below(&self.all.root, folder_of(like)).ok_or("it isn’t in the library")?.join(COVER_FILE);
                Mend::Cover(std::fs::read(cover).map_err(|e| format!("{COVER_FILE}: {e}"))?)
            }
            Fix::Gaps => Mend::Gaps { cover },
            _ => Mend::Repair,
        };
        let before = books::look(path, like)?;
        if before.checked.protected {
            return Err("the book is protected, so it can’t be changed".into());
        }
        let work = |part: &Path| {
            books::mend(path, part, like, how)?;
            let after = books::look(part, like)?;
            let is_left = match fix {
                Fix::Cover => after.gaps.iter().any(|gap| gap.kind == GapKind::Cover),
                Fix::Gaps => after.gaps.iter().any(|gap| gap.kind.is_taken(cover)),
                _ => after.checked.findings.iter().any(|one| one.remedy == Remedy::Repair),
            };
            if is_left {
                return Err("it couldn’t be put right, so the file was left as it was".to_string());
            }
            nothing_new(&before.checked.findings, &after.checked.findings)
        };
        change_after(path, |part| work(part).map_err(io::Error::other), bin).map_err(|e| e.to_string())
    }
}

impl Now {
    fn refresh(&mut self, root: &Path) -> Result<(), String> {
        let is = stamp(&root.join(DATABASE)).map_err(|why| format!("the library can’t be reached: {why}"))?;
        if self.was != Some(is) {
            self.records = records::read(root)?;
            self.was = Some(is);
        }
        Ok(())
    }
}

/// Fails when something is wrong that wasn't before. The lines a finding names
/// may be others by now.
fn nothing_new(before: &[checks::Finding], after: &[checks::Finding]) -> Result<(), String> {
    let count = |all: &[checks::Finding]| {
        let mut counts = HashMap::<_, usize>::new();
        for one in all {
            let place: String = one.place.chars().filter(|one| !one.is_ascii_digit()).collect();
            *counts.entry((one.text.clone(), place)).or_default() += 1;
        }
        counts
    };
    let before = count(before);
    match count(after).into_iter().find(|(what, many)| before.get(what).is_none_or(|old| many > old)) {
        Some(((text, _), _)) => Err(format!("the new file would have something wrong that this one hasn’t, so it was left as it was: {text}")),
        None => Ok(()),
    }
}

fn delete_folder(folder: &Path, path: &str, now: &Records, bin: Option<TakeAway>) -> Result<(), String> {
    let inside = key(path) + "/";
    if now.books.iter().any(|book| (key(&book.folder) + "/").starts_with(&inside)) {
        return Err("Calibre has a book there by now".into());
    }
    if path.is_empty() || !has_no_book(folder) {
        return Err("there is something else in it by now".into());
    }
    take(folder, bin).map_err(|e| e.to_string())
}

fn take(path: &Path, bin: Option<TakeAway>) -> io::Result<()> {
    match bin {
        Some(bin) => bin(path),
        None if path.is_dir() => std::fs::remove_dir_all(path),
        None => std::fs::remove_file(path),
    }
}

#[cfg(test)]
mod tests {
    use super::super::check::check;
    use super::super::sample::Sample;
    use super::*;
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use tempfile::{tempdir, TempDir};

    /// Every file of the library with what is in it.
    fn state(library: &Sample) -> BTreeMap<String, Vec<u8>> {
        let (mut all, mut waiting) = (BTreeMap::new(), vec![library.root().to_path_buf()]);
        while let Some(folder) = waiting.pop() {
            for item in std::fs::read_dir(folder).unwrap().map(|item| item.unwrap().path()) {
                if item.is_dir() {
                    waiting.push(item);
                } else {
                    let name = item.strip_prefix(library.root()).unwrap().to_string_lossy().replace('\\', "/");
                    all.insert(name, Sha256::digest(std::fs::read(item).unwrap()).to_vec());
                }
            }
        }
        all
    }

    /// The paths that are no longer as they were.
    fn changed(before: &BTreeMap<String, Vec<u8>>, library: &Sample) -> Vec<String> {
        let after = state(library);
        let all: std::collections::BTreeSet<_> = before.keys().chain(after.keys()).collect();
        all.into_iter().filter(|path| before.get(*path) != after.get(*path)).cloned().collect()
    }

    fn checked(library: &Sample) -> Checked {
        check(library.root(), &Job::default()).unwrap()
    }

    /// The findings that have this fix, each as its path and whether it is ticked.
    fn offered(checked: &Checked, kind: Kind, fix: Fix) -> Vec<(String, bool)> {
        let parts = checked.report.groups.iter().filter(|group| group.kind == kind).flat_map(|group| &group.parts);
        parts.filter(|part| part.fix == Some(fix)).flat_map(|part| &part.findings).map(|one| (one.path.clone(), one.ticked)).collect()
    }

    fn all(checked: &mut Checked, kind: Kind, fix: Fix, bin: Option<TakeAway>) -> Fixed {
        let paths: Vec<_> = offered(checked, kind, fix).into_iter().map(|(path, _)| path).collect();
        assert!(!paths.is_empty());
        checked.fix(kind, fix, &paths, &Job::default(), bin).unwrap()
    }

    fn whys(fixed: &Fixed) -> Vec<&str> {
        fixed.left.iter().map(|one| one.why.as_str()).collect()
    }

    /// A Recycle Bin for the tests.
    struct Bin(TempDir);

    impl Bin {
        fn new() -> Self {
            Bin(tempdir().unwrap())
        }
        fn put(&self, path: &Path) -> io::Result<()> {
            std::fs::rename(path, self.0.path().join(path.file_name().unwrap()))
        }
        fn has(&self, path: &str) -> PathBuf {
            let path = self.0.path().join(path.rsplit('/').next().unwrap());
            assert!(path.exists(), "{path:?}");
            path
        }
    }

    #[test]
    fn deletes_what_syncing_left() {
        let library = Sample::whole();
        let (epub, folder) = (library.file(1, "epub"), library.folder(1));
        let trace = |name: &str| format!("{folder}/{name}");
        let same = epub.replace(".epub", ".sync-conflict-20261208-101500-ABCDEFG.epub");
        let other = epub.replace(".epub", ".sync-conflict-20261209-101500-ABCDEFG.epub");
        let finished = trace("~syncthing~cover.jpg.tmp");
        library.copy(&epub, &same);
        library.write(&other, "other");
        library.write(&finished, "a co");
        library.write(&trace("gone.epub.part"), "half");
        library.write(&trace("empty.epub"), "");
        let before = state(&library);
        let mut checked = checked(&library);
        let ticked = [(trace("empty.epub"), true), (same.clone(), true), (finished.clone(), true)];
        let unticked = [(trace("gone.epub.part"), false), (other.clone(), false)];
        assert_eq!(offered(&checked, Kind::Traces, Fix::Delete), [finished_last(ticked), unticked.to_vec()].concat());
        // Only those that were chosen, and they can be had back.
        let bin = Bin::new();
        let chosen = [same.clone(), finished.clone()];
        let fixed = checked.fix(Kind::Traces, Fix::Delete, &chosen, &Job::default(), Some(&|path| bin.put(path))).unwrap();
        assert_eq!((fixed.done, fixed.left.len()), (2, 0));
        let mut gone = chosen.to_vec();
        gone.sort();
        assert_eq!(changed(&before, &library), gone);
        bin.has(&same);
        assert_eq!(offered(&checked, Kind::Traces, Fix::Delete).len(), 3);
        assert_eq!(all(&mut checked, Kind::Traces, Fix::Delete, None).done, 3);
        assert_eq!(checked.report.groups, []);
        assert_eq!(state(&library), state(&Sample::whole()).into_keys().map(|path| (path.clone(), before[&path].clone())).collect());
    }

    /// In the order of the paths, which the page shows them in.
    fn finished_last(ticked: [(String, bool); 3]) -> Vec<(String, bool)> {
        let mut all = ticked.to_vec();
        all.sort_by_key(|(path, _)| path.to_lowercase());
        all
    }

    #[test]
    fn a_conflict_copy_of_the_database_says_what_is_in_it() {
        let library = Sample::whole();
        let trace = "metadata.sync-conflict-20261208-101500-ABCDEFG.db";
        library.copy(DATABASE, trace);
        let text = |library: &Sample| checked(library).report.groups[0].findings().next().unwrap().text.clone();
        assert_eq!(text(&library), "A conflict copy, the same as metadata.db");
        library.open().execute("DELETE FROM books WHERE id = 3", []).unwrap();
        library.remove(&library.file(1, "mobi"));
        let report = checked(&library).report;
        let traces = report.groups.iter().find(|group| group.kind == Kind::Traces).unwrap();
        let one = traces.findings().next().unwrap();
        assert_eq!((one.text.as_str(), one.ticked), ("A conflict copy of the database, with 1 book that the library hasn’t", false));
    }

    #[test]
    fn what_changed_since_the_check_is_left_alone() {
        let library = Sample::whole();
        let (folder, pdf) = (library.folder(2), library.file(3, "pdf"));
        let at = |name: &str| format!("{folder}/{name}");
        for name in ["a.pdf", "b.pdf", "c.pdf"] {
            library.copy(&pdf, &at(name));
        }
        library.write("Nobody/Left (9)/cover.jpg", "a cover");
        library.write("Nobody/Left (10)/cover.jpg", "a cover");
        library.write("Somebody/Left (11)/cover.jpg", "a cover");
        let mut checked = checked(&library);
        assert_eq!(offered(&checked, Kind::Unknown, Fix::Delete), ["a.pdf", "b.pdf", "c.pdf"].map(|name| (at(name), true)));
        library.write(&at("a.pdf"), "something else");
        // Calibre took one of them in, and put a book into a folder.
        library.record(4, "Maps", &["Somebody"], &["PDF"]);
        library.open().execute("UPDATE books SET path = ? WHERE id = 4", [&folder]).unwrap();
        library.open().execute("UPDATE data SET name = 'b' WHERE book = 4", []).unwrap();
        library.record(5, "Left", &["Somebody"], &[]);
        library.open().execute("UPDATE books SET path = 'Somebody/Left (11)' WHERE id = 5", []).unwrap();
        library.write("Nobody/Left (10)/new.epub", "new");
        let before = state(&library);
        let fixed = all(&mut checked, Kind::Unknown, Fix::Delete, None);
        assert_eq!(whys(&fixed), ["it has changed since the check", "Calibre has it among its books by now"]);
        assert_eq!((fixed.done, changed(&before, &library)), (1, vec![at("c.pdf")]));
        let fixed = all(&mut checked, Kind::Empty, Fix::Delete, None);
        assert_eq!(whys(&fixed), ["there is something else in it by now", "Calibre has a book there by now"]);
    }

    #[test]
    fn a_copy_is_kept_when_the_other_one_is_gone() {
        let library = Sample::whole();
        let pdf = library.file(3, "pdf");
        library.copy(&pdf, "J. Doe/copy.pdf");
        let mut checked = checked(&library);
        library.remove(&pdf);
        let fixed = all(&mut checked, Kind::Unknown, Fix::Delete, None);
        assert!(fixed.done == 0 && whys(&fixed)[0].contains("isn’t there as it was"), "{fixed:?}");
        assert!(library.place("J. Doe/copy.pdf").exists());
    }

    #[test]
    fn deletes_folders_without_a_book() {
        let library = Sample::whole();
        let before = state(&library);
        library.write("Nobody/Left (9)/cover.jpg", "a cover");
        let mut checked = checked(&library);
        let bin = Bin::new();
        assert_eq!(all(&mut checked, Kind::Empty, Fix::Delete, Some(&|path| bin.put(path))).done, 1);
        assert!(bin.has("Nobody").join("Left (9)").join("cover.jpg").exists());
        assert!(checked.report.groups.is_empty() && changed(&before, &library).is_empty());
    }

    #[test]
    fn writes_the_title_and_the_authors_of_the_record() {
        let library = Sample::whole();
        let (epub, fb2) = (library.file(1, "epub"), library.file(2, "fb2"));
        library.epub(&epub, "River Stones", "Marko S. Made-Up, Jr. Sample", "river");
        library.fb2(&fb2, "Степ", "Невідомо", "степ");
        library.open().execute("INSERT OR IGNORE INTO authors (name) VALUES ('Олена Вигадана')", []).unwrap();
        let before = state(&library);
        let mut checked = checked(&library);
        // One name with both people isn't the two of the record.
        assert_eq!(offered(&checked, Kind::Named, Fix::Tags), [(epub.clone(), false), (fb2.clone(), false)]);
        let changes: Vec<_> = checked.report.groups[0].findings().map(|one| one.changes.iter().map(|one| format!("{}: {} → {}", one.what, one.old, one.new)).collect::<Vec<_>>()).collect();
        assert_eq!(changes[1], ["Title: Степ → Степова зоря", "Authors: Невідомо → Олена Вигадана"]);
        let bin = Bin::new();
        let fixed = all(&mut checked, Kind::Named, Fix::Tags, Some(&|path| bin.put(path)));
        assert_eq!((fixed.done, whys(&fixed)), (2, vec![]));
        assert_eq!(changed(&before, &library), [epub.clone(), fb2.clone()]);
        assert_eq!(books::read(&library.place(&epub)).unwrap().tags.authors, ["Marko Made-Up", "Sample, Jr."]);
        assert_eq!(books::read(&library.place(&fb2)).unwrap().tags.title, "Степова зоря");
        assert_eq!(books::read_as_named(&bin.has(&fb2), "a.fb2").unwrap().tags.title, "Степ");
        assert_eq!(checked.report.groups, []);
        assert_eq!(super::super::check::check(library.root(), &Job::default()).unwrap().report.groups, []);
    }

    #[test]
    fn names_with_a_part_more_or_less_are_ticked() {
        let library = Sample::empty();
        for (id, record, file, ticked) in [
            (1, "Jan M. Sample", "Jan Sample", true),
            (2, "J. Doe", "J. R. Doe", true),
            (3, "Jan Sample", "Ivan Sample", false),
            (4, "Unknown", "Jan Sample", false),
        ] {
            library.record(id, &format!("Book {id}"), &[record], &["FB2"]);
            library.fb2(&library.file(id, "fb2"), &format!("Book {id}"), file, &format!("words{id}"));
            let offered = offered(&checked(&library), Kind::Named, Fix::Tags);
            assert!(offered.contains(&(library.file(id, "fb2"), ticked)), "{record}: {offered:?}");
        }
    }

    #[test]
    fn a_book_whose_record_changed_is_left_alone() {
        let library = Sample::whole();
        let fb2 = library.file(2, "fb2");
        library.fb2(&fb2, "Степ", "Олена Вигадана", "степ");
        let mut checked = checked(&library);
        library.open().execute("UPDATE books SET title = 'Another one, and longer' WHERE id = 2", []).unwrap();
        // The same second and the same size would hide it.
        library.open().execute_batch("CREATE TABLE more (x); INSERT INTO more VALUES (zeroblob(20000))").unwrap();
        let before = state(&library);
        assert_eq!(whys(&all(&mut checked, Kind::Named, Fix::Tags, None)), ["its record has changed since the check"]);
        assert_eq!(changed(&before, &library), Vec::<String>::new());
    }

    /// Puts these words of a book of the library in place of others.
    fn rewrite(library: &Sample, path: &str, old: &str, new: &str) {
        let text = std::fs::read_to_string(library.place(path)).unwrap();
        assert!(text.contains(old));
        library.write(path, &text.replace(old, new));
    }

    #[test]
    fn puts_covers_in_and_takes_gaps_out() {
        let library = Sample::whole();
        let fb2 = library.file(2, "fb2");
        rewrite(&library, &fb2, "<lang>", "<coverpage><image href=\"#c.jpg\"/></coverpage><lang>");
        rewrite(&library, &fb2, "<section>", "<section><image href=\"#a.jpg\"/><image href=\"#b.jpg\"/>");
        let mut checked = checked(&library);
        assert_eq!(offered(&checked, Kind::Pictures, Fix::Cover), [(fb2.clone(), true)]);
        assert_eq!(offered(&checked, Kind::Pictures, Fix::Gaps), [(fb2.clone(), false)]);
        let texts: Vec<_> = checked.report.groups[0].findings().map(|one| one.text.as_str()).collect();
        assert_eq!(texts, ["The picture of the cover isn’t in the file (#c.jpg)", "2 pictures aren’t in the file (#a.jpg, #b.jpg)"]);
        // What is beside the book may be no picture.
        let before = state(&library);
        assert_eq!(whys(&all(&mut checked, Kind::Pictures, Fix::Cover, None)), ["cover.jpg isn’t a JPEG picture"]);
        assert_eq!(changed(&before, &library), Vec::<String>::new());
        // The cover has a fix of its own, and stays when the others go.
        let whole = std::fs::read(library.place(&fb2)).unwrap();
        assert_eq!(all(&mut checked, Kind::Pictures, Fix::Gaps, None).done, 1);
        assert_eq!(offered(&checked, Kind::Pictures, Fix::Cover), [(fb2.clone(), true)]);
        std::fs::write(library.place(&fb2), whole).unwrap();
        let mut checked = super::tests::checked(&library);
        std::fs::write(library.place(&format!("{}/cover.jpg", library.folder(2))), b"\xFF\xD8\xFF made up").unwrap();
        let before = state(&library);
        assert_eq!(all(&mut checked, Kind::Pictures, Fix::Cover, None).done, 1);
        assert_eq!(offered(&checked, Kind::Pictures, Fix::Cover), []);
        assert_eq!(all(&mut checked, Kind::Pictures, Fix::Gaps, None).done, 1);
        assert_eq!(changed(&before, &library), std::slice::from_ref(&fb2));
        assert_eq!(checked.report.groups, []);
        let text = std::fs::read_to_string(library.place(&fb2)).unwrap();
        assert!(text.contains("<image href=\"#c.jpg\"/>") && !text.contains("#a.jpg") && text.contains("степ 59"));
        // Without one beside the book it is a gap like the others.
        library.remove(&format!("{}/cover.jpg", library.folder(2)));
        rewrite(&library, &fb2, "id=\"c.jpg\"", "id=\"d.jpg\"");
        assert_eq!(offered(&super::tests::checked(&library), Kind::Pictures, Fix::Gaps), [(fb2, false)]);
    }

    #[test]
    fn repairs_what_check_books_can_and_gives_a_title() {
        let library = Sample::whole();
        let (epub, fb2) = (library.file(1, "epub"), library.file(2, "fb2"));
        crate::books::sample::identified(&library.place(&epub), "River Stones", "Marko Made-Up &amp; Sample, Jr.", "river", " ");
        rewrite(&library, &fb2, "<book-title>Степова зоря</book-title>", "");
        let before = state(&library);
        let mut checked = checked(&library);
        assert_eq!(offered(&checked, Kind::Damaged, Fix::Repair), [(epub.clone(), true)]);
        assert_eq!(offered(&checked, Kind::Damaged, Fix::Tags), [(fb2.clone(), true)]);
        let bin = Bin::new();
        assert_eq!(all(&mut checked, Kind::Damaged, Fix::Repair, Some(&|path| bin.put(path))).done, 1);
        assert_eq!(changed(&before, &library), std::slice::from_ref(&epub));
        bin.has(&epub);
        assert_eq!(all(&mut checked, Kind::Damaged, Fix::Tags, None).done, 1);
        assert_eq!((changed(&before, &library), checked.report.groups.len()), (vec![epub, fb2], 0));
    }

    #[test]
    fn a_fix_stops_between_two_files_and_fails_for_one_alone() {
        let library = Sample::whole();
        library.write("a.epub.part", "");
        library.write("b.epub.part", "");
        let mut checked = checked(&library);
        let paths = ["a.epub.part", "b.epub.part", "metadata.db"].map(String::from);
        let job = Job::default();
        job.stop();
        let fixed = checked.fix(Kind::Traces, Fix::Delete, &paths, &job, None).unwrap();
        assert!(fixed.stopped && fixed.done == 0);
        let bin = |path: &Path| if path.ends_with("a.epub.part") { Err(io::Error::other("no")) } else { std::fs::remove_file(path) };
        let fixed = checked.fix(Kind::Traces, Fix::Delete, &paths, &Job::default(), Some(&bin)).unwrap();
        assert_eq!((fixed.done, whys(&fixed)), (1, vec!["no"]));
        assert!(library.place(DATABASE).exists() && library.place("a.epub.part").exists());
        // Of a check that was stopped nothing is sure.
        let checked = &mut check(library.root(), &job).unwrap();
        assert!(checked.fix(Kind::Traces, Fix::Delete, &paths, &Job::default(), None).is_err());
    }
}
