//! FB2: one XML file with the text, the notes, the pictures and the tags.

use super::archive::{Archive, Trouble};
use super::xml::{self, changed, element, Change, Element, Lines, Text};
use super::{instead, lines, BookEdit, BookTags, Gap, GapKind, Looked, JPEG};
use crate::checks::{Checked, Finding, Remedy, Weight};
use base64::prelude::{Engine, BASE64_STANDARD};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The parts of a name, in the order it is said.
const NAME: [&str; 3] = ["first-name", "middle-name", "last-name"];
/// The order of what `title-info` holds.
const ORDER: [&str; 11] =
    ["genre", "author", "book-title", "annotation", "keywords", "date", "coverpage", "lang", "src-lang", "translator", "sequence"];

/// What goes with the last picture in it, when nothing else is there.
const HOLLOW: [&str; 8] = ["p", "title", "subtitle", "coverpage", "a", "strong", "emphasis", "style"];

/// The book's name in its zip, if it is in one, and its text.
pub(super) fn open(path: &Path) -> Result<(Option<String>, Text), Trouble> {
    let mut start = [0; 2];
    let is_zip = File::open(path)?.read(&mut start)? == 2 && start == *b"PK";
    let (name, bytes) = if is_zip {
        let mut zip = Archive::open(path)?;
        let name = zip.names().iter().find(|name| name.to_lowercase().ends_with(".fb2")).cloned();
        let name = name.ok_or_else(|| Trouble::Broken("there is no .fb2 in the zip".into()))?;
        let bytes = zip.read(&name).expect("the name is from the zip")?;
        (Some(name), bytes)
    } else {
        (None, std::fs::read(path)?)
    };
    Ok((name, Text::decode(&bytes).map_err(Trouble::Broken)?))
}

/// The description and where the text it was read from begins. It is read alone,
/// if it can be: a book whose text is broken still has its tags.
fn description(source: &str) -> Result<(usize, Option<Element>), String> {
    const END: &str = "</description>";
    let alone = source.find("<description").and_then(|start| Some(start..start + source[start..].find(END)? + END.len()));
    let Some(range) = alone else {
        return Ok((0, whole(source)?.children.into_iter().find(|one| one.is("description"))));
    };
    let start = range.start;
    let root = xml::parse(&source[range], false).map_err(|e| format!("its description isn't well-formed: {}", e.why))?;
    Ok((start, Some(root)))
}

fn whole(source: &str) -> Result<Element, String> {
    let root = xml::parse(source, false).map_err(|e| format!("it isn't well-formed: line {}: {}", e.line, e.why))?;
    if root.is("FictionBook") { Ok(root) } else { Err("it isn't an FB2 inside".into()) }
}

pub(super) fn tags(source: &str) -> Result<BookTags, String> {
    let (start, description) = description(source)?;
    let info = description.as_ref().and_then(|one| one.child("title-info"));
    Ok(info.map(|info| tags_of(&source[start..], info)).unwrap_or_default())
}

fn tags_of(source: &str, info: &Element) -> BookTags {
    let text = |name| info.child(name).map(|one| one.text(source)).unwrap_or_default();
    let series = |name| info.child("sequence").and_then(|one| one.attribute(name)).map(super::one_line).unwrap_or_default();
    BookTags {
        title: text("book-title"),
        authors: info.children_named("author").map(|one| name_of(source, one)).filter(|name| !name.is_empty()).collect(),
        series: series("name"),
        number: if series("name").is_empty() { String::new() } else { super::number(&series("number")) },
        language: text("lang"),
        description: info.child("annotation").map(|one| paragraphs(source, one)).unwrap_or_default(),
    }
}

/// `First Middle Last`, or the nickname of one without a name.
fn name_of(source: &str, author: &Element) -> String {
    let part = |name| author.child(name).map(|one| one.text(source)).unwrap_or_default();
    let name = NAME.map(part).into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    if name.is_empty() { part("nickname") } else { name }
}

fn paragraphs(source: &str, annotation: &Element) -> String {
    let all: Vec<_> = annotation.children.iter().map(|one| one.text(source)).collect();
    if all.is_empty() { annotation.text(source) } else { lines(all.iter().map(String::as_str)) }
}

/// What is written in the book, with its notes.
pub(super) fn text(path: &Path) -> Option<String> {
    let (_, text) = open(path).ok()?;
    let root = text.parse(false).ok()?;
    Some(root.children_named("body").map(|body| body.raw_text(&text.text)).collect())
}

