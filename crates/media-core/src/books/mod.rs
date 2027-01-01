//! EPUB and FB2 files: the tags of a book, and what is wrong with its file.
//! How a book is checked and repaired is in `docs/checks.md`.

mod archive;
mod check;
mod epub;
mod fb2;
#[cfg(test)]
pub(crate) mod sample;
mod xml;

pub use check::CheckBooks;

use crate::carry::change;
use crate::checks::Checked;
use archive::Trouble;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use xml::Text;

/// What the tags of a book say; empty where there is nothing.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BookTags {
    pub title: String,
    pub authors: Vec<String>,
    pub series: String,
    /// The number in the series.
    pub number: String,
    /// As the file has it, e.g. `en` or `uk-UA`.
    pub language: String,
    /// The paragraphs, each on a line of its own.
    pub description: String,
}

/// The tags that may be changed; `None` leaves one alone, an empty one is taken out.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct BookEdit {
    pub title: Option<String>,
    pub authors: Option<Vec<String>>,
    pub series: Option<String>,
    pub number: Option<String>,
    pub language: Option<String>,
    pub description: Option<String>,
}

impl BookEdit {
    /// With single spaces, and without what doesn't differ from the tags.
    fn against(self, tags: &BookTags) -> Self {
        let line = |new: Option<String>, old: &String| new.map(|new| one_line(&new)).filter(|new| new != old);
        let authors = |new: Vec<String>| new.iter().map(|name| one_line(name)).filter(|name| !name.is_empty()).collect::<Vec<_>>();
        BookEdit {
            title: line(self.title, &tags.title),
            authors: self.authors.map(authors).filter(|new| *new != tags.authors),
            series: line(self.series, &tags.series),
            number: line(self.number.map(|new| number(&new)), &tags.number),
            language: line(self.language, &tags.language),
            description: self.description.map(|new| lines(new.lines())).filter(|new| *new != tags.description),
        }
    }

    /// What the tags are to say after the change.
    fn applied(&self, tags: &BookTags) -> BookTags {
        let or = |new: &Option<String>, old: &String| new.as_ref().unwrap_or(old).clone();
        let series = or(&self.series, &tags.series);
        BookTags {
            title: or(&self.title, &tags.title),
            authors: self.authors.as_ref().unwrap_or(&tags.authors).clone(),
            // There is no number without a series.
            number: if series.is_empty() { String::new() } else { or(&self.number, &tags.number) },
            series,
            language: or(&self.language, &tags.language),
            description: or(&self.description, &tags.description),
        }
    }
}

/// A number in a series: Calibre writes `2.0` for the second one.
fn number(text: &str) -> String {
    let text = one_line(text);
    text.strip_suffix(".0").map(str::to_string).unwrap_or(text)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The lines that have something, with single spaces.
fn lines<'a>(all: impl Iterator<Item = &'a str>) -> String {
    all.map(one_line).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

/// The formats, as the settings name them.
pub const FORMATS: &[&str] = &["EPUB", "FB2"];

/// The only type of pictures that is put into books.
const JPEG: &str = "image/jpeg";

/// A picture that a book names and hasn't got.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Gap {
    /// As the book calls it.
    pub name: String,
    pub kind: GapKind,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum GapKind {
    Cover,
    /// The book lists it, and nothing shows it.
    Listed,
    /// The text may show it.
    Shown,
}

impl GapKind {
    /// Whether it is one of those that `Mend::Gaps` takes out.
    pub fn is_taken(self, cover: bool) -> bool {
        self == GapKind::Shown || (cover && self == GapKind::Cover)
    }
}

/// What is wrong with a book.
pub(crate) struct Looked {
    /// The worst first.
    pub checked: Checked,
    /// The pictures it hasn't got; each is one of the findings too.
    pub gaps: Vec<Gap>,
}

/// Says what is wrong with the book. `like` is the name that tells its type.
pub(crate) fn look(path: &Path, like: &str) -> Result<Looked, String> {
    let mut looked = if is_epub(like) { epub::check(path)? } else { fb2::check(path)? };
    looked.checked.findings.sort_by_key(|finding| finding.weight);
    Ok(looked)
}

/// What can be changed in a book besides its tags.
pub(crate) enum Mend {
    /// What Check books can repair.
    Repair,
    /// Puts this picture where the cover is missing.
    Cover(Vec<u8>),
    /// Takes out what names the pictures it hasn't got; the cover too, or not.
    Gaps { cover: bool },
}

/// Writes the book at `from` to `to` with the change. `like` is the name that tells its type.
pub(crate) fn mend(from: &Path, to: &Path, like: &str, mend: Mend) -> Result<(), String> {
    if let Mend::Cover(picture) = &mend {
        if !picture.starts_with(&[0xFF, 0xD8, 0xFF]) {
            return Err("cover.jpg isn’t a JPEG picture".into());
        }
    }
    match (is_epub(like), mend) {
        (true, Mend::Repair) => epub::repair(from, to),
        (true, Mend::Cover(picture)) => epub::put_cover(from, to, picture),
        (true, Mend::Gaps { cover }) => epub::take_gaps(from, to, cover),
        (false, Mend::Repair) => Err("an FB2 can't be repaired".into()),
        (false, Mend::Cover(picture)) => fb2::put_cover(from, to, &picture),
        (false, Mend::Gaps { cover }) => fb2::take_gaps(from, to, cover),
    }
}

/// What the app shows of a book.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BookInfo {
    #[serde(flatten)]
    pub tags: BookTags,
    /// `EPUB 3`, `FB2`.
    pub format: String,
    /// DRM keeps it from being changed.
    pub protected: bool,
}

