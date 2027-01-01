//! Calibre libraries as catalogs: each is a folder, with no service to sign in
//! to. Nothing is written there but what the user ticks after a check. The check
//! and the fixes are in `media_core::calibre`, and all of it is in `docs/calibre.md`.

use super::service::About;
use super::{change, check_on, find, find_on};
use crate::file_ops_cmds::names;
use crate::file_ops::{self, Operation};
use crate::{books as book_modules, dialogs, network_cmds, open_with, window, CmdResult};
use media_core::busy::Write;
use media_core::calibre::{self, Checked, Fix, Fixed, Group, Ignored, Job, Kept, Kind, Progress, Report, Snapshots};
use media_core::catalogs::{Books, Catalog};
use media_core::desk::Desk;
use media_core::library::has_bin;
use media_core::store;
use serde::Serialize;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, Manager, State};

pub(super) const ABOUT: About = About {
    id: "calibre",
    label: "Calibre",
    what: "Books, in a folder on this computer or on the network",
    port: 0,
    page: "",
    icon: "book",
    has_user: false,
    secret: "",
    help: "The folder where Calibre keeps the books, with metadata.db in it. Each Calibre library is a catalog of its own. Media Desk never writes its database.",
    is_folder: true,
    knows_titles: false,
};

/// What the library at the path says of itself. Fails when it isn't Calibre's.
async fn books(path: PathBuf) -> Result<Books, String> {
    let read = spawn_blocking(move || calibre::summary(&path));
    let (library, count) = read.await.map_err(|e| e.to_string())??;
    Ok(Books { library, count })
}

/// Reads again how many books there are. What was read last stays when it can't be.
pub(super) async fn refresh(desk: &Desk, catalog: &Catalog) -> Result<(), String> {
    let books = books(PathBuf::from(&catalog.url)).await?;
    change(desk, catalog, |catalog| keep(catalog, books))
}

/// Keeps what was read of the library. Its id stays when a broken database no
/// longer says it: the snapshots are wanted just then.
fn keep(catalog: &mut Catalog, mut books: Books) {
    if let Some(before) = catalog.books.take().filter(|_| books.library.is_empty()) {
        books.library = before.library;
    }
    catalog.books = Some(books);
}

/// The folder at an address the user gave, opened once Windows has signed in to
/// it. `None` when the user cancels that.
async fn folder(app: &AppHandle, path: &str) -> CmdResult<Option<PathBuf>> {
    let path = network_cmds::path_at(path).ok_or(r"Choose a folder, or enter a whole path, like D:\Books or \\computer\folder.")?;
    Ok(network_cmds::open(app, &path).await?.then_some(path))
}

/// Adds the library in the folder. Returns false when the user cancels the sign-in it needs.
#[tauri::command(async)]
pub(crate) async fn add_calibre(app: AppHandle, desk: State<'_, Desk>, path: String) -> CmdResult<bool> {
    check_on(&desk, &ABOUT)?;
    let Some(path) = folder(&app, &path).await? else { return Ok(false) };
    let books = books(path.clone()).await?;
    add(&desk, &path, books)?;
    Ok(true)
}

fn add(desk: &Desk, path: &Path, books: Books) -> Result<(), String> {
    let url = path.to_string_lossy().into_owned();
    desk.store.update(|s| {
        if s.catalogs.iter().any(|one| !one.is_service() && one.url.to_lowercase() == url.to_lowercase()) {
            return Err("This library is in the list already.".to_string());
        }
        let id = store::next_id(s.catalogs.iter().map(|one| one.id.as_str()), "catalog");
        s.catalogs.push(Catalog { id, service: ABOUT.id.into(), url, user: None, libraries: Vec::new(), books: Some(books) });
        Ok(())
    })?;
    desk.store.save()
}

/// The library's own id, by the id of its catalog.
fn library_of(desk: &Desk, id: &str) -> CmdResult<String> {
    library_in(find(desk, id)?)
}

fn library_in(catalog: Catalog) -> CmdResult<String> {
    catalog.books.map(|books| books.library).ok_or_else(|| "it isn't a Calibre library".into())
}

/// The snapshots of the library, the oldest first.
#[tauri::command(async)]
pub(crate) fn snapshots(desk: State<Desk>, snapshots: State<Snapshots>, id: String) -> CmdResult<Vec<Kept>> {
    Ok(snapshots.kept(&library_of(&desk, &id)?))
}

