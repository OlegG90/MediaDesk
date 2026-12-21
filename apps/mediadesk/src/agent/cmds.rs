//! Commands of the agent's panel and of its settings.

use super::lookup::{self, SourceInfo};
use super::pi::Pi;
use super::{places, tell_services, Agent};
use crate::catalogs::shelves;
use crate::media::check_edit_tags;
use crate::{dialogs, CmdResult};
use media_core::desk::Desk;
use media_core::lookups::Kind;
use media_core::rename::{self, Outcome};
use media_core::settings::{AgentModel, Dock};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, State};

/// A model Pi has.
#[derive(Serialize)]
struct Model {
    provider: String,
    id: String,
    name: String,
}

impl Model {
    /// Whether it is the one that was chosen.
    fn is(&self, chosen: &AgentModel) -> bool {
        self.provider == chosen.provider && self.id == chosen.id
    }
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
    /// And that names from the catalogs' libraries do.
    accepted_catalogs: bool,
    /// And that the tags of music do.
    accepted_tags: bool,
    /// What "Undo last" would undo, if anything.
    undo: Option<String>,
}

fn model(value: &Value) -> Option<Model> {
    let text = |field: &str| value[field].as_str().map(str::to_string);
    Some(Model { provider: text("provider")?, id: text("id")?, name: text("name").or(text("id"))? })
}

/// Makes Pi use this model until it ends; its own settings stay as they are.
async fn use_model(pi: &Pi, AgentModel { provider, id }: &AgentModel) -> CmdResult<()> {
    pi.ask("set_model", json!({ "provider": provider, "modelId": id })).await.map(|_| ())
}

/// Starts Pi if it doesn't run, with the model chosen before, and says which
/// models it has.
#[tauri::command(async)]
pub(crate) async fn agent_open(app: AppHandle, agent: State<'_, Agent>, desk: State<'_, Desk>) -> CmdResult<Opened> {
    let Some(pi) = agent.start(&app).await? else {
        return Ok(Opened { installed: false, models: Vec::new(), model: None });
    };
    let models = pi.ask("get_available_models", json!({})).await?;
    let models: Vec<_> = models["models"].as_array().into_iter().flatten().filter_map(model).collect();
    let chosen = desk.store.read(|s| s.agent_model.clone());
    if let Some(chosen) = chosen.filter(|chosen| models.iter().any(|model| model.is(chosen))) {
        // Without it Pi's own model serves, and the panel says which that is.
        let _ = use_model(&pi, &chosen).await;
    }
    let state = pi.ask("get_state", json!({})).await?;
    Ok(Opened { installed: true, models, model: model(&state["model"]) })
}

/// Ends Pi; the chat ends with it.
#[tauri::command(async)]
pub(crate) async fn agent_close(agent: State<'_, Agent>) -> CmdResult<()> {
    agent.stop().await;
    Ok(())
}

/// Switches the model until the agent ends.
#[tauri::command(async)]
pub(crate) async fn agent_set_model(agent: State<'_, Agent>, model: AgentModel) -> CmdResult<()> {
    use_model(&*agent.pi().await?, &model).await
}

/// Keeps the model for the next starts.
#[tauri::command]
pub(crate) fn keep_agent_model(desk: State<Desk>, model: AgentModel) -> CmdResult<()> {
    desk.store.change(|s| s.agent_model = Some(model))
}

/// Sends a message to the agent. `keys` are the files it is about from now on,
/// or `None` when they are the same as before.
#[tauri::command(async)]
pub(crate) async fn agent_prompt(
    agent: State<'_, Agent>,
    desk: State<'_, Desk>,
    message: String,
    keys: Option<Vec<String>>,
) -> CmdResult<()> {
    if !desk.store.read(|s| s.agent_accepted) {
        return Err("the notice about the names has to be accepted first".into());
    }
    let pi = agent.pi().await?;
    if let Some(keys) = keys {
        agent.select(&desk, &keys)?;
    }
    agent.prompt(&pi, &message).await
}

/// Stops the answer being written.
#[tauri::command(async)]
pub(crate) async fn agent_abort(agent: State<'_, Agent>) -> CmdResult<()> {
    agent.pi().await?.ask("abort", json!({})).await.map(|_| ())
}

/// Starts a new chat with the same model, and no files selected.
#[tauri::command(async)]
pub(crate) async fn agent_new(agent: State<'_, Agent>) -> CmdResult<()> {
    let pi = agent.pi().await?;
    pi.ask("abort", json!({})).await?;
    let state = pi.ask("get_state", json!({})).await?;
    pi.ask("new_session", json!({})).await?;
    agent.forget()?;
    // Pi goes back to its own model, while the panel shows this one.
    match model(&state["model"]) {
        Some(Model { provider, id, .. }) => use_model(&pi, &AgentModel { provider, id }).await,
        None => Ok(()),
    }
}

