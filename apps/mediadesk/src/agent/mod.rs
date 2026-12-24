//! The agent: a chat with Pi Coding Agent about the files the user selected.
//! Pi runs as a child process and has Media Desk's tools only; what it proposes
//! is checked here, shown, and written once the user says so.

pub(crate) mod cmds;
mod files;
pub(crate) mod lookup;
mod pi;
mod pipe;
mod places;
pub(crate) mod web;

use crate::catalogs::shelves::{self, Shelf};
use crate::media::check_edit_tags;
use crate::{CmdResult, LABEL};
use files::{Fitting, Proposal, Selection};
use lookup::Ask;
use media_core::desk::Desk;
use media_core::media::{has_tags, FileKind};
use media_core::placing::{self, Placed};
use media_core::programs::PI;
use media_core::rename::{LastPlan, Outcome, Preview, UndoLog};
use media_core::scanner;
use media_core::settings::Settings;
use media_core::tags;
use pi::{Pi, Told};
use pipe::{Call, Pipe};
use places::Places;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::async_runtime::{spawn, spawn_blocking, JoinHandle};
use tauri::{AppHandle, Emitter, Manager};

const EXTENSION: &str = include_str!("mediadesk.js");
const PROMPT: &str = include_str!("prompt.md");
/// What the agent hears about tags until the user has read the notice.
const NO_TAGS: &str = "The tags of the music aren't for you until the user allows it, with the button \"Propose…\" below the chat. You may propose names.";

pub(crate) struct Agent {
    running: tokio::sync::Mutex<Option<Running>>,
    /// Counts the starts of Pi and says which of them the window listens to; 0 for none.
    runs: AtomicU64,
    heard: AtomicU64,
    selection: Mutex<Selection>,
    plan: LastPlan,
    /// The libraries as the agent was last told of them, by their numbers.
    shelves: Mutex<Vec<Shelf>>,
    /// The plan of places the user sees.
    places: Mutex<Places>,
    /// Held while files are moved, there or back: one thing at a time.
    moving: tokio::sync::Mutex<()>,
    /// The user wants the files being moved to stop.
    stop: Arc<AtomicBool>,
    log: Arc<UndoLog>,
    /// What happened in the window since the last message, for the next one.
    news: Mutex<Vec<String>>,
    /// How many times files got other names, and how many of them the library knows of.
    renames: AtomicU64,
    scanned: AtomicU64,
}

struct Running {
    run: u64,
    pi: Arc<Pi>,
    /// Answers the calls of this Pi.
    pipe: JoinHandle<()>,
}

/// What the window hears while the agent works.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "type")]
enum News {
    /// A new message begins.
    Message,
    /// The message goes on.
    Text { text: String },
    /// The agent uses a tool; `about` says what for.
    Tool { name: String, about: String },
    Error { error: String },
    /// After an error Pi tries again by itself.
    Retry,
    /// Something the user should know of, such as a service that couldn't be told.
    Note { text: String },
    /// The agent is done with the last request.
    Settled,
    /// Pi ended by itself.
    Ended { error: String },
}

/// How far the file being moved is.
#[derive(Clone, Serialize)]
struct Progress {
    name: String,
    percent: u64,
}

/// New names for the user to look at.
#[derive(Clone, Serialize)]
struct Shown {
    preview: Preview,
    /// The agent's reasons, by the files' keys.
    why: HashMap<String, String>,
}

impl Agent {
    /// `undo` is where the renames that can be undone are kept.
    pub(crate) fn new(undo: PathBuf) -> Self {
        Agent {
            running: tokio::sync::Mutex::default(),
            runs: AtomicU64::new(0),
            heard: AtomicU64::new(0),
            selection: Mutex::default(),
            plan: LastPlan::default(),
            shelves: Mutex::default(),
            places: Mutex::default(),
            moving: tokio::sync::Mutex::default(),
            stop: Arc::default(),
            log: Arc::new(UndoLog::load(undo)),
            news: Mutex::default(),
            renames: AtomicU64::new(0),
            scanned: AtomicU64::new(0),
        }
    }

    /// The Pi that runs, if one does.
    async fn pi(&self) -> CmdResult<Arc<Pi>> {
        self.running.lock().await.as_ref().map(|running| running.pi.clone()).ok_or_else(|| "the agent isn't running".into())
    }

