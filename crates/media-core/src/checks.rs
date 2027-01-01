//! Checks: modules that say what is wrong with a file and never change it.
//! What can be put right goes to a new file beside the original, by the rules
//! of the tools. The design is in `docs/checks.md`.

use crate::library::Entry;
use crate::modules::{self, Module};
use crate::programs::Program;
use crate::tools::{Run, Tool};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

/// How bad a finding is, the worst first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    /// A program may not open the file, or a part of it is missing.
    Error,
    /// The file opens, but isn't quite as its format wants it.
    Warning,
}

/// What can be done about a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Remedy {
    /// The check can make a new file without it.
    Repair,
    /// The user can write what is missing into the tags.
    Tags,
    None,
}

/// One thing that is wrong with a file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finding {
    pub text: String,
    /// What in the file it is about.
    pub place: String,
    pub weight: Weight,
    pub remedy: Remedy,
}

impl Finding {
    pub(crate) fn new(text: impl Into<String>, place: impl Into<String>, weight: Weight, remedy: Remedy) -> Self {
        Finding { text: text.into(), place: place.into(), weight, remedy }
    }

    /// An error that nothing can be done about.
    pub(crate) fn error(text: impl Into<String>, place: impl Into<String>) -> Self {
        Self::new(text, place, Weight::Error, Remedy::None)
    }
}

/// What is wrong now and wasn't before, or is wrong more often. The lines that
/// a finding names may be others by now.
pub(crate) fn newly_wrong<'a>(before: &[Finding], after: &'a [Finding]) -> Option<&'a Finding> {
    fn place(one: &Finding) -> String {
        let (start, rest) = one.place.split_once("line ").unwrap_or((&one.place, ""));
        format!("{start}{}", rest.trim_start_matches(|one: char| one.is_ascii_digit()))
    }
    let mut left: Vec<_> = before.iter().map(|one| (&one.text, place(one))).collect();
    after.iter().find(|one| match left.iter().position(|old| *old == (&one.text, place(one))) {
        Some(at) => {
            left.swap_remove(at);
            false
        }
        None => true,
    })
}

/// What a check says of a file.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Checked {
    /// The worst first.
    pub findings: Vec<Finding>,
    /// DRM keeps the file from being checked and repaired.
    pub protected: bool,
}

pub trait Check: Sync {
    /// `check:<name>`, as the settings keep it.
    fn id(&self) -> &'static str;
    /// Its name among the modules, e.g. `Check books`.
    fn label(&self) -> &'static str;
    /// What it does, for the list of modules.
    fn what(&self) -> &'static str;
    /// The files it is for, in words, for the list of modules.
    fn takes(&self) -> &'static [&'static str];
    /// Whether it makes sense for the file.
    fn accepts(&self, file: &Entry) -> bool;
    /// Reads the file. Fails only when that can't be done, which says nothing
    /// about what is in it. `like` is the name that tells its type.
    fn check(&self, path: &Path, like: &str) -> Result<Checked, String>;
    /// Writes a new file to `to` without the findings that can be repaired.
    fn repair(&self, file: &Entry, to: &Path) -> Result<(), String>;
}

/// The check as a module, for the settings.
pub fn module(check: &dyn Check, off: &[String]) -> Module {
    Module {
        id: check.id().into(),
        label: check.label(),
        what: check.what(),
        takes: check.takes(),
        on: modules::is_on(check.id(), off),
        problem: None,
    }
}

/// The repair a check offers, run as a tool is.
pub struct Repair<C>(pub C);

