"""Checks an EPUB file: container first, then the package inside it.

Run from the repo root:

    python scripts/check_epub.py path/to/book.epub

In Media Desk, add it under System > Actions as (with the scripts folder of
your checkout in place of the path below):

    Command: pythonw
    Args:    C:\\path\\to\\MediaDesk\\scripts\\check_epub.py --gui "%f"

``pythonw`` has no console of its own, so the report appears as a dialog.
Custom actions run detached, so the app shows no result of its own. The book
is never changed. Exits 0 when there are no errors, 1 when there are.

Structure only, with the standard library: ``mimetype`` first and stored,
``META-INF/container.xml``, the OPF package (manifest and spine), the spine
documents as XML, and the CRC of every entry. It is not EPUBCheck: no schema
or rendering validation.
"""

from __future__ import annotations

import posixpath
import sys
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path
from urllib.parse import unquote

from bookcheck import Report, main

CONTAINER = "{urn:oasis:names:tc:opendocument:xmlns:container}"
OPF = "{http://www.idpf.org/2007/opf}"
DC = "{http://purl.org/dc/elements/1.1/}"
OPF_MIME = "application/oebps-package+xml"
XHTML_MIME = "application/xhtml+xml"


def parse(data: bytes, where: str, report: Report) -> ET.Element | None:
    try:
        return ET.fromstring(data)
    except ET.ParseError as exc:
        report.error(f"{where} is not well-formed XML: {exc}")
        return None


def resolve(base_dir: str, href: str) -> str | None:
    """The zip entry a manifest href points at, or None for an outside one."""
    href = href.split("#", 1)[0].strip()
    if not href or "://" in href or href.startswith(("mailto:", "data:")):
        return None
    joined = posixpath.normpath(posixpath.join(base_dir, unquote(href)))
    return joined.lstrip("/")


def check_epub(path: Path, report: Report) -> None:
    try:
        archive = zipfile.ZipFile(path)
    except (zipfile.BadZipFile, OSError) as exc:
        report.error(f"not a readable zip archive: {exc}")
        return

    with archive:
        names = archive.namelist()
        seen: set[str] = set()
        for name in names:
            if name in seen:
                report.error(f"duplicate entry in the archive: {name}")
            seen.add(name)

        if not names or names[0] != "mimetype":
            report.error("the first entry in the archive is not 'mimetype'")
        else:
            info = archive.getinfo("mimetype")
            if info.compress_type != zipfile.ZIP_STORED:
                report.error("'mimetype' is compressed; EPUB wants it stored")
            content = archive.read("mimetype").decode("utf-8", "replace").strip()
            if content != "application/epub+zip":
                report.error(f"'mimetype' says {content!r}, not 'application/epub+zip'")

        bad = archive.testzip()
        if bad is not None:
            report.error(f"entry does not pass its CRC check: {bad}")

        if "META-INF/container.xml" not in seen:
            report.error("no META-INF/container.xml")
            return
        container = parse(archive.read("META-INF/container.xml"), "META-INF/container.xml", report)
        if container is None:
            return
        rootfile = container.find(f".//{CONTAINER}rootfile")
        opf_path = rootfile.get("full-path") if rootfile is not None else None
        if not opf_path:
            report.error("container.xml names no rootfile (the OPF package)")
            return
        media_type = rootfile.get("media-type")
        if media_type and media_type != OPF_MIME:
            report.error(f"the rootfile's media-type is {media_type!r}, not {OPF_MIME!r}")
        if opf_path not in seen:
            report.error(f"the package named by container.xml is not in the archive: {opf_path}")
            return

        if "META-INF/encryption.xml" in seen:
            report.warning("the book is encrypted; encrypted content is not checked")

        check_package(archive, seen, opf_path, report)


def check_package(archive: zipfile.ZipFile, names: set[str], opf_path: str, report: Report) -> None:
    opf = parse(archive.read(opf_path), opf_path, report)
    if opf is None:
        return
    base = posixpath.dirname(opf_path)

    metadata = opf.find(f"{OPF}metadata")
    wanted = {f"{DC}title": "a dc:title", f"{DC}identifier": "a dc:identifier"}
    for tag, label in wanted.items():
        if metadata is None or metadata.find(tag) is None:
            report.error(f"the metadata has no {label}")
    if metadata is None or metadata.find(f"{DC}language") is None:
        report.warning("the metadata has no dc:language")

    manifest = opf.find(f"{OPF}manifest")
    items: dict[str, tuple[str, str]] = {}
    if manifest is None:
        report.error("the package has no manifest")
    else:
        for item in manifest.findall(f"{OPF}item"):
            item_id, href = item.get("id"), item.get("href")
            if not item_id or not href:
                report.error("a manifest item has no id or no href")
                continue
            if item_id in items:
                report.error(f"the manifest has the id twice: {item_id}")
            items[item_id] = (href, item.get("media-type", ""))
            entry = resolve(base, href)
            if entry is not None and entry not in names:
                report.error(f"manifest item {item_id!r} points at a missing file: {href}")

    spine = opf.find(f"{OPF}spine")
    if spine is None:
        report.error("the package has no spine")
        return
    refs = spine.findall(f"{OPF}itemref")
    if not refs:
        report.error("the spine is empty")
    toc = spine.get("toc")
    if toc and toc not in items:
        report.error(f"the spine's toc id is not in the manifest: {toc}")
    for ref in refs:
        idref = ref.get("idref")
        target = items.get(idref or "")
        if target is None:
            report.error(f"a spine itemref is not in the manifest: {idref!r}")
            continue
        href, media_type = target
        entry = resolve(base, href)
        if entry is not None and media_type == XHTML_MIME and entry in names:
            parse(archive.read(entry), href, report)


def main_epub(argv: list[str] | None = None) -> int:
    return main(sys.argv[1:] if argv is None else argv, check_epub, "EPUB")


if __name__ == "__main__":
    raise SystemExit(main_epub())