    /// Starts Pi unless it runs. `None` when it isn't installed.
    async fn start(&self, app: &AppHandle) -> CmdResult<Option<Arc<Pi>>> {
        let mut running = self.running.lock().await;
        if let Some(running) = &*running {
            return Ok(Some(running.pi.clone()));
        }
        let Some(path) = app.state::<Desk>().find(&PI) else { return Ok(None) };
        let (extension, prompt) = write_files(app).map_err(|e| format!("the agent's files can't be written: {e}"))?;
        let pipe = Pipe::open().map_err(|e| format!("the agent can't be reached: {e}"))?;
        let run = self.runs.fetch_add(1, Ordering::SeqCst) + 1;
        let teller = app.clone();
        let pi = Pi::start(&path, &extension, &prompt, &pipe.name, move |told| tell(&teller, run, told))?;
        self.heard.store(run, Ordering::SeqCst);
        let app = app.clone();
        let pipe = spawn(async move {
            let _ = pipe.serve(move |call| answer(app.clone(), call)).await;
        });
        *running = Some(Running { run, pi: pi.clone(), pipe });
        self.forget()?;
        Ok(Some(pi))
    }

    /// Ends Pi and what it started.
    pub(crate) async fn stop(&self) {
        self.stop_if(|_| true).await;
    }

    async fn stop_if(&self, is_meant: impl Fn(&Running) -> bool) {
        let mut running = self.running.lock().await;
        let stopped = running.take_if(|running| is_meant(running));
        if stopped.is_some() {
            self.heard.store(0, Ordering::SeqCst);
        }
        drop(running);
        if let Some(Running { pi, pipe, .. }) = stopped {
            pipe.abort();
            pi.stop().await;
        }
    }

    /// A new chat knows nothing of the files before it.
    fn forget(&self) -> CmdResult<()> {
        self.news.lock().unwrap().clear();
        self.selection.lock().unwrap().set(Vec::new())
    }

    /// Sends the message with what the agent has to know about the window.
    async fn prompt(&self, pi: &Pi, message: &str) -> CmdResult<()> {
        let news = self.news.lock().unwrap().clone();
        let message = match news.len() {
            0 => message.to_string(),
            _ => format!("{message}\n\n<mediadesk>\n{}\n</mediadesk>", news.join("\n")),
        };
        pi.ask("prompt", json!({ "message": message })).await?;
        // Told now; what came in the meantime waits for the next message.
        let mut waiting = self.news.lock().unwrap();
        let told = news.len().min(waiting.len());
        waiting.drain(..told);
        Ok(())
    }

    fn select(&self, desk: &Desk, keys: &[String]) -> CmdResult<()> {
        let entries = desk.library.within_reach(keys);
        if entries.is_empty() && !keys.is_empty() {
            return Err("the files can't be reached".into());
        }
        let news = match entries.len() {
            0 => "The user selected no files.".to_string(),
            count => format!("The user selected other files, {count} in all: see mediadesk_selection."),
        };
        self.selection.lock().unwrap().set(entries)?;
        self.news.lock().unwrap().push(news);
        Ok(())
    }

    /// Notes for the agent what the user did with the names and tags.
    fn renamed(&self, did: &str, outcome: &Outcome) {
        if outcome.moved.is_empty() {
            return;
        }
        self.renames.fetch_add(1, Ordering::SeqCst);
        self.selection.lock().unwrap().follow(&outcome.moved);
        self.news.lock().unwrap().push(format!("The user {did}: {} files have other names, tags or places now.", outcome.done));
    }