impl<C: Check> Tool for Repair<C> {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    fn label(&self) -> &'static str {
        self.0.label()
    }
    fn doing(&self) -> &'static str {
        "Repairing"
    }
    fn what(&self) -> &'static str {
        self.0.what()
    }
    fn takes(&self) -> &'static [&'static str] {
        self.0.takes()
    }
    fn accepts(&self, file: &Entry) -> bool {
        self.0.accepts(file)
    }
    fn needs(&self) -> &'static [Program] {
        &[]
    }
    fn extension(&self, file: &Entry, _options: &Value) -> String {
        crate::rename::extension(&file.name).unwrap_or_default().into()
    }

    fn is_repair(&self) -> bool {
        true
    }

    /// Repairs the file and checks what came of it: it is kept only when what
    /// was to be repaired is gone and nothing else is wrong with it.
    fn run(&self, Run { file, output, job, .. }: &Run) -> Result<Option<String>, String> {
        let before = self.0.check(&file.path, &file.name)?;
        if !before.findings.iter().any(|finding| finding.remedy == Remedy::Repair) {
            return Err("there is nothing to repair".into());
        }
        // Each step is short; between them the user may have stopped it.
        let goes_on = || if job.is_cancelled() { Err("cancelled".to_string()) } else { Ok(()) };
        goes_on()?;
        job.progress(25);
        self.0.repair(file, output)?;
        goes_on()?;
        job.progress(60);
        let after = self.0.check(output, &file.name)?.findings;
        if let Some(wrong) = after.iter().find(|finding| finding.remedy == Remedy::Repair).or_else(|| newly_wrong(&before.findings, &after)) {
            return Err(format!("the new file wasn't kept, as something was still wrong with it: {} ({})", wrong.text, wrong.place));
        }
        let left = after.iter().find(|finding| finding.weight == Weight::Error);
        Ok(left.map(|finding| format!("{} as before, which can’t be repaired", finding.text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::FileKind;
    use crate::tools::{self, Job};
    use std::fs;

    #[test]
    fn a_finding_on_another_line_is_not_a_new_one() {
        let at = |place: &str| Finding::error("A link leads nowhere", place);
        let before = [at("#a, line 3"), at("#b, line 20")];
        assert_eq!(newly_wrong(&before, &[at("#b, line 2"), at("#a, line 30")]), None);
        for new in ["#c, line 3", "#a, line 4"] {
            assert_eq!(newly_wrong(&before, &[at("#a, line 3"), at(new)]), Some(&at(new)));
        }
    }

    /// Wants a file to begin with `good`, and knows how to put that right.
    struct Wants {
        repairs: &'static str,
    }

    impl Check for Wants {
        fn id(&self) -> &'static str {
            "check:wants"
        }
        fn label(&self) -> &'static str {
            "Wants"
        }
        fn what(&self) -> &'static str {
            ""
        }
        fn takes(&self) -> &'static [&'static str] {
            &[]
        }
        fn accepts(&self, _file: &Entry) -> bool {
            true
        }
        fn check(&self, path: &Path, _like: &str) -> Result<Checked, String> {
            let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
            let mut findings = Vec::new();
            if !text.starts_with("good") {
                findings.push(Finding::new("Not good", "", Weight::Error, Remedy::Repair));
            }
            if text.contains("lost") {
                findings.push(Finding::error("Something is lost", ""));
            }
            Ok(Checked { findings, protected: false })
        }
        fn repair(&self, file: &Entry, to: &Path) -> Result<(), String> {
            let text = fs::read_to_string(&file.path).map_err(|e| e.to_string())?;
            fs::write(to, format!("{}{text}", self.repairs)).map_err(|e| e.to_string())
        }
    }

    fn repaired(text: &str, repairs: &'static str) -> (Result<Option<String>, String>, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.epub");
        fs::write(&path, text).unwrap();
        let meta = path.metadata().unwrap();
        let file = Entry {
            key: "s:a.epub".into(),
            folder: String::new(),
            name: "a.epub".into(),
            size: meta.len(),
            mtime: crate::library::modified(&meta),
            source_id: "s".into(),
            kind: FileKind::Book,
            path,
        };
        let made = tools::run(&Repair(Wants { repairs }), &file, &Value::Null, &|_| None, &Job::default());
        assert_eq!(fs::read_to_string(&file.path).unwrap(), text, "the original stays");
        let mut names: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|one| one.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        (made.map(|made| made.doubt), names)
    }

    #[test]
    fn keeps_only_a_file_that_is_right() {
        assert_eq!(repaired("bad", "good "), (Ok(None), vec!["a (2).epub".into(), "a.epub".into()]));
        // What can't be repaired speaks for keeping the original.
        let (doubt, names) = repaired("bad and lost", "good ");
        assert!(doubt.unwrap().unwrap().starts_with("Something is lost") && names.len() == 2);
        // It is wrong still, or in a new way, or nothing was wrong.
        for (text, repairs) in [("bad", "worse "), ("bad", "good but lost "), ("good", "good ")] {
            let (made, names) = repaired(text, repairs);
            assert!(made.is_err() && names == ["a.epub"], "{text}, {repairs}");
        }
    }
}
