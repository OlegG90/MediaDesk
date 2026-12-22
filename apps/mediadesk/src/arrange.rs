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
use media_core::settings::Settings;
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
    Module { id: id.into(), label, what, on: modules::is_on(id, off), problem: None }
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
    let rename = rename.then_some(names.episode);
    let own = names::series_of_folder(root.file_name().map(|name| name.to_string_lossy()).as_deref().unwrap_or_default());
    let plan = move || {
        let mut plan = Plan { root, own, template, rename, ..Plan::default() };
        plan.arrange(videos.into_iter().zip(beside).collect());
        let checked = placing::look(&mut plan.placed);
        (plan, checked)
    };
    let (plan, checked) = spawn_blocking(plan).await.map_err(|_| "the plan crashed".to_string())?;
    let mut kept = arranging.plan.lock().unwrap();
    kept.0 += 1;
    let shown = plan.shown(kept.0, checked);
    kept.1 = plan.placed;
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
    let outcome = placing::apply(placed, false, arranging.log.clone(), |_, _, _| true).await;
    scanner::rescan(&desk).await?;
    outcome
}

/// Puts the episodes moved last back where they were, with their old names.
#[tauri::command(async)]
pub(crate) async fn arrange_undo(desk: State<'_, Desk>, arranging: State<'_, Arranging>) -> CmdResult<Outcome> {
    let outcome = rename::undo_last(arranging.log.clone(), |_, _, _| true).await;
    scanner::rescan(&desk).await?;
    outcome
}

/// A plan being made.
#[derive(Default)]
struct Plan {
    /// The folder arranged.
    root: PathBuf,
    /// The series it is named for, if any.
    own: String,
    template: String,
    /// The template for episodes, when they get new names too.
    rename: Option<String>,
    placed: Vec<Placed>,
    /// Some episodes are of the series the folder is named for.
    inside: bool,
    left: Vec<Skipped>,
    unchanged: usize,
}

impl Plan {
    /// Finds the places of the videos, each with the files beside it. The
    /// episodes of a series are written alike, by the one that has capitals,
    /// and have its year if one of them says it.
    fn arrange(&mut self, videos: Vec<(Entry, Vec<Entry>)>) {
        let found: Vec<Option<Series>> = videos.iter().map(|(video, _)| names::series(&video.name, &video.folder)).collect();
        let mut best: HashMap<String, (String, Option<String>)> = HashMap::new();
        for series in found.iter().flatten() {
            let (title, year) = best.entry(series.title.to_lowercase()).or_insert_with(|| (series.title.clone(), None));
            if *title == title.to_lowercase() {
                title.clone_from(&series.title);
            }
            if year.is_none() {
                year.clone_from(&series.year);
            }
        }
        for ((video, beside), series) in videos.into_iter().zip(found) {
            let series = series.map(|series| {
                let (title, year) = best[&series.title.to_lowercase()].clone();
                Series { title, year, ..series }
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
        let own = !self.own.is_empty() && self.own.to_lowercase() == series.title.to_lowercase();
        let way = match self.way(&series, own) {
            Ok(way) => way,
            Err(why) => return self.left.push(Skipped { name: video.name, why }),
        };
        let name = self.rename.as_ref().and_then(|template| {
            let templates = media_core::settings::NameTemplates { episode: template.clone(), ..Default::default() };
            let given = names::Given { title: Some(series.title.clone()), year: None };
            names::new_name(&video.name, &video.folder, &templates, &given).ok()
        });
        let name = name.unwrap_or_else(|| video.name.clone());
        let folder = way.iter().fold(self.root.clone(), |folder, name| folder.join(name));
        if same(&video.path, &folder.join(&name)) {
            self.unchanged += 1;
            return;
        }
        // Those beside it keep what comes after its name: `.ukr.srt`.
        let (old, new) = (stem(&video.name).len(), stem(&name).to_string());
        let along = beside.iter().map(|other| format!("{new}{}", other.name.get(old..).unwrap_or_default()));
        let names = std::iter::once(name).chain(along).collect();
        self.inside |= own;
        let files = std::iter::once(video).chain(beside).collect();
        self.placed.push(Placed { files, root: self.root.clone(), way, names });
    }

    /// The folders below the one arranged that the episodes of the series go
    /// to; for the series the folder is named for, `own`, only its season's.
    /// Folders there already for the series or the season are used.
    fn way(&self, series: &Series, own: bool) -> CmdResult<Vec<String>> {
        let parts: Vec<&str> = self.template.split('/').collect();
        let at = parts.iter().position(|part| part.contains("{n}")).unwrap_or(0);
        let (outer, inner) = (parts[..=at].join("/"), parts[at + 1..].join("/"));
        let mut way = if own { Vec::new() } else { names::series_folders(&outer, series)? };
        if let [only] = way.as_mut_slice() {
            let title = series.title.to_lowercase();
            if let Some(there) = subfolders(&self.root).into_iter().find(|dir| names::series_of_folder(dir).to_lowercase() == title) {
                *only = there;
            }
        }
        let mut seasons = if inner.is_empty() { Vec::new() } else { names::series_folders(&inner, series)? };
        if let [only] = seasons.as_mut_slice() {
            let at = way.iter().fold(self.root.clone(), |folder, name| folder.join(name));
            let season = series.season.parse().ok();
            if let Some(there) = subfolders(&at).into_iter().find(|dir| names::season_of_folder(dir) == season) {
                *only = there;
            }
        }
        way.extend(seasons);
        Ok(way)
    }

    /// The plan grouped by the folders the episodes go to.
    fn shown(&self, id: u64, checked: Vec<placing::Checked>) -> Shown {
        let mut folders: Vec<ShownFolder> = Vec::new();
        for (place, checked) in self.placed.iter().zip(checked) {
            let episode = Episode {
                key: place.files[0].key.clone(),
                name: place.names[0].clone(),
                old: place.files[0].name.clone(),
                along: place.files.len() - 1,
                conflict: checked.conflict,
            };
            match folders.iter_mut().find(|folder| folder.way == place.way) {
                Some(folder) => folder.episodes.push(episode),
                None => folders.push(ShownFolder { way: place.way.clone(), fresh: checked.fresh, episodes: vec![episode] }),
            }
        }
        folders.sort_by(|a, b| a.way.cmp(&b.way));
        for folder in &mut folders {
            folder.episodes.sort_by(|a, b| a.name.cmp(&b.name));
        }
        Shown { id, own: self.inside, folders, left: self.left.clone(), unchanged: self.unchanged }
    }
}

/// The names of the folders in a folder.
fn subfolders(folder: &Path) -> Vec<String> {
    let Ok(read) = fs::read_dir(folder) else { return Vec::new() };
    read.flatten().filter(|one| one.path().is_dir()).map(|one| one.file_name().to_string_lossy().into_owned()).collect()
}

/// Whether two paths are of one file, as Windows compares names.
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
        let own = names::series_of_folder(&dir.file_name().unwrap().to_string_lossy());
        let template = "{n} ({y})/Season {s}".into();
        let rename = rename.then(|| "{n}.{s00e00}.[{t}]".into());
        let mut plan = Plan { root: dir.to_path_buf(), own, template, rename, ..Plan::default() };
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
}
