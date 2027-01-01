//! Check books, the check for EPUB and FB2.

use super::{epub, is_epub, look, FORMATS};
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
        look(path, like).map(|looked| looked.checked)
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
    use super::super::archive::Archive;
    use super::super::sample::{self, FB2, OPF};
    use super::super::{mend, GapKind, Mend};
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

    fn gaps(path: &Path) -> Vec<(String, GapKind)> {
        look(path, &path.to_string_lossy()).unwrap().gaps.into_iter().map(|gap| (gap.name, gap.kind)).collect()
    }

    /// The book after the change, with nothing newly wrong.
    fn mended(path: &Path, how: Mend) -> PathBuf {
        let new = path.with_file_name(format!("new {}", path.file_name().unwrap().to_string_lossy()));
        mend(path, &new, &path.to_string_lossy(), how).unwrap();
        assert_eq!(found(&new), Vec::<String>::new());
        new
    }

    const JPEG: &[u8] = b"\xFF\xD8\xFF made up";

    #[test]
    fn a_picture_that_nothing_shows_goes_from_the_list() {
        let (_dir, path) = epub(&without("OPS/p.png"), &[]);
        assert_eq!(found(&path), ["A picture is missing from the file (OPS/p.png)"]);
        assert_eq!(gaps(&path), [("OPS/p.png".into(), GapKind::Listed)]);
        let checked = CheckBooks.check(&path, "a.epub").unwrap();
        assert_eq!((checked.findings[0].weight, checked.findings[0].remedy), (Weight::Warning, Remedy::Repair));
        let mut new = Archive::open(&mended(&path, Mend::Repair)).unwrap();
        let opf = String::from_utf8(new.read("OPS/content.opf").unwrap().unwrap()).unwrap();
        assert!(!opf.contains("p.png") && opf.contains("urn:isbn:made-up") && opf.contains("a.mp3"));
    }

    #[test]
    fn takes_out_what_names_a_missing_picture() {
        const CHAPTER: &str = "OPS/text/one more.xhtml";
        let page = r#"<html><head><style>p { background: url('../p.png') red }</style></head><body><p>Words <img src="../p.png" alt="x"/> here</p>
<div><svg><image xlink:href="../p.png"/></svg></div><p id="here"><img src="../p.png"/></p><p><img src="../q.png"/></p><p style="color: red; background: url(../p.png)">End</p></body></html>"#;
        let opf = OPF.replace("  </manifest>", "<item id=\"s\" href=\"s.css\" media-type=\"text/css\"/></manifest>").replace("</metadata>", "<meta name=\"cover\" content=\"p1\"/></metadata>");
        let css = "a { background: url( \"p.png\" ); } b { background: url(q.png) }";
        for cover in [false, true] {
            let opf = if cover { opf.clone() } else { opf.replace("content=\"p1\"", "content=\"q\"") };
            let mut files: Vec<_> = with("OPS/content.opf", &opf).into_iter().filter(|(name, _)| *name != "OPS/p.png").collect();
            files.iter_mut().find(|(name, _)| *name == CHAPTER).unwrap().1 = page;
            files.push(("OPS/s.css", css));
            let (_dir, path) = epub(&files, &[]);
            assert_eq!(gaps(&path), [("OPS/p.png".into(), if cover { GapKind::Cover } else { GapKind::Shown })]);
            let mut new = Archive::open(&mended(&path, Mend::Gaps { cover: true })).unwrap();
            let mut read = |name| String::from_utf8(new.read(name).unwrap().unwrap()).unwrap();
            assert_eq!(read("OPS/s.css"), "a { background: none; } b { background: url(q.png) }");
            assert_eq!(
                read(CHAPTER),
                r#"<html><head><style>p { background: none red }</style></head><body><p>Words here</p>
<p id="here"></p><p><img src="../q.png"/></p><p style="color: red; background: none">End</p></body></html>"#
            );
            let opf = read("OPS/content.opf");
            assert!(!opf.contains("p.png") && opf.contains("name=\"cover\"") != cover, "{opf}");
        }
    }

    #[test]
    fn taking_gaps_out_loses_no_words_and_no_cover() {
        const CHAPTER: &str = "OPS/text/one more.xhtml";
        let take = |page: &str, opf: &str, cover: bool| {
            let mut files: Vec<_> = with(CHAPTER, page).into_iter().filter(|(name, _)| *name != "OPS/p.png").collect();
            files.iter_mut().find(|(name, _)| name.ends_with(".opf")).unwrap().1 = opf;
            let (dir, path) = epub(&files, &[]);
            let new = dir.path().join("b.epub");
            mend(&path, &new, "a.epub", Mend::Gaps { cover })?;
            let mut zip = Archive::open(&new).unwrap();
            let mut read = |name| String::from_utf8(zip.read(name).unwrap().unwrap()).unwrap();
            Ok::<_, String>((read(CHAPTER), read("OPS/content.opf")))
        };
        // A reader shows what is in the object.
        let page = "<html><body><object data=\"../p.png\"><p>The river</p></object><object data=\"../p.png\"/></body></html>";
        assert_eq!(take(page, OPF, true).unwrap().0, "<html><body><object data=\"../p.png\"><p>The river</p></object></body></html>");
        // A page that can't be changed would name it still.
        assert!(take("<html><p><img src=\"../p.png\"></html>", OPF, true).unwrap_err().contains("isn’t well-formed"));
        // The cover may be had from elsewhere.
        let opf = OPF.replace("</metadata>", "<meta name=\"cover\" content=\"p1\"/></metadata>");
        let page = "<html><body><img src=\"../p.png\"/></body></html>";
        assert_eq!(take(page, &opf, false).unwrap(), (page.to_string(), opf.clone()));
        assert!(!take(page, &opf, true).unwrap().1.contains("p.png"));
    }

    #[test]
    fn puts_a_cover_into_an_epub() {
        for cover in ["<meta name=\"cover\" content=\"p1\"/>", ""] {
            let opf = OPF.replace("</metadata>", &format!("{cover}</metadata>"));
            let opf = if cover.is_empty() { opf.replace("id=\"p1\"", "id=\"p1\" properties=\"svg cover-image\"") } else { opf };
            let files: Vec<_> = with("OPS/content.opf", &opf).into_iter().filter(|(name, _)| *name != "OPS/p.png").collect();
            let (_dir, path) = epub(&files, &[]);
            assert_eq!(found(&path), ["The picture of the cover is missing from the file (OPS/p.png)"]);
            let mut new = Archive::open(&mended(&path, Mend::Cover(JPEG.into()))).unwrap();
            assert_eq!(new.read("OPS/p.png").unwrap().unwrap(), JPEG);
            assert!(String::from_utf8(new.read("OPS/content.opf").unwrap().unwrap()).unwrap().contains("href=\"p.png\" media-type=\"image/jpeg\""));
            assert!(mend(&path, &path.with_file_name("b"), "a.epub", Mend::Cover(b"GIF89a".into())).is_err());
        }
    }

    #[test]
    fn puts_a_cover_into_an_fb2() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.fb2");
        let without = FB2.split_once("<binary").unwrap().0.to_string() + "</FictionBook>";
        for (text, id) in [
            (FB2.replace("id=\"cover.png\"", "id=\"other.png\""), "cover.png"),
            (FB2.replace("GgoAAA==", "GgoAA=A"), "cover.png"),
            (without.clone(), "cover.png"),
            (without.replace("#cover.png", "#"), "cover.jpg"),
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(gaps(&path).iter().map(|gap| gap.1).collect::<Vec<_>>(), [GapKind::Cover]);
            let new = std::fs::read_to_string(mended(&path, Mend::Cover(JPEG.into()))).unwrap();
            assert!(new.contains(&format!("<image l:href=\"#{id}\"/>")) && new.contains(&format!("<binary id=\"{id}\" content-type=\"image/jpeg\">/9j/IG1hZGUgdXA=</binary>")), "{new}");
        }
    }

    #[test]
    fn takes_gaps_out_of_an_fb2() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("a.fb2");
        let more = "<p>Слова <image l:href=\"#x.png\"/>далі</p><image l:href=\"#\"/><p><image l:href=\"#x.png\"/></p><image l:href=\"#cover.png\"/></section></body>\n<body";
        std::fs::write(&path, FB2.replace("</section></body>\n<body", more)).unwrap();
        assert_eq!(gaps(&path), [("#x.png".into(), GapKind::Shown), ("#".into(), GapKind::Shown)]);
        let new = std::fs::read_to_string(mended(&path, Mend::Gaps { cover: true })).unwrap();
        assert!(new.contains("<p>Слова далі</p><image l:href=\"#cover.png\"/></section>") && new.contains("coverpage"), "{new}");
        // With the cover gone its page goes too.
        std::fs::write(&path, FB2.replace("id=\"cover.png\"", "id=\"other.png\"")).unwrap();
        let new = std::fs::read_to_string(mended(&path, Mend::Gaps { cover: true })).unwrap();
        assert!(!new.contains("coverpage") && new.contains("other.png"));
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
