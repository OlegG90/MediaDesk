//! EPUB: a zip with pages, pictures and a package, which lists them all, says
//! in which order they are read, and has the tags.

use super::archive::{Archive, Trouble};
use super::fb2::missing_tags;
use super::xml::{any_entity, changed, Change, Element, Malformed, Text};
use super::{instead, lines, one_line, BookEdit, BookInfo, BookTags, Gap, GapKind, Looked, JPEG};
use crate::checks::{Checked, Finding, Remedy, Weight};
use quick_xml::escape::{escape, unescape_with};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::path::Path;

const TYPE: &[u8] = b"application/epub+zip";
const TYPE_FILE: &str = "mimetype";
const CONTAINER: &str = "META-INF/container.xml";
const ENCRYPTION: &str = "META-INF/encryption.xml";
/// The ways to obfuscate fonts, which readers undo by themselves.
const OBFUSCATED: [&str; 2] = ["http://www.idpf.org/2008/embedding", "http://ns.adobe.com/pdf/enc#RC"];
const DC: &str = "http://purl.org/dc/elements/1.1/";
/// What holds the text of a book and how it looks, by the ends of the names.
const TEXTS: [&str; 6] = [".xhtml", ".html", ".htm", ".xml", ".svg", ".css"];
/// What shows a picture on a page, each with the attribute that names it.
const SHOW: [(&str, &str); 5] = [("img", "src"), ("image", "href"), ("object", "data"), ("source", "src"), ("embed", "src")];
/// What goes with the last picture in it, when nothing else is there.
const HOLLOW: [&str; 11] = ["p", "div", "span", "a", "svg", "g", "figure", "picture", "center", "em", "strong"];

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

    /// What gives the package an identifier of its own, which its root points to:
    /// the changes, and the new elements.
    fn identified(&self) -> (Vec<Change>, Vec<String>) {
        let source = self.source();
        let identifier = new_identifier();
        let wanted = self.root.attribute("unique-identifier").filter(|id| !id.is_empty());
        // There may be an empty one.
        if let Some(one) = self.named("identifier").find(|one| wanted.is_some() && one.attribute("id") == wanted) {
            return (vec![one.filled(source, &identifier)], Vec::new());
        }
        let id = wanted.filter(|id| self.is_free(id)).map_or_else(|| self.free_id("book-id"), str::to_string);
        let mut changes = Vec::new();
        if wanted != Some(id.as_str()) {
            changes.push(self.root.with_attribute(source, "unique-identifier", &id));
        }
        let new = self.new_dc("identifier", &identifier).replacen('>', &format!(" id=\"{}\">", escape(id.as_str())), 1);
        (changes, vec![new])
    }

    fn items(&self) -> impl Iterator<Item = &Element> {
        self.root.child("manifest").into_iter().flat_map(|manifest| manifest.children_named("item"))
    }

    /// The line of the list with the picture of the cover.
    fn cover(&self) -> Option<&Element> {
        let is_cover = |item: &&Element| item.attribute("properties").is_some_and(|all| all.split(' ').any(|one| one == "cover-image"));
        let id = self.calibre("cover").and_then(|meta| meta.attribute("content"));
        self.items().find(is_cover).or_else(|| self.items().find(|item| id.is_some() && item.attribute("id") == id))
    }

    /// The pictures of the list that aren't in the zip, each with its line there.
    fn gaps(&self, zip: &mut Archive) -> Result<Vec<(&Element, Gap)>, Trouble> {
        let pictures = self.items().filter(|item| item.attribute("media-type").is_some_and(|media| media.starts_with("image/")));
        let missing: Vec<_> = pictures
            .filter_map(|item| Some((item, resolve(&self.name, item.attribute("href")?)?)))
            .filter(|(_, name)| !zip.has(name))
            .collect();
        if missing.is_empty() {
            return Ok(Vec::new());
        }
        let cover = self.cover().map(|item| item.outer.start);
        let texts: Vec<_> = texts(zip)?.iter().map(|(_, text)| searchable(&text.text)).collect();
        let is_named = |name: &str| texts.iter().any(|text| names(text, name));
        let gaps = missing.into_iter().map(|(item, name)| {
            let kind = match () {
                () if cover == Some(item.outer.start) => GapKind::Cover,
                () if self.is_used(item) || is_named(&name) => GapKind::Shown,
                () => GapKind::Listed,
            };
            (item, Gap { name, kind })
        });
        Ok(gaps.collect())
    }

    /// Whether anything else in the package names the line of the list.
    fn is_used(&self, item: &Element) -> bool {
        let Some(id) = item.attribute("id") else { return false };
        let names = |one: &Element| ["idref", "fallback", "content", "media-overlay"].iter().any(|name| one.attribute(name) == Some(id));
        self.root.all().filter(|one| one.outer != item.outer).any(names)
    }
}

