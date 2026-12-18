//! The agent: a chat with Pi Coding Agent about the files the user selected.
//! Pi runs as a child process and has MediaHub's tools only; what it proposes
//! is checked here, shown, and written once the user says so.

pub(crate) mod cmds;
mod files;
pub(crate) mod lookup;
mod pi;
mod pipe;

use crate::settings::AppSettings;
use crate::{programs, CmdResult};
use files::{Fitting, Proposal, Selection};
use lookup::Ask;
use media_core::media::MediaType;
use media_core::rename::{LastPlan, Outcome, Preview, UndoLog};
use media_core::scanner;
use media_core::section::{Section, Sections};
use media_core::store::{self, Store};
use pi::{Pi, Told};
use pipe::{Call, Pipe};
use serde::Serialize;
use serde_json::{json, Value};
use shell_common::sections::UMBRELLA;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::{spawn, spawn_blocking, JoinHandle};
use tauri::{AppHandle, Emitter, Manager};

const EXTENSION: &str = include_str!("mediahub.js");
const PROMPT: &str = include_str!("prompt.md");

pub(crate) struct Agent {
    running: tokio::sync::Mutex<Option<Running>>,
    /// Counts the starts of Pi and says which of them the window listens to; 0 for none.
    runs: AtomicU64,
    heard: AtomicU64,
    selection: Mutex<Selection>,
    plan: LastPlan,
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
    /// The agent is done with the last request.
    Settled,
    /// Pi ended by itself.
    Ended { error: String },
}

/// New names for the user to look at.
#[derive(Clone, Serialize)]
struct Shown {
    preview: Preview,
    /// The agent's reasons, by the files' keys.
    why: HashMap<String, String>,
}

impl Agent {
    pub(crate) fn new() -> Self {
        Agent {
            running: tokio::sync::Mutex::default(),
            runs: AtomicU64::new(0),
            heard: AtomicU64::new(0),
            selection: Mutex::default(),
            plan: LastPlan::default(),
            log: Arc::new(UndoLog::load(store::state_file(UMBRELLA).with_extension("undo.json"))),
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
        let Some(path) = programs::pi(&app.state()) else { return Ok(None) };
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
            _ => format!("{message}\n\n<mediahub>\n{}\n</mediahub>", news.join("\n")),
        };
        pi.ask("prompt", json!({ "message": message })).await?;
        // Told now; what came in the meantime waits for the next message.
        let mut waiting = self.news.lock().unwrap();
        let told = news.len().min(waiting.len());
        waiting.drain(..told);
        Ok(())
    }

    fn select(&self, section: &Section, keys: &[String]) -> CmdResult<()> {
        let entries = section.library.within_reach(keys);
        if entries.is_empty() && !keys.is_empty() {
            return Err("the files can't be reached".into());
        }
        let news = match entries.len() {
            0 => "The user selected no files.".to_string(),
            count => format!("The user selected other files, {count} in all: see mediahub_selection."),
        };
        self.selection.lock().unwrap().set(entries)?;
        self.news.lock().unwrap().push(news);
        Ok(())
    }

    /// Notes for the agent what the user did with the names.
    fn renamed(&self, did: &str, outcome: &Outcome) {
        if outcome.moved.is_empty() {
            return;
        }
        self.renames.fetch_add(1, Ordering::SeqCst);
        self.selection.lock().unwrap().follow(&outcome.moved);
        self.news.lock().unwrap().push(format!("The user {did}: {} files have other names now.", outcome.done));
    }

    /// Checks a proposal and shows it to the user. The answer is for the agent.
    async fn propose(&self, app: &AppHandle, proposal: Proposal) -> CmdResult<String> {
        let sections = app.state::<Sections>();
        let section = sections.get(MediaType::Video)?;
        let renames = self.renames.load(Ordering::SeqCst);
        if self.scanned.load(Ordering::SeqCst) != renames {
            // Until then the library looks for subtitles beside the old names.
            scanner::rescan(section).await?;
            self.scanned.store(renames, Ordering::SeqCst);
        }
        let Fitting { entries, names, skipped, why } = self.selection.lock().unwrap().fit(proposal)?;
        let beside = section.library.beside(&entries);
        let preview = self.plan.preview(move || (Fitting::wanted(entries, names, beside), skipped)).await?;
        let report = self.selection.lock().unwrap().report(&preview);
        app.emit_to(shell_common::LABEL, "agent-names", Shown { preview, why }).map_err(|e| e.to_string())?;
        Ok(report)
    }
}

/// Writes the extension and the system prompt where Pi can read them.
fn write_files(app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let folder = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("agent");
    let templates = app.state::<Sections>().get(MediaType::Video)?.store.read(|s| s.name_templates.clone()).unwrap_or_default();
    let prompt = PROMPT.replace("{film}", &templates.film).replace("{episode}", &templates.episode);
    // `.mjs`: a module, whatever a `package.json` in the folders above says.
    let (extension, system) = (folder.join("mediahub.mjs"), folder.join("prompt.md"));
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&extension, EXTENSION))
        .and_then(|()| std::fs::write(&system, prompt))
        .map_err(|e| e.to_string())?;
    Ok((extension, system))
}

/// Answers a call of one of MediaHub's tools.
async fn answer(app: AppHandle, Call { tool, args }: Call) -> Result<String, String> {
    let agent = app.state::<Agent>();
    let settings = app.clone();
    match tool.as_str() {
        "mediahub_selection" => {
            let files = agent.selection.lock().unwrap().list();
            let databases = spawn_blocking(move || lookup::ready(&settings.state::<Store<AppSettings>>())).await;
            let mut answer = json!({ "files": files, "databases": databases.map_err(|e| e.to_string())? });
            if files.as_array().is_some_and(Vec::is_empty) {
                answer["note"] = json!("Nothing is selected. The user selects with \"Ask the agent…\" in the menu of a file or a folder in Video.");
            }
            Ok(answer.to_string())
        }
        "mediahub_lookup" => {
            let ask: Ask = serde_json::from_value(args).map_err(|e| format!("the call can't be read: {e}"))?;
            let found = spawn_blocking(move || lookup::run(&settings.state::<Store<AppSettings>>(), &ask)).await;
            found.map_err(|e| e.to_string())?.map(|found| found.to_string())
        }
        "mediahub_propose" => {
            let proposal: Proposal = serde_json::from_value(args).map_err(|e| format!("the proposal can't be read: {e}"))?;
            agent.propose(&app, proposal).await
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
        let _ = app.emit_to(shell_common::LABEL, "agent", news);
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
            let about = [&args["source"], &args["query"], &args["id"]].map(text);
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
        let lookup = json!({ "type": "tool_execution_start", "toolName": "mediahub_lookup", "args": { "source": "TMDb", "query": "Dusk" } });
        assert_eq!(news_of(&lookup), Some(News::Tool { name: "mediahub_lookup".into(), about: "TMDb: Dusk".into() }));
        assert_eq!(news_of(&json!({ "type": "message_start", "message": { "role": "user" } })), None);
    }

    #[test]
    fn the_prompt_has_a_place_for_the_templates() {
        assert!(PROMPT.contains("{film}") && PROMPT.contains("{episode}"));
    }
}
