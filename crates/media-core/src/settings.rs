//! The app's settings, all of them in one file.

use crate::actions::Action;
use crate::library::Source;
use crate::lookups::{self, Database};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub sources: Vec<Source>,
    pub actions: Vec<Action>,
    /// The ids of the modules turned off.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub disabled_modules: Vec<String>,
    /// Where the programs are that the user chose, by their ids.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub programs: BTreeMap<String, String>,
    /// The name of the app last chosen in "Open with", by file extension.
    pub last_apps: BTreeMap<String, String>,
    /// Closing the window hides the app in the tray.
    pub tray: bool,
    /// How files are named; the usual way until it is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_templates: Option<NameTemplates>,
    pub agent_dock: Dock,
    /// The user has read that the agent sends names to the model's provider.
    pub agent_accepted: bool,
    /// The model chosen for the agent; Pi's own until one is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_model: Option<AgentModel>,
    /// The databases the agent may search; the usual ones until the list is changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lookups: Option<Vec<Database>>,
}

impl Settings {
    /// The databases the agent may search.
    pub fn databases(&self) -> Vec<Database> {
        self.lookups.clone().unwrap_or_else(lookups::usual)
    }

    /// The templates files are named by.
    pub fn templates(&self) -> NameTemplates {
        self.name_templates.clone().unwrap_or_default()
    }
}

/// The templates files are named by, without the extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NameTemplates {
    pub film: String,
    pub episode: String,
    pub audio: String,
}

/// Films and episodes get the names Jellyfin and Plex understand.
impl Default for NameTemplates {
    fn default() -> Self {
        NameTemplates { film: "{n}.({y})".into(), episode: "{n}.{s00e00}.[{t}]".into(), audio: "{artist} - {title}".into() }
    }
}

/// A model of the agent, as Pi refers to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentModel {
    pub provider: String,
    pub id: String,
}

/// Where the agent's panel is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dock {
    #[default]
    Right,
    Bottom,
}
