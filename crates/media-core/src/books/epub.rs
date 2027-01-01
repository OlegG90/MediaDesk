//! EPUB: a zip with pages, pictures and a package, which lists them all, says
//! in which order they are read, and has the tags.

use super::archive::{Archive, Trouble};
use super::fb2::missing_tags;
use super::xml::{any_entity, changed, Change, Element, Malformed, Text};
use super::{instead, lines, one_line, BookEdit, BookInfo, BookTags};
use crate::checks::{Checked, Finding, Remedy, Weight};
use quick_xml::escape::{escape, unescape_with};
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::path::Path;

const TYPE: &[u8] = b"application/epub+zip";
const TYPE_FILE: &str = "mimetype";
const CONTAINER: &str = "META-INF/container.xml";
const ENCRYPTION: &str = "META-INF/encryption.xml";
/// The ways to obfuscate fonts, which readers undo by themselves.
const OBFUSCATED: [&str; 2] = ["http://www.idpf.org/2008/embedding", "http://ns.adobe.com/pdf/enc#RC"];
const DC: &str = "http://purl.org/dc/elements/1.1/";

/// The package of a book, as it was read.
struct Package {
    /// Its name in the zip.
    name: String,
    text: Text,
    root: Element,
}

/// One of the small files that say something of the book, or `None` when it
/// isn't there or makes no sense.
fn side_file(zip: &mut Archive, name: &str) -> Result<Option<Element>, Trouble> {
    match zip.read(name) {
        None | Some(Err(Trouble::Broken(_))) => Ok(None),
        Some(bytes) => Ok(Text::decode(&bytes?).ok().and_then(|text| text.parse(false).ok())),
    }
}

/// Where the package is, and whether the container says so; without that it is
/// the only one in the zip.
fn locate(zip: &mut Archive) -> Result<Option<(String, bool)>, Trouble> {
    let root = side_file(zip, CONTAINER)?;
    let named = root.as_ref().and_then(|root| root.all().find(|one| one.is("rootfile"))).and_then(|one| one.attribute("full-path"));
    let named = named.filter(|name| zip.has(name)).map(|name| (name.to_string(), true));
    Ok(named.or_else(|| Some((only_package(zip)?, false))))
}

/// The only package in the zip, when there is exactly one.
fn only_package(zip: &Archive) -> Option<String> {
    let mut all = zip.names().iter().filter(|name| name.to_lowercase().ends_with(".opf"));
    all.next().filter(|_| all.next().is_none()).cloned()
}

fn open_package(zip: &mut Archive, name: String) -> Result<Result<Package, Malformed>, Trouble> {
    let bytes = zip.read(&name).ok_or_else(|| Trouble::Broken("it has no package".into()))??;
    let text = match Text::decode(&bytes) {
        Ok(text) => text,
        Err(why) => return Ok(Err(Malformed { why, line: 1 })),
    };
    Ok(text.parse(false).map(|root| Package { name, text, root }))
}

/// The package wherever it is: a book without a container still has its tags.
fn find_package(zip: &mut Archive) -> Result<Package, Trouble> {
    let (name, _) = locate(zip)?.ok_or_else(|| Trouble::Broken("the package, where the tags of an EPUB are, isn't there".into()))?;
    open_package(zip, name)?.map_err(|e| Trouble::Broken(format!("its package isn't well-formed: line {}: {}", e.line, e.why)))
}

/// Whether DRM keeps the book closed: more than fonts is encrypted.
fn is_protected(zip: &mut Archive) -> Result<bool, Trouble> {
    let Some(root) = side_file(zip, ENCRYPTION)? else { return Ok(false) };
    let files = root.all().filter(|one| one.is("EncryptedData"));
    let ways: Vec<_> = files.filter_map(|one| one.child("EncryptionMethod")?.attribute("Algorithm")).collect();
    Ok(ways.iter().any(|way| !OBFUSCATED.contains(way)))
}