/// Deletes the snapshot of the library that was made at that time.
#[tauri::command(async)]
pub(crate) fn delete_snapshot(
    desk: State<Desk>,
    check: State<LibraryCheck>,
    snapshots: State<Snapshots>,
    id: String,
    taken: u64,
) -> CmdResult<()> {
    let library = library_of(&desk, &id)?;
    snapshots.delete(&library, taken)?;
    // The check can be kept again.
    if let Some(run) = check.0.lock().unwrap().as_mut().filter(|run| run.library == library && run.kept == Some(taken)) {
        run.kept = None;
    }
    Ok(())
}

/// The check that runs, or the last one: there is one at a time.
#[derive(Default)]
pub(crate) struct LibraryCheck(Mutex<Option<Run>>);

struct Run {
    job: Arc<Job>,
    /// The id of the catalog.
    catalog: String,
    /// The library's own id, as the catalog has it, or as the check has read it since.
    library: String,
    /// The folder that is checked.
    folder: PathBuf,
    /// The folder of the catalog, when a copy of it is checked.
    copy_of: Option<String>,
    /// What came of it, once it is over.
    outcome: Option<Result<Checked, String>>,
    /// The snapshot that was made of it.
    kept: Option<u64>,
    /// The fix that runs.
    fixing: Option<Fix>,
    /// What came of the last fix.
    fixed: Option<Fixed>,
}

/// How far the check is, or how it ended.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    catalog: String,
    folder: PathBuf,
    copy_of: Option<String>,
    running: bool,
    /// What runs is this fix, and no check.
    fixing: Option<Fix>,
    progress: Progress,
    /// Why there is no result.
    error: Option<String>,
}

/// What a check found, with what has changed since a snapshot.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outcome {
    report: Report,
    /// Those to compare with, the oldest first.
    snapshots: Vec<Kept>,
    /// The one it is compared with.
    since: Option<u64>,
    changes: Vec<Group>,
    /// The copy is of another library.
    is_another: bool,
    /// It can be kept as a snapshot.
    can_keep: bool,
    /// It was kept.
    kept: Option<u64>,
    /// What is left out of the report.
    ignored: Vec<Group>,
    /// Findings can be ignored.
    can_ignore: bool,
    /// The fixes that can be made.
    fixes: Vec<Fix>,
    /// What they take away goes to the Recycle Bin.
    has_bin: bool,
    /// What came of the last one.
    fixed: Option<Fixed>,
}

impl LibraryCheck {
    /// Drops the check of a catalog that is gone.
    pub(super) fn forget(&self, id: &str) {
        let mut run = self.0.lock().unwrap();
        if let Some(run) = run.take_if(|run| run.catalog == id) {
            run.job.stop();
        }
    }

    /// Takes the place of the last check, unless that one still runs.
    fn start(&self, run: Run) -> CmdResult<()> {
        let mut last = self.0.lock().unwrap();
        if last.as_ref().is_some_and(|run| run.outcome.is_none()) {
            return Err("Another library is being checked or fixed. Stop that, or wait until it is done.".into());
        }
        *last = Some(run);
        Ok(())
    }

    /// Keeps what came of the check `job`, unless it was dropped.
    fn end(&self, job: &Arc<Job>, outcome: Result<Checked, String>) {
        let mut run = self.0.lock().unwrap();
        if let Some(run) = run.as_mut().filter(|run| Arc::ptr_eq(&run.job, job)) {
            // Calibre gives a library a new id when it is made anew.
            if let Some(checked) = outcome.as_ref().ok().filter(|checked| run.copy_of.is_none() && !checked.library().is_empty()) {
                run.library = checked.library().into();
            }
            run.outcome = Some(outcome);
        }
    }

    /// Takes the result out for a fix, which is asked for with the folder and the
    /// job it has; `end_fix` gives it back.
    fn start_fix(&self, fix: Fix, off: &[String]) -> CmdResult<(Checked, Arc<Job>, PathBuf)> {
        let mut last = self.0.lock().unwrap();
        let run = last.as_mut().ok_or("there is no check")?;
        match run.outcome.take() {
            None => Err("the library is still being checked or fixed".into()),
            Some(Ok(checked)) if fixes(run, &checked, off).contains(&fix) => {
                (run.job, run.fixing, run.fixed) = (Arc::new(run.job.again()), Some(fix), None);
                Ok((checked, run.job.clone(), run.folder.clone()))
            }
            outcome => {
                run.outcome = outcome;
                Err("this can’t be done with the library now".into())
            }
        }
    }

