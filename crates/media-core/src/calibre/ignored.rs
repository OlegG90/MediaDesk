//! The findings of a library that the user doesn't want to be told of again.

use super::report::{Group, Kind, Report};
use super::snapshots::Snapshots;
use crate::store;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A finding by what is said of it: when that changes, it is told again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ignored {
    pub kind: Kind,
    pub path: String,
    pub text: String,
}

impl Report {
    /// Takes out what is ignored, and returns it in groups of its own.
    pub fn leave_out(&mut self, ignored: &[Ignored]) -> Vec<Group> {
        let mut out = self.groups.clone();
        let sort = |groups: &mut Vec<Group>, wanted: bool| {
            for group in groups.iter_mut() {
                for part in &mut group.parts {
                    let is = |path: &str, text: &str| ignored.iter().any(|one| one.kind == group.kind && one.path == path && one.text == text);
                    part.findings.retain(|one| is(&one.path, &one.text) == wanted);
                }
                group.parts.retain(|part| !part.findings.is_empty());
            }
            groups.retain(|group| !group.parts.is_empty());
        };
        sort(&mut self.groups, false);
        sort(&mut out, true);
        out
    }
}

/// They are kept beside the snapshots of the library.
impl Snapshots {
    fn ignored_file(&self, library: &str) -> Option<PathBuf> {
        Some(self.folder(library)?.join("ignored.list"))
    }

    /// Those of a library; none when the list can't be read.
    pub fn ignored(&self, library: &str) -> Vec<Ignored> {
        self.ignored_file(library).and_then(|path| store::read_json(&path).ok()?).unwrap_or_default()
    }

    /// Ignores the finding from now on, or no longer.
    pub fn ignore(&self, library: &str, finding: Ignored, on: bool) -> Result<(), String> {
        let path = self.ignored_file(library).ok_or("the library has no id to remember that by")?;
        // A list that can't be read isn't written over.
        let mut all: Vec<Ignored> = store::read_json(&path)?.unwrap_or_default();
        // One thing is said of a file in a group, but for its pictures.
        all.retain(|one| *one != finding);
        if on {
            all.push(finding);
        }
        let failed = |e| store::failed(&path, e);
        if all.is_empty() {
            return std::fs::remove_file(&path).map_err(failed);
        }
        let folder = path.parent().unwrap_or(&path);
        std::fs::create_dir_all(folder).map_err(failed)?;
        store::write_atomically(&path, &serde_json::to_vec(&all).map_err(|e| e.to_string())?).map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::super::check::{check, Job};
    use super::super::sample::Sample;
    use super::*;

    #[test]
    fn what_is_ignored_is_told_again_when_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let kept = Snapshots::beside(&dir.path().join("mediadesk.json"));
        let library = Sample::whole();
        library.write("loose.txt", "at the top");
        library.write("other.txt", "another");
        let report = |left: usize, out: usize| {
            let mut report = check(library.root(), &Job::default()).unwrap().report;
            let ignored = report.leave_out(&kept.ignored(Sample::ID));
            let count = |groups: &[Group]| groups.iter().flat_map(Group::findings).count();
            assert_eq!((count(&report.groups), count(&ignored)), (left, out));
        };
        let finding = Ignored { kind: Kind::Unknown, path: "loose.txt".into(), text: "The only copy here".into() };
        report(2, 0);
        for _ in 0..2 {
            kept.ignore(Sample::ID, finding.clone(), true).unwrap();
        }
        assert_eq!(kept.ignored(Sample::ID), std::slice::from_ref(&finding));
        // It is no snapshot, and doesn't go with the last of them.
        assert!(kept.of(Sample::ID).is_empty() && kept.kept(Sample::ID).is_empty());
        report(1, 1);
        library.write("other.txt", "at the top");
        report(2, 0);
        kept.ignore(Sample::ID, finding.clone(), false).unwrap();
        assert_eq!(kept.ignored(Sample::ID), []);
        assert!(kept.ignore("../x", finding.clone(), true).is_err());
        // One of a newer version, or a broken one, isn't lost.
        kept.ignore(Sample::ID, finding.clone(), true).unwrap();
        let path = kept.ignored_file(Sample::ID).unwrap();
        std::fs::write(&path, "[{\"kind\": \"later\"}]").unwrap();
        assert!(kept.ignored(Sample::ID).is_empty() && kept.ignore(Sample::ID, finding, true).is_err());
        assert!(std::fs::read_to_string(path).unwrap().contains("later"));
    }
}
