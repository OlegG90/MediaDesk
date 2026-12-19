//! The files the agent works on, and the plan it makes for them. The plan is
//! untrusted: what doesn't fit the selection fails here, and what doesn't fit
//! the disk in `media_core::rename`.

use media_core::library::Entry;
use media_core::rename::{Moved, Preview, Skipped, Wanted};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// The most files one request may be about.
const MOST_FILES: usize = 200;

/// The files the user selected. Each has a number the agent knows it by; a new
/// selection goes on counting, so an old number never means another file.
#[derive(Default)]
pub(crate) struct Selection {
    entries: Vec<Entry>,
    first: usize,
}

/// New names as the agent hands them over.
#[derive(Debug, Deserialize)]
pub(crate) struct Proposal {
    changes: Vec<Named>,
    #[serde(default)]
    skipped: Vec<Unnamed>,
}

#[derive(Debug, Deserialize)]
struct Named {
    id: usize,
    name: String,
    #[serde(default)]
    why: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct Unnamed {
    pub(super) id: usize,
    #[serde(default)]
    pub(super) why: String,
}

/// A proposal that fits the selection.
#[derive(Default)]
pub(crate) struct Fitting {
    pub(crate) entries: Vec<Entry>,
    pub(crate) names: Vec<String>,
    pub(crate) skipped: Vec<Skipped>,
    /// The reason for each new name, by the file's key.
    pub(crate) why: HashMap<String, String>,
}

impl Selection {
    pub(crate) fn set(&mut self, entries: Vec<Entry>) -> Result<(), String> {
        if entries.len() > MOST_FILES {
            return Err(format!("{} files are too many at once: the most is {MOST_FILES}", entries.len()));
        }
        self.first += self.entries.len();
        self.entries = entries;
        Ok(())
    }

    /// The files for the agent: numbers and paths within the added folders.
    pub(crate) fn list(&self) -> Value {
        let path = |entry: &Entry| match entry.folder.as_str() {
            "" => entry.name.clone(),
            folder => format!("{folder}/{}", entry.name),
        };
        self.entries.iter().enumerate().map(|(i, entry)| json!({ "id": self.first + i, "path": path(entry) })).collect()
    }

    /// Finds the files a proposal is about. One with a number that isn't there,
    /// or is there twice, fails as a whole; a file it leaves out counts as skipped.
    pub(crate) fn fit(&self, proposal: Proposal) -> Result<Fitting, String> {
        let mut finder = self.finder();
        let mut fitting = Fitting::default();
        for Named { id, name, why } in proposal.changes {
            let entry = finder.find(id)?;
            fitting.why.insert(entry.key.clone(), why);
            fitting.entries.push(entry.clone());
            fitting.names.push(name);
        }
        for Unnamed { id, why } in proposal.skipped {
            fitting.skipped.push(Skipped { name: finder.find(id)?.name.clone(), why });
        }
        let left_out = finder.left_out().map(|entry| Skipped { name: entry.name.clone(), why: "the agent left it out".into() });
        fitting.skipped.extend(left_out);
        Ok(fitting)
    }

    /// Finds the files a plan is about, each once.
    pub(crate) fn finder(&self) -> Finder<'_> {
        Finder { selection: self, seen: HashSet::new() }
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Leaves out the files that went to other folders. The rest get new numbers.
    pub(crate) fn leave(&mut self, moved: &[Moved]) {
        let went = |entry: &Entry| moved.iter().any(|one| one.from == entry.path && one.from.parent() != one.to.parent());
        if self.entries.iter().any(went) {
            self.first += self.entries.len();
            self.entries.retain(|entry| !went(entry));
        }
    }

    /// Follows files that got other names.
    pub(crate) fn follow(&mut self, moved: &[Moved]) {
        self.leave(moved);
        for entry in &mut self.entries {
            let Some(one) = moved.iter().find(|one| one.from == entry.path) else { continue };
            let Some(name) = one.to.file_name().map(|name| name.to_string_lossy().into_owned()) else { continue };
            // A key ends with the file's path within its source.
            entry.key.truncate(entry.key.len().saturating_sub(entry.name.len()));
            entry.key.push_str(&name);
            entry.name = name;
            entry.path = one.to.clone();
        }
    }

    /// What to tell the agent about the preview the user sees now.
    pub(crate) fn report(&self, preview: &Preview) -> String {
        let id = |key: &str| self.entries.iter().position(|entry| entry.key == key).map(|i| self.first + i);
        let conflicts: Vec<Value> = preview
            .changes
            .iter()
            .filter_map(|change| Some(json!({ "id": id(&change.key), "name": change.new_name, "why": change.conflict.as_ref()? })))
            .collect();
        let mut report = json!({ "shown": preview.changes.len() - conflicts.len(), "namedSoAlready": preview.unchanged });
        if !conflicts.is_empty() {
            report["notPossible"] = json!(conflicts);
        }
        report.to_string()
    }
}

/// Finds files by their numbers.
pub(crate) struct Finder<'a> {
    selection: &'a Selection,
    seen: HashSet<usize>,
}

