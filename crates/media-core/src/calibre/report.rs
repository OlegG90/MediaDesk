//! What a check of a library says: the findings, by what they are.

use crate::checks::Weight;
use serde::{Deserialize, Serialize};

/// The groups of findings, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Missing,
    Damaged,
    Pictures,
    Unknown,
    Empty,
    Traces,
    Same,
    Named,
    Gone,
    Back,
    Changed,
    New,
}

impl Kind {
    /// Its name, and what it means.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Kind::Missing => ("Books without their file", "Calibre lists them, and the file isn’t there"),
            Kind::Damaged => ("Damaged books", "The file can’t be read, or a part of it is missing"),
            Kind::Pictures => ("Pictures that the book hasn’t got", "It names them, and they aren’t in the file. The text is whole"),
            Kind::Unknown => ("Files that Calibre doesn’t know", "They are in its folders and not in metadata.db"),
            Kind::Empty => ("Folders without a book", "Only a cover or nothing is left in them"),
            Kind::Traces => ("Traces of syncing", "Conflict copies, files that didn’t finish, empty files"),
            Kind::Same => ("The same file in several books", "Byte for byte"),
            Kind::Named => ("Another title or author in the file", "Other programs may not recognise such a book"),
            Kind::Gone => ("Gone", "In the snapshot, and no longer here"),
            Kind::Back => ("Back after it was removed", "An earlier snapshot had it, a later one didn’t"),
            Kind::Changed => ("Changed", "The same place, other contents"),
            Kind::New => ("New", "In no snapshot"),
        }
    }

    /// How bad it is; `None` for what is only said.
    pub fn weight(self) -> Option<Weight> {
        match self {
            Kind::Missing | Kind::Damaged | Kind::Gone => Some(Weight::Error),
            Kind::New => None,
            _ => Some(Weight::Warning),
        }
    }
}

/// What is done about a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fix {
    /// As Check books does it.
    Repair,
    /// Puts Calibre's cover into the book.
    Cover,
    /// Takes out of the book what names a picture that isn't there.
    Gaps,
    Delete,
    /// Writes the title and the authors of the record into the book.
    Tags,
}

/// What a finding is, as far as it tells what can be done about it. They are
/// shown in this order in their group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Case {
    /// Only said, such as what has changed since a snapshot.
    #[default]
    Said,
    Lost,
    Repairable,
    /// The file has no title, and the record does.
    Untitled,
    Broken,
    NoCover,
    /// A picture that is listed and never shown.
    Listed,
    Gap,
    /// Of syncing, and nothing is lost with it.
    Leftover,
    /// Of syncing, and the only one of its kind.
    Differs,
    /// The same as a file of a book.
    Copy,
    OnlyCopy,
    NoBook,
    Twice,
    /// The names of the same people, of which one side has more parts.
    NamedCloser,
    NamedOtherwise,
}

impl Case {
    /// What these are and what helps, what the app can do, and whether that is
    /// what the user most likely wants.
    fn words(self) -> (&'static str, Option<Fix>, bool) {
        match self {
            Case::Said => ("", None, false),
            Case::Lost => ("Put the file back from a backup, or remove the book in Calibre.", None, false),
            Case::Repairable => ("These can be put right. The text stays as it is.", Some(Fix::Repair), true),
            Case::Untitled => ("The title is missing inside the book. Calibre has it.", Some(Fix::Tags), true),
            Case::Broken => ("Only another copy of the book helps.", None, false),
            Case::NoCover => ("The cover is missing inside the book. Calibre has it beside the book.", Some(Fix::Cover), true),
            Case::Listed => ("The book lists these pictures and never shows them.", Some(Fix::Repair), true),
            Case::Gap => ("Nobody has these pictures here. Another copy of the book may have them.", Some(Fix::Gaps), false),
            Case::Leftover => ("Nothing is lost with these.", Some(Fix::Delete), true),
            Case::Differs => ("Look at these first: they aren’t the same as a file that is here.", Some(Fix::Delete), false),
            Case::Copy => ("Calibre has these books: the same file, or the same text.", Some(Fix::Delete), true),
            Case::OnlyCopy => ("The only copies here. Add them in Calibre, then check again.", None, false),
            Case::NoBook => ("No book is lost with these.", Some(Fix::Delete), true),
            Case::Twice => ("Remove the one you don’t need in Calibre.", None, false),
            Case::NamedCloser => ("The same people, with a name or an initial more or less.", Some(Fix::Tags), true),
            Case::NamedOtherwise => (
                "Something else is written. Tick where Calibre is right; where the file is, correct it in Calibre.",
                Some(Fix::Tags),
                false,
            ),
        }
    }

    pub fn fix(self) -> Option<Fix> {
        self.words().1
    }
}

/// The size of a file and when it last changed.
pub(super) type Stamp = (u64, u64);

/// What a fix writes in place of what.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    pub what: &'static str,
    pub old: String,
    pub new: String,
}

/// One thing that was found.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Finding {
    /// The book's title, or the name of the file or folder.
    pub name: String,
    /// Where it is or was, in the library and `/`-separated.
    pub path: String,
    pub text: String,
    /// It is ticked until the user says otherwise.
    pub ticked: bool,
    /// What its fix writes into the book.
    pub changes: Vec<Change>,
    #[serde(skip)]
    pub(super) case: Case,
    /// The file as it was checked: one that has changed since is left alone.
    #[serde(skip)]
    pub(super) was: Option<Stamp>,
    /// The file that has the same, as it was: without it this is no copy.
    #[serde(skip)]
    pub(super) twin: Option<(String, Stamp)>,
}