fn is_epub(name: &str) -> bool {
    name.to_lowercase().ends_with(".epub")
}

/// Reads the tags of the book.
pub fn read(path: &Path) -> Result<BookInfo, String> {
    read_as(path, is_epub(&path.to_string_lossy()))
}

/// The same, for a file whose type another name tells.
pub(crate) fn read_as_named(path: &Path, like: &str) -> Result<BookInfo, String> {
    read_as(path, is_epub(like))
}

fn read_as(path: &Path, is_epub: bool) -> Result<BookInfo, String> {
    if is_epub {
        epub::read(path)
    } else {
        let (_, text) = fb2::open(path).map_err(Trouble::why)?;
        Ok(BookInfo { tags: fb2::tags(&text.text)?, format: "FB2".into(), protected: false })
    }
}

/// Fewer letters than this don't tell one book from another.
const ENOUGH: usize = 100;

/// The letters and figures of a book's text, without its markup, spaces and
/// punctuation: the same text in another format has the same. `None` when it
/// can't be read, or is too short to tell books by. `like` is the name that
/// tells its type.
pub(crate) fn letters(path: &Path, like: &str) -> Option<String> {
    let text = if is_epub(like) { epub::text(path) } else { fb2::text(path) }?;
    let letters: String = text.chars().filter(|one| one.is_alphanumeric()).collect();
    (letters.chars().nth(ENOUGH - 1).is_some()).then_some(letters)
}

/// Writes the tags to the book. All else in it stays; the file is never there
/// half written, and one that wouldn't read back with the new tags isn't kept.
pub fn write(path: &Path, edit: BookEdit) -> Result<(), String> {
    write_with(path, edit, |work| change(path, work)).map(drop)
}

/// The same, with `change` to put the new file in the place of the old one.
/// Returns whether there was anything to write.
pub(crate) fn write_with(path: &Path, edit: BookEdit, change: impl FnOnce(&dyn Fn(&Path) -> io::Result<()>) -> io::Result<()>) -> Result<bool, String> {
    let is_epub = is_epub(&path.to_string_lossy());
    let info = read_as(path, is_epub)?;
    if info.protected {
        return Err("the book is protected, so it can't be changed".into());
    }
    let edit = edit.against(&info.tags);
    if edit == BookEdit::default() {
        return Ok(false);
    }
    if edit.title.as_ref().is_some_and(String::is_empty) {
        return Err("a book needs a title".into());
    }
    let expected = edit.applied(&info.tags);
    if expected.series.is_empty() && edit.number.as_ref().is_some_and(|number| !number.is_empty()) {
        return Err("a number needs a series".into());
    }
    let work = |part: &Path| {
        let written = if is_epub { epub::write(path, part, &expected, &edit) } else { fb2::write(path, part, &expected, &edit) };
        let read = written.and_then(|()| read_as(part, is_epub)).map_err(io::Error::other)?;
        match read.tags == expected {
            true => Ok(()),
            false => Err(io::Error::other("the tags didn't read back as they were written, so the file was left as it was")),
        }
    };
    change(&work).map(|()| true).map_err(|e| e.to_string())
}

/// The bytes of one file of a book in place of those it had.
fn instead(name: &str, text: &Text, new: &str) -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([(name.to_string(), text.encode(new))])
}

#[cfg(test)]
mod tests {
    use super::archive::Archive;
    use super::sample::{self, FB2, OPF};
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn edit() -> BookEdit {
        let some = |text: &str| Some(text.to_string());
        BookEdit {
            title: some(" Stones &  <Sand> "),
            authors: Some(vec!["Iryna Sample".into(), "Olena Anna Made-Up".into()]),
            series: some("Hills"),
            number: some("3.0"),
            language: some("uk"),
            description: some("One.\n\n  Two & three. "),
        }
    }

