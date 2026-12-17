//! MediaHub's own settings. What belongs to a section is in the section's file.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppSettings {
    #[serde(default)]
    pub(crate) tray: bool,
    #[serde(default)]
    pub(crate) breader_path: Option<String>,
}
