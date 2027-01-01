//! What a check of a library says: the findings, by what they are.

use crate::checks::Weight;
use serde::Serialize;

/// The groups of findings, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Missing,
    Damaged,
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

/// One thing that was found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    /// The book's title, or the name of the file or folder.
    pub name: String,
    /// Where it is or was, in the library and `/`-separated.
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub kind: Kind,
    pub label: &'static str,
    pub what: &'static str,
    pub weight: Option<Weight>,
    pub findings: Vec<Finding>,
}

/// The findings by their group, by path in each. There is no empty group.
pub(super) fn grouped(found: Vec<(Kind, Finding)>) -> Vec<Group> {
    let mut groups = std::collections::BTreeMap::<Kind, Vec<Finding>>::new();
    for (kind, finding) in found {
        groups.entry(kind).or_default().push(finding);
    }
    let group = |(kind, mut findings): (Kind, Vec<Finding>)| {
        findings.sort_by_key(|one| one.path.to_lowercase());
        let (label, what) = kind.words();
        Group { kind, label, what, weight: kind.weight(), findings }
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
        for Finding { name, path, text: what } in &group.findings {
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
        let finding = |name: &str, path: &str| Finding { name: name.into(), path: path.into(), text: "Gone".into() };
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