pub(super) fn read(path: &Path) -> Result<BookInfo, String> {
    let read = || {
        let mut zip = Archive::open(path)?;
        let package = find_package(&mut zip)?;
        let version = package.root.attribute("version").and_then(|version| version.split('.').next()).unwrap_or_default();
        Ok::<_, Trouble>(BookInfo { tags: package.tags(), format: format!("EPUB {version}").trim_end().into(), protected: is_protected(&mut zip)? })
    };
    read().map_err(Trouble::why)
}

/// What is written on its pages, in the order they are read.
pub(super) fn text(path: &Path) -> Option<String> {
    let mut zip = Archive::open(path).ok()?;
    let package = find_package(&mut zip).ok()?;
    let items = package.root.child("manifest")?.children_named("item");
    let names: HashMap<_, _> = items.filter_map(|item| Some((item.attribute("id")?, resolve(&package.name, item.attribute("href")?)?))).collect();
    let mut all = String::new();
    for chapter in package.root.child("spine")?.children_named("itemref") {
        let bytes = zip.read(names.get(chapter.attribute("idref")?)?)?.ok()?;
        let page = Text::decode(&bytes).ok()?;
        all.extend(page.parse(true).ok()?.child("body").map(|body| body.raw_text(&page.text)));
    }
    Some(all)
}

/// Writes the book with the tags of `edit` to `to`; `tags` is all they say then.
pub(super) fn write(from: &Path, to: &Path, tags: &BookTags, edit: &BookEdit) -> Result<(), String> {
    let write = || {
        let mut zip = Archive::open(from)?;
        let package = find_package(&mut zip)?;
        let new = package.edited(tags, edit);
        zip.rewrite(to, None, &instead(&package.name, &package.text, &new))
    };
    write().map_err(Trouble::why)
}

impl Package {
    fn source(&self) -> &str {
        &self.text.text
    }

    fn metadata(&self) -> Option<&Element> {
        self.root.child("metadata")
    }

    /// What holds the title and the like: old packages have a level more.
    fn core(&self) -> Option<&Element> {
        let metadata = self.metadata()?;
        Some(metadata.child("dc-metadata").unwrap_or(metadata))
    }

    fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.core().into_iter().flat_map(move |core| core.children_named(name))
    }

    fn metas(&self) -> impl Iterator<Item = &Element> {
        self.metadata().into_iter().flat_map(Element::all).filter(|one| one.is("meta"))
    }

    /// What is said about the element, as an EPUB 3 does: `<meta refines="#id" property="role">`.
    fn refining<'a>(&'a self, of: &'a Element) -> impl Iterator<Item = &'a Element> {
        let id = of.attribute("id");
        self.metas().filter(move |meta| id.is_some() && meta.attribute("refines").and_then(|id| id.strip_prefix('#')) == id)
    }

    fn refined(&self, of: &Element, property: &str) -> Option<String> {
        self.refining(of).find(|meta| meta.attribute("property") == Some(property)).map(|meta| meta.text(self.source()))
    }

    /// The main title of several, or the first that says something.
    fn title(&self) -> Option<&Element> {
        let main = self.named("title").find(|one| self.refined(one, "title-type").as_deref() == Some("main"));
        main.or_else(|| self.first("title"))
    }

    /// The first of this name that isn't empty, or the first at all.
    fn first<'a>(&'a self, name: &'a str) -> Option<&'a Element> {
        let said = self.named(name).find(|one| !one.text(self.source()).is_empty());
        said.or_else(|| self.named(name).next())
    }

    /// Those who wrote it, with their names: not the translators and the others.
    fn authors(&self) -> Vec<(&Element, String)> {
        let role = |one: &Element| one.attribute("role").map(str::to_string).or_else(|| self.refined(one, "role"));
        let authors = self.named("creator").filter(|one| role(one).is_none_or(|role| role.is_empty() || role == "aut"));
        authors.map(|one| (one, one.text(self.source()))).filter(|(_, name)| !name.is_empty()).collect()
    }

    /// The series as an EPUB 3 says them; the first is the one shown.
    fn collections(&self) -> impl Iterator<Item = &Element> {
        let is_series = |one: &&Element| self.refined(one, "collection-type").is_none_or(|kind| kind == "series");
        self.metas().filter(|one| one.attribute("property") == Some("belongs-to-collection") && one.attribute("refines").is_none()).filter(is_series)
    }

    /// The series as Calibre says it, which many readers know, also in an EPUB 2.
    fn calibre(&self, name: &str) -> Option<&Element> {
        self.metas().find(|one| one.attribute("name") == Some(name))
    }

    fn series(&self) -> (String, String) {
        let content = |name| self.calibre(name).and_then(|one| one.attribute("content")).map(one_line).unwrap_or_default();
        let (series, number) = match self.collections().next() {
            Some(one) => (one.text(self.source()), self.refined(one, "group-position").unwrap_or_default()),
            None => (content("calibre:series"), content("calibre:series_index")),
        };
        if series.is_empty() { Default::default() } else { (series, super::number(&number)) }
    }

    fn tags(&self) -> BookTags {
        let text = |one: Option<&Element>| one.map(|one| one.text(self.source())).unwrap_or_default();
        let (series, number) = self.series();
        BookTags {
            title: text(self.title()),
            authors: self.authors().into_iter().map(|(_, name)| name).collect(),
            series,
            number,
            language: text(self.first("language")),
            description: self.first("description").map(|one| self.paragraphs(one)).unwrap_or_default(),
        }
    }

    /// The text of a description, which may be a piece of HTML.
    fn paragraphs(&self, one: &Element) -> String {
        let raw = one.raw_text(self.source());
        if !(raw.contains("</") || raw.contains("/>") || raw.contains("<br")) {
            return lines(raw.lines());
        }
        let mut text = String::new();
        for (at, piece) in raw.split('<').enumerate() {
            let Some((tag, words)) = piece.split_once('>').filter(|_| at > 0) else {
                text.push_str(piece);
                continue;
            };
            let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or_default().to_lowercase();
            if ["p", "br", "div", "li", "h1", "h2", "h3", "h4"].contains(&name.as_str()) {
                text.push('\n');
            }
            text.push_str(words);
        }
        lines(unescape_with(&text, any_entity).map_or_else(|_| text.clone(), String::from).lines())
    }

    /// A new element of the Dublin Core, where the title and the like are from.
    fn new_dc(&self, name: &str, text: &str) -> String {
        let places = [Some(&self.root), self.metadata(), self.core()];
        let is_known = places.into_iter().flatten().any(|one| one.declares("xmlns:dc"));
        let space = if is_known { String::new() } else { format!(" xmlns:dc=\"{DC}\"") };
        format!("<dc:{name}{space}>{}</dc:{name}>", escape(text))
    }

    /// The package with the tags of `edit`; `tags` is all they say then.
    fn edited(&self, tags: &BookTags, edit: &BookEdit) -> String {
        let source = self.source();
        let (mut changes, mut added): (Vec<Change>, Vec<String>) = Default::default();
        let mut gone: Vec<&Element> = Vec::new();
        // One text: in its element, in a new one, or without either.
        let mut put = |name: &str, old: Option<&Element>, text: &str| match old {
            // With only the first gone, the next one would be read.
            Some(_) if text.is_empty() => changes.extend(self.named(name).map(|one| one.removed(source))),
            Some(one) => changes.push(one.filled(source, &escape(text))),
            None if text.is_empty() => {}
            None => added.push(self.new_dc(name, text)),
        };
        if let Some(title) = &edit.title {
            put("title", self.title(), title);
            // How the old one is sorted.
            gone.extend(self.title().into_iter().flat_map(|one| self.refining(one)).filter(|one| one.attribute("property") == Some("file-as")));
            gone.extend(self.calibre("calibre:title_sort"));
        }
        if let Some(language) = &edit.language {
            put("language", self.first("language"), language);
        }
        if edit.description.is_some() {
            put("description", self.first("description"), &tags.description);
        }
        if let Some(names) = &edit.authors {
            let old = self.authors();
            let same = |name: &String| old.iter().find(|(_, one)| one == name).map(|(one, _)| *one);
            // One who stays may have more said about them.
            let new = names.iter().map(|name| same(name).map_or_else(|| self.new_dc("creator", name), |one| source[one.outer.clone()].to_string()));
            let new = new.collect::<Vec<_>>();
            for (at, (one, name)) in old.iter().enumerate() {
                match at {
                    0 if !new.is_empty() => changes.push((one.outer.clone(), new.join("\n    "))),
                    _ => changes.push(one.removed(source)),
                }
                if !names.contains(name) {
                    gone.extend(self.refining(one));
                }
            }
            if old.is_empty() {
                added.extend(new);
            }
        }
        if edit.series.is_some() || edit.number.is_some() {
            gone.extend(["calibre:series", "calibre:series_index"].into_iter().filter_map(|name| self.calibre(name)));
            let (calibre, collection) = self.new_series(&tags.series, &tags.number);
            added.extend(calibre);
            // The new one takes the place of the first, or it wouldn't be the first; without a new one all go.
            let old: Vec<_> = self.collections().take(if collection.is_empty() { usize::MAX } else { 1 }).collect();
            gone.extend(old.iter().flat_map(|one| self.refining(one)));
            match old.first() {
                Some(one) if !collection.is_empty() => changes.push((one.outer.clone(), collection.join("\n    "))),
                Some(_) => gone.extend(&old),
                None => added.extend(collection),
            }
        }
        changes.extend(gone.into_iter().map(|one| one.removed(source)));
        self.changed(changes, &added)
    }

    /// The text with the changes, and with new elements at the end of the metadata.
    fn changed(&self, mut changes: Vec<Change>, added: &[String]) -> String {
        let source = self.source();
        let more: String = added.iter().map(|one| format!("\n    {one}")).collect();
        match self.metadata() {
            _ if more.is_empty() => {}
            // Whatever else changes, no element ends where the last one does but itself.
            Some(metadata) => {
                let core = self.core().unwrap_or(metadata);
                let at = source[..core.inner.end].trim_end().len().max(core.inner.start);
                changes.push(if core.inner.is_empty() { core.filled(source, &format!("{more}\n  ")) } else { (at..at, more) });
            }
            None => {
                let name = format!("{}metadata", self.root.prefix());
                changes.push(self.root.added(source, None, &format!("\n  <{name}>{more}\n  </{name}>")));
            }
        }
        changed(source, changes)
    }

    /// The series as Calibre says it, and as an EPUB 3 does if this is one.
    fn new_series(&self, series: &str, number: &str) -> (Vec<String>, Vec<String>) {
        let mut collection = Vec::new();
        if series.is_empty() {
            return Default::default();
        }
        let meta = format!("{}meta", self.root.prefix());
        let mut all = vec![format!("<{meta} name=\"calibre:series\" content=\"{}\"/>", escape(series))];
        if !number.is_empty() {
            all.push(format!("<{meta} name=\"calibre:series_index\" content=\"{}\"/>", escape(number)));
        }
        if self.collections().next().is_some() || self.root.attribute("version").is_some_and(|version| version.starts_with('3')) {
            let id = self.free_id("series");
            collection.push(format!("<{meta} property=\"belongs-to-collection\" id=\"{id}\">{}</{meta}>", escape(series)));
            collection.push(format!("<{meta} refines=\"#{id}\" property=\"collection-type\">series</{meta}>"));
            if !number.is_empty() {
                collection.push(format!("<{meta} refines=\"#{id}\" property=\"group-position\">{}</{meta}>", escape(number)));
            }
        }
        (all, collection)
    }

    fn is_free(&self, id: &str) -> bool {
        !self.root.all().any(|one| one.attribute("id") == Some(id))
    }

    /// An id that nothing in the package has.
    fn free_id(&self, id: &str) -> String {
        std::iter::once(id.to_string()).chain((2u32..).map(|n| format!("{id}-{n}"))).find(|id| self.is_free(id)).expect("the numbers don't run out")
    }

    fn has_identifier(&self) -> bool {
        self.named("identifier").any(|one| !one.text(self.source()).is_empty())
    }

    /// The package with an identifier of its own, which its root points to.
    fn identified(&self) -> String {
        let source = self.source();
        let identifier = new_identifier();
        let wanted = self.root.attribute("unique-identifier").filter(|id| !id.is_empty());
        // There may be an empty one.
        if let Some(one) = self.named("identifier").find(|one| wanted.is_some() && one.attribute("id") == wanted) {
            return self.changed(vec![one.filled(source, &identifier)], &[]);
        }
        let id = wanted.filter(|id| self.is_free(id)).map_or_else(|| self.free_id("book-id"), str::to_string);
        let mut changes = Vec::new();
        if wanted != Some(id.as_str()) {
            changes.push(self.root.with_attribute(source, "unique-identifier", &id));
        }
        let new = self.new_dc("identifier", &identifier).replacen('>', &format!(" id=\"{}\">", escape(id.as_str())), 1);
        self.changed(changes, &[new])
    }
}

