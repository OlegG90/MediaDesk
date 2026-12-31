//! Arrange series, a module: lays out the episodes in a folder into folders of
//! their series and seasons, in place, named by the catalogs' template for
//! series. Files beside an episode, like its subtitles, go with it; nothing is
//! written over, and the move can be undone.

use crate::file_ops_cmds::path_in;
use crate::media::names::{self, Series};
use crate::CmdResult;
use media_core::desk::Desk;
use media_core::library::Entry;
use media_core::media::FileKind;
use media_core::modules::{self, Module};
use media_core::placing::{self, Placed};
use media_core::rename::{self, stem, Outcome, Skipped, UndoLog};
use media_core::scanner;
use media_core::settings::{NameTemplates, Settings};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::State;
use tokio::task::spawn_blocking;

/// The id and the name of the module.
const MODULE: (&str, &str) = ("arrange-series", "Arrange series");

/// The module, for the settings.
pub(crate) fn module(off: &[String]) -> Module {
    let (id, label) = MODULE;
    let what = "Lay out the episodes in a folder into folders of their series and seasons, as in the catalogs";
    Module { id: id.into(), label, what, takes: &["Folders"], on: modules::is_on(id, off), problem: None }
}

/// Refuses when the module is turned off.
fn check(desk: &Desk) -> CmdResult<()> {
    let (id, label) = MODULE;
    desk.store.read(|s| modules::check(id, label, &s.disabled_modules))
}

/// The last plan shown, and what can be undone.
pub(crate) struct Arranging {
    plan: Mutex<(u64, Vec<Placed>)>,
    log: Arc<UndoLog>,
}

impl Arranging {
    /// `undo` is the file the moves that can be undone are kept in.
    pub(crate) fn new(undo: PathBuf) -> Self {
        Arranging { plan: Mutex::default(), log: Arc::new(UndoLog::load(undo)) }
    }
}

/// A plan as the window shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Shown {
    id: u64,
    /// The folder is the series' own: its seasons are made in it.
    own: bool,
    folders: Vec<ShownFolder>,
    /// Videos that stay where they are, and why.
    left: Vec<Skipped>,
    /// Episodes that are in their place, with their names, already.
    unchanged: usize,
}

/// A folder episodes go to, below the one arranged.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShownFolder {
    way: Vec<String>,
    /// For each folder of the way, whether it is to be made.
    fresh: Vec<bool>,
    episodes: Vec<Episode>,
}

/// An episode, the name it gets, and why it can't go if it can't.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Episode {
    key: String,
    /// The name it gets.
    name: String,
    /// The name it has now.
    old: String,
    /// The files that go with it, like subtitles: how many.
    along: usize,
    /// Why it keeps its name though the episodes are renamed.
    #[serde(skip_serializing_if = "Option::is_none")]
    unnamed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    conflict: Option<String>,
}

/// What arranging the folder would do. With `rename` the episodes also get
/// names by the template for episodes.
#[tauri::command(async)]
pub(crate) async fn arrange_preview(
    desk: State<'_, Desk>,
    arranging: State<'_, Arranging>,
    source_id: String,
    folder: String,
    rename: bool,
) -> CmdResult<Shown> {
    check(&desk)?;
    let root = path_in(&desk, &source_id, &folder)?;
    let files = desk.library.inside(&source_id, &folder);
    let videos: Vec<Entry> = files.into_iter().filter(|entry| entry.kind == FileKind::Video).collect();
    let beside = desk.library.beside(&videos);
    let (template, names) = desk.store.read(|s| (Settings::folder_templates(s).series, Settings::templates(s)));
    let rename = rename.then(|| NameTemplates { episode: names.episode, ..NameTemplates::default() });
    // A later preview makes this one out of date, whichever ends first.
    let id = {
        let mut kept = arranging.plan.lock().unwrap();
        kept.0 += 1;
        kept.1.clear();
        kept.0
    };
    let plan = move || {
        let mut plan = Plan::new(root, template, rename);
        plan.arrange(videos.into_iter().zip(beside).collect());
        let checked = placing::look(&mut plan.placed);
        (plan, checked)
    };
    let (plan, checked) = spawn_blocking(plan).await.map_err(|_| "the plan crashed".to_string())?;
    let shown = plan.shown(id, &checked);
    let mut kept = arranging.plan.lock().unwrap();
    if kept.0 == id {
        // Only what can be done is kept.
        kept.1 = plan.placed.into_iter().zip(checked).filter(|(_, checked)| checked.conflict.is_none()).map(|(place, _)| place).collect();
    }
    Ok(shown)
}