    fn end_fix(&self, job: &Arc<Job>, checked: Option<Checked>, fixed: CmdResult<Fixed>) -> CmdResult<()> {
        let mut last = self.0.lock().unwrap();
        // The catalog may be gone by now.
        let Some(run) = last.as_mut().filter(|run| Arc::ptr_eq(&run.job, job)) else { return Ok(()) };
        run.fixing = None;
        run.outcome = Some(checked.ok_or_else(|| "The fixing crashed. Check the library again.".into()));
        let fixed = fixed?;
        if fixed.done > 0 {
            // The snapshot is of what was there before.
            run.kept = None;
        }
        run.fixed = Some(fixed);
        Ok(())
    }

    /// Asks the last check, once it is over and has a result.
    fn ask<T>(&self, question: impl FnOnce(&mut Run, &Checked) -> CmdResult<T>) -> CmdResult<T> {
        let mut last = self.0.lock().unwrap();
        let run = last.as_mut().ok_or("there is no check")?;
        let outcome = run.outcome.take().ok_or("the library is still being checked")?;
        let answer = outcome.as_ref().map_err(String::clone).and_then(|checked| question(run, checked));
        run.outcome = Some(outcome);
        answer
    }
}

/// Starts to check the library of a catalog, or a copy of it in another folder.
/// Returns false when the user cancels the sign-in it needs.
#[tauri::command(async)]
pub(crate) async fn check_library(
    app: AppHandle,
    desk: State<'_, Desk>,
    check: State<'_, LibraryCheck>,
    id: String,
    copy: Option<String>,
    zone: i64,
) -> CmdResult<bool> {
    let catalog = find_on(&desk, &id)?;
    let library = library_in(catalog.clone())?;
    let Some(folder) = folder(&app, copy.as_deref().unwrap_or(&catalog.url)).await? else { return Ok(false) };
    let job = Arc::new(Job::new(zone));
    let copy_of = copy.map(|_| catalog.url.clone());
    let is_copy = copy_of.is_some();
    let run = Run { job: job.clone(), catalog: id, library, folder: folder.clone(), copy_of, outcome: None, kept: None, fixing: None, fixed: None };
    check.start(run)?;
    tauri::async_runtime::spawn(async move {
        let own = job.clone();
        let checked = spawn_blocking(move || calibre::check(&folder, &own)).await.unwrap_or_else(|_| Err("the check crashed".into()));
        if let (Ok(checked), false) = (&checked, is_copy) {
            let books = Books { library: checked.library().into(), count: checked.report.books };
            // A count that couldn’t be kept is read again with the page.
            let _ = change(&app.state::<Desk>(), &catalog, |catalog| keep(catalog, books));
        }
        app.state::<LibraryCheck>().end(&job, checked);
    });
    Ok(true)
}

/// How far the check is; nothing when there was none.
#[tauri::command(async)]
pub(crate) fn library_check(check: State<LibraryCheck>) -> Option<Status> {
    let run = check.0.lock().unwrap();
    run.as_ref().map(|run| Status {
        catalog: run.catalog.clone(),
        folder: run.folder.clone(),
        copy_of: run.copy_of.clone(),
        running: run.outcome.is_none(),
        fixing: run.fixing,
        progress: run.job.progress(),
        error: run.outcome.as_ref().and_then(|outcome| outcome.as_ref().err().cloned()),
    })
}

#[tauri::command(async)]
pub(crate) fn stop_library_check(check: State<LibraryCheck>) {
    if let Some(run) = check.0.lock().unwrap().as_ref() {
        run.job.stop();
    }
}

/// What the check found, compared with the snapshot made at `since`, or with the
/// last one. `zone` is how many minutes the user's clock is ahead of UTC.
#[tauri::command(async)]
pub(crate) fn library_report(
    desk: State<Desk>,
    check: State<LibraryCheck>,
    snapshots: State<Snapshots>,
    since: Option<u64>,
    zone: i64,
) -> CmdResult<Outcome> {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    check.ask(|run, checked| Ok(result(run, checked, &snapshots, &off, since, zone)))
}

/// What can be done about the findings: nothing in a copy, nor when not all is
/// known of the library, and what a module does only while it is on.
fn fixes(run: &Run, checked: &Checked, off: &[String]) -> Vec<Fix> {
    if run.copy_of.is_some() || !checked.report.is_sure() {
        return Vec::new();
    }
    let is_on = |fix: &Fix| match fix {
        Fix::Repair => book_modules::can_repair(off),
        Fix::Tags => book_modules::can_edit_tags(off),
        Fix::Cover | Fix::Gaps | Fix::Delete => true,
    };
    [Fix::Repair, Fix::Cover, Fix::Gaps, Fix::Delete, Fix::Tags].into_iter().filter(is_on).collect()
}