/// `urn:uuid:…`, made at random.
fn new_identifier() -> String {
    // Each has keys of its own, from the system.
    let half = || u128::from(RandomState::new().hash_one(std::time::SystemTime::now()));
    let bits = half() << 64 | half();
    let bits = bits & !(0xF << 76) & !(0x3 << 62) | 0x4 << 76 | 0x2 << 62;
    let all = format!("{bits:032x}");
    format!("urn:uuid:{}-{}-{}-{}-{}", &all[..8], &all[8..12], &all[12..16], &all[16..20], &all[20..])
}

/// What is wrong with the book.
pub(super) fn check(path: &Path) -> Result<Checked, String> {
    let mut found = Vec::new();
    match look(path, &mut found) {
        Ok(protected) => Ok(Checked { findings: if protected { Vec::new() } else { found }, protected }),
        Err(Trouble::System(why)) => Err(why),
        Err(Trouble::Broken(why)) => {
            found.push(Finding::error("The file can’t be read", why));
            Ok(Checked { findings: found, protected: false })
        }
    }
}

fn repairable(text: &str, place: impl Into<String>) -> Finding {
    Finding::new(text, place, Weight::Error, Remedy::Repair)
}

/// Adds what is wrong with the book, and tells whether it is protected.
fn look(path: &Path, found: &mut Vec<Finding>) -> Result<bool, Trouble> {
    let mut zip = Archive::open(path)?;
    if is_protected(&mut zip)? {
        return Ok(true);
    }
    // One that is broken can't be put right by copying it.
    let mut broken = Vec::new();
    for at in 0..zip.names().len() {
        match zip.try_reading(at) {
            Err(Trouble::Broken(why)) => {
                let name = zip.names()[at].clone();
                found.push(Finding::error("A part of the file is damaged", format!("{name}: {why}")));
                broken.push(name);
            }
            read => read?,
        }
    }
    found.extend(wrong_type(&mut zip)?.map(|text| repairable(text, TYPE_FILE)));
    let place = locate(&mut zip)?;
    if !matches!(place, Some((_, true))) {
        let text = if zip.has(CONTAINER) { "It doesn’t say where the package is" } else { "The file that says where the package is, is missing" };
        found.push(if place.is_some() { repairable(text, CONTAINER) } else { Finding::error(text, CONTAINER) });
    }
    let Some((name, _)) = place else { return Ok(false) };
    if broken.contains(&name) {
        return Ok(false);
    }
    let package = match open_package(&mut zip, name.clone())? {
        Ok(package) => package,
        Err(e) => {
            found.push(Finding::error("The package isn’t well-formed XML", format!("{name}, line {}: {}", e.line, e.why)));
            return Ok(false);
        }
    };
    for (part, text) in [("manifest", "The package has no list of its files"), ("spine", "The package has no order of the chapters")] {
        if package.root.child(part).is_none() {
            found.push(Finding::error(text, &name));
        }
    }
    found.extend(missing_tags(&package.tags(), &name));
    if !package.has_identifier() {
        found.push(repairable("No identifier", &name));
    }
    package.look_at_files(&mut zip, &broken, found)?;
    Ok(false)
}

