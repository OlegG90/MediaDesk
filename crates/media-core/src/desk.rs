//! What the app works with: its settings, and the library of the folders in them.

use crate::library::Library;
use crate::settings::Settings;
use crate::store::{self, Store};
use std::path::Path;

pub struct Desk {
    pub store: Store<Settings>,
    pub library: Library,
}

impl Desk {
    /// Loads the settings file `state`, with the library's cache beside it.
    pub fn load(state: &Path) -> Self {
        Desk { store: Store::load(state.to_path_buf()), library: Library::load(store::cache_file(state)) }
    }
}