/// Writes the book with the tags of `edit` to `to`; `tags` is all they say then.
pub(super) fn write(from: &Path, to: &Path, tags: &BookTags, edit: &BookEdit) -> Result<(), String> {
    rewrite(from, to, |source| edited(source, tags, edit))
}

/// Writes the book to `to` with what `change` makes of its text.
fn rewrite(from: &Path, to: &Path, change: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    let (name, text) = open(from).map_err(Trouble::why)?;
    if text.broken {
        return Err("some of its letters aren't in the encoding it names, so it can't be changed without losing them".into());
    }
    let new = change(&text.text)?;
    match name {
        Some(name) => {
            let mut zip = Archive::open(from).map_err(Trouble::why)?;
            zip.rewrite(to, None, &instead(&name, &text, &new)).map_err(Trouble::why)
        }
        None => std::fs::write(to, text.encode(&new)).map_err(|e| e.to_string()),
    }
}

/// Writes the book to `to` with the picture, a JPEG, where its cover is missing.
pub(super) fn put_cover(from: &Path, to: &Path, picture: &[u8]) -> Result<(), String> {
    rewrite(from, to, |source| {
        let root = whole(source)?;
        let cover = gaps(source, &root).into_iter().find(|one| one.kind == GapKind::Cover);
        let Missing { href, image, data, .. } = cover.ok_or("its cover isn’t missing")?;
        let picture = BASE64_STANDARD.encode(picture);
        if let Some(data) = data {
            return Ok(changed(source, vec![data.with_attribute(source, "content-type", JPEG), (data.inner.clone(), picture)]));
        }
        let mut changes = Vec::new();
        // The book may name nothing where the cover is to be.
        let is_free = |id: &str| !root.all().any(|one| one.attribute("id") == Some(id));
        let id = if id_of(href).is_empty() {
            let free = std::iter::once("cover.jpg".to_string()).chain((2u32..).map(|n| format!("cover-{n}.jpg"))).find(|id| is_free(id)).expect("the numbers don't run out");
            changes.push(image.with_attribute(source, image.whole_name("href").unwrap_or("href"), &format!("#{free}")));
            free
        } else {
            id_of(href).to_string()
        };
        let name = format!("{}binary", root.prefix());
        let new = format!("\n<{name} id=\"{}\" content-type=\"{JPEG}\">{picture}</{name}>", quick_xml::escape::escape(id.as_str()));
        changes.push(root.added(source, root.children.last(), &new));
        Ok(changed(source, changes))
    })
}

/// Writes the book to `to` without what names the pictures that it hasn't got.
pub(super) fn take_gaps(from: &Path, to: &Path, cover: bool) -> Result<(), String> {
    rewrite(from, to, |source| {
        let root = whole(source)?;
        let gone: HashSet<_> = gaps(source, &root).into_iter().filter(|gap| gap.kind.is_taken(cover)).map(|gap| gap.href.to_string()).collect();
        let shows = |one: &Element| one.is("image") && one.attribute("href").is_some_and(|href| gone.contains(href));
        Ok(changed(source, root.without(source, &shows, &HOLLOW)))
    })
}

fn edited(source: &str, tags: &BookTags, edit: &BookEdit) -> Result<String, String> {
    let (start, description) = description(source)?;
    let part = &source[start..];
    let new_info = |prefix: &str| {
        let empty = format!("<{prefix}title-info></{prefix}title-info>");
        let info = xml::parse(&empty, false).expect("it is well-formed");
        changed(&empty, changes(&empty, &info, tags, edit))
    };
    let changes = match &description {
        Some(description) => match description.child("title-info") {
            Some(info) if !info.is_short(part) => changes(part, info, tags, edit),
            Some(short) => vec![(short.outer.clone(), new_info(short.prefix()))],
            None => vec![description.added(part, None, &new_info(description.prefix()))],
        },
        None => {
            let root = whole(source)?;
            let prefix = root.prefix();
            let new = format!("\n<{prefix}description>{}</{prefix}description>", new_info(prefix));
            vec![root.added(part, root.children_named("stylesheet").last(), &new)]
        }
    };
    Ok(source[..start].to_string() + &changed(part, changes))
}

