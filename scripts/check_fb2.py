"""Checks an FB2 file: well-formed XML in the FictionBook structure.

Run from the repo root:

    python scripts/check_fb2.py path/to/book.fb2

In Media Desk, add it under System > Actions as (with the scripts folder of
your checkout in place of the path below):

    Command: pythonw
    Args:    C:\\path\\to\\MediaDesk\\scripts\\check_fb2.py --gui "%f"

``pythonw`` has no console of its own, so the report appears as a dialog.
Custom actions run detached, so the app shows no result of its own. The book
is never changed. Exits 0 when there are no errors, 1 when there are.

Checks the shape of the format with the standard library: the XML parses,
the root is ``FictionBook`` in its namespace, ``title-info`` names the book,
there is at least one body with a section, and internal links to pictures
find their ``binary``. A ``.fb2.zip`` is opened and its FB2 inside checked.
It is no schema validation.
"""

from __future__ import annotations

import sys
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

from bookcheck import Report, main

FB = "{http://www.gribuser.ru/xml/fictionbook/2.0}"
XLINK = "{http://www.w3.org/1999/xlink}"
AUTHOR_PARTS = (f"{FB}first-name", f"{FB}last-name", f"{FB}nickname", f"{FB}home-page")


def local_name(tag: str) -> str:
    return tag.rsplit("}", 1)[-1]


def read_fb2(path: Path, report: Report) -> bytes | None:
    """The FB2 bytes, from the file itself or from a zip holding one."""
    data = path.read_bytes()
    if not data.startswith(b"PK"):
        return data
    try:
        with zipfile.ZipFile(path) as archive:
            inside = [name for name in archive.namelist() if name.lower().endswith(".fb2")]
            if not inside:
                report.error("the zip holds no .fb2 file")
                return None
            return archive.read(inside[0])
    except (zipfile.BadZipFile, OSError) as exc:
        report.error(f"not a readable zip archive: {exc}")
        return None


def check_fb2(path: Path, report: Report) -> None:
    data = read_fb2(path, report)
    if data is None:
        return
    if not data.strip():
        report.error("the file is empty")
        return

    try:
        root = ET.fromstring(data)
    except ET.ParseError as exc:
        report.error(f"not well-formed XML: {exc}")
        return

    if local_name(root.tag) != "FictionBook":
        report.error(f"the root element is {local_name(root.tag)!r}, not 'FictionBook'")
        return
    if not root.tag.startswith(FB):
        report.error("the root element is not in the FictionBook 2.0 namespace")

    check_title_info(root, report)
    check_bodies(root, report)
    check_links(root, report)


def check_title_info(root: ET.Element, report: Report) -> None:
    title_info = root.find(f"{FB}description/{FB}title-info")
    if title_info is None:
        report.error("no description/title-info")
        return
    if title_info.find(f"{FB}book-title") is None:
        report.error("title-info has no book-title")
    if title_info.find(f"{FB}author") is None:
        report.error("title-info has no author")
    elif not any(title_info.find(f"{FB}author/{part}") is not None for part in AUTHOR_PARTS):
        report.warning("the author names nobody: no first/last name, nickname or home page")
    if title_info.find(f"{FB}lang") is None:
        report.warning("title-info has no lang")


def check_bodies(root: ET.Element, report: Report) -> None:
    bodies = root.findall(f"{FB}body")
    if not bodies:
        report.error("no body: the book has no content")
        return
    for body in bodies:
        if body.find(f".//{FB}section") is None:
            report.error("a body has no section")


def check_links(root: ET.Element, report: Report) -> None:
    ids = {element.get("id") for element in root.iter() if element.get("id")}
    for element in root.iter():
        href = element.get(f"{XLINK}href")
        if href and href.startswith("#") and href[1:] not in ids:
            report.error(f"a {local_name(element.tag)} links to a missing #{href[1:]}")


def main_fb2(argv: list[str] | None = None) -> int:
    return main(sys.argv[1:] if argv is None else argv, check_fb2, "FB2")


if __name__ == "__main__":
    raise SystemExit(main_fb2())