fn result(run: &Run, checked: &Checked, snapshots: &Snapshots, off: &[String], since: Option<u64>, zone: i64) -> Outcome {
    let is_another = run.copy_of.is_some() && checked.library() != run.library;
    let mut all = if is_another { Vec::new() } else { snapshots.of(&run.library) };
    // It doesn't differ from itself.
    all.retain(|one| Some(one.taken) != run.kept);
    let since = since.filter(|since| all.iter().any(|one| one.taken == *since)).or(all.last().map(|one| one.taken));
    let mut report = checked.report.clone();
    let has_bin = has_bin(&run.folder);
    if !has_bin {
        report.untick();
    }
    let ignored = if is_another { Vec::new() } else { report.leave_out(&snapshots.ignored(&run.library)) };
    Outcome {
        report,
        ignored,
        can_ignore: run.copy_of.is_none() && !checked.library().is_empty(),
        fixes: fixes(run, checked, off),
        has_bin,
        fixed: run.fixed.clone(),
        snapshots: all.iter().map(calibre::Snapshot::kept).collect(),
        changes: since.map(|since| checked.since(&all, since, zone)).unwrap_or_default(),
        since,
        is_another,
        can_keep: run.copy_of.is_none() && run.kept.is_none() && checked.report.is_whole() && !checked.library().is_empty(),
        kept: run.kept,
    }
}

/// Fixes the findings of a group at these paths, as the user has seen and ticked
/// them. Ends when that is done; `library_check` says how far it is.
#[tauri::command(async)]
pub(crate) async fn fix_library(
    app: AppHandle,
    desk: State<'_, Desk>,
    check: State<'_, LibraryCheck>,
    kind: Kind,
    fix: Fix,
    paths: Vec<String>,
) -> CmdResult<()> {
    check_on(&desk, &ABOUT)?;
    let off = desk.store.read(|s| s.disabled_modules.clone());
    let (mut checked, job, folder) = check.start_fix(fix, &off)?;
    let (own, owner) = (job.clone(), window::handle(&app));
    let work = move || {
        // An app closed meanwhile waits for the files.
        let _write = Write::start();
        let bin = |path: &Path| match file_ops::run(Operation::Delete, vec![path.into()], owner) {
            Ok(true) => Ok(()),
            Ok(false) => Err(io::Error::other("it wasn’t deleted")),
            Err(why) => Err(io::Error::other(why)),
        };
        let fixed = checked.fix(kind, fix, &paths, &own, has_bin(&folder).then_some(&bin));
        (checked, fixed)
    };
    let (checked, fixed) = match spawn_blocking(work).await {
        Ok((checked, fixed)) => (Some(checked), fixed),
        Err(e) => (None, Err(e.to_string())),
    };
    check.end_fix(&job, checked, fixed)
}

/// Leaves a finding out of this check and the next ones, or takes that back.
#[tauri::command(async)]
pub(crate) fn ignore_finding(check: State<LibraryCheck>, snapshots: State<Snapshots>, finding: Ignored, on: bool) -> CmdResult<()> {
    check.ask(|run, _| {
        if run.copy_of.is_some() {
            return Err("Nothing is ignored in a copy.".into());
        }
        snapshots.ignore(&run.library, finding, on)
    })
}

/// Keeps what the last check found the library to be.
#[tauri::command(async)]
pub(crate) fn save_snapshot(check: State<LibraryCheck>, snapshots: State<Snapshots>) -> CmdResult<()> {
    check.ask(|run, checked| {
        if run.copy_of.is_some() {
            return Err("No snapshot is made of a copy.".into());
        }
        if run.kept.is_none() {
            run.kept = Some(snapshots.save(checked)?.taken);
        }
        Ok(())
    })
}

/// Writes all the findings to a file the user chooses. Returns false when they cancel.
#[tauri::command(async)]
pub(crate) async fn save_findings(
    app: AppHandle,
    desk: State<'_, Desk>,
    check: State<'_, LibraryCheck>,
    snapshots: State<'_, Snapshots>,
    since: Option<u64>,
    zone: i64,
) -> CmdResult<bool> {
    let off = desk.store.read(|s| s.disabled_modules.clone());
    let (table, folder) = check.ask(|run, checked| {
        let Outcome { report, changes, .. } = result(run, checked, &snapshots, &off, since, zone);
        Ok((calibre::csv(report.groups.iter().chain(&changes)), run.folder.clone()))
    })?;
    let file = dialogs::ask(&app, |dialog| dialog.add_filter("CSV", &["csv"]).set_file_name("Calibre library.csv").blocking_save_file()).await?;
    let Some(file) = file else { return Ok(false) };
    if is_under(&file, &folder) {
        return Err("The list can’t be saved in the library: nothing is written there. Choose another folder.".into());
    }
    std::fs::write(&file, table).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(true)
}

