//! What the app works with: its settings, and the library of the folders in them.

use crate::library::Library;
use crate::programs::Program;
use crate::settings::Settings;
use crate::store::{self, Store};
use std::path::{Path, PathBuf};

pub struct Desk {
    pub store: Store<Settings>,
    pub library: Library,
}

impl Desk {
    /// Loads the settings file `state`, with the library's cache beside it.
    pub fn load(state: &Path) -> Self {
        Desk { store: Store::load(state.to_path_buf()), library: Library::load(store::cache_file(state)) }
    }

    /// The path of the added folder `id`.
    pub fn path_of(&self, id: &str) -> Result<PathBuf, String> {
        let path = self.store.read(|s| s.sources.iter().find(|source| source.id == id).map(|source| source.path.clone()));
        path.ok_or_else(|| "the folder is gone".into())
    }

    /// Where the program is, as chosen in the settings or found.
    pub fn find(&self, program: &Program) -> Option<PathBuf> {
        let chosen = self.store.read(|s| s.programs.get(program.id).cloned());
        program.find(chosen.as_deref())
    }
}
