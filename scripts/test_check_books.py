"""Checks for the EPUB and FB2 scripts, on files made up here.

Run from the repo root:

    python -m unittest discover -s scripts -p "test_check_books.py"
"""

from __future__ import annotations

import tempfile
import unittest
import zipfile
from pathlib import Path

from bookcheck import Report
from check_epub import check_epub
from check_fb2 import check_fb2

CONTAINER = """<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"""

CHAPTER = """<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>Text</p></body></html>
"""


def opf(items: str, refs: str, title: str = "<dc:title>Book</dc:title>") -> str:
    return f"""<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    {title}
    <dc:identifier id="id">urn:made-up:1</dc:identifier>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>{items}</manifest>
  <spine>{refs}</spine>
</package>
"""


def make_epub(path: Path, *, stored_mimetype: bool = True, manifest: str | None = None, refs: str | None = None) -> None:
    items = manifest or '<item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>'
    spine_refs = refs or '<itemref idref="ch1"/>'
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(zipfile.ZipInfo("mimetype"), "application/epub+zip", compress_type=zipfile.ZIP_STORED if stored_mimetype else zipfile.ZIP_DEFLATED)
        archive.writestr("META-INF/container.xml", CONTAINER)
        archive.writestr("OEBPS/content.opf", opf(items, spine_refs))
        archive.writestr("OEBPS/ch1.xhtml", CHAPTER)


GOOD_FB2 = """<?xml version="1.0" encoding="UTF-8"?>
<FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0" xmlns:l="http://www.w3.org/1999/xlink">
  <description><title-info>
    <genre>prose</genre>
    <author><first-name>Made</first-name><last-name>Up</last-name></author>
    <book-title>Made-up book</book-title>
    <lang>en</lang>
  </title-info></description>
  <body><section><title><p>One</p></title><p>Text <image l:href="#pic"/></p></section></body>
  <binary id="pic" content-type="image/png">AAAA</binary>
</FictionBook>
"""


class EpubTest(unittest.TestCase):
    def check(self, build) -> Report:
        report = Report()
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "book.epub"
            build(path)
            check_epub(path, report)
        return report

    def test_a_sound_epub_has_no_errors(self) -> None:
        report = self.check(make_epub)
        self.assertEqual([i.message for i in report.issues if i.severity == "error"], [])

    def test_a_compressed_mimetype_is_an_error(self) -> None:
        report = self.check(lambda p: make_epub(p, stored_mimetype=False))
        self.assertTrue(any("compressed" in i.message for i in report.issues))

    def test_a_spine_ref_outside_the_manifest_is_an_error(self) -> None:
        report = self.check(lambda p: make_epub(p, refs='<itemref idref="gone"/>'))
        self.assertTrue(any("gone" in i.message for i in report.issues))

    def test_a_missing_manifest_file_is_an_error(self) -> None:
        report = self.check(lambda p: make_epub(p, manifest='<item id="ch1" href="nope.xhtml" media-type="application/xhtml+xml"/>', refs=""))
        self.assertTrue(any("nope.xhtml" in i.message for i in report.issues))


class Fb2Test(unittest.TestCase):
    def check(self, text: str) -> Report:
        report = Report()
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "book.fb2"
            path.write_text(text, encoding="utf-8")
            check_fb2(path, report)
        return report

    def test_a_sound_fb2_has_no_errors(self) -> None:
        report = self.check(GOOD_FB2)
        self.assertEqual([i.message for i in report.issues if i.severity == "error"], [])

    def test_broken_xml_is_an_error(self) -> None:
        report = self.check("<FictionBook><body>")
        self.assertTrue(any("well-formed" in i.message for i in report.issues))

    def test_a_missing_book_title_is_an_error(self) -> None:
        report = self.check(GOOD_FB2.replace("<book-title>Made-up book</book-title>", ""))
        self.assertTrue(any("book-title" in i.message for i in report.issues))

    def test_a_dangling_picture_link_is_an_error(self) -> None:
        report = self.check(GOOD_FB2.replace('l:href="#pic"', 'l:href="#gone"'))
        self.assertTrue(any("#gone" in i.message for i in report.issues))


if __name__ == "__main__":
    unittest.main()