/// Whether the file would be in the folder, however the two are written.
fn is_under(file: &Path, folder: &Path) -> bool {
    let whole = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.into());
    names(&whole(file.parent().unwrap_or(file))).starts_with(&names(&whole(folder)))
}

/// Opens Explorer at a file of the library that was checked, or at the nearest folder that is there.
#[tauri::command(async)]
pub(crate) fn show_in_library(check: State<LibraryCheck>, path: String) -> CmdResult<()> {
    let root = check.ask(|run, _| Ok(run.folder.clone()))?;
    open_with::show_in_explorer(&calibre::nearest(&root, &path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn books() -> Books {
        Books { library: "an-id".into(), count: 3 }
    }

    #[test]
    fn a_library_is_added_once_and_is_no_place_for_files() {
        let dir = tempdir().unwrap();
        let desk = Desk::load(&dir.path().join("mediadesk.json"));
        add(&desk, Path::new(r"D:\Books"), books()).unwrap();
        assert!(add(&desk, Path::new(r"d:\books"), books()).is_err());
        add(&desk, Path::new(r"D:\Comics"), books()).unwrap();
        // As it was written, and read again.
        let settings = Desk::load(&dir.path().join("mediadesk.json")).store.read(Clone::clone);
        assert_eq!(settings.catalogs.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["catalog-1", "catalog-2"]);
        assert_eq!(settings.catalogs[0].books, Some(books()));
        assert!(super::super::shelves::shelves(&settings).is_empty());
        // No key is looked for, so none has to be there.
        super::super::remove(&desk, "catalog-1").unwrap();
        assert_eq!(desk.store.read(|s| s.catalogs.len()), 1);
    }

    #[test]
    fn a_broken_database_does_not_lose_the_id() {
        let mut catalog = Catalog { id: "c".into(), service: "calibre".into(), url: "D:".into(), user: None, libraries: vec![], books: Some(books()) };
        keep(&mut catalog, Books { library: String::new(), count: 2 });
        assert_eq!(catalog.books, Some(Books { library: "an-id".into(), count: 2 }));
        keep(&mut catalog, Books { library: "other".into(), count: 1 });
        assert_eq!(catalog.books, Some(Books { library: "other".into(), count: 1 }));
    }

    #[test]
    fn one_library_is_checked_at_a_time() {
        let run = |catalog: &str| Run {
            job: Arc::new(Job::default()),
            catalog: catalog.into(),
            library: "an-id".into(),
            folder: PathBuf::new(),
            copy_of: None,
            outcome: None,
            kept: None,
            fixing: None,
            fixed: None,
        };
        let check = LibraryCheck::default();
        let first = run("catalog-1");
        let job = first.job.clone();
        check.start(first).unwrap();
        assert!(check.start(run("catalog-2")).is_err());
        assert!(check.ask(|_, _| Ok(())).is_err());
        check.end(&job, Err("no".into()));
        assert_eq!(check.ask(|_, _| Ok(())), Err("no".into()));
        check.start(run("catalog-2")).unwrap();
        // The end of a check that isn't there any more changes nothing.
        check.end(&job, Err("late".into()));
        assert!(check.0.lock().unwrap().as_ref().unwrap().outcome.is_none());
        check.forget("catalog-1");
        assert!(check.0.lock().unwrap().is_some());
        check.forget("catalog-2");
        assert!(check.0.lock().unwrap().is_none());
    }

    #[test]
    fn tells_what_is_in_the_library() {
        let dir = tempdir().unwrap();
        let library = dir.path().join("Library");
        std::fs::create_dir_all(library.join("A")).unwrap();
        assert!(is_under(&library.join("list.csv"), &library) && is_under(&library.join("A").join("list.csv"), &library));
        assert!(is_under(&library.join("A").join("..").join("list.csv"), &library));
        assert!(!is_under(&dir.path().join("list.csv"), &library) && !is_under(&dir.path().join("Library 2").join("list.csv"), &library));
    }
}