/// Whether the text has the name of the picture, wherever it stands: one that may
/// be shown isn't called useless.
fn names(searchable: &str, picture: &str) -> bool {
    searchable.contains(&picture.rsplit('/').next().unwrap_or_default().to_lowercase())
}

fn searchable(text: &str) -> String {
    unquoted(text).replace("&amp;", "&").to_lowercase()
}

/// The pages and the styles of the book that can be read, with their names.
fn texts(zip: &mut Archive) -> Result<Vec<(String, Text)>, Trouble> {
    let is_text = |name: &&String| !name.starts_with("META-INF/") && TEXTS.iter().any(|end| name.to_lowercase().ends_with(end));
    let names: Vec<_> = zip.names().iter().filter(is_text).cloned().collect();
    let mut all = Vec::new();
    for name in names {
        match zip.read(&name).expect("the name is from the zip") {
            Err(Trouble::Broken(_)) => {}
            bytes => all.extend(Text::decode(&bytes?).ok().map(|text| (name, text))),
        }
    }
    Ok(all)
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
pub(super) fn check(path: &Path) -> Result<Looked, String> {
    let (mut found, mut gaps) = (Vec::new(), Vec::new());
    let protected = match look(path, &mut found, &mut gaps) {
        Ok(protected) => protected,
        Err(Trouble::System(why)) => return Err(why),
        Err(Trouble::Broken(why)) => {
            found.push(Finding::error("The file can’t be read", why));
            false
        }
    };
    Ok(Looked { checked: Checked { findings: if protected { Vec::new() } else { found }, protected }, gaps })
}

fn repairable(text: &str, place: impl Into<String>) -> Finding {
    Finding::new(text, place, Weight::Error, Remedy::Repair)
}

/// Adds what is wrong with the book, and tells whether it is protected.
fn look(path: &Path, found: &mut Vec<Finding>, gaps: &mut Vec<Gap>) -> Result<bool, Trouble> {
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
    for (_, gap) in package.gaps(&mut zip)? {
        let text = if gap.kind == GapKind::Cover { "The picture of the cover is missing from the file" } else { "A picture is missing from the file" };
        let remedy = if gap.kind == GapKind::Listed { Remedy::Repair } else { Remedy::None };
        found.push(Finding::new(text, &gap.name, Weight::Warning, remedy));
        gaps.push(gap);
    }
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
        let items: Vec<_> = self.items().collect();
        let types: HashMap<_, _> = items.iter().filter_map(|item| Some((item.attribute("id")?, *item))).collect();
        for item in &items {
            let Some(name) = item.attribute("href").and_then(|href| resolve(&self.name, href)) else { continue };
            let media = item.attribute("media-type").unwrap_or_default();
            let is_page = media == "application/xhtml+xml";
            if !zip.has(&name) {
                // The pictures are told of apart: a book can be read without them.
                if !media.starts_with("image/") {
                    found.push(Finding::error(format!("{} is missing from the file", if is_page { "A chapter" } else { "A file" }), name));
                }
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
                let (mut changes, added) = if package.has_identifier() { Default::default() } else { package.identified() };
                let useless = package.gaps(&mut zip)?.into_iter().filter(|(_, gap)| gap.kind == GapKind::Listed);
                changes.extend(useless.map(|(item, _)| item.removed(package.source())));
                if !changes.is_empty() || !added.is_empty() {
                    new.extend(instead(&package.name, &package.text, &package.changed(changes, &added)));
                }
            }
        }
        zip.rewrite(to, Some((TYPE_FILE, TYPE)), &new)
    };
    repair().map_err(Trouble::why)
}

/// Writes the book to `to` with the picture, a JPEG, where its cover is missing.
pub(super) fn put_cover(from: &Path, to: &Path, picture: Vec<u8>) -> Result<(), String> {
    let put = || {
        let mut zip = Archive::open(from)?;
        let package = find_package(&mut zip)?;
        let gap = package.gaps(&mut zip)?.into_iter().find(|(_, gap)| gap.kind == GapKind::Cover);
        let (item, gap) = gap.ok_or_else(|| Trouble::Broken("its cover isn’t missing".into()))?;
        let mut new = BTreeMap::from([(gap.name, picture)]);
        if item.attribute("media-type") != Some(JPEG) {
            let source = package.source();
            new.extend(instead(&package.name, &package.text, &changed(source, vec![item.with_attribute(source, "media-type", JPEG)])));
        }
        zip.rewrite(to, None, &new)
    };
    put().map_err(Trouble::why)
}