impl Finding {
    pub(super) fn new(name: &str, path: &str, text: impl Into<String>) -> Self {
        Finding { name: name.into(), path: path.into(), text: text.into(), ..Finding::default() }
    }

    pub(super) fn is(self, case: Case) -> Self {
        Finding { ticked: case.words().2, case, ..self }
    }

    pub(super) fn at(self, was: Option<Stamp>) -> Self {
        Finding { was, ..self }
    }
}

/// Findings of a group about which the same can be done.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    /// What they are, and what helps.
    pub what: &'static str,
    pub fix: Option<Fix>,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub kind: Kind,
    pub label: &'static str,
    pub what: &'static str,
    pub weight: Option<Weight>,
    pub parts: Vec<Part>,
}

impl Group {
    pub fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.parts.iter().flat_map(|part| &part.findings)
    }
}

/// The findings by their group, by path in each. There is no empty group.
pub(super) fn grouped(found: Vec<(Kind, Finding)>) -> Vec<Group> {
    let mut groups = std::collections::BTreeMap::<Kind, Vec<Finding>>::new();
    for (kind, finding) in found {
        groups.entry(kind).or_default().push(finding);
    }
    let group = |(kind, mut findings): (Kind, Vec<Finding>)| {
        // By what can be done, and by path in that.
        findings.sort_by_cached_key(|one| (one.case, one.path.to_lowercase()));
        let mut parts: Vec<Part> = Vec::new();
        for finding in findings {
            let (what, fix, _) = finding.case.words();
            match parts.last_mut() {
                Some(part) if part.what == what => part.findings.push(finding),
                _ => parts.push(Part { what, fix, findings: vec![finding] }),
            }
        }
        let (label, what) = kind.words();
        Group { kind, label, what, weight: kind.weight(), parts }
    };
    groups.into_iter().map(group).collect()
}

/// What a check says of a library.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub books: usize,
    /// How many files were read.
    pub files: usize,
    /// What is wrong with the database itself.
    pub damage: Option<String>,
    /// Calibre changed the library meanwhile.
    pub changed: bool,
    /// It was stopped, so this isn't all.
    pub stopped: bool,
    /// Why it couldn't go on.
    pub broken_off: Option<String>,
    pub groups: Vec<Group>,
}

impl Report {
    /// Whether the check ran to its end.
    pub fn is_whole(&self) -> bool {
        !self.stopped && self.broken_off.is_none()
    }

    /// Leaves it to the user to tick anything, where nothing can be had back.
    pub fn untick(&mut self) {
        let parts = self.groups.iter_mut().flat_map(|group| &mut group.parts);
        parts.flat_map(|part| &mut part.findings).for_each(|one| one.ticked = false);
    }

    /// Whether what it says may be acted on: a broken database may have more
    /// books than could be read of it, and their files look like nobody's.
    pub fn is_sure(&self) -> bool {
        self.is_whole() && self.damage.is_none()
    }
}

/// `1.2 MB`.
pub(super) fn size(bytes: u64) -> String {
    let (mut size, mut unit) = (bytes as f64, "bytes");
    for next in ["KB", "MB", "GB"] {
        if size < 1024.0 {
            break;
        }
        (size, unit) = (size / 1024.0, next);
    }
    if unit == "bytes" { format!("{bytes} bytes") } else { format!("{size:.1} {unit}") }
}

/// The day of a moment, as `20 September 2026`.
pub(super) fn day(taken: u64) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    // The days since 1 March of year 0, by eras of 400 years: a leap day is then a year's last.
    let days = (taken / 86_400) as i64 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (date, month) = (day - (153 * month + 2) / 5 + 1, (month + 2) % 12);
    format!("{date} {} {}", MONTHS[month as usize], era * 400 + year + i64::from(month < 2))
}

/// The findings as a table that a spreadsheet opens.
pub fn csv<'a>(groups: impl Iterator<Item = &'a Group>) -> String {
    // The mark tells Excel that it is UTF-8.
    let mut text = String::from("\u{feff}Group,Weight,Name,Path,Finding\r\n");
    for group in groups {
        let weight = match group.weight {
            Some(Weight::Error) => "Error",
            Some(Weight::Warning) => "Warning",
            None => "",
        };
        for Finding { name, path, text: what, .. } in group.findings() {
            let cells = [group.label, weight, name, path, what].map(cell);
            text.push_str(&cells.join(","));
            text.push_str("\r\n");
        }
    }
    text
}

/// A cell, quoted. The names come from files: one that begins as a formula does
/// must not become one.
fn cell(text: &str) -> String {
    let guard = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) { "'" } else { "" };
    format!("\"{guard}{}\"", text.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_table() {
        let finding = |name: &str, path: &str| Finding::new(name, path, "Gone");
        let groups = grouped(vec![
            (Kind::New, finding("x", "b")),
            (Kind::Missing, finding("=1+1", "B, \"c\"")),
            (Kind::Missing, finding("y", "a")),
        ]);
        let text = csv(groups.iter());
        let lines: Vec<_> = text.trim_start_matches('\u{feff}').lines().collect();
        assert_eq!(lines[1], r#""Books without their file","Error","y","a","Gone""#);
        assert_eq!(lines[2], r#""Books without their file","Error","'=1+1","B, ""c""","Gone""#);
        assert_eq!(lines[3], r#""New","","x","b","Gone""#);
    }
}