/// Moves the episodes with these keys of the plan `id`, with the files beside them.
#[tauri::command(async)]
pub(crate) async fn arrange_apply(desk: State<'_, Desk>, arranging: State<'_, Arranging>, id: u64, keys: Vec<String>) -> CmdResult<Outcome> {
    check(&desk)?;
    let placed = {
        let mut kept = arranging.plan.lock().unwrap();
        if kept.0 != id {
            return Err("the plan is out of date".into());
        }
        // A plan is applied once.
        kept.0 += 1;
        std::mem::take(&mut kept.1)
    };
    let placed = placed.into_iter().filter(|place| keys.contains(&place.files[0].key)).collect();
    let outcome = placing::apply(placed, false, arranging.log.clone(), |_, _, _| true).await?;
    Ok(rescanned(&desk, outcome).await)
}

/// Puts the episodes moved last back where they were, with their old names.
#[tauri::command(async)]
pub(crate) async fn arrange_undo(desk: State<'_, Desk>, arranging: State<'_, Arranging>) -> CmdResult<Outcome> {
    let outcome = rename::undo_last(arranging.log.clone(), |_, _, _| true).await?;
    Ok(rescanned(&desk, outcome).await)
}

/// Looks at the folders again after files were moved. What was done stands,
/// and can be undone, also when that fails: it goes into the notes.
async fn rescanned(desk: &Desk, mut outcome: Outcome) -> Outcome {
    if let Err(why) = scanner::rescan(desk).await {
        outcome.notes.push(format!("the folders can't be looked at again: {why}"));
    }
    outcome
}

/// A plan being made.
struct Plan {
    /// The folder arranged.
    root: PathBuf,
    /// The series it is named for, if any, with its year if the name says it.
    own: Option<(String, Option<String>)>,
    template: String,
    /// The templates, when the episodes get new names too.
    rename: Option<NameTemplates>,
    /// The folders in a folder, as read once.
    folders: HashMap<PathBuf, Vec<String>>,
    placed: Vec<Placed>,
    /// Why an episode keeps its name, by its key.
    unnamed: HashMap<String, String>,
    /// Some episodes are of the series the folder is named for.
    inside: bool,
    left: Vec<Skipped>,
    unchanged: usize,
}

impl Plan {
    fn new(root: PathBuf, template: String, rename: Option<NameTemplates>) -> Self {
        let own = root.file_name().and_then(|name| names::series_of_folder(&name.to_string_lossy()));
        let (folders, placed, unnamed, left) = Default::default();
        Plan { root, own, template, rename, folders, placed, unnamed, inside: false, left, unchanged: 0 }
    }

    /// Finds the places of the videos, each with the files beside it. The
    /// episodes of a series are written alike: as the folder named for it, or
    /// the one that has capitals.
    /// One without a year gets the year the others say, when they say one.
    fn arrange(&mut self, videos: Vec<(Entry, Vec<Entry>)>) {
        let found: Vec<Option<Series>> = videos.iter().map(|(video, _)| names::series(&video.name, &video.folder)).collect();
        let mut best: HashMap<String, (String, Vec<String>)> = HashMap::new();
        // The folder named for a series writes it as the user does.
        if let Some((title, _)) = &self.own {
            best.insert(title.to_lowercase(), (title.clone(), Vec::new()));
        }
        for series in found.iter().flatten() {
            let (title, years) = best.entry(series.title.to_lowercase()).or_insert_with(|| (series.title.clone(), Vec::new()));
            if *title == title.to_lowercase() {
                title.clone_from(&series.title);
            }
            if let Some(year) = series.year.as_ref().filter(|year| !years.contains(year)) {
                years.push(year.clone());
            }
        }
        for ((video, beside), series) in videos.into_iter().zip(found) {
            let series = series.map(|series| {
                let (title, years) = &best[&series.title.to_lowercase()];
                let year = series.year.or_else(|| (years.len() == 1).then(|| years[0].clone()));
                Series { title: title.clone(), year, ..series }
            });
            self.add(video, beside, series);
        }
    }