/// What is wrong with the first file of an EPUB, which says that it is one.
fn wrong_type(zip: &mut Archive) -> Result<Option<&'static str>, Trouble> {
    let Some(bytes) = zip.read(TYPE_FILE) else { return Ok(Some("The type of the book is missing")) };
    let is_right = match bytes {
        Err(Trouble::Broken(_)) => false,
        bytes => bytes? == TYPE,
    };
    let (is_first, is_stored) = zip.is_first_and_stored(TYPE_FILE)?;
    Ok(match (is_right, is_first, is_stored) {
        (false, ..) => Some("The type of the book is wrong"),
        (_, false, _) => Some("The type of the book isn’t the first in the file"),
        (.., false) => Some("The type of the book is compressed"),
        _ => None,
    })
}

impl Package {
    /// Adds what is wrong with the files the package lists.
    fn look_at_files(&self, zip: &mut Archive, broken: &[String], found: &mut Vec<Finding>) -> Result<(), Trouble> {
        let items: Vec<_> = self.root.child("manifest").into_iter().flat_map(|manifest| manifest.children_named("item")).collect();
        let types: HashMap<_, _> = items.iter().filter_map(|item| Some((item.attribute("id")?, *item))).collect();
        for item in &items {
            let Some(name) = item.attribute("href").and_then(|href| resolve(&self.name, href)) else { continue };
            let media = item.attribute("media-type").unwrap_or_default();
            let is_page = media == "application/xhtml+xml";
            if !zip.has(&name) {
                let what = match media {
                    _ if is_page => "A chapter",
                    _ if media.starts_with("image/") => "A picture",
                    _ => "A file",
                };
                found.push(Finding::error(format!("{what} is missing from the file"), name));
                continue;
            }
            if !is_page || broken.contains(&name) {
                continue;
            }
            let bytes = zip.read(&name).expect("it is there")?;
            let wrong = match Text::decode(&bytes) {
                Ok(text) => text.parse(true).err().map(|e| format!("{name}, line {}: {}", e.line, e.why)),
                Err(why) => Some(format!("{name}: {why}")),
            };
            found.extend(wrong.map(|place| Finding::error("A chapter isn’t well-formed XML", place)));
        }
        for chapter in self.root.child("spine").into_iter().flat_map(|spine| spine.children_named("itemref")) {
            let id = chapter.attribute("idref").unwrap_or_default();
            if !types.contains_key(id) {
                found.push(Finding::error("The order names a chapter that isn’t in the list", format!("{}, “{id}”", self.name)));
            }
        }
        Ok(())
    }
}