/// Applies the names and tags of the preview `id` to the files with these keys.
#[tauri::command(async)]
pub(crate) async fn agent_apply(app: AppHandle, agent: State<'_, Agent>, id: u64, keys: Vec<String>) -> CmdResult<Outcome> {
    let _turn = agent.begin()?;
    if agent.plan.changes_tags(id, &keys) {
        // It may have been turned off since the agent proposed them.
        check_edit_tags(&app.state::<Desk>())?;
    }
    let outcome = agent.plan.apply_logged(id, keys, agent.log.clone(), agent.watch(&app)).await?;
    agent.renamed("applied the changes", &outcome);
    tell_services(&app, &outcome);
    Ok(outcome)
}

/// Asks for another folder for one file of the plan `id`. Returns the plan with
/// it, or nothing when the user cancels.
#[tauri::command(async)]
pub(crate) async fn place_change(
    app: AppHandle,
    agent: State<'_, Agent>,
    desk: State<'_, Desk>,
    id: u64,
    key: String,
) -> CmdResult<Option<places::Shown>> {
    let start = agent.places.lock().unwrap().folder_of(id, &key)?;
    let picked = dialogs::ask(&app, move |dialog| {
        let dialog = dialog.set_title("Choose a folder in a library");
        // It may have to be made yet.
        let start = start.iter().flat_map(|start| start.ancestors()).find(|folder| folder.is_dir());
        let dialog = if let Some(start) = start { dialog.set_directory(start) } else { dialog };
        dialog.blocking_pick_folder()
    });
    let Some(folder) = picked.await? else { return Ok(None) };
    let shelves = desk.store.read(shelves::shelves);
    agent.places.lock().unwrap().change(id, &key, &folder, &shelves)?;
    agent.look(id).await.map(Some)
}

/// Moves the files with these keys to their places in the plan `id`, or copies
/// them when they are to be kept.
#[tauri::command(async)]
pub(crate) async fn place_apply(
    app: AppHandle,
    agent: State<'_, Agent>,
    id: u64,
    keys: Vec<String>,
    keep: bool,
) -> CmdResult<Outcome> {
    let _turn = agent.begin()?;
    let shelves = app.state::<Desk>().store.read(shelves::shelves);
    let placed = agent.places.lock().unwrap().take(id, &keys, &shelves)?;
    agent.put(&app, placed, keep).await
}

/// Stops the files being moved or changed; those that are done stay so.
#[tauri::command]
pub(crate) fn place_stop(agent: State<Agent>) {
    agent.stop.store(true, Ordering::SeqCst);
}

/// Gives the files of the last apply their old names, tags and places back.
#[tauri::command(async)]
pub(crate) async fn agent_undo(app: AppHandle, agent: State<'_, Agent>) -> CmdResult<Outcome> {
    let _turn = agent.begin()?;
    let outcome = rename::undo_last(agent.log.clone(), agent.watch(&app)).await?;
    agent.renamed("undid the last change", &outcome);
    tell_services(&app, &outcome);
    Ok(outcome)
}

/// What the panel needs to know before the agent runs.
#[tauri::command]
pub(crate) fn agent_settings(agent: State<Agent>, desk: State<Desk>) -> AgentSettings {
    desk.store.read(|s| AgentSettings {
        dock: s.agent_dock,
        accepted: s.agent_accepted,
        accepted_catalogs: s.agent_accepted_catalogs,
        accepted_tags: s.may_send_tags(),
        undo: agent.log.last(),
    })
}

/// Puts the panel on the right or at the bottom.
#[tauri::command]
pub(crate) fn set_agent_dock(desk: State<Desk>, dock: Dock) -> CmdResult<()> {
    desk.store.change(|s| s.agent_dock = dock)
}

/// The user has read where the names go, and with them those in the catalogs or the tags.
#[tauri::command]
pub(crate) fn accept_agent(desk: State<Desk>, catalogs: bool, tags: bool) -> CmdResult<()> {
    desk.store.change(|s| {
        s.agent_accepted = true;
        s.agent_accepted_catalogs |= catalogs;
        s.agent_accepted_tags |= tags;
    })
}

#[tauri::command(async)]
pub(crate) fn lookup_sources(desk: State<Desk>) -> Vec<SourceInfo> {
    lookup::sources(&desk.store)
}

/// Adds a database the agent may search; an empty `url` means the usual one of its kind.
#[tauri::command(async)]
pub(crate) fn add_lookup_source(desk: State<Desk>, name: String, kind: Kind, url: String) -> CmdResult<()> {
    lookup::add(&desk.store, &name, kind, &url)
}

#[tauri::command(async)]
pub(crate) fn remove_lookup_source(desk: State<Desk>, name: String) -> CmdResult<()> {
    lookup::remove(&desk.store, &name)
}

/// Keeps a database's key, or removes it when it is empty.
#[tauri::command(async)]
pub(crate) fn set_lookup_key(name: String, key: String) -> CmdResult<()> {
    lookup::set_key(&name, &key)
}
