//! A section: one kind of media with its own settings and library. Both live
//! under the section's app name, so it is the same section in its own app and
//! under MediaHub.

use crate::library::Library;
use crate::media::MediaType;
use crate::store::{self, SectionSettings, Store};
use std::path::{Path, PathBuf};

pub struct Section {
    pub media_type: MediaType,
    pub store: Store<SectionSettings>,
    pub library: Library,
}

impl Section {
    /// Loads a section from its settings file, with the cache beside it.
    pub fn load(media_type: MediaType, state: &Path) -> Self {
        Section {
            media_type,
            store: Store::load(state.to_path_buf()),
            library: Library::load(store::cache_file(state)),
        }
    }
}

/// Where a section keeps its settings.
pub fn state_file(media_type: MediaType) -> PathBuf {
    store::state_file(media_type.app_name())
}

/// The sections a shell hosts.
pub struct Sections(Vec<Section>);

impl Sections {
    pub fn load(media_types: &[MediaType]) -> Self {
        Sections(media_types.iter().map(|&media| Section::load(media, &state_file(media))).collect())
    }

    /// The section of one kind, or an error when this shell doesn't host it.
    pub fn get(&self, media_type: MediaType) -> Result<&Section, String> {
        let section = self.0.iter().find(|section| section.media_type == media_type);
        section.ok_or_else(|| format!("{} is not part of this app", media_type.app_name()))
    }
}