fn changes(source: &str, info: &Element, tags: &BookTags, edit: &BookEdit) -> Vec<Change> {
    let prefix = info.prefix();
    let named = |name: &str| format!("{prefix}{name}");
    let mut changes = Vec::new();
    // New ones at one place go in the order they are put, which is that of `ORDER`.
    // What goes in place of the elements of this name; each empty one just goes.
    let mut put = |name: &str, old: &[&Element], new: &str| match old {
        [first, rest @ ..] => {
            changes.push(if new.is_empty() { first.removed(source) } else { (first.outer.clone(), new.to_string()) });
            changes.extend(rest.iter().map(|one| one.removed(source)));
        }
        [] if new.is_empty() => {}
        [] => {
            let place = ORDER.iter().position(|one| *one == name).unwrap_or(ORDER.len());
            let before = info.children.iter().rev().find(|child| ORDER[..=place].iter().any(|one| child.is(one)));
            changes.push(info.added(source, before, &format!("\n{new}")));
        }
    };
    // The first one, or all of them when they go: the next one would be read then.
    let old = |name: &str, goes: bool| info.children.iter().filter(|one| one.is(name)).take(if goes { usize::MAX } else { 1 }).collect::<Vec<_>>();
    if let Some(authors) = &edit.authors {
        let old = old("author", true);
        let author = |name: &String| match old.iter().find(|one| name_of(source, one) == *name) {
            // It may say more than the name.
            Some(one) => source[one.outer.clone()].to_string(),
            None => new_author(prefix, name),
        };
        put("author", &old, &authors.iter().map(author).collect::<Vec<_>>().join("\n"));
    }
    if let Some(title) = &edit.title {
        put("book-title", &old("book-title", false), &element(&named("book-title"), title));
    }
    if edit.description.is_some() {
        let inside: String = tags.description.lines().map(|line| element(&named("p"), line)).collect();
        let new = if inside.is_empty() { inside } else { format!("<{0}>{inside}</{0}>", named("annotation")) };
        put("annotation", &old("annotation", new.is_empty()), &new);
    }
    if let Some(language) = &edit.language {
        put("lang", &old("lang", language.is_empty()), &element(&named("lang"), language));
    }
    if edit.series.is_some() || edit.number.is_some() {
        let escape = |text: &str| quick_xml::escape::escape(text).into_owned();
        let number = if tags.number.is_empty() { String::new() } else { format!(" number=\"{}\"", escape(&tags.number)) };
        let new = if tags.series.is_empty() { String::new() } else { format!("<{} name=\"{}\"{number}/>", named("sequence"), escape(&tags.series)) };
        put("sequence", &old("sequence", new.is_empty()), &new);
    }
    changes
}

/// The last word is the last name; a single one is a nickname.
fn new_author(prefix: &str, name: &str) -> String {
    let named = |part: &str, text: &str| element(&format!("{prefix}{part}"), text);
    let words: Vec<_> = name.split(' ').collect();
    let inside = match &words[..] {
        [first, middle @ .., last] => {
            let [one, two, three] = NAME;
            named(one, first) + &named(two, &middle.join(" ")) + &named(three, last)
        }
        _ => named("nickname", name),
    };
    format!("<{prefix}author>{inside}</{prefix}author>")
}

/// What is wrong with the book.
pub(super) fn check(path: &Path) -> Result<Looked, String> {
    let mut gaps = Vec::new();
    let findings = look(path, &mut gaps)?;
    Ok(Looked { checked: Checked { findings, protected: false }, gaps })
}