/// Writes the book to `to` without what names the pictures that it hasn't got.
pub(super) fn take_gaps(from: &Path, to: &Path, cover: bool) -> Result<(), String> {
    let take = || {
        let mut zip = Archive::open(from)?;
        let package = find_package(&mut zip)?;
        let source = package.source();
        let gaps: Vec<_> = package.gaps(&mut zip)?.into_iter().filter(|(_, gap)| gap.kind.is_taken(cover)).collect();
        let names: HashSet<_> = gaps.iter().map(|(_, gap)| gap.name.as_str()).collect();
        let mut new = BTreeMap::new();
        for (name, text) in texts(&mut zip)? {
            if let Some(changed) = without(&name, &text, &names).map_err(Trouble::Broken)? {
                new.extend(instead(&name, &text, &changed));
            }
        }
        let ids: HashSet<_> = gaps.iter().filter_map(|(item, _)| item.attribute("id")).collect();
        let about = |meta: &&Element| {
            let refined = meta.attribute("refines").and_then(|id| id.strip_prefix('#'));
            let cover = meta.attribute("content").filter(|_| meta.attribute("name") == Some("cover"));
            [refined, cover].into_iter().flatten().any(|id| ids.contains(id))
        };
        let gone = gaps.iter().map(|(item, _)| *item).chain(package.metas().filter(about));
        let changes = gone.map(|one| one.removed(source)).collect();
        new.extend(instead(&package.name, &package.text, &changed(source, changes)));
        zip.rewrite(to, None, &new)
    };
    take().map_err(Trouble::why)
}

/// The page or the style `name` without the pictures, or `None` when it has none
/// of them. Fails when it names one and can't be changed.
fn without(name: &str, text: &Text, pictures: &HashSet<&str>) -> Result<Option<String>, String> {
    let source = text.text.as_str();
    let is_one = |href: &str| resolve(name, href).is_some_and(|name| pictures.contains(name.as_str()));
    if name.to_lowercase().ends_with(".css") {
        let new = without_urls(source, &is_one);
        return if new.is_some() && text.broken { Err(format!("{name} can’t be changed without losing some of its letters")) } else { Ok(new) };
    }
    let root = match text.parse(true) {
        Ok(root) => root,
        Err(e) if pictures.iter().any(|picture| names(&searchable(source), picture)) => return Err(format!("{name}, which names it, isn’t well-formed: {}", e.why)),
        Err(_) => return Ok(None),
    };
    // What is in an object is shown in place of a picture that isn't there.
    let is_filled = |one: &Element| one.is("object") && !(one.children.is_empty() && one.raw_text(source).trim().is_empty());
    let shows = |one: &Element| SHOW.iter().any(|(tag, attribute)| one.is(tag) && one.attribute(attribute).is_some_and(is_one)) && !is_filled(one);
    let mut changes = root.without(source, &shows, &HOLLOW);
    let gone: Vec<_> = changes.iter().map(|(range, _)| range.clone()).collect();
    for one in root.all().filter(|one| !gone.iter().any(|range| range.contains(&one.outer.start))) {
        if let Some(style) = one.attribute("style").and_then(|style| without_urls(style, &is_one)) {
            changes.push(one.with_attribute(source, "style", &style));
        }
        if one.is("style") && !one.inner.is_empty() {
            changes.extend(without_urls(&source[one.inner.clone()], &is_one).map(|style| (one.inner.clone(), style)));
        }
    }
    Ok((!changes.is_empty()).then(|| changed(source, changes)))
}

/// The style with `none` for each `url(…)` that is one of them.
fn without_urls(style: &str, is_one: &dyn Fn(&str) -> bool) -> Option<String> {
    let (mut new, mut at) = (String::new(), 0);
    while let Some(start) = style[at..].find("url(").map(|start| at + start) {
        let Some(end) = style[start..].find(')').map(|end| start + end + 1) else { break };
        let href = style[start + 4..end - 1].trim().trim_matches(['"', '\'']);
        new.push_str(&style[at..start]);
        new.push_str(if is_one(href) { "none" } else { &style[start..end] });
        at = end;
    }
    new.push_str(&style[at..]);
    (new != style).then_some(new)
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
