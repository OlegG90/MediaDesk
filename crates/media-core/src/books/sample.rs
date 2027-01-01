//! Made-up books for the tests.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub const OPF: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="uid">urn:isbn:made-up</dc:identifier>
    <dc:title id="t">River Stones</dc:title>
    <meta refines="#t" property="file-as">Stones, River</meta>
    <dc:creator id="a1">Marko Made-Up</dc:creator>
    <meta refines="#a1" property="role">aut</meta>
    <dc:creator id="a2">Iryna Sample</dc:creator>
    <meta refines="#a2" property="role">aut</meta>
    <dc:creator id="tr">Not An Author</dc:creator>
    <meta refines="#tr" property="role">trl</meta>
    <dc:language>en</dc:language>
    <dc:description>&lt;p&gt;One &amp;amp; two.&lt;/p&gt;&lt;p&gt;Three.&lt;/p&gt;</dc:description>
    <meta property="belongs-to-collection" id="c">Lake Towns</meta>
    <meta refines="#c" property="collection-type">series</meta>
    <meta refines="#c" property="group-position">2</meta>
    <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="c1" href="text/one%20more.xhtml" media-type="application/xhtml+xml"/>
    <item id="p1" href="p.png" media-type="image/png"/>
    <item id="web" href="https://example.com/a.mp3" media-type="audio/mpeg"/>
  </manifest>
  <spine><itemref idref="c1"/></spine>
</package>
"##;
pub const CONTAINER: &str = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
pub const PAGE: &str = "<?xml version=\"1.0\"?><!DOCTYPE html><html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>Words&nbsp;here</p></body></html>";
pub const TYPE: (&str, &str) = ("mimetype", "application/epub+zip");

/// The files of a book with nothing wrong.
pub fn files() -> Vec<(&'static str, &'static str)> {
    vec![TYPE, ("META-INF/container.xml", CONTAINER), ("OPS/content.opf", OPF), ("OPS/text/one more.xhtml", PAGE), ("OPS/p.png", "not looked at")]
}

/// Writes the zip; the files named in `packed` are compressed.
pub fn zip(path: &Path, files: &[(&str, &str)], packed: &[&str]) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, text) in files {
        let method = if packed.contains(name) { CompressionMethod::Deflated } else { CompressionMethod::Stored };
        zip.start_file(*name, SimpleFileOptions::default().compression_method(method)).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

pub const FB2: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
<description><title-info>
<genre>sf</genre>
<author><first-name>Олена</first-name><last-name>Вигадана</last-name><email>made@up.example</email></author>
<book-title>Степова зоря</book-title>
<annotation><p>Перше.</p><p>Друге.</p></annotation>
<coverpage><image l:href="#cover.png"/></coverpage>
<lang>uk</lang>
<sequence name="Степ" number="1"/>
</title-info></description>
<body><section><p>Слова<a l:href="#n1">1</a></p></section></body>
<body name="notes"><section id="n1"><p>Примітка</p></section></body>
<binary id="cover.png" content-type="image/png">iVBORw0K
GgoAAA==</binary>
</FictionBook>
"##;

/// An EPUB with nothing wrong, with a title, an author and a text of its own.
pub fn epub(path: &Path, title: &str, author: &str, text: &str) {
    identified(path, title, author, text, "urn:made-up");
}

/// The same with this identifier, which may be none.
pub fn identified(path: &Path, title: &str, author: &str, text: &str, identifier: &str) {
    let opf = format!(
        r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">{identifier}</dc:identifier><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>en</dc:language></metadata><manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#
    );
    let page = format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{title}</title></head><body><p>{text}</p></body></html>");
    zip(path, &[TYPE, ("META-INF/container.xml", CONTAINER), ("OPS/content.opf", &opf), ("OPS/a.xhtml", &page)], &[]);
}

/// The same for an FB2.
pub fn fb2(title: &str, author: &str, text: &str) -> String {
    format!(
        r#"<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><author><nickname>{author}</nickname></author><book-title>{title}</book-title><lang>uk</lang></title-info></description><body><section><p>{text}</p></section></body></FictionBook>"#
    )
}