fn look(path: &Path, missing: &mut Vec<Gap>) -> Result<Vec<Finding>, String> {
    let text = match open(path) {
        Ok((_, text)) => text,
        Err(Trouble::System(why)) => return Err(why),
        Err(Trouble::Broken(why)) => return Ok(vec![Finding::error("The file can’t be read", why)]),
    };
    let source = text.text.as_str();
    let root = match text.parse(false) {
        Ok(root) => root,
        Err(e) => return Ok(vec![Finding::error("The text isn’t well-formed XML", format!("line {}: {}", e.line, e.why))]),
    };
    if !root.is("FictionBook") {
        return Ok(vec![Finding::error("It isn’t an FB2 inside", format!("its root is {}", root.name))]);
    }
    let mut found = Vec::new();
    let bodies: Vec<_> = root.children_named("body").collect();
    if bodies.is_empty() {
        found.push(Finding::error("There is no text in the book", "body"));
    }
    let info = root.child("description").and_then(|one| one.child("title-info"));
    let tags = info.map(|info| tags_of(source, info)).unwrap_or_default();
    found.extend(missing_tags(&tags, "title-info"));
    if info.is_some_and(|info| !tags.authors.is_empty() && info.children_named("author").count() > tags.authors.len()) {
        // The tags show only the others, so there is nothing to write there.
        found.push(Finding::new("An author has no name", "title-info", Weight::Warning, Remedy::None));
    }
    for body in bodies.iter().filter(|body| body.child("section").is_none()) {
        found.push(match body.attribute("name") {
            Some("notes") => Finding::new("The notes have no section", "body “notes”", Weight::Warning, Remedy::None),
            Some(name) => Finding::new("A part of the text has no section", format!("body “{name}”"), Weight::Warning, Remedy::None),
            None => Finding::new("The text has no section", "body", Weight::Warning, Remedy::None),
        });
    }
    let lines = Lines::of(source);
    for Missing { href, image, data, kind, .. } in gaps(source, &root) {
        let what = if kind == GapKind::Cover { "The picture of the cover" } else { "A picture" };
        let (how, at) = data.map_or(("missing", image), |data| ("broken", data));
        found.push(Finding::new(format!("{what} is {how}"), format!("{href}, line {}", lines.at(at.outer.start)), Weight::Warning, Remedy::None));
        missing.push(Gap { name: href.into(), kind });
    }
    links(&lines, &root, &mut found);
    Ok(found)
}

/// What a reader needs of the tags and isn't there; `place` is where it would be.
pub(super) fn missing_tags(tags: &BookTags, place: &str) -> Vec<Finding> {
    let missing = [
        (tags.title.is_empty(), "No title", Weight::Error),
        (tags.authors.is_empty(), "No author", Weight::Warning),
        (tags.language.is_empty(), "No language", Weight::Warning),
    ];
    missing.into_iter().filter(|(is, ..)| *is).map(|(_, text, weight)| Finding::new(text, place, weight, Remedy::Tags)).collect()
}

/// A picture that the text names and that can't be shown.
struct Missing<'a> {
    href: &'a str,
    /// Where it is named first.
    image: &'a Element,
    /// What is there under this name, when that is no picture.
    data: Option<&'a Element>,
    kind: GapKind,
}

/// The id of the picture that a link names, which may be empty.
fn id_of(href: &str) -> &str {
    href.trim_start_matches('#')
}

fn gaps<'a>(source: &str, root: &'a Element) -> Vec<Missing<'a>> {
    let cover = root.all().filter(|one| one.is("coverpage")).flat_map(Element::all).find(|one| one.is("image")).map(|one| one.outer.start);
    let data: HashMap<_, _> = root.children_named("binary").filter_map(|one| Some((one.attribute("id")?, one))).collect();
    let mut seen = HashSet::new();
    let tell = |image: &'a Element| {
        let href = image.attribute("href").filter(|href| seen.insert(*href))?;
        let data = data.get(id_of(href)).copied();
        let kind = if cover == Some(image.outer.start) { GapKind::Cover } else { GapKind::Shown };
        let is_whole = data.is_some_and(|data| is_base64(&source[data.inner.clone()]));
        (!is_whole).then_some(Missing { href, image, data, kind })
    };
    root.all().filter(|one| one.is("image")).filter_map(tell).collect()
}

/// Whether the text is some bytes written as base64, all of them.
fn is_base64(text: &str) -> bool {
    let letters = text.bytes().filter(|byte| !byte.is_ascii_whitespace());
    let (mut count, mut fill) = (0usize, 0usize);
    for letter in letters {
        match letter {
            b'=' => fill += 1,
            // Nothing comes after the end.
            _ if fill > 0 => return false,
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' => count += 1,
            _ => return false,
        }
    }
    // Some programs leave the end out.
    count > 1 && count % 4 != 1 && (fill == 0 || (fill <= 2 && (count + fill) % 4 == 0))
}

fn links(lines: &Lines, root: &Element, found: &mut Vec<Finding>) {
    let ids: HashSet<_> = root.all().filter_map(|one| one.attribute("id")).collect();
    let mut seen = HashSet::new();
    for link in root.all().filter(|one| one.is("a")) {
        let Some(target) = link.attribute("href").and_then(|href| href.strip_prefix('#')) else { continue };
        if !ids.contains(target) && seen.insert(target) {
            let place = format!("#{target}, line {}", lines.at(link.outer.start));
            found.push(Finding::new("A link leads nowhere", place, Weight::Warning, Remedy::None));
        }
    }
}
