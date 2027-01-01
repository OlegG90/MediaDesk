//! Places in the catalogs for the files the user selected: what the agent is
//! told of the libraries, and the plan it makes. The plan is untrusted: what
//! doesn't fit the selection or a library fails here, and what doesn't fit the
//! disk in `media_core::placing`.

use super::files::{Selection, Unnamed};
use crate::catalogs::shelves::{self, Item, Shelf};
use media_core::catalogs::{plain_path, Kind};
use media_core::desk::Desk;
use media_core::library::Entry;
use media_core::placing::{self, Checked, Placed};
use media_core::settings::Settings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tokio::spawn;

/// How much of a folder the agent is shown.
const MOST_ITEMS: usize = 60;

/// Where the files are to go, as the agent hands it over.
#[derive(Debug, Deserialize)]
pub(crate) struct Proposal {
    places: Vec<Wanted>,
    #[serde(default)]
    skipped: Vec<Unnamed>,
}

#[derive(Debug, Deserialize)]
struct Wanted {
    id: usize,
    library: usize,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    why: String,
    /// The library has the film, episode or track already, under another name.
    #[serde(default)]
    already: bool,
}

/// What the agent looks for in the libraries.
#[derive(Debug, Deserialize)]
pub(crate) struct Find {
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    kind: Option<Kind>,
    #[serde(default)]
    library: Option<usize>,
    #[serde(default)]
    folder: Option<String>,
}

/// One file of the plan. Without a place it only says why.
pub(super) struct Row {
    /// The file itself, then those beside it.
    files: Vec<Entry>,
    place: Option<(Shelf, Vec<String>)>,
    checked: Checked,
    why: String,
    already: bool,
}

/// The plan on screen. A new one has another number.
#[derive(Default)]
pub(super) struct Places {
    id: u64,
    rows: Vec<Row>,
}

/// The plan as the window shows it, without paths.
#[derive(Clone, Serialize)]
pub(crate) struct Shown {
    id: u64,
    rows: Vec<ShownRow>,
}

#[derive(Clone, Serialize)]
struct ShownRow {
    key: String,
    name: String,
    beside: Vec<String>,
    place: Option<ShownPlace>,
    why: String,
    already: bool,
    /// Why it can't be put there.
    conflict: Option<String>,
}

#[derive(Clone, Serialize)]
struct ShownPlace {
    catalog: &'static str,
    library: String,
    way: Vec<ShownFolder>,
}

#[derive(Clone, Serialize)]
struct ShownFolder {
    name: String,
    /// It will be made.
    fresh: bool,
}

/// The libraries for the agent, with how their files are laid out.
pub(super) async fn libraries(desk: &Desk) -> (Vec<Shelf>, Value) {
    let (shelves, templates, all_off) = desk.store.read(|s| {
        // A Calibre library is no place for files, and isn't told of.
        let all_off = s.catalogs.iter().any(|one| one.books.is_none()) && s.catalogs_on().all(|one| one.books.is_some());
        (shelves::shelves(s), Settings::folder_templates(s), all_off)
    });
    let samples: Vec<_> = shelves.iter().cloned().map(|shelf| spawn(async move { shelf.samples().await })).collect();
    let mut listed: Vec<Value> = shelves
        .iter()
        .enumerate()
        .map(|(number, shelf)| {
            json!({
                "library": number, "catalog": shelf.service.label, "name": shelf.name, "kind": shelf.kind,
                "count": shelf.count, "mainFor": shelf.main_for,
            })
        })
        .collect();
    for (one, samples) in listed.iter_mut().zip(samples) {
        match samples.await {
            Ok(Ok(samples)) => one["laidOutLike"] = samples.into_iter().map(|item| item.path).collect(),
            Ok(Err(why)) => one["notReached"] = json!(why),
            Err(e) => one["notReached"] = json!(e.to_string()),
        }
    }
    let mut answer = json!({ "libraries": listed, "newFolders": templates });
    if all_off {
        answer["note"] = json!("The user's catalogs are turned off. They turn them on in System, under Modules.");
    } else if listed.is_empty() {
        answer["note"] = json!("There is no library to put files into. The user connects one in System, under Catalogs, and shows there where its folders are.");
    }
    (shelves, answer)
}

