//! MediaHub's own settings. What belongs to a section is in the section's file.

use crate::agent::lookup::{self, Source};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppSettings {
    #[serde(default)]
    pub(crate) tray: bool,
    #[serde(default)]
    pub(crate) breader_path: Option<String>,
    #[serde(default)]
    pub(crate) agent_dock: Dock,
    /// Where Pi is, when the user chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pi_path: Option<String>,
    /// The user has read that the agent sends names to the model's provider.
    #[serde(default)]
    pub(crate) agent_accepted: bool,
    /// The databases the agent may search; the usual ones until the list is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lookups: Option<Vec<Source>>,
}

impl AppSettings {
    pub(crate) fn sources(&self) -> Vec<Source> {
        self.lookups.clone().unwrap_or_else(lookup::usual_sources)
    }
}

/// Where the agent's panel is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Dock {
    #[default]
    Right,
    Bottom,
}
