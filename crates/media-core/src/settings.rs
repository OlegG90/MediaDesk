//! The app's settings, all of them in one file.

use crate::actions::Action;
use crate::library::Source;
use crate::lookups::{self, Database};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub actions: Vec<Action>,
    /// The ids of the modules turned off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_modules: Vec<String>,
    /// Where the programs are that the user chose, by their ids.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub programs: BTreeMap<String, String>,
    /// The name of the app last chosen in "Open with", by file extension.
    #[serde(default)]
    pub last_apps: BTreeMap<String, String>,
    /// Closing the window hides the app in the tray.
    #[serde(default)]
    pub tray: bool,
    /// How files are named; the usual way until it is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_templates: Option<NameTemplates>,
    #[serde(default)]
    pub agent_dock: Dock,
    /// The user has read that the agent sends names to the model's provider.
    #[serde(default)]
    pub agent_accepted: bool,
    /// The databases the agent may search; the usual ones until the list is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lookups: Option<Vec<Database>>,
}

impl Settings {
    pub fn databases(&self) -> Vec<Database> {
        self.lookups.clone().unwrap_or_else(lookups::usual)
    }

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

/// Where the agent's panel is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dock {
    #[default]
    Right,
    Bottom,
}