/// Answers what the agent looks for in the libraries.
pub(super) async fn find(desk: &Desk, shelves: &[Shelf], find: Find) -> Result<Value, String> {
    let query = find.query.as_deref().map(str::trim).filter(|query| !query.is_empty());
    if let Some(number) = find.library.filter(|_| query.is_none()) {
        let folder = find.folder.unwrap_or_default();
        let plain = if folder.is_empty() { Some(Default::default()) } else { plain_path(&folder) };
        let inside = plain.ok_or_else(|| format!("{folder} is not a folder of a library"))?;
        let inside = inside.to_string_lossy().replace('\\', "/");
        return Ok(described(&shelf(shelves, number)?.list(&inside).await?));
    }
    let query = query.ok_or("a search needs a query, or a library with a folder of it")?;
    let (found, failed) = shelves::search(desk, shelves, query, find.kind).await;
    let look = |(number, item): (usize, Item)| {
        let shelf = shelves[number].clone();
        spawn(async move {
            let mut one = json!({ "library": number, "path": item.path });
            if item.size.is_some() {
                one["size"] = megabytes(&item);
            } else if let Ok(items) = shelf.list(&item.path).await {
                one["has"] = described(&items);
            }
            one
        })
    };
    let looks: Vec<_> = found.into_iter().map(look).collect();
    let mut listed = Vec::new();
    for look in looks {
        listed.extend(look.await.ok());
    }
    let mut answer = json!({ "found": listed });
    if !failed.is_empty() {
        answer["notAsked"] = json!(failed);
    }
    Ok(answer)
}

fn shelf(shelves: &[Shelf], number: usize) -> Result<&Shelf, String> {
    shelves.get(number).ok_or_else(|| format!("{number} is not a library; call mediadesk_catalogs"))
}

/// The names in one folder, with the sizes of the files.
fn described(items: &[Item]) -> Value {
    let one = |item: &Item| match item.size {
        None => json!(format!("{}/", item.name())),
        Some(_) => json!({ "file": item.name(), "size": megabytes(item) }),
    };
    let mut described: Vec<Value> = items.iter().take(MOST_ITEMS).map(one).collect();
    if items.len() > MOST_ITEMS {
        described.push(json!(format!("and {} more", items.len() - MOST_ITEMS)));
    }
    json!(described)
}

fn megabytes(item: &Item) -> Value {
    item.size.map_or(Value::Null, |size| json!(format!("{} MB", size.div_ceil(1_000_000))))
}

/// Finds the files and the libraries a proposal is about; it fails as a whole.
/// The files beside others, which go along, get no row of their own.
pub(super) fn fit(
    selection: &Selection,
    shelves: &[Shelf],
    proposal: Proposal,
    beside: impl Fn(&[Entry]) -> Vec<Vec<Entry>>,
) -> Result<Vec<Row>, String> {
    let files = selection.entries();
    let mut along: HashMap<&str, Vec<Entry>> = files.iter().map(|entry| entry.key.as_str()).zip(beside(files)).collect();
    let mut finder = selection.finder();
    let mut placed = Vec::new();
    for wanted in proposal.places {
        placed.push((finder.find(wanted.id)?, wanted));
    }
    // A sound track selected with its video goes where that goes.
    let goes_along: HashSet<String> = placed.iter().flat_map(|(entry, _)| &along[entry.key.as_str()]).map(|entry| entry.key.clone()).collect();
    let mut rows = Vec::new();
    for (entry, Wanted { library, folder, why, already, .. }) in placed {
        if goes_along.contains(&entry.key) {
            continue;
        }
        let shelf = shelf(shelves, library)?;
        if !shelf.takes(entry.kind) {
            return Err(format!("{}: {} is not a library for it", entry.name, shelf.name));
        }
        let mut files = vec![entry.clone()];
        files.append(along.get_mut(entry.key.as_str()).unwrap_or(&mut Vec::new()));
        let place = Some((shelf.clone(), placing::way(&folder)?));
        rows.push(Row { files, place, checked: Checked::default(), why, already });
    }
    let mut unplaced = Vec::new();
    for Unnamed { id, why } in proposal.skipped {
        unplaced.push((finder.find(id)?, why));
    }
    unplaced.extend(finder.left_out().map(|entry| (entry, "the agent left it out".into())));
    unplaced.retain(|(entry, _)| !goes_along.contains(&entry.key));
    rows.extend(unplaced.into_iter().map(|(entry, why)| {
        let mut files = vec![entry.clone()];
        files.append(along.get_mut(entry.key.as_str()).unwrap_or(&mut Vec::new()));
        Row { files, place: None, checked: Checked::default(), why, already: false }
    }));
    Ok(rows)
}

