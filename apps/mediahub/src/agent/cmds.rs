//! Commands of the agent's panel and of its settings.

use super::lookup::{self, Kind, SourceInfo};
use super::Agent;
use crate::settings::{AppSettings, Dock};
use crate::CmdResult;
use media_core::media::MediaType;
use media_core::rename::{self, Outcome};
use media_core::section::Sections;
use media_core::store::Store;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, State};

/// A model Pi has.
#[derive(Serialize)]
struct Model {
    provider: String,
    id: String,
    name: String,
}

#[derive(Serialize)]
pub(crate) struct Opened {
    /// Without Pi there are no models either.
    installed: bool,
    models: Vec<Model>,
    /// The one in use.
    model: Option<Model>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgentSettings {
    dock: Dock,
    /// The user has read that names leave this computer.
    accepted: bool,
    can_undo: bool,
}

fn model(value: &Value) -> Option<Model> {
    let text = |field: &str| value[field].as_str().map(str::to_string);
    Some(Model { provider: text("provider")?, id: text("id")?, name: text("name").or(text("id"))? })
}

/// Starts Pi if it doesn't run, and says which models it has.
#[tauri::command(async)]
pub(crate) async fn agent_open(app: AppHandle, agent: State<'_, Agent>) -> CmdResult<Opened> {
    let Some(pi) = agent.start(&app).await? else {
        return Ok(Opened { installed: false, models: Vec::new(), model: None });
    };
    let models = pi.ask("get_available_models", json!({})).await?;
    let state = pi.ask("get_state", json!({})).await?;
    Ok(Opened {
        installed: true,
        models: models["models"].as_array().into_iter().flatten().filter_map(model).collect(),
        model: model(&state["model"]),
    })
}

/// Ends Pi; the chat ends with it.
#[tauri::command(async)]
pub(crate) async fn agent_close(agent: State<'_, Agent>) -> CmdResult<()> {
    agent.stop().await;
    Ok(())
}

#[tauri::command(async)]
pub(crate) async fn agent_set_model(agent: State<'_, Agent>, provider: String, id: String) -> CmdResult<()> {
    agent.pi().await?.ask("set_model", json!({ "provider": provider, "modelId": id })).await.map(|_| ())
}

/// Sends a message to the agent. `keys` are the files it is about from now on,
/// or `None` when they are the same as before.
#[tauri::command(async)]
pub(crate) async fn agent_prompt(
    agent: State<'_, Agent>,
    sections: State<'_, Sections>,
    settings: State<'_, Store<AppSettings>>,
    message: String,
    keys: Option<Vec<String>>,
) -> CmdResult<()> {
    if !settings.read(|s| s.agent_accepted) {
        return Err("the notice about the names has to be accepted first".into());
    }
    let pi = agent.pi().await?;
    if let Some(keys) = keys {
        agent.select(sections.get(MediaType::Video)?, &keys)?;
    }
    agent.prompt(&pi, &message).await
}

/// Stops the answer being written.
#[tauri::command(async)]
pub(crate) async fn agent_abort(agent: State<'_, Agent>) -> CmdResult<()> {
    agent.pi().await?.ask("abort", json!({})).await.map(|_| ())
}

/// Starts a new chat, with no files selected.
#[tauri::command(async)]
pub(crate) async fn agent_new(agent: State<'_, Agent>) -> CmdResult<()> {
    let pi = agent.pi().await?;
    pi.ask("abort", json!({})).await?;
    pi.ask("new_session", json!({})).await?;
    agent.forget()
}

/// Applies the names of the preview `id` to the files with these keys.
#[tauri::command(async)]
pub(crate) async fn agent_apply(agent: State<'_, Agent>, id: u64, keys: Vec<String>) -> CmdResult<Outcome> {
    let outcome = agent.plan.apply(id, keys, Some(agent.log.clone())).await?;
    agent.renamed("applied the names", &outcome);
    Ok(outcome)
}

/// Gives the files of the last apply their old names back.
#[tauri::command(async)]
pub(crate) async fn agent_undo(agent: State<'_, Agent>) -> CmdResult<Outcome> {
    let outcome = rename::undo_last(agent.log.clone()).await?;
    agent.renamed("undid the last names", &outcome);
    Ok(outcome)
}

#[tauri::command]
pub(crate) fn agent_settings(agent: State<Agent>, settings: State<Store<AppSettings>>) -> AgentSettings {
    let (dock, accepted) = settings.read(|s| (s.agent_dock, s.agent_accepted));
    AgentSettings { dock, accepted, can_undo: !agent.log.is_empty() }
}

#[tauri::command]
pub(crate) fn set_agent_dock(settings: State<Store<AppSettings>>, dock: Dock) -> CmdResult<()> {
    settings.update(|s| s.agent_dock = dock);
    settings.save()
}

#[tauri::command]
pub(crate) fn accept_agent(settings: State<Store<AppSettings>>) -> CmdResult<()> {
    settings.update(|s| s.agent_accepted = true);
    settings.save()
}

#[tauri::command(async)]
pub(crate) fn lookup_sources(settings: State<Store<AppSettings>>) -> Vec<SourceInfo> {
    lookup::sources(&settings)
}

/// Adds a database the agent may search; an empty `url` means the usual one of its kind.
#[tauri::command(async)]
pub(crate) fn add_lookup_source(settings: State<Store<AppSettings>>, name: String, kind: Kind, url: String) -> CmdResult<()> {
    lookup::add(&settings, &name, kind, &url)
}

#[tauri::command(async)]
pub(crate) fn remove_lookup_source(settings: State<Store<AppSettings>>, name: String) -> CmdResult<()> {
    lookup::remove(&settings, &name)
}

/// Keeps a database's key, or removes it when it is empty.
#[tauri::command(async)]
pub(crate) fn set_lookup_key(name: String, key: String) -> CmdResult<()> {
    lookup::set_key(&name, &key)
}
