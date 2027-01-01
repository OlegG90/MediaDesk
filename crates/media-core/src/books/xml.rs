//! XML as books have it: read into a tree that remembers where each element is,
//! so that one of them can be changed and all else stays letter for letter.

use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8};
use quick_xml::escape::{escape, resolve_html5_entity, resolve_xml_entity, unescape_with};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::ops::Range;

/// Deeper than any book goes; a file made to be deeper isn't one.
const DEPTH: usize = 500;

/// What isn't well-formed, and where.
#[derive(Debug, PartialEq)]
pub(super) struct Malformed {
    pub why: String,
    pub line: usize,
}

/// The text of a file, and how it was written there.
pub(super) struct Text {
    pub text: String,
    encoding: &'static Encoding,
    mark: &'static [u8],
    /// Some of the bytes mean nothing in the encoding the file names.
    pub broken: bool,
}

impl Text {
    /// Reads the text in the encoding the file itself names.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (encoding, mark): (_, &'static [u8]) = match bytes {
            [0xEF, 0xBB, 0xBF, ..] => (UTF_8, &[0xEF, 0xBB, 0xBF]),
            [0xFF, 0xFE, ..] => (UTF_16LE, &[0xFF, 0xFE]),
            [0xFE, 0xFF, ..] => (UTF_16BE, &[0xFE, 0xFF]),
            [b'<', 0, ..] => (UTF_16LE, &[]),
            [0, b'<', ..] => (UTF_16BE, &[]),
            _ => (named(bytes)?, &[]),
        };
        let (text, broken) = encoding.decode_without_bom_handling(&bytes[mark.len()..]);
        Ok(Text { text: text.into_owned(), encoding, mark, broken })
    }

    /// The bytes of another text, written as this one was. A letter that the
    /// encoding doesn't have becomes a reference to it, such as `&#1111;`.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut bytes = self.mark.to_vec();
        match self.encoding {
            e if e == UTF_16LE => bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
            e if e == UTF_16BE => bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
            e => bytes.extend_from_slice(&e.encode(text).0),
        }
        bytes
    }

    /// The tree of the text. `html` is for pages, which may use the names that
    /// HTML has for characters.
    pub fn parse(&self, html: bool) -> Result<Element, Malformed> {
        if self.broken {
            let at = self.text.find('\u{FFFD}').unwrap_or(0);
            return Err(Malformed { why: format!("some letters aren't in {}", self.encoding.name()), line: line(&self.text, at) });
        }
        parse(&self.text, html)
    }
}

/// The encoding that the first line names; UTF-8 without one.
fn named(bytes: &[u8]) -> Result<&'static Encoding, String> {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]);
    let declaration = start.trim_start().strip_prefix("<?xml").and_then(|rest| rest.split_once("?>")).map_or("", |(inside, _)| inside);
    let Some((_, rest)) = declaration.split_once("encoding") else { return Ok(UTF_8) };
    let label = rest.trim_start().trim_start_matches('=').trim_start();
    let label = label.trim_start_matches(['"', '\'']).split(['"', '\'']).next().unwrap_or_default();
    match Encoding::for_label(label.as_bytes()) {
        // The bytes would have shown it.
        Some(e) if e == UTF_16LE || e == UTF_16BE => Ok(UTF_8),
        Some(encoding) => Ok(encoding),
        None => Err(format!("its encoding, {label}, isn't known")),
    }
}

/// The number of the line that has the byte `at`, from one.
fn line(text: &str, at: usize) -> usize {
    text.as_bytes()[..at.min(text.len())].iter().filter(|&&byte| byte == b'\n').count() + 1
}

/// Where the lines of a text end, for asking about many places in it.
pub(super) struct Lines(Vec<usize>);

impl Lines {
    pub fn of(text: &str) -> Self {
        Lines(text.match_indices('\n').map(|(at, _)| at).collect())
    }

    /// The number of the line that has the byte `at`, from one.
    pub fn at(&self, at: usize) -> usize {
        self.0.partition_point(|&end| end < at) + 1
    }
}

/// What a name stands for, by XML or by HTML.
pub(super) fn any_entity(name: &str) -> Option<&'static str> {
    resolve_xml_entity(name).or_else(|| resolve_html5_entity(name))
}

/// The name without what stands before a colon.
fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, name)| name)
}