    fn check_edit(path: &Path) {
        let before = read(path).unwrap().tags;
        write(path, edit()).unwrap();
        let after = read(path).unwrap().tags;
        assert_eq!((after.title.as_str(), after.language.as_str()), ("Stones & <Sand>", "uk"));
        assert_eq!(after.authors, ["Iryna Sample", "Olena Anna Made-Up"]);
        assert_eq!((after.series.as_str(), after.number.as_str()), ("Hills", "3"));
        assert_eq!(after.description, "One.\nTwo & three.");
        // An empty one is taken out, but for the title.
        let empty = BookEdit { authors: Some(vec![]), series: Some(String::new()), language: Some(String::new()), description: Some(String::new()), ..Default::default() };
        write(path, empty).unwrap();
        assert_eq!(read(path).unwrap().tags, BookTags { title: after.title, ..Default::default() });
        assert!(write(path, BookEdit { title: Some(" ".into()), ..Default::default() }).is_err());
        // It has no series any more.
        assert!(write(path, BookEdit { number: Some("2".into()), ..Default::default() }).is_err());
        write(path, BookEdit { title: Some(before.title.clone()), authors: Some(before.authors.clone()), ..Default::default() }).unwrap();
        let tags = read(path).unwrap().tags;
        assert_eq!((tags.title, tags.authors), (before.title, before.authors));
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn reads_and_writes_the_tags_of_an_epub() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.epub");
        sample::zip(&path, &sample::files(), &["OPS/content.opf"]);
        let info = read(&path).unwrap();
        assert_eq!((info.format.as_str(), info.protected), ("EPUB 3", false));
        assert_eq!(info.tags.authors, ["Marko Made-Up", "Iryna Sample"]);
        assert_eq!((info.tags.series.as_str(), info.tags.number.as_str()), ("Lake Towns", "2"));
        assert_eq!(info.tags.description, "One & two.\nThree.");
        check_edit(&path);

        // Nothing else has changed, and nothing about those who are gone is left.
        let mut zip = Archive::open(&path).unwrap();
        for (name, text) in sample::files().into_iter().filter(|(name, _)| !name.ends_with(".opf")) {
            assert_eq!(zip.read(name).unwrap().unwrap(), text.as_bytes(), "{name}");
        }
        assert!(zip.is_first_and_stored("mimetype").unwrap() == (true, true));
        let opf = String::from_utf8(zip.read("OPS/content.opf").unwrap().unwrap()).unwrap();
        assert!(!opf.contains("#a1") && !opf.contains("Stones, River") && !opf.contains("calibre") && opf.contains("Not An Author"), "{opf}");
        assert!(opf.ends_with(OPF.split_once("</metadata>").unwrap().1));
    }

    #[test]
    fn writes_the_tags_of_an_old_epub() {
        let dir = tempdir().unwrap();
        let old = r#"<package version="2.0"><metadata><dc-metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:Title>x</dc:Title><dc:title>Old</dc:title></dc-metadata><x-metadata><meta name="calibre:series" content="Lake"/><meta name="calibre:series_index" content="2.0"/></x-metadata></metadata><manifest/></package>"#;
        for (name, opf) in [("a", old), ("b", "<package version=\"2.0\"><metadata/></package>"), ("c", "<package version=\"3.0\"/>")] {
            let folder = dir.path().join(name);
            fs::create_dir(&folder).unwrap();
            let path = folder.join("a.epub");
            let files: Vec<_> = sample::files().into_iter().map(|(one, text)| (one, if one.ends_with(".opf") { opf } else { text })).collect();
            sample::zip(&path, &files, &[]);
            if name == "a" {
                let tags = read(&path).unwrap().tags;
                assert_eq!((tags.title.as_str(), tags.series.as_str(), tags.number.as_str()), ("Old", "Lake", "2"));
                check_edit(&path);
            } else {
                write(&path, edit()).unwrap();
                assert_eq!(read(&path).unwrap().tags.series, "Hills");
            }
        }
    }