/// The name in the zip of what the package calls `href`, or `None` when it is on the web.
fn resolve(package: &str, href: &str) -> Option<String> {
    let href = href.split('#').next().unwrap_or_default();
    let has_scheme = href.split_once(':').is_some_and(|(scheme, _)| scheme.chars().all(|c| c.is_ascii_alphanumeric()));
    if href.is_empty() || has_scheme {
        return None;
    }
    let mut parts: Vec<&str> = package.split('/').collect();
    parts.pop();
    let href = unquoted(href);
    if href.starts_with('/') {
        parts.clear();
    }
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The text with `%20` and the like as what they stand for.
fn unquoted(text: &str) -> String {
    let (mut bytes, mut rest) = (Vec::new(), text.as_bytes());
    while let [first, more @ ..] = rest {
        let code = more.get(..2).filter(|_| *first == b'%').and_then(|code| u8::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &more[2..] } else { more };
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

/// Writes the book to `to` without what can be repaired.
pub(super) fn repair(from: &Path, to: &Path) -> Result<(), String> {
    let repair = || {
        let mut zip = Archive::open(from)?;
        let mut new = BTreeMap::new();
        if let Some((name, is_named)) = locate(&mut zip)? {
            if !is_named {
                new.insert(CONTAINER.to_string(), container(&name).into_bytes());
            }
            if let Ok(package) = open_package(&mut zip, name)? {
                if !package.has_identifier() {
                    new.extend(instead(&package.name, &package.text, &package.identified()));
                }
            }
        }
        zip.rewrite(to, Some((TYPE_FILE, TYPE)), &new)
    };
    repair().map_err(Trouble::why)
}

fn container(package: &str) -> String {
    let path = escape(package);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="{path}" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#
    )
}
