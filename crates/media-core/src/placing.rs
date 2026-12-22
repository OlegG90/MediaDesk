//! Putting files into the folders of a library, with those beside them. Whoever
//! says where, the checks here hold: a place is made of plain names below the
//! library's folder, and nothing is ever written over.

use crate::library::{lower, Entry};
use crate::rename::{self, check, is_taken, look_at, unhurried, Moved, Outcome, UndoLog};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The most folders below the library's own.
const DEEPEST: usize = 6;

/// A file and the folder it is to go to.
#[derive(Clone)]
pub struct Placed {
    /// The file itself, then those beside it.
    pub files: Vec<Entry>,
    /// The library's folder.
    pub root: PathBuf,
    /// The folders below it, one after another.
    pub way: Vec<String>,
    /// The name each file is to have there, in the order of `files`.
    pub names: Vec<String>,
}

/// What stands against a place, and which of its folders are new.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Checked {
    /// One for each folder of the way.
    pub fresh: Vec<bool>,
    pub conflict: Option<String>,
}

impl Placed {
    /// The files keep their names.
    pub fn new(files: Vec<Entry>, root: PathBuf, way: Vec<String>) -> Self {
        let names = files.iter().map(|file| file.name.clone()).collect();
        Placed { files, root, way, names }
    }

    /// The folder they go to, which may have to be made.
    pub fn folder(&self) -> PathBuf {
        self.way.iter().fold(self.root.clone(), |folder, name| folder.join(name))
    }

    /// Each file with where it is to be.
    fn moves(&self) -> impl Iterator<Item = (&Entry, PathBuf)> {
        let folder = self.folder();
        self.files.iter().zip(&self.names).map(move |(entry, name)| (entry, folder.join(name)))
    }

    /// The folders that aren't there yet, the outer ones first.
    fn missing(&self) -> Vec<PathBuf> {
        let mut folder = self.root.clone();
        let all = self.way.iter().map(|name| {
            folder.push(name);
            folder.clone()
        });
        all.filter(|folder| !folder.is_dir()).collect()
    }
}

/// The names of the folders in a way written as one path.
pub fn way(text: &str) -> Result<Vec<String>, String> {
    let way: Vec<String> = text.split(['/', '\\']).filter(|name| !name.is_empty()).map(str::to_string).collect();
    if way.len() > DEEPEST {
        return Err(format!("{text}: that is too many folders"));
    }
    for name in &way {
        check(name).map_err(|why| format!("{name}: {}", why.replace("file name", "folder's name")))?;
    }
    Ok(way)
}

/// The folders a template gives made-up media, or why it can't be used. `facts`
/// are the fields it may have, with their values; it has to have the first.
pub fn sample(template: &str, facts: &[(&str, &str)]) -> Result<String, String> {
    if !template.contains(&format!("{{{}}}", facts[0].0)) {
        return Err(format!("{{{}}} is missing", facts[0].0));
    }
    let filled = facts.iter().fold(template.to_string(), |text, (key, value)| text.replace(&format!("{{{key}}}"), value));
    if filled.contains(['{', '}']) {
        let known: Vec<String> = facts.iter().map(|(key, _)| format!("{{{key}}}")).collect();
        return Err(format!("only {} are known here", known.join(", ")));
    }
    way(&filled).map(|way| way.join("/"))
}

/// Looks at the disk for what stands against each place. The files get the size
/// and time they have now: a later change is noticed by them. May block.
pub fn look(places: &mut [Placed]) -> Vec<Checked> {
    let mut targets: HashMap<String, usize> = HashMap::new();
    for (_, to) in places.iter().flat_map(Placed::moves) {
        *targets.entry(lower(&to)).or_default() += 1;
    }
    let look = |place: &mut Placed| {
        if !place.root.is_dir() {
            let conflict = Some("the library's folder can't be reached".into());
            return Checked { fresh: vec![false; place.way.len()], conflict };
        }
        let missing = place.missing().len();
        let fresh = (0..place.way.len()).map(|i| i + missing >= place.way.len()).collect();
        Checked { fresh, conflict: place.files.iter_mut().try_for_each(look_at).err().or_else(|| against(place, &targets)) }
    };
    places.iter_mut().map(look).collect()
}