    #[test]
    fn reads_and_writes_the_tags_of_an_fb2() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.fb2");
        fs::write(&path, FB2).unwrap();
        let info = read(&path).unwrap();
        assert_eq!((info.format.as_str(), info.tags.title.as_str(), info.tags.language.as_str()), ("FB2", "Степова зоря", "uk"));
        assert_eq!(info.tags.authors, ["Олена Вигадана"]);
        assert_eq!((info.tags.series.as_str(), info.tags.number.as_str()), ("Степ", "1"));
        assert_eq!(info.tags.description, "Перше.\nДруге.");
        // An author who stays keeps what else is known of them.
        write(&path, BookEdit { authors: Some(vec!["Іван".into(), "Олена Вигадана".into()]), ..Default::default() }).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("<nickname>Іван</nickname>") && text.contains("made@up.example"));
        assert_eq!(text.split_once("</description>").unwrap().1, FB2.split_once("</description>").unwrap().1);
        check_edit(&path);
    }

    #[test]
    fn new_tags_of_an_fb2_are_in_the_order_of_the_format() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.fb2");
        for info in ["", "<title-info/>", "<title-info><genre>sf</genre></title-info>"] {
            fs::write(&path, format!("<FictionBook><description>{info}<document-info/></description><body/></FictionBook>")).unwrap();
            write(&path, edit()).unwrap();
            let text = fs::read_to_string(&path).unwrap();
            let places = ["<title-info", "<author", "<book-title", "<annotation", "<lang", "<sequence"].map(|tag| text.find(tag).unwrap());
            assert!(places.is_sorted() && text.contains("<document-info/>") && text.contains("<genre") == info.contains("genre"), "{text}");
        }
    }

    #[test]
    fn gives_a_description_to_an_fb2_without_one() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.fb2");
        for text in [
            "<FictionBook/>",
            "<FictionBook><stylesheet/><description/><body/></FictionBook>",
            "<f:FictionBook xmlns:f='x'><f:stylesheet/><f:body/></f:FictionBook>",
            "<f:FictionBook xmlns:f='x'><f:description><f:title-info><f:lang>en</f:lang></f:title-info></f:description></f:FictionBook>",
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(read(&path).unwrap().tags.title, "");
            write(&path, edit()).unwrap();
            let new = fs::read_to_string(&path).unwrap();
            assert!(new.contains("f:title-info") == text.contains("f:") && xml::parse(&new, false).is_ok(), "{new}");
            assert!(new.find("stylesheet") < new.find("title-info"));
        }
    }

    #[test]
    fn takes_out_every_one_of_several_and_changes_only_the_first() {
        let dir = tempdir().unwrap();
        let book = dir.path().join("a.fb2");
        fs::write(&book, FB2.replace("<sequence", "<sequence name=\"First\"/><sequence")).unwrap();
        let path = dir.path().join("a.epub");
        let second = "<meta property=\"belongs-to-collection\">Second</meta><dc:language>de</dc:language></metadata>";
        let opf = OPF.replace("</metadata>", second);
        let files: Vec<_> = sample::files().into_iter().map(|(one, text)| (one, if one.ends_with(".opf") { opf.as_str() } else { text })).collect();
        sample::zip(&path, &files, &[]);
        for path in [&book, &path] {
            let set = |series: &str| BookEdit { series: Some(series.into()), language: Some(series.into()), ..Default::default() };
            write(path, set("New")).unwrap();
            assert_eq!(read(path).unwrap().tags.series, "New");
            write(path, set("")).unwrap();
            assert_eq!(read(path).unwrap().tags.series, "");
        }
    }

    #[test]
    fn keeps_the_encoding_and_the_zip_of_an_fb2() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.fb2");
        let text = FB2.replace("UTF-8", "windows-1251");
        let bytes = encoding_rs::WINDOWS_1251.encode(&text).0;
        fs::write(&path, &bytes).unwrap();
        write(&path, BookEdit { title: Some("Café Їжак".into()), ..Default::default() }).unwrap();
        assert_eq!(read(&path).unwrap().tags.title, "Café Їжак");
        let new = text.replace("Степова зоря", "Caf&#233; Їжак");
        assert_eq!(fs::read(&path).unwrap(), encoding_rs::WINDOWS_1251.encode(&new).0.as_ref());

        fs::remove_file(&path).unwrap();
        let path = dir.path().join("a.fb2.zip");
        sample::zip(&path, &[("Книга.fb2", FB2), ("read.me", "hello")], &["Книга.fb2"]);
        check_edit(&path);
        let mut zip = Archive::open(&path).unwrap();
        assert_eq!((zip.names().to_vec(), zip.read("read.me").unwrap().unwrap()), (vec!["Книга.fb2".to_string(), "read.me".into()], b"hello".to_vec()));
    }

    #[test]
    fn a_book_that_makes_no_sense_stays_as_it_is() {
        let dir = tempdir().unwrap();
        for (name, bytes) in [("a.epub", &b"not a zip"[..]), ("a.fb2", b"<Book/>"), ("b.fb2", b"<a><description><title-info/></description>\xFF</a>")] {
            let path = dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            assert!(write(&path, edit()).is_err(), "{name}");
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }
}