    /// Finds the place of a video, with the files beside it.
    fn add(&mut self, video: Entry, beside: Vec<Entry>, series: Option<Series>) {
        let Some(series) = series else {
            let why = "No episode number in its name or folder".into();
            return self.left.push(Skipped { name: video.name, why });
        };
        let own = self.own.as_ref().is_some_and(|own| fits(own, &series));
        let way = match self.way(&series, own) {
            Ok(way) => way,
            Err(why) => return self.left.push(Skipped { name: video.name, why }),
        };
        let name = match &self.rename {
            None => video.name.clone(),
            Some(templates) => {
                let given = names::Given { title: Some(series.title.clone()), year: series.year.clone() };
                names::new_name(&video.name, &video.folder, templates, &given).unwrap_or_else(|why| {
                    self.unnamed.insert(video.key.clone(), why);
                    video.name.clone()
                })
            }
        };
        let place = Placed { files: vec![video], root: self.root.clone(), way, names: vec![name] };
        let video = &place.files[0];
        let is_there = video.path.parent().is_some_and(|folder| same(folder, &place.folder()));
        if is_there && video.name == place.names[0] {
            self.unchanged += 1;
            return;
        }
        // Those beside it keep what comes after its name: `.ukr.srt`.
        let (old, new) = (stem(&video.name).len(), stem(&place.names[0]).to_string());
        let Placed { mut files, root, way, mut names } = place;
        names.extend(beside.iter().map(|other| format!("{new}{}", other.name.get(old..).unwrap_or_default())));
        files.extend(beside);
        self.inside |= own;
        self.placed.push(Placed { files, root, way, names });
    }

    /// The folders below the one arranged that the episodes of the series go
    /// to; for the series the folder is named for, `own`, only its season's.
    /// Folders there already for the series or the season are used.
    fn way(&mut self, series: &Series, own: bool) -> CmdResult<Vec<String>> {
        let parts: Vec<&str> = self.template.split('/').collect();
        let at = parts.iter().position(|part| part.contains("{n}")).unwrap_or(0);
        let (outer, inner) = (parts[..=at].join("/"), parts[at + 1..].join("/"));
        let mut way = if own { Vec::new() } else { names::series_folders(&outer, series)? };
        if let [only] = way.as_mut_slice() {
            let root = self.root.clone();
            let fitting = |dir: &&String| names::series_of_folder(dir).is_some_and(|there| fits(&there, series));
            // The folder the template names, if it is there, else another of the series.
            if let Some(there) = self.subfolders(&root).iter().filter(fitting).max_by_key(|dir| *dir == only) {
                *only = there.clone();
            }
        }
        let mut seasons = if inner.is_empty() { Vec::new() } else { names::series_folders(&inner, series)? };
        if let [only] = seasons.as_mut_slice() {
            let at = way.iter().fold(self.root.clone(), |folder, name| folder.join(name));
            let season = series.season.parse().ok();
            if let Some(there) = self.subfolders(&at).iter().find(|dir| names::season_of_folder(dir) == season) {
                *only = there.clone();
            }
        }
        way.extend(seasons);
        Ok(way)
    }

    /// The names of the folders in a folder.
    fn subfolders(&mut self, folder: &Path) -> &Vec<String> {
        self.folders.entry(folder.to_path_buf()).or_insert_with(|| {
            let Ok(read) = fs::read_dir(folder) else { return Vec::new() };
            read.flatten().filter(|one| one.path().is_dir()).map(|one| one.file_name().to_string_lossy().into_owned()).collect()
        })
    }

    /// The plan grouped by the folders the episodes go to.
    fn shown(&self, id: u64, checked: &[placing::Checked]) -> Shown {
        let mut folders: Vec<ShownFolder> = Vec::new();
        for (place, checked) in self.placed.iter().zip(checked) {
            let file = &place.files[0];
            let episode = Episode {
                key: file.key.clone(),
                name: place.names[0].clone(),
                old: file.name.clone(),
                along: place.files.len() - 1,
                unnamed: self.unnamed.get(&file.key).cloned(),
                conflict: checked.conflict.clone(),
            };
            match folders.iter_mut().find(|folder| folder.way == place.way) {
                Some(folder) => folder.episodes.push(episode),
                None => folders.push(ShownFolder { way: place.way.clone(), fresh: checked.fresh.clone(), episodes: vec![episode] }),
            }
        }
        folders.sort_by(|a, b| a.way.cmp(&b.way));
        for folder in &mut folders {
            folder.episodes.sort_by(|a, b| a.name.cmp(&b.name));
        }
        Shown { id, own: self.inside, folders, left: self.left.clone(), unchanged: self.unchanged }
    }
}

/// Whether a folder named for this title and year is the series': the title
/// is the same, and so is the year when both say one.
fn fits((title, year): &(String, Option<String>), series: &Series) -> bool {
    title.to_lowercase() == series.title.to_lowercase() && (year.is_none() || series.year.is_none() || *year == series.year)
}

