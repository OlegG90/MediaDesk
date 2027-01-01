//! Books: their tags in the details, and the check that says what is wrong
//! with them. Each of the two is a module of its own.

use crate::media::cmds::{within, InfoCache, TO_WRITE};
use crate::tools::{self, Runs};
use crate::CmdResult;
use media_core::books::{self, BookEdit, CheckBooks};
use media_core::busy::Write;
use media_core::checks::{self, Check, Checked, Repair};
use media_core::desk::Desk;
use media_core::library::Entry;
use media_core::modules::{self, Module};
use media_core::tools::stamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, State};

/// The id and the name of the module that changes the tags of books.
const EDIT_TAGS: (&str, &str) = ("edit-book-tags", "Edit book tags");

static REPAIR: Repair<CheckBooks> = Repair(CheckBooks);

/// Both modules, for the settings.
pub(crate) fn modules(off: &[String]) -> [Module; 2] {
    let (id, label) = EDIT_TAGS;
    let what = "Change the title, authors, series, language and description of books";
    let edit = Module { id: id.into(), label, what, takes: books::FORMATS, on: modules::is_on(id, off), problem: None };
    [edit, checks::module(&CheckBooks, off)]
}

/// Whether the fixes of a Calibre library that are theirs may be used: the
/// repair of books, and the writing of their tags.
pub(crate) fn can_repair(off: &[String]) -> bool {
    modules::is_on(CheckBooks.id(), off)
}

pub(crate) fn can_edit_tags(off: &[String]) -> bool {
    modules::is_on(EDIT_TAGS.0, off)
}

/// Refuses what one of the modules does when it is turned off.
fn check_module(desk: &Desk, id: &str, label: &str) -> CmdResult<()> {
    desk.store.read(|s| modules::check(id, label, &s.disabled_modules))
}

fn check_check(desk: &Desk) -> CmdResult<()> {
    check_module(desk, CheckBooks.id(), CheckBooks.label())
}

/// Writes tag fields to a book; what was read of it before is dropped.
#[tauri::command(async)]
pub(crate) async fn set_book_tags(desk: State<'_, Desk>, cache: State<'_, InfoCache>, key: String, edit: BookEdit) -> CmdResult<()> {
    let (id, label) = EDIT_TAGS;
    check_module(&desk, id, label)?;
    let path = desk.library.resolve(&key)?;
    within(TO_WRITE, "the writing", move || {
        let _write = Write::start();
        books::write(&path, edit)
    })
    .await?;
    cache.forget(&key);
    Ok(())
}

/// What the check says of a book, and which book it was: one that changes
/// later isn't repaired by it.
#[derive(Serialize)]
pub(crate) struct CheckedBook {
    #[serde(flatten)]
    checked: Checked,
    size: u64,
    mtime: u64,
}

/// Says what is wrong with a book. Reads all of it, and changes nothing.
#[tauri::command(async)]
pub(crate) async fn check_book(desk: State<'_, Desk>, key: String) -> CmdResult<CheckedBook> {
    check_check(&desk)?;
    let file = desk.library.entry(&key)?;
    let check = move || {
        // As it is now: its tags may have been written since the last scan.
        let (size, mtime) = stamp(&file.path)?;
        let checked = CheckBooks.check(&file.path, &file.name)?;
        Ok(CheckedBook { checked, size, mtime })
    };
    spawn_blocking(check).await.map_err(|_| "the check crashed")?
}

/// A book to repair, as it was when it was checked.
#[derive(Deserialize)]
pub(crate) struct Chosen {
    key: String,
    size: u64,
    mtime: u64,
}

/// Starts making repaired copies of the books, after what the tools do already.
#[tauri::command(async)]
pub(crate) fn repair_books(app: AppHandle, desk: State<Desk>, runs: State<Runs>, files: Vec<Chosen>) -> CmdResult<()> {
    check_check(&desk)?;
    let mut known = desk.library.entries_of(&files.iter().map(|file| file.key.clone()).collect::<Vec<_>>());
    let task = |Chosen { key, size, mtime }| {
        let file = known.remove(&key).ok_or("the file is gone")?;
        Ok(tools::Task::new(&REPAIR, Entry { size, mtime, ..file }, Value::Null))
    };
    let tasks = files.into_iter().map(task).collect::<CmdResult<Vec<_>>>()?;
    tools::start(app, &runs, tasks);
    Ok(())
}