impl<'a> Finder<'a> {
    pub(crate) fn find(&mut self, id: usize) -> Result<&'a Entry, String> {
        let Selection { entries, first } = self.selection;
        let entry = id.checked_sub(*first).and_then(|i| entries.get(i));
        let entry = entry.ok_or_else(|| format!("{id} is not an id of a selected file; call mediadesk_selection again"))?;
        match self.seen.insert(id) {
            true => Ok(entry),
            false => Err(format!("the id {id} is there twice")),
        }
    }

    /// The files that weren't asked for.
    pub(crate) fn left_out(self) -> impl Iterator<Item = &'a Entry> {
        let Selection { entries, first } = self.selection;
        entries.iter().enumerate().filter(move |(i, _)| !self.seen.contains(&(first + i))).map(|(_, entry)| entry)
    }
}

impl Fitting {
    /// The renames to check on disk, each with the files beside it.
    pub(crate) fn wanted(entries: Vec<Entry>, names: Vec<String>, beside: Vec<Vec<Entry>>) -> Vec<Wanted> {
        let files = entries.into_iter().zip(names).zip(beside);
        files.map(|((entry, name), beside)| Wanted { entry, name, beside }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(folder: &str, name: &str) -> Entry {
        let path = format!("C:/Videos/{folder}/{name}");
        serde_json::from_value(json!({
            "key": format!("s1:{folder}/{name}"), "path": path, "folder": folder, "name": name,
            "size": 1, "mtime": 1, "sourceId": "s1",
        }))
        .unwrap()
    }

    fn proposal(value: Value) -> Proposal {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn an_old_number_never_means_another_file() {
        let mut selection = Selection::default();
        selection.set(vec![entry("a", "1.mkv"), entry("a", "2.mkv")]).unwrap();
        selection.set(vec![entry("b", "3.mkv")]).unwrap();
        assert_eq!(selection.list(), json!([{ "id": 2, "path": "b/3.mkv" }]));
        assert!(selection.fit(proposal(json!({ "changes": [{ "id": 0, "name": "x.mkv" }] }))).is_err());
        assert!(selection.set(vec![entry("a", "1.mkv"); MOST_FILES + 1]).is_err());
        assert_eq!(selection.entries.len(), 1);
    }

    #[test]
    fn a_proposal_fits_the_selection_or_fails() {
        let mut selection = Selection::default();
        selection.set(vec![entry("", "1.mkv"), entry("", "2.mkv"), entry("", "3.mkv")]).unwrap();
        let fitting = selection
            .fit(proposal(json!({ "changes": [{ "id": 1, "name": "B.mkv", "why": "TMDb" }], "skipped": [{ "id": 0, "why": "?" }] })))
            .unwrap();
        assert_eq!((fitting.entries[0].name.as_str(), fitting.names[0].as_str()), ("2.mkv", "B.mkv"));
        assert_eq!(fitting.why["s1:/2.mkv"], "TMDb");
        assert_eq!(fitting.skipped.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["1.mkv", "3.mkv"]);
        for wrong in [
            json!({ "changes": [{ "id": 3, "name": "x.mkv" }] }),
            json!({ "changes": [{ "id": 1, "name": "x.mkv" }, { "id": 1, "name": "y.mkv" }] }),
            json!({ "changes": [{ "id": 1, "name": "x.mkv" }], "skipped": [{ "id": 1 }] }),
        ] {
            assert!(selection.fit(proposal(wrong)).is_err());
        }
        assert!(serde_json::from_value::<Proposal>(json!({ "changes": [{ "id": -1, "name": "x.mkv" }] })).is_err());
    }

    #[test]
    fn follows_a_renamed_file() {
        let mut selection = Selection::default();
        selection.set(vec![entry("a", "1.mkv")]).unwrap();
        let moved = json!({ "from": "C:/Videos/a/1.mkv", "to": "C:/Videos/a/Film.mkv", "size": 1, "mtime": 1 });
        selection.follow(&[serde_json::from_value(moved).unwrap()]);
        assert_eq!(selection.list(), json!([{ "id": 0, "path": "a/Film.mkv" }]));
        assert_eq!(selection.entries[0].key, "s1:a/Film.mkv");
        // One that went elsewhere is no longer selected.
        let moved = json!({ "from": "C:/Videos/a/Film.mkv", "to": "D:/Film.mkv", "size": 1, "mtime": 1 });
        selection.leave(&[serde_json::from_value(moved).unwrap()]);
        assert_eq!((selection.list(), selection.first), (json!([]), 1));
    }
}