impl Places {
    /// Puts another plan in place of the one before. Returns its number.
    pub(super) fn set(&mut self, rows: Vec<Row>) -> u64 {
        self.id += 1;
        self.rows = rows;
        self.id
    }

    /// The plan `id`, if it is still the one on screen.
    fn of(&mut self, id: u64) -> Result<&mut Vec<Row>, String> {
        match self.id == id && !self.rows.is_empty() {
            true => Ok(&mut self.rows),
            false => Err("The plan is out of date: ask the agent for another.".into()),
        }
    }

    /// Gives a file another place: the folder at `path`, in one of the libraries.
    pub(super) fn change(&mut self, id: u64, key: &str, path: &Path, shelves: &[Shelf]) -> Result<(), String> {
        let row = self.of(id)?.iter_mut().find(|row| row.files[0].key == key).ok_or("the file isn't in the plan")?;
        let kind = row.files[0].kind;
        let ways = shelves.iter().filter(|shelf| shelf.takes(kind)).filter_map(|shelf| Some((shelf.clone(), shelf.way_to(path)?)));
        // One library may lie inside another.
        let place = ways.min_by_key(|(_, way)| way.len());
        row.place = Some(place.ok_or("That folder isn't in a library for such files.")?);
        (row.why, row.already) = ("Chosen by you.".into(), false);
        Ok(())
    }

    /// The folder a file is to go to, for a dialog to start in.
    pub(super) fn folder_of(&mut self, id: u64, key: &str) -> Result<Option<PathBuf>, String> {
        let row = self.of(id)?.iter().find(|row| row.files[0].key == key);
        Ok(row.and_then(Row::placed).map(|placed| placed.folder()))
    }

    /// The places in the plan `id`, to be checked against the disk.
    pub(super) fn placed(&mut self, id: u64) -> Result<Vec<Placed>, String> {
        Ok(self.of(id)?.iter().filter_map(Row::placed).collect())
    }

    /// Keeps what the disk says of those places, and returns the plan to show.
    pub(super) fn keep(&mut self, id: u64, placed: Vec<Placed>, checked: Vec<Checked>) -> Result<Shown, String> {
        let rows = self.of(id)?;
        for (row, (placed, checked)) in rows.iter_mut().filter(|row| row.place.is_some()).zip(placed.into_iter().zip(checked)) {
            (row.files, row.checked) = (placed.files, checked);
        }
        Ok(Shown { id, rows: rows.iter().map(Row::shown).collect() })
    }