/// Whether two paths are of one folder, as Windows compares names.
fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_core::library::{scan_source, Source};

    /// The files made in a folder, and a plan over it as the window would ask.
    fn plan(dir: &Path, made: &[&str], rename: bool) -> (Plan, Vec<placing::Checked>) {
        for file in made {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        let source = Source { id: "s".into(), path: dir.to_path_buf(), ..Source::default() };
        let mut entries = scan_source(&source).1.entries;
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let rename = rename.then(NameTemplates::default);
        let mut plan = Plan::new(dir.to_path_buf(), "{n} ({y})/Season {s}".into(), rename);
        let (videos, others): (Vec<Entry>, Vec<Entry>) = entries.into_iter().partition(|entry| entry.kind == FileKind::Video);
        let with = |video: Entry| {
            let stem = format!("{}.", stem(&video.name));
            let beside = others.iter().filter(|other| other.folder == video.folder && other.name.starts_with(&stem)).cloned().collect();
            (video, beside)
        };
        plan.arrange(videos.into_iter().map(with).collect());
        let checked = placing::look(&mut plan.placed);
        (plan, checked)
    }

    /// Each place as `folder/name`, with the names of the files that go along.
    fn places(plan: &Plan) -> Vec<String> {
        plan.placed.iter().map(|place| format!("{}/{}", place.way.join("/"), place.names.join(" + "))).collect()
    }

    #[test]
    fn lays_out_several_series_using_the_folders_there() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Old seasons");
        fs::create_dir_all(folder.join("Caminandes (2013)/Season 1")).unwrap();
        let made = ["Pioneer One 2x01 Home.mkv", "pioneer.one.s01e02.mkv", "pioneer.one.s01e02.ukr.srt", "Caminandes S01E03.mp4", "Sintel (2010).mkv"];
        let (plan, checked) = plan(&folder, &made, false);
        let mut found = places(&plan);
        found.sort();
        assert_eq!(found, [
            "Caminandes (2013)/Season 1/Caminandes S01E03.mp4",
            "Pioneer One/Season 01/pioneer.one.s01e02.mkv + pioneer.one.s01e02.ukr.srt",
            "Pioneer One/Season 02/Pioneer One 2x01 Home.mkv",
        ]);
        assert!(checked.iter().all(|one| one.conflict.is_none()));
        assert_eq!(plan.left.iter().map(|left| left.name.as_str()).collect::<Vec<_>>(), ["Sintel (2010).mkv"]);
        assert!(!plan.inside);
    }

    #[tokio::test]
    async fn makes_seasons_in_the_series_own_folder_and_renames_and_undoes() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Pioneer One (2010)");
        let made = ["Pioneer One.S01E01.Earthfall.mkv", "Pioneer One.S01E01.Earthfall.eng.srt", "Season 02/Pioneer.One.S02E01.[Home].mkv"];
        let (plan, _) = plan(&folder, &made, true);
        assert!(plan.inside);
        assert_eq!(places(&plan), ["Season 01/Pioneer One.S01E01.[Earthfall].mkv + Pioneer One.S01E01.[Earthfall].eng.srt", "Season 02/Pioneer One.S02E01.[Home].mkv"]);

        let log = Arc::new(UndoLog::load(dir.path().join("undo.json")));
        let outcome = placing::apply(plan.placed, false, log.clone(), |_, _, _| true).await.unwrap();
        assert_eq!((outcome.done, outcome.notes.len()), (2, 0));
        assert!(folder.join("Season 01/Pioneer One.S01E01.[Earthfall].eng.srt").exists());
        // Arranged once, there is nothing more to do.
        let (again, _) = super::tests::plan(&folder, &[], true);
        assert_eq!((again.placed.len(), again.unchanged), (0, 2));

        log.undo_last(&|_, _, _| true).unwrap();
        assert!(folder.join("Pioneer One.S01E01.Earthfall.eng.srt").exists() && !folder.join("Season 01").exists());
    }

    #[test]
    fn keeps_series_of_other_years_and_release_folders_apart() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("TV");
        fs::create_dir_all(folder.join("Doctor Who (1963)")).unwrap();
        let made = ["Doctor.Who.2005.S02E01.mkv", "Doctor Who S02E02.mkv", "Show.S01.1080p/Show.S01E01.mkv", "Show.S01.1080p/Show.S02E01.mkv"];
        let (plan, _) = plan(&folder, &made, false);
        let mut found = places(&plan);
        found.sort();
        assert_eq!(found, [
            "Doctor Who (2005)/Season 02/Doctor Who S02E02.mkv",
            "Doctor Who (2005)/Season 02/Doctor.Who.2005.S02E01.mkv",
            "Show/Season 01/Show.S01E01.mkv",
            "Show/Season 02/Show.S02E01.mkv",
        ]);
    }

    #[test]
    fn a_name_that_differs_in_case_alone_is_still_given() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Caminandes (2013)");
        let (plan, _) = plan(&folder, &["Season 01/caminandes.S01E01.[Llama Drama].mkv"], true);
        assert_eq!((places(&plan).as_slice(), plan.unchanged), (["Season 01/Caminandes.S01E01.[Llama Drama].mkv".to_string()].as_slice(), 0));
    }
}
