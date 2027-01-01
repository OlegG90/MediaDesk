//! The app's settings, all of them in one file.

use crate::actions::Action;
use crate::catalogs::{Catalog, Kind, LibraryRef};
use crate::library::Source;
use crate::lookups::{self, Database};
use crate::modules;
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
    /// The window's colours; Windows' own until one is chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    /// How files are named; the usual way until it is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_templates: Option<NameTemplates>,
    /// How new folders in a library are named; the usual way until it is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_templates: Option<FolderTemplates>,
    /// The user has read that the agent sends names to the model's provider.
    pub agent_accepted: bool,
    /// The user has read that it sends names from the catalogs' libraries too.
    pub agent_accepted_catalogs: bool,
    /// The user has read that it sends the tags of music too.
    pub agent_accepted_tags: bool,
    /// The model chosen for the agent; Pi's own until one is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_model: Option<AgentModel>,
    /// The databases the agent may search; the usual ones until the list is changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lookups: Option<Vec<Database>>,
    /// The services that keep media in libraries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub catalogs: Vec<Catalog>,
    /// The library chosen for what is new, by its kind.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub main_libraries: BTreeMap<Kind, LibraryRef>,
}

/// The colours the user chose for the window, over those of Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
}

impl Settings {
    /// The databases the agent may search.
    pub fn databases(&self) -> Vec<Database> {
        self.lookups.clone().unwrap_or_else(lookups::usual)
    }

    /// The catalogs whose services aren't turned off.
    pub fn catalogs_on(&self) -> impl Iterator<Item = &Catalog> {
        self.catalogs.iter().filter(|catalog| modules::is_on(&catalog.module(), &self.disabled_modules))
    }

    /// The library for new files of a kind: the one chosen while it is there,
    /// else the first that takes them, of a catalog for music alone first.
    pub fn main_library(&self, kind: Kind) -> Option<LibraryRef> {
        let mut taking = Vec::new();
        for catalog in self.catalogs_on() {
            let for_music = catalog.libraries.iter().all(|library| library.kind == Kind::Music);
            let of_kind = catalog.libraries.iter().filter(|library| library.kind.takes(kind));
            taking.extend(of_kind.map(|library| (for_music, catalog.library_ref(library))));
        }
        let chosen = self.main_libraries.get(&kind);
        let found = taking.iter().find(|(_, library)| Some(library) == chosen);
        let found = found.or_else(|| taking.iter().find(|(for_music, _)| *for_music));
        found.or(taking.first()).map(|(_, library)| library.clone())
    }

    /// Whether the tags of music may go to the model's provider: the notice
    /// about the catalogs says so too.
    pub fn may_send_tags(&self) -> bool {
        self.agent_accepted_tags || self.agent_accepted_catalogs
    }

    /// The templates files are named by.
    pub fn templates(&self) -> NameTemplates {
        self.name_templates.clone().unwrap_or_default()
    }

    /// The templates new folders in a library are named by.
    pub fn folder_templates(&self) -> FolderTemplates {
        self.folder_templates.clone().unwrap_or_default()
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

/// The templates new folders are named by, where a library has no way of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderTemplates {
    pub films: String,
    pub series: String,
    pub music: String,
}

impl Default for FolderTemplates {
    fn default() -> Self {
        FolderTemplates { films: "{n} ({y})".into(), series: "{n} ({y})/Season {s}".into(), music: "{artist}/{album}".into() }
    }
}

/// A model of the agent, as Pi refers to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentModel {
    pub provider: String,
    pub id: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogs::Library;

    #[test]
    fn music_goes_to_a_catalog_for_music_until_another_library_is_chosen() {
        let catalog = |id: &str, service: &str, libraries: &[(&str, Kind)]| Catalog {
            id: id.into(),
            service: service.into(),
            url: format!("http://{id}"),
            user: None,
            libraries: libraries
                .iter()
                .map(|(id, kind)| Library { id: (*id).into(), name: (*id).into(), kind: *kind, count: None, folders: vec![] })
                .collect(),
            books: None,
        };
        let jellyfin = catalog("j", "jellyfin", &[("all", Kind::Mixed), ("series", Kind::Series), ("music", Kind::Music)]);
        let navidrome = catalog("n", "navidrome", &[("1", Kind::Music)]);
        let mut settings = Settings { catalogs: vec![jellyfin, navidrome], ..Settings::default() };
        let library = |catalog: &str, library: &str| Some(LibraryRef { catalog: catalog.into(), library: library.into() });

        assert_eq!(settings.main_library(Kind::Music), library("n", "1"));
        assert_eq!(settings.main_library(Kind::Series), library("j", "all"));
        settings.main_libraries = [(Kind::Music, "music"), (Kind::Series, "series")]
            .map(|(kind, id)| (kind, library("j", id).unwrap()))
            .into();
        assert_eq!(settings.main_library(Kind::Music), library("j", "music"));
        assert_eq!(settings.main_library(Kind::Series), library("j", "series"));
        // The chosen one is turned off; the choice is kept for when it is on again.
        settings.disabled_modules = vec!["catalog:jellyfin".into()];
        assert_eq!((settings.main_library(Kind::Music), settings.main_library(Kind::Series)), (library("n", "1"), None));
        settings.disabled_modules.clear();
        assert_eq!(settings.main_library(Kind::Music), library("j", "music"));
        // The chosen one is gone.
        settings.catalogs.remove(0);
        assert_eq!(settings.main_library(Kind::Music), library("n", "1"));
        assert_eq!(settings.main_library(Kind::Series), None);
    }
}