    /// Takes the plan to apply it to these files: that is done once. Their
    /// libraries must be among the `shelves` there are now.
    pub(super) fn take(&mut self, id: u64, keys: &[String], shelves: &[Shelf]) -> Result<Vec<Placed>, String> {
        let rows = self.of(id)?;
        let is_chosen = |row: &&Row| row.checked.conflict.is_none() && keys.contains(&row.files[0].key);
        let mut places = rows.iter().filter(is_chosen).filter_map(|row| row.place.as_ref());
        if let Some((gone, _)) = places.find(|(shelf, _)| !shelves.iter().any(|one| one.is(shelf))) {
            return Err(format!("{} › {} has changed, was removed or is turned off: ask the agent for another plan.", gone.service.label, gone.name));
        }
        Ok(std::mem::take(rows).iter().filter(is_chosen).filter_map(Row::placed).collect())
    }

    /// What to tell the agent about the plan the user sees now.
    pub(super) fn report(&self) -> String {
        let stuck = |row: &Row| Some(json!({ "file": row.files[0].name, "why": row.checked.conflict.as_ref()? }));
        let stuck: Vec<Value> = self.rows.iter().filter_map(stuck).collect();
        let placed = self.rows.iter().filter(|row| row.place.is_some()).count();
        let mut report = json!({ "shown": placed - stuck.len() });
        if !stuck.is_empty() {
            report["notPossible"] = json!(stuck);
        }
        report.to_string()
    }
}

impl Row {
    fn placed(&self) -> Option<Placed> {
        let (shelf, way) = self.place.as_ref()?;
        Some(Placed::new(self.files.clone(), shelf.here.clone(), way.clone()))
    }