    /// The library after the renames and moves the user applied: until a scan
    /// it looks for subtitles beside the old names.
    async fn catch_up(&self, desk: &Desk) -> CmdResult<()> {
        let renames = self.renames.load(Ordering::SeqCst);
        if self.scanned.load(Ordering::SeqCst) != renames {
            scanner::rescan(desk).await?;
            self.scanned.store(renames, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Begins to move files, unless others are being moved.
    fn begin(&self) -> CmdResult<tokio::sync::MutexGuard<'_, ()>> {
        let turn = self.moving.try_lock().map_err(|_| "Other files are being moved: wait until that is done, or stop it.")?;
        self.stop.store(false, Ordering::SeqCst);
        Ok(turn)
    }

    /// Refuses a plan while files are being changed: it would be made for what they were.
    fn is_still(&self) -> CmdResult<()> {
        match self.moving.try_lock() {
            Ok(_) => Ok(()),
            Err(_) => Err("files of the plan before are being changed now; hand this over again when the user says so".into()),
        }
    }

    /// The libraries as the agent was told of them, unless they have changed or
    /// a service was turned off since.
    fn shelves(&self, desk: &Desk) -> CmdResult<Vec<Shelf>> {
        let shelves = self.shelves.lock().unwrap().clone();
        let now = desk.store.read(shelves::shelves);
        if !shelves.iter().all(|shelf| now.iter().any(|one| one.is(shelf))) {
            return Err("the user's libraries have changed; call mediadesk_catalogs again".into());
        }
        Ok(shelves)
    }

    /// Checks a plan of places and shows it to the user. The answer is for the agent.
    async fn place(&self, app: &AppHandle, proposal: places::Proposal) -> CmdResult<String> {
        let desk = app.state::<Desk>();
        self.catch_up(&desk).await?;
        self.is_still()?;
        let shelves = self.shelves(&desk)?;
        let rows = places::fit(&self.selection.lock().unwrap(), &shelves, proposal, |files| desk.library.beside(files))?;
        if rows.is_empty() {
            return Err("no files are selected".into());
        }
        let id = self.places.lock().unwrap().set(rows);
        let shown = self.look(id).await?;
        let report = self.places.lock().unwrap().report();
        app.emit_to(LABEL, "agent-places", shown).map_err(|e| e.to_string())?;
        Ok(report)
    }

    /// The plan `id` as it is on the disk now. A share may take long to answer,
    /// so the plan isn't held meanwhile.
    async fn look(&self, id: u64) -> CmdResult<places::Shown> {
        let mut placed = self.places.lock().unwrap().placed(id)?;
        let look = spawn_blocking(move || {
            let checked = placing::look(&mut placed);
            (placed, checked)
        });
        let (placed, checked) = look.await.map_err(|e| e.to_string())?;
        self.places.lock().unwrap().keep(id, placed, checked)
    }

    /// Moves the files to their places, or copies them.
    async fn put(&self, app: &AppHandle, placed: Vec<Placed>, keep: bool) -> CmdResult<Outcome> {
        let outcome = placing::apply(placed, keep, self.log.clone(), self.watch(app)).await?;
        if !outcome.moved.is_empty() {
            self.renames.fetch_add(1, Ordering::SeqCst);
            let did = if keep { "copied" } else { "moved" };
            let mut news = format!("The user {did} {} files to their places in the catalogs.", outcome.done);
            if !keep {
                let mut selection = self.selection.lock().unwrap();
                selection.leave(&outcome.moved);
                news.push_str(&format!(" Files still selected: {}, with other ids.", selection.entries().len()));
            }
            self.news.lock().unwrap().push(news);
        }
        tell_services(app, &outcome);
        Ok(outcome)
    }

    /// Shows how far the file being moved is, and stops it when the user says so.
    fn watch(&self, app: &AppHandle) -> impl Fn(&Path, u64, u64) -> bool + Send + 'static {
        const EVERY: Duration = Duration::from_millis(200);
        let (app, stop, last) = (app.clone(), self.stop.clone(), Mutex::new(None::<Instant>));
        move |file, done, size| {
            let mut last = last.lock().unwrap();
            if last.is_none_or(|last| last.elapsed() > EVERY) {
                *last = Some(Instant::now());
                let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let _ = app.emit_to(LABEL, "agent-progress", Progress { name, percent: done * 100 / size.max(1) });
            }
            !stop.load(Ordering::SeqCst)
        }
    }

    /// Checks a proposal and shows it to the user. The answer is for the agent.
    async fn propose(&self, app: &AppHandle, proposal: Proposal) -> CmdResult<String> {
        let desk = app.state::<Desk>();
        self.catch_up(&desk).await?;
        self.is_still()?;
        let Fitting { mut wanted, skipped, why } = self.selection.lock().unwrap().fit(proposal)?;
        if wanted.iter().any(|one| one.tags.is_some()) {
            names_only(&desk).map_or(Ok(()), Err)?;
            if !desk.store.read(Settings::may_send_tags) {
                return Err(NO_TAGS.into());
            }
        }
        let entries: Vec<_> = wanted.iter().map(|one| one.entry.clone()).collect();
        for (one, beside) in wanted.iter_mut().zip(desk.library.beside(&entries)) {
            one.beside = beside;
        }
        let preview = self.plan.preview(move || (wanted, skipped)).await?;
        let report = self.selection.lock().unwrap().report(&preview);
        app.emit_to(LABEL, "agent-names", Shown { preview, why }).map_err(|e| e.to_string())?;
        Ok(report)
    }
}

/// Has the catalogs' services look again where files came or went. It goes on
/// by itself: the files are in place whether or not a service answers.
fn tell_services(app: &AppHandle, outcome: &Outcome) {
    let paths: Vec<PathBuf> = outcome.moved.iter().flat_map(|one| [one.from.clone(), one.to.clone()]).collect();
    let app = app.clone();
    spawn(async move {
        for text in shelves::touched(&app.state::<Desk>(), &paths).await {
            let _ = app.emit_to(LABEL, "agent", News::Note { text });
        }
    });
}

/// Tells the agent to leave tags as they are, when changing them is turned off.
fn names_only(desk: &Desk) -> Option<String> {
    check_edit_tags(desk).err().map(|why| format!("{why}. Propose only names."))
}

/// The selected files for the agent, with their sizes and the tags and length of the music
/// among them when the user agreed to that. Reads the files.
fn described(entries: &[media_core::library::Entry], mut files: Value, with_tags: bool) -> Value {
    for (entry, file) in entries.iter().zip(files.as_array_mut().into_iter().flatten()) {
        file["size"] = json!(format!("{} MB", entry.size.div_ceil(1_000_000)));
        if !with_tags || entry.kind != FileKind::Audio || !has_tags(&entry.name) {
            continue;
        }
        if let Ok(([title, artist, album, track], seconds)) = tags::describe(&entry.path) {
            let text = |text: String| Some(text).filter(|text| !text.is_empty());
            let track = track.parse::<u32>().ok();
            file["tags"] = json!({ "artist": text(artist), "album": text(album), "title": text(title), "track": track });
            file["seconds"] = json!(seconds);
        }
    }
    files
}

/// Writes the extension and the system prompt where Pi can read them.
fn write_files(app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let folder = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("agent");
    let templates = app.state::<Desk>().store.read(Settings::templates);
    let prompt = PROMPT.replace("{film}", &templates.film).replace("{episode}", &templates.episode).replace("{audio}", &templates.audio);
    // `.mjs`: a module, whatever a `package.json` in the folders above says.
    let (extension, system) = (folder.join("mediadesk.mjs"), folder.join("prompt.md"));
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&extension, EXTENSION))
        .and_then(|()| std::fs::write(&system, prompt))
        .map_err(|e| e.to_string())?;
    Ok((extension, system))
}

