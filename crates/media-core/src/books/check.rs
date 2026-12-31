//! Check books, the check for EPUB and FB2.

use super::{epub, fb2, is_epub, FORMATS};
use crate::checks::{Check, Checked};
use crate::library::Entry;
use crate::media::FileKind;
use std::path::Path;

pub struct CheckBooks;

impl Check for CheckBooks {
    fn id(&self) -> &'static str {
        "check:books"
    }
    fn label(&self) -> &'static str {
        "Check books"
    }
    fn what(&self) -> &'static str {
        "Find what is wrong with books, and repair what can be repaired in a new file"
    }
    fn takes(&self) -> &'static [&'static str] {
        FORMATS
    }

    fn accepts(&self, file: &Entry) -> bool {
        file.kind == FileKind::Book
    }

    fn check(&self, path: &Path, like: &str) -> Result<Checked, String> {
        let mut checked = if is_epub(like) { epub::check(path)? } else { Checked { findings: fb2::check(path)?, protected: false } };
        checked.findings.sort_by_key(|finding| finding.weight);
        Ok(checked)
    }

    fn repair(&self, file: &Entry, to: &Path) -> Result<(), String> {
        if !is_epub(&file.name) {
            return Err("an FB2 can't be repaired".into());
        }
        epub::repair(&file.path, to)
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample::{self, FB2, OPF};
    use super::*;
    use crate::checks::{Remedy, Weight};
    use std::path::PathBuf;
    use tempfile::{tempdir, TempDir};

    /// What the check says of a file, each as `text (place)`.
    fn found(path: &Path) -> Vec<String> {
        let checked = CheckBooks.check(path, &path.to_string_lossy()).unwrap();
        checked.findings.iter().map(|one| format!("{} ({})", one.text, one.place)).collect()
    }

    fn epub(files: &[(&str, &str)], packed: &[&str]) -> (TempDir, PathBuf) {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.epub");
        sample::zip(&path, files, packed);
        (dir, path)
    }

    fn fb2(text: &str) -> Vec<String> {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.fb2");
        std::fs::write(&path, text).unwrap();
        found(&path)
    }

    fn with<'a>(name: &str, text: &'a str) -> Vec<(&'static str, &'a str)> {
        sample::files().into_iter().map(|(one, old)| (one, if one == name { text } else { old })).collect()
    }

    fn without(name: &str) -> Vec<(&'static str, &'static str)> {
        sample::files().into_iter().filter(|(one, _)| *one != name).collect()
    }

    #[test]
    fn a_sound_book_has_no_findings() {
        let (_dir, path) = epub(&sample::files(), &["OPS/content.opf"]);
        assert_eq!(found(&path), Vec::<String>::new());
        assert_eq!(fb2(FB2), Vec::<String>::new());
        let zipped = path.with_file_name("a.fb2.zip");
        sample::zip(&zipped, &[("book.fb2", FB2)], &["book.fb2"]);
        assert_eq!(found(&zipped), Vec::<String>::new());
    }

    #[test]
    fn finds_what_is_wrong_with_an_epub_and_repairs_what_it_can() {
        const CHAPTER: &str = "OPS/text/one more.xhtml";
        let no_identifier = OPF.replace("    <dc:identifier id=\"uid\">urn:isbn:made-up</dc:identifier>\n", "");
        let empty_identifier = OPF.replace("urn:isbn:made-up", "").replace("unique-identifier=\"uid\"", "unique-identifier=''");
        let taken = no_identifier.replace("unique-identifier=\"uid\"", "unique-identifier=\"t\"");
        let last = [sample::files().split_off(1), vec![sample::TYPE]].concat();
        for (files, packed, finding) in [
            (without("mimetype"), vec![], "The type of the book is missing (mimetype)"),
            (last, vec![], "The type of the book isn’t the first in the file (mimetype)"),
            (sample::files(), vec!["mimetype"], "The type of the book is compressed (mimetype)"),
            (with("mimetype", "application/zip"), vec![], "The type of the book is wrong (mimetype)"),
            (without("META-INF/container.xml"), vec![], "The file that says where the package is, is missing (META-INF/container.xml)"),
            (with("META-INF/container.xml", "<a/>"), vec![], "It doesn’t say where the package is (META-INF/container.xml)"),
            (with("OPS/content.opf", &no_identifier), vec![], "No identifier (OPS/content.opf)"),
            (with("OPS/content.opf", &empty_identifier), vec![], "No identifier (OPS/content.opf)"),
            (with("OPS/content.opf", &taken), vec![], "No identifier (OPS/content.opf)"),
        ] {
            let (dir, path) = epub(&files, &packed);
            let checked = CheckBooks.check(&path, "a.epub").unwrap();
            assert_eq!(found(&path), [finding]);
            assert_eq!((checked.findings[0].weight, checked.findings[0].remedy), (Weight::Error, Remedy::Repair));
            let new = dir.path().join("b.epub");
            epub::repair(&path, &new).unwrap();
            assert_eq!(found(&new), Vec::<String>::new(), "{finding}");
            // Where every program looks for the type: right after the first header.
            assert_eq!(std::fs::read(&new).unwrap()[30..58], *b"mimetypeapplication/epub+zip");
            assert_eq!(super::super::read(&new).unwrap().tags, super::super::read(&path).unwrap().tags);
        }

        let lost = OPF.replace("idref=\"c1\"", "idref=\"c9\"");
        let bare = "<package><metadata/></package>";
        for (files, findings) in [
            (without(CHAPTER), vec!["A chapter is missing from the file (OPS/text/one more.xhtml)"]),
            (without("OPS/p.png"), vec!["A picture is missing from the file (OPS/p.png)"]),
            (with(CHAPTER, "<html>\n<p></html>"), vec!["A chapter isn’t well-formed XML (OPS/text/one more.xhtml, line 2: "]),
            (with("OPS/content.opf", &lost), vec!["The order names a chapter that isn’t in the list (OPS/content.opf, “c9”)"]),
            (with("OPS/content.opf", "<package>"), vec!["The package isn’t well-formed XML (OPS/content.opf, line 1: "]),
            (without("OPS/content.opf"), vec!["It doesn’t say where the package is (META-INF/container.xml)"]),
            (
                with("OPS/content.opf", bare),
                vec![
                    "The package has no list of its files (",
                    "The package has no order of the chapters (",
                    "No title (OPS/content.opf)",
                    "No identifier (",
                    "No author (",
                    "No language (",
                ],
            ),
        ] {
            let (_dir, path) = epub(&files, &[]);
            let all = found(&path);
            assert!(all.len() == findings.len() && all.iter().zip(&findings).all(|(one, start)| one.starts_with(start)), "{all:?}");
        }
    }

    #[test]
    fn a_damaged_file_is_a_finding() {
        let (_dir, path) = epub(&sample::files(), &[]);
        let mut bytes = std::fs::read(&path).unwrap();
        let at = bytes.windows(5).position(|part| part == b"Words").unwrap();
        bytes[at] = b'w';
        std::fs::write(&path, &bytes).unwrap();
        let all = found(&path);
        assert!(all.len() == 1 && all[0].starts_with("A part of the file is damaged (OPS/text/one more.xhtml: "), "{all:?}");
        std::fs::write(&path, &bytes[..300]).unwrap();
        assert!(found(&path)[0].starts_with("The file can’t be read ("));
        // Nothing is known of a file that isn't there.
        assert!(CheckBooks.check(&path.with_file_name("no.epub"), "no.epub").is_err());
    }

    #[test]
    fn a_book_with_drm_is_left_alone_but_not_one_with_obfuscated_fonts() {
        let lock = |way: &str| {
            format!("<encryption><EncryptedData><EncryptionMethod Algorithm=\"{way}\"/><KeyInfo><EncryptionMethod Algorithm='x'/></KeyInfo></EncryptedData></encryption>")
        };
        for (way, protected) in [("http://www.w3.org/2001/04/xmlenc#aes128-cbc", true), ("http://www.idpf.org/2008/embedding", false)] {
            let text = lock(way);
            let (_dir, path) = epub(&[without("mimetype"), vec![("META-INF/encryption.xml", text.as_str())]].concat(), &[]);
            let checked = CheckBooks.check(&path, "a.epub").unwrap();
            assert_eq!((checked.protected, checked.findings.is_empty()), (protected, protected));
            let before = std::fs::read(&path).unwrap();
            let edit = super::super::BookEdit { title: Some("New".into()), ..Default::default() };
            assert_eq!(super::super::write(&path, edit).is_err(), protected);
            assert_eq!(std::fs::read(&path).unwrap() == before, protected);
        }
    }

    #[test]
    fn finds_what_is_wrong_with_an_fb2() {
        for (old, new, finding) in [
            ("</body>\n<body", "\n<body", "The text isn’t well-formed XML (line "),
            ("Слова", "Слова&nbsp;", "The text isn’t well-formed XML (line 12: "),
            ("FictionBook", "Book", "It isn’t an FB2 inside (its root is Book)"),
            ("Степова зоря", " ", "No title (title-info)"),
            ("<lang>uk</lang>", "", "No language (title-info)"),
            ("<sequence", "<author><email>a@b.example</email></author><sequence", "An author has no name (title-info)"),
            ("<section id=\"n1\"><p>Примітка</p></section>", "<p id=\"n1\">x</p>", "The notes have no section (body “notes”)"),
            ("id=\"cover.png\"", "id=\"other.png\"", "The picture of the cover is missing (#cover.png, line 8)"),
            ("GgoAAA==", "GgoAA=A", "The picture of the cover is broken (#cover.png, line 14)"),
            ("id=\"n1\"", "id=\"n2\"", "A link leads nowhere (#n1, line 12)"),
        ] {
            let all = fb2(&FB2.replace(old, new));
            assert!(all.len() == 1 && all[0].starts_with(finding), "{finding}: {all:?}");
        }
        assert_eq!(fb2("<FictionBook/>"), ["There is no text in the book (body)", "No title (title-info)", "No author (title-info)", "No language (title-info)"]);
    }
}