    fn shown(&self) -> ShownRow {
        let (file, beside) = self.files.split_first().expect("a row has a file");
        let place = self.place.as_ref().map(|(shelf, way)| {
            let folders = way.iter().zip(&self.checked.fresh);
            let way = folders.map(|(name, fresh)| ShownFolder { name: name.clone(), fresh: *fresh }).collect();
            ShownPlace { catalog: shelf.service.label, library: shelf.name.clone(), way }
        });
        ShownRow {
            key: file.key.clone(),
            name: file.name.clone(),
            beside: beside.iter().map(|entry| entry.name.clone()).collect(),
            place,
            why: self.why.clone(),
            already: self.already,
            conflict: self.checked.conflict.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_core::catalogs::{Catalog, Folder, Library};
    use std::fs;

    /// Two libraries, `films` and `music`, with their folders in `dir`.
    fn libraries_in(dir: &Path) -> Vec<Shelf> {
        let library = |name: &str, kind| {
            let here = dir.join(name);
            fs::create_dir_all(&here).unwrap();
            let folders = vec![Folder { here: Some(here), ..Folder::new(&format!("/{name}")) }];
            Library { id: name.into(), name: name.into(), kind, count: None, folders }
        };
        let libraries = vec![library("films", Kind::Films), library("music", Kind::Music)];
        let catalog = Catalog { id: "c".into(), service: "jellyfin".into(), url: "http://nas".into(), user: None, libraries, books: None };
        shelves::shelves(&Settings { catalogs: vec![catalog], ..Settings::default() })
    }

    fn entry(dir: &Path, name: &str, kind: &str) -> Entry {
        fs::write(dir.join(name), name).unwrap();
        let path = dir.join(name);
        serde_json::from_value(json!({ "key": format!("s:{name}"), "path": path, "folder": "", "name": name, "size": 1, "mtime": 1, "sourceId": "s", "kind": kind })).unwrap()
    }

    fn look(places: &mut Places) -> Shown {
        let mut placed = places.placed(places.id).unwrap();
        let checked = placing::look(&mut placed);
        places.keep(places.id, placed, checked).unwrap()
    }

    fn proposal(value: Value) -> Proposal {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_plan_is_checked_changed_and_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        let shelves = libraries_in(dir.path());
        let (film, subtitles) = (entry(dir.path(), "a.mkv", "video"), entry(dir.path(), "a.srt", "subtitles"));
        let mut selection = Selection::default();
        selection.set(vec![film, entry(dir.path(), "b.mkv", "video"), entry(dir.path(), "c.mp3", "audio")]).unwrap();
        let beside = |files: &[Entry]| files.iter().map(|one| if one.name == "a.mkv" { vec![subtitles.clone()] } else { vec![] }).collect();
        let plan = json!({ "places": [{ "id": 0, "library": 0, "folder": "A (2010)", "why": "new" }], "skipped": [{ "id": 2, "why": "no artist" }] });

        let mut places = Places::default();
        places.set(fit(&selection, &shelves, proposal(plan), beside).unwrap());
        let shown = serde_json::to_value(look(&mut places)).unwrap();
        assert_eq!(shown["rows"][0]["place"], json!({ "catalog": "Jellyfin", "library": "films", "way": [{ "name": "A (2010)", "fresh": true }] }));
        assert_eq!((&shown["rows"][0]["beside"], &shown["rows"][1]["why"]), (&json!(["a.srt"]), &json!("no artist")));
        assert_eq!(shown["rows"][2]["why"], "the agent left it out");
        assert_eq!(places.report(), r#"{"shown":1}"#);

        // A folder of the user's choice has to be in a library for such a file.
        let id = places.id;
        assert!(places.change(id, "s:c.mp3", &dir.path().join("films"), &shelves).is_err());
        assert!(places.change(id, "s:c.mp3", dir.path(), &shelves).is_err());
        places.change(id, "s:c.mp3", &dir.path().join("music/Ost"), &shelves).unwrap();
        look(&mut places);
        assert!(places.take(id + 1, &[], &shelves).is_err());
        let keys = ["s:a.mkv".into(), "s:b.mkv".into(), "s:c.mp3".into()];
        // A service that is turned off meanwhile leaves the plan for later.
        assert!(places.take(id, &keys, &[]).err().unwrap().contains("turned off"));
        let taken = places.take(id, &keys, &shelves).unwrap();
        assert_eq!(taken.iter().map(|one| one.way.join("/")).collect::<Vec<_>>(), ["A (2010)", "Ost"]);
        assert!(places.take(id, &[], &shelves).is_err());
    }

    #[test]
    fn a_selected_sound_track_goes_with_its_video() {
        let dir = tempfile::tempdir().unwrap();
        let shelves = libraries_in(dir.path());
        let (film, track) = (entry(dir.path(), "a.mkv", "video"), entry(dir.path(), "a.ac3", "audio"));
        let mut selection = Selection::default();
        selection.set(vec![film, track.clone()]).unwrap();
        let beside = |files: &[Entry]| files.iter().map(|one| if one.name == "a.mkv" { vec![track.clone()] } else { vec![] }).collect();
        let films = |id| json!({ "id": id, "library": 0, "folder": "A" });
        for plan in [json!({ "places": [films(0), films(1)] }), json!({ "places": [films(0)] })] {
            let rows = fit(&selection, &shelves, proposal(plan), beside).unwrap();
            assert_eq!(rows.iter().map(|row| row.files.len()).collect::<Vec<_>>(), [2]);
        }
        // Without a place for the video the track is still seen.
        let rows = fit(&selection, &shelves, proposal(json!({ "places": [] })), beside).unwrap();
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn a_plan_that_does_not_fit_fails() {
        let dir = tempfile::tempdir().unwrap();
        let shelves = libraries_in(dir.path());
        let mut selection = Selection::default();
        selection.set(vec![entry(dir.path(), "a.mkv", "video")]).unwrap();
        for wrong in [
            json!({ "id": 1, "library": 0 }),
            json!({ "id": 0, "library": 2 }),
            json!({ "id": 0, "library": 1 }),
            json!({ "id": 0, "library": 0, "folder": "../out" }),
            json!({ "id": 0, "library": 0, "folder": "C:/out" }),
        ] {
            let plan = proposal(json!({ "places": [wrong] }));
            assert!(fit(&selection, &shelves, plan, |files| vec![vec![]; files.len()]).is_err(), "{wrong}");
        }
    }
}