/// Answers a call of one of Media Desk's tools.
async fn answer(app: AppHandle, Call { tool, args }: Call) -> Result<String, String> {
    let agent = app.state::<Agent>();
    let desk = app.clone();
    match tool.as_str() {
        "mediadesk_selection" => {
            let (entries, files) = {
                let selection = agent.selection.lock().unwrap();
                (selection.entries().to_vec(), selection.list())
            };
            let read = spawn_blocking(move || {
                let store = &desk.state::<Desk>().store;
                let with_tags = store.read(Settings::may_send_tags);
                let any = entries.iter().any(|entry| has_tags(&entry.name));
                let off = names_only(&desk.state::<Desk>()).filter(|_| any);
                let without = (!with_tags && any).then(|| NO_TAGS.to_string());
                let notes: Vec<_> = without.into_iter().chain(off).collect();
                (described(&entries, files, with_tags), lookup::described(store), web::is_on(store), notes)
            });
            let (files, databases, web, notes) = read.await.map_err(|e| e.to_string())?;
            let mut answer = json!({ "files": files, "databases": databases, "webSearch": web });
            if !notes.is_empty() {
                answer["note"] = json!(notes.join(" "));
            }
            if files.as_array().is_some_and(Vec::is_empty) {
                answer["note"] = json!("Nothing is selected. The user selects with \"Ask the agent…\" in the menu of a file or a folder in Media.");
            }
            Ok(answer.to_string())
        }
        "mediadesk_lookup" => {
            let ask: Ask = serde_json::from_value(args).map_err(|e| format!("the call can't be read: {e}"))?;
            let found = spawn_blocking(move || lookup::run(&desk.state::<Desk>().store, &ask)).await;
            found.map_err(|e| e.to_string())?.map(|found| found.to_string())
        }
        "mediadesk_web" => {
            let ask: web::Ask = serde_json::from_value(args).map_err(|e| format!("the call can't be read: {e}"))?;
            let found = spawn_blocking(move || web::run(&desk.state::<Desk>().store, &ask)).await;
            found.map_err(|e| e.to_string())?.map(|found| found.to_string())
        }
        "mediadesk_propose" => {
            let proposal: Proposal = serde_json::from_value(args).map_err(|e| format!("the proposal can't be read: {e}"))?;
            agent.propose(&app, proposal).await
        }
        "mediadesk_catalogs" | "mediadesk_find" | "mediadesk_place" if !desk.state::<Desk>().store.read(|s| s.agent_accepted_catalogs) => {
            Err("The user has to allow this first: with \"Put into a catalog…\" in the menu of a file or a folder in Media.".into())
        }
        "mediadesk_catalogs" => {
            let (shelves, answer) = places::libraries(&desk.state::<Desk>()).await;
            *agent.shelves.lock().unwrap() = shelves;
            Ok(answer.to_string())
        }
        "mediadesk_find" => {
            let find: places::Find = serde_json::from_value(args).map_err(|e| format!("the call can't be read: {e}"))?;
            let shelves = agent.shelves(&desk.state::<Desk>())?;
            places::find(&desk.state::<Desk>(), &shelves, find).await.map(|found| found.to_string())
        }
        "mediadesk_place" => {
            let proposal: places::Proposal = serde_json::from_value(args).map_err(|e| format!("the plan can't be read: {e}"))?;
            agent.place(&app, proposal).await
        }
        _ => Err(format!("there is no tool {tool}")),
    }
}