/// An element, with its place in the text it was read from.
#[derive(Debug, Default)]
pub(super) struct Element {
    /// As written, with its prefix.
    pub name: String,
    attributes: Vec<(String, String)>,
    /// From the first letter of its tag to the last of its end.
    pub outer: Range<usize>,
    /// What is between the tags; for `<a/>` it is where that ends.
    pub inner: Range<usize>,
    pub children: Vec<Element>,
}

impl Element {
    pub fn is(&self, name: &str) -> bool {
        local(&self.name) == name
    }

    /// The prefix with its colon, or nothing.
    pub fn prefix(&self) -> &str {
        &self.name[..self.name.len() - local(&self.name).len()]
    }

    /// The value of an attribute, whatever its prefix.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| local(key) == name).map(|(_, value)| value.as_str())
    }

    /// The name of an attribute as it is written, with its prefix.
    pub fn whole_name(&self, name: &str) -> Option<&str> {
        self.attributes.iter().map(|(key, _)| key.as_str()).find(|key| local(key) == name)
    }

    /// Whether the attribute is there under exactly this name.
    pub fn declares(&self, name: &str) -> bool {
        self.attributes.iter().any(|(key, _)| key == name)
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.is(name))
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.is(name))
    }

    /// This one and all in it, in the order of the text.
    pub fn all(&self) -> impl Iterator<Item = &Element> {
        let mut waiting = vec![self];
        std::iter::from_fn(move || {
            let next = waiting.pop()?;
            waiting.extend(next.children.iter().rev());
            Some(next)
        })
    }

    /// The words in it and in what it holds, with single spaces.
    pub fn text(&self, source: &str) -> String {
        super::one_line(&self.raw_text(source))
    }

    /// The same with the spaces and the lines as they are.
    pub fn raw_text(&self, source: &str) -> String {
        let mut reader = Reader::from_str(&source[self.inner.clone()]);
        let mut text = String::new();
        while let Ok(event) = reader.read_event() {
            match event {
                Event::Text(part) => text.push_str(&part),
                Event::CData(part) => text.push_str(&part),
                Event::GeneralRef(name) => {
                    let raw = format!("&{};", &*name);
                    text.push_str(&unescape_with(&raw, any_entity).unwrap_or_default());
                }
                Event::Eof => break,
                _ => {}
            }
        }
        text
    }

    /// Whether it is written as `<a/>`.
    pub fn is_short(&self, source: &str) -> bool {
        self.inner.start == self.outer.end && source[self.outer.clone()].ends_with("/>")
    }

    /// The change that puts `inside`, which is XML, in place of what it holds.
    pub fn filled(&self, source: &str, inside: &str) -> Change {
        if !self.is_short(source) {
            return (self.inner.clone(), inside.into());
        }
        let tag = source[self.outer.clone()].trim_end_matches("/>").trim_end();
        (self.outer.clone(), format!("{tag}>{inside}</{}>", self.name))
    }

    /// The change that adds `more`, which is XML, after the child `after`, or
    /// before all of them.
    pub fn added(&self, source: &str, after: Option<&Element>, more: &str) -> Change {
        if self.is_short(source) {
            return self.filled(source, more);
        }
        let at = after.map_or(self.inner.start, |child| child.outer.end);
        (at..at, more.into())
    }

    /// The change that writes an attribute into its tag, over the old one.
    pub fn with_attribute(&self, source: &str, name: &str, value: &str) -> Change {
        let new = format!("{name}=\"{}\"", escape(value));
        let mut at = self.outer.start + 1 + self.name.len();
        let first = at;
        // `name = "value"`, with any space around its parts.
        while let Some((before, rest)) = source[at..self.inner.start].split_once('=') {
            let (inside, quoted) = (rest.trim_start(), before.trim());
            let Some(quote) = inside.chars().next().filter(|c| ['"', '\''].contains(c)) else { break };
            let Some(length) = inside[1..].find(quote) else { break };
            let end = at + before.len() + 1 + (rest.len() - inside.len()) + length + 2;
            if quoted == name {
                return (at + before.len() - before.trim_start().len()..end, new);
            }
            at = end;
        }
        (first..first, format!(" {new}"))
    }

    /// The changes that take out each element that `goes` in this one, and those of
    /// the names in `hollow` that nothing else is left in. One with an id stays:
    /// a link may lead to it.
    pub fn without(&self, source: &str, goes: &dyn Fn(&Element) -> bool, hollow: &[&str]) -> Vec<Change> {
        fn is_gone(one: &Element, source: &str, goes: &dyn Fn(&Element) -> bool, hollow: &[&str]) -> bool {
            let may_go = || hollow.contains(&local(&one.name)) && one.attribute("id").is_none() && !one.children.is_empty();
            let is_left = || one.children.iter().any(|child| !is_gone(child, source, goes, hollow)) || !one.raw_text(source).trim().is_empty();
            goes(one) || (may_go() && !is_left())
        }
        let (mut changes, mut waiting) = (Vec::new(), vec![self]);
        while let Some(one) = waiting.pop() {
            match is_gone(one, source, goes, hollow) {
                // The words on its two sides stay apart.
                true if source[one.outer.end..].starts_with(char::is_whitespace) => changes.push(one.removed(source)),
                true => changes.push((one.outer.clone(), String::new())),
                false => waiting.extend(&one.children),
            }
        }
        changes
    }

    /// The change that takes it out, with the space before it.
    pub fn removed(&self, source: &str) -> Change {
        (source[..self.outer.start].trim_end().len()..self.outer.end, String::new())
    }
}