/// The first reason why the files can't go to this place.
fn against(place: &Placed, targets: &HashMap<String, usize>) -> Option<String> {
    place.moves().find_map(|(entry, to)| {
        if lower(&entry.path) == lower(&to) {
            Some("it is in this folder already".into())
        } else if is_taken(&entry.path, &to) {
            Some(format!("{} is there already", entry.name))
        } else if targets[&lower(&to)] > 1 {
            Some(format!("two files would be {} there", entry.name))
        } else {
            None
        }
    })
}

/// Moves the files to their places on a background thread, or copies them when
/// they are to be kept. What was moved can be undone, copies can't. However
/// long it takes, the app stays open until it ends.
pub async fn apply(
    places: Vec<Placed>,
    keep: bool,
    log: Arc<UndoLog>,
    watch: impl Fn(&Path, u64, u64) -> bool + Send + 'static,
) -> Result<Outcome, String> {
    let work = move || {
        let groups = places.iter().map(group).collect();
        if keep { Ok(log.copy(groups, &watch)) } else { log.record(groups, &watch) }
    };
    unhurried("the move", work).await
}

/// The files of one place as they are to be moved, with the folders to make.
fn group(place: &Placed) -> Vec<Moved> {
    let mut group: Vec<Moved> = place.moves().map(|(entry, to)| rename::moved(entry, to)).collect();
    if let Some(first) = group.first_mut() {
        first.made = place.missing();
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carry::Watch;
    use crate::library::{scan_source, Source};
    use std::fs;

    const SILENT: Watch = &|_, _, _| true;

    struct Rig {
        dir: tempfile::TempDir,
        log: Arc<UndoLog>,
    }

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for folder in ["in", "library/Old/Season 01"] {
                fs::create_dir_all(dir.path().join(folder)).unwrap();
            }
            let log = Arc::new(UndoLog::load(dir.path().join("undo.json")));
            Rig { dir, log }
        }

        /// Files in the `in` folder, to be put there.
        fn placed(&self, names: &[&str], to: &str) -> Placed {
            let folder = self.dir.path().join("in");
            for name in names {
                fs::write(folder.join(name), name).unwrap();
            }
            let found = scan_source(&Source { id: "s".into(), path: folder, ..Source::default() }).1.entries;
            let files = names.iter().map(|name| found.iter().find(|one| one.name == *name).unwrap().clone()).collect();
            Placed::new(files, self.dir.path().join("library"), way(to).unwrap())
        }

        async fn apply(&self, places: &[Placed], keep: bool) -> Outcome {
            apply(places.to_vec(), keep, self.log.clone(), |_, _, _| true).await.unwrap()
        }

        fn has(&self, path: &str) -> bool {
            self.dir.path().join(path).exists()
        }
    }

    #[tokio::test]
    async fn moves_files_into_new_folders_and_back() {
        let rig = Rig::new();
        let mut places = [
            rig.placed(&["a1.mkv", "a1.srt"], "New (2020)/Season 01"),
            rig.placed(&["a2.mkv"], "New (2020)/Season 01"),
            rig.placed(&["old.mkv"], "old/Season 02"),
        ];
        let fresh: Vec<_> = look(&mut places).into_iter().map(|one| (one.fresh, one.conflict)).collect();
        assert_eq!(fresh, [(vec![true, true], None), (vec![true, true], None), (vec![false, true], None)]);

        let outcome = rig.apply(&places, false).await;
        assert_eq!((outcome.done, outcome.notes.len(), outcome.moved.len()), (3, 0, 4));
        assert!(rig.has("library/New (2020)/Season 01/a1.srt") && rig.has("library/Old/Season 02/old.mkv") && !rig.has("in/a1.mkv"));

        // The old folder went since; it is made again. Something else came
        // into one of the new folders: that stays.
        fs::remove_dir(rig.dir.path().join("in")).unwrap();
        fs::write(rig.dir.path().join("library/Old/Season 02/note.txt"), b"mine").unwrap();
        assert_eq!(rig.log.undo_last(SILENT).unwrap().done, 3);
        assert!(["in/a1.mkv", "in/a1.srt", "in/a2.mkv", "in/old.mkv"].iter().all(|path| rig.has(path)));
        assert!(!rig.has("library/New (2020)") && rig.has("library/Old/Season 01") && rig.has("library/Old/Season 02/note.txt"));
    }

    #[tokio::test]
    async fn never_puts_a_file_over_another() {
        let rig = Rig::new();
        fs::write(rig.dir.path().join("library/Old/a.srt"), b"there").unwrap();
        let mut places =
            [rig.placed(&["a.mkv", "a.srt"], "Old"), rig.placed(&["b.mkv"], "New"), rig.placed(&["b.mkv"], "NEW"), rig.placed(&["c.mkv"], "")];
        places[3].root = rig.dir.path().join("in");
        let why: Vec<_> = look(&mut places).into_iter().map(|one| one.conflict.unwrap()).collect();
        assert_eq!(why, ["a.srt is there already", "two files would be b.mkv there", "two files would be b.mkv there", "it is in this folder already"]);

        // Even when it is asked to: all of a film's files go, or none.
        let outcome = rig.apply(&places[..1], false).await;
        assert_eq!((outcome.done, outcome.notes.len()), (0, 1));
        assert!(rig.has("in/a.mkv") && !rig.has("library/Old/a.mkv"));
        assert_eq!(fs::read(rig.dir.path().join("library/Old/a.srt")).unwrap(), b"there");
        assert!(rig.log.is_empty());
    }

    #[tokio::test]
    async fn a_failed_place_leaves_no_folders() {
        let rig = Rig::new();
        let mut places = [rig.placed(&["a.mkv"], "New/Season 01")];
        look(&mut places);
        fs::write(rig.dir.path().join("in/a.mkv"), b"changed since").unwrap();
        assert_eq!(rig.apply(&places, false).await.done, 0);
        assert!(!rig.has("library/New") && rig.has("in/a.mkv"));
    }

    #[tokio::test]
    async fn keeps_a_copy_and_stops_when_told() {
        let rig = Rig::new();
        let mut places = [rig.placed(&["a.mkv"], "New"), rig.placed(&["b.mkv"], "New")];
        look(&mut places);
        let stopped = apply(places.to_vec(), true, rig.log.clone(), |file, _, _| !file.ends_with("b.mkv")).await.unwrap();
        assert_eq!((stopped.done, stopped.notes.len()), (1, 1));
        assert!(rig.has("in/a.mkv") && rig.has("library/New/a.mkv") && rig.has("in/b.mkv"));
        assert_eq!(fs::read_dir(rig.dir.path().join("library/New")).unwrap().count(), 1);
        // There is nothing to move back.
        assert!(rig.log.is_empty());
    }

    #[tokio::test]
    async fn a_stop_holds_for_renames_too() {
        let rig = Rig::new();
        let mut places = [rig.placed(&["a.mkv"], "New"), rig.placed(&["b.mkv"], "New")];
        look(&mut places);
        let stopped = apply(places.to_vec(), false, rig.log.clone(), |file, _, _| !file.ends_with("b.mkv")).await.unwrap();
        assert_eq!((stopped.done, stopped.notes.len()), (1, 1));
        assert!(rig.has("library/New/a.mkv") && rig.has("in/b.mkv"));
        assert_eq!(rig.log.last().as_deref(), Some("a.mkv"));
        assert_eq!(rig.log.undo_last(SILENT).unwrap().done, 1);
        assert!(rig.has("in/a.mkv") && !rig.has("library/New"));
    }

    #[test]
    fn samples_show_what_a_template_makes() {
        let facts = [("n", "Caminandes"), ("y", "2013"), ("s", "01")];
        assert_eq!(sample("{n} ({y})/Season {s}", &facts).as_deref(), Ok("Caminandes (2013)/Season 01"));
        for wrong in ["Season {s}", "{n}/{t}", "{n}/../x", "{n}:{y}"] {
            assert!(sample(wrong, &facts).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_way_is_made_of_plain_names() {
        assert_eq!(way("Show (2013)/Season 01").unwrap(), ["Show (2013)", "Season 01"]);
        assert_eq!(way(r"a\b/").unwrap(), ["a", "b"]);
        assert!(way("").unwrap().is_empty());
        for text in ["../x", "a/..", "a/./b", "C:/x", "a/NUL", "a /b", "a/b/c/d/e/f/g"] {
            assert!(way(text).is_err(), "{text}");
        }
    }
}