/// Passes on to the window what Pi tells, unless its chat was closed.
fn tell(app: &AppHandle, run: u64, told: Told) {
    let heard = app.state::<Agent>().heard.load(Ordering::SeqCst);
    let news = match told {
        Told::Event(event) => news_of(&event),
        Told::Ended(error) => {
            let app = app.clone();
            spawn(async move { app.state::<Agent>().stop_if(|running| running.run == run).await });
            Some(News::Ended { error })
        }
    };
    if let Some(news) = news.filter(|_| heard == run) {
        let _ = app.emit_to(LABEL, "agent", news);
    }
}

/// What an event of Pi's means for the window, if anything.
fn news_of(event: &Value) -> Option<News> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let message = &event["message"];
    match event["type"].as_str()? {
        "message_start" if message["role"] == "assistant" => Some(News::Message),
        "message_update" if event["assistantMessageEvent"]["type"] == "text_delta" => {
            Some(News::Text { text: text(&event["assistantMessageEvent"]["delta"]) })
        }
        "message_end" if message["stopReason"] == "error" => Some(News::Error { error: text(&message["errorMessage"]) }),
        "tool_execution_start" => {
            let args = &event["args"];
            let about = [&args["database"], &args["query"], &args["id"]].map(text);
            let about: Vec<String> = about.into_iter().filter(|part| !part.is_empty()).collect();
            Some(News::Tool { name: text(&event["toolName"]), about: about.join(": ") })
        }
        "auto_retry_start" => Some(News::Retry),
        "agent_settled" => Some(News::Settled),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_hears_what_pi_does() {
        let delta = json!({ "type": "message_update", "assistantMessageEvent": { "type": "text_delta", "delta": "Hi" } });
        assert_eq!(news_of(&delta), Some(News::Text { text: "Hi".into() }));
        let thinking = json!({ "type": "message_update", "assistantMessageEvent": { "type": "thinking_delta", "delta": "Hm" } });
        assert_eq!(news_of(&thinking), None);
        let failed = json!({ "type": "message_end", "message": { "role": "assistant", "stopReason": "error", "errorMessage": "410" } });
        assert_eq!(news_of(&failed), Some(News::Error { error: "410".into() }));
        let lookup = json!({ "type": "tool_execution_start", "toolName": "mediadesk_lookup", "args": { "database": "TMDb", "query": "Dusk" } });
        assert_eq!(news_of(&lookup), Some(News::Tool { name: "mediadesk_lookup".into(), about: "TMDb: Dusk".into() }));
        assert_eq!(news_of(&json!({ "type": "message_start", "message": { "role": "user" } })), None);
    }

    #[test]
    fn the_prompt_has_a_place_for_the_templates() {
        assert!(["{film}", "{episode}", "{audio}"].iter().all(|place| PROMPT.contains(place)));
    }
}