/// What a part of the text is to be replaced by.
pub(super) type Change = (Range<usize>, String);

/// The text with the changes, which don't overlap. Those at one place go in
/// the order they were given.
pub(super) fn changed(source: &str, mut changes: Vec<Change>) -> String {
    changes.sort_by_key(|(range, _)| range.start);
    let (mut text, mut at) = (String::with_capacity(source.len()), 0);
    for (range, new) in changes {
        text.push_str(&source[at..range.start.max(at)]);
        text.push_str(&new);
        at = range.end.max(at);
    }
    text.push_str(&source[at..]);
    text
}

/// `<name>text</name>`, or nothing for an empty text.
pub(super) fn element(name: &str, text: &str) -> String {
    if text.is_empty() { String::new() } else { format!("<{name}>{}</{name}>", escape(text)) }
}

/// Reads the whole text, which has to be well-formed.
pub(super) fn parse(source: &str, html: bool) -> Result<Element, Malformed> {
    let mut reader = Reader::from_str(source);
    reader.config_mut().check_comments = true;
    // The elements that are open, the last one innermost, inside a made-up one.
    let mut open = vec![Element::default()];
    let mut entities: Vec<String> = Vec::new();
    loop {
        let from = reader.buffer_position() as usize;
        let failed = |why: String| Malformed { why, line: line(source, from) };
        let event = reader.read_event().map_err(|e| Malformed { why: e.to_string(), line: line(source, reader.error_position() as usize) })?;
        let to = reader.buffer_position() as usize;
        let known = |name: &str| {
            let own = || entities.iter().any(|one| one == name).then_some("");
            resolve_xml_entity(name).or_else(own).or_else(|| resolve_html5_entity(name).filter(|_| html))
        };
        match event {
            Event::Start(tag) => {
                if open.len() > DEPTH {
                    return Err(failed("its elements go too deep".into()));
                }
                open.push(read_tag(&tag, from..to, known).map_err(failed)?);
            }
            Event::Empty(tag) => {
                let element = read_tag(&tag, from..to, known).map_err(failed)?;
                last(&mut open).children.push(element);
            }
            Event::End(_) => {
                let mut element = open.pop().unwrap_or_default();
                element.inner.end = from;
                element.outer.end = to;
                last(&mut open).children.push(element);
            }
            Event::Text(text) => {
                if open.len() == 1 && !text.trim().is_empty() {
                    return Err(failed("there is text outside of it all".into()));
                }
                if text.chars().any(|c| c < ' ' && !matches!(c, '\t' | '\n' | '\r')) {
                    return Err(failed("there is a character that XML doesn't allow".into()));
                }
            }
            Event::GeneralRef(name) => {
                unescape_with(&format!("&{};", &*name), known).map_err(|_| failed(format!("&{}; means nothing", &*name)))?;
            }
            Event::DocType(text) => {
                let own = text.split("<!ENTITY").skip(1).filter_map(|rest| rest.split_whitespace().next());
                entities = own.map(str::to_string).collect();
            }
            Event::Eof => {
                if open.len() > 1 {
                    return Err(failed(format!("<{}> isn't closed", last(&mut open).name)));
                }
                let mut roots = std::mem::take(&mut open[0].children);
                return match roots.len() {
                    1 => Ok(roots.remove(0)),
                    0 => Err(failed("there is nothing in it".into())),
                    _ => Err(Malformed { why: "it has more than one root".into(), line: line(source, roots[1].outer.start) }),
                };
            }
            _ => {}
        }
    }
}

fn last(open: &mut [Element]) -> &mut Element {
    open.last_mut().expect("the made-up one stays")
}

/// Reads a tag, whose names and values have to be as XML wants them.
fn read_tag<'e>(tag: &BytesStart, at: Range<usize>, known: impl Fn(&str) -> Option<&'e str>) -> Result<Element, String> {
    let name = tag.name().as_ref().to_string();
    if !name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        return Err(format!("<{name}> isn't a name"));
    }
    let mut attributes = Vec::new();
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(|e| format!("in <{name}>, {e}"))?;
        if attribute.value.contains('<') {
            return Err(format!("in <{name}>, a value isn't closed"));
        }
        let value = unescape_with(&attribute.value, &known).map_err(|e| format!("in <{name}>, {e}"))?;
        attributes.push((attribute.key.as_ref().to_string(), value.into_owned()));
    }
    Ok(Element { name, attributes, inner: at.end..at.end, outer: at, children: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_leaves_all_else_as_it_was() {
        let source = "<a>\n  <b x='1'>old</b>\n  <c/>\n  <d>gone</d>\n</a>";
        let root = parse(source, false).unwrap();
        let (b, c) = (root.child("b").unwrap(), root.child("c").unwrap());
        let changes = vec![
            root.child("d").unwrap().removed(source),
            b.filled(source, "new"),
            c.filled(source, &element("e", "1 < 2")),
            root.added(source, Some(b), "<n/>"),
        ];
        assert_eq!(changed(source, changes), "<a>\n  <b x='1'>new</b><n/>\n  <c><e>1 &lt; 2</e></c>\n</a>");
        assert_eq!(b.attribute("x"), Some("1"));
    }

    #[test]
    fn writes_an_attribute_over_the_old_one() {
        for (source, wanted) in [
            ("<a x='1' id=\"old\" y='2'/>", "<a x='1' id=\"n\" y='2'/>"),
            ("<a x='id=\"z\"'\n\tid = ''>t</a>", "<a x='id=\"z\"'\n\tid=\"n\">t</a>"),
            ("<a xid='1'/>", "<a id=\"n\" xid='1'/>"),
            ("<a>t</a>", "<a id=\"n\">t</a>"),
        ] {
            let root = parse(source, false).unwrap();
            assert_eq!(changed(source, vec![root.with_attribute(source, "id", "n")]), wanted);
        }
    }

    #[test]
    fn says_what_is_not_well_formed_and_where() {
        for (source, at) in [
            ("<a>\n<b></a>", 2),
            ("<a>", 1),
            ("", 1),
            ("<a/>\n<b/>", 2),
            ("<a/>x", 1),
            ("<a>&nbsp;</a>", 1),
            ("<a>\nBed & Breakfast</a>", 2),
            ("<a x='1' x='2'/>", 1),
            ("<a x=1/>", 1),
            ("<a x='<'/>", 1),
            ("<a x='&no;'/>", 1),
            ("<a>\u{1}</a>", 1),
            ("<a><1/></a>", 1),
        ] {
            assert_eq!(parse(source, false).map(|_| ()).unwrap_err().line, at, "{source}");
        }
    }

    #[test]
    fn a_page_may_use_the_names_of_html() {
        let page = "<?xml version='1.0'?><!DOCTYPE html [<!ENTITY own 'x'>]><!-- a --><p title='&eacute;'>a&nbsp;b&#160;&own;</p>";
        assert!(parse(page, true).is_ok());
        assert_eq!(parse("<p>a&amp;b <i>c</i>\n&eacute;</p>", true).unwrap().text("<p>a&amp;b <i>c</i>\n&eacute;</p>"), "a&b c é");
    }

    #[test]
    fn keeps_the_encoding_of_the_file() {
        let source = "<?xml version=\"1.0\" encoding=\"windows-1251\"?><a>Зоря</a>";
        let bytes = encoding_rs::WINDOWS_1251.encode(source).0.into_owned();
        let text = Text::decode(&bytes).unwrap();
        assert_eq!((text.text.as_str(), text.broken), (source, false));
        assert_eq!(text.encode(source), bytes);
        assert!(text.encode("<a>é</a>").ends_with(b"<a>&#233;</a>"));

        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain("<a>Ї</a>".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let text = Text::decode(&wide).unwrap();
        assert_eq!((text.text.as_str(), text.encode(&text.text)), ("<a>Ї</a>", wide));

        assert!(Text::decode(b"<a>\n\xFF</a>").unwrap().parse(false).is_err_and(|e| e.line == 2));
        assert!(Text::decode(b"<?xml version='1.0' encoding='no-such'?><a/>").is_err());
    }
}
