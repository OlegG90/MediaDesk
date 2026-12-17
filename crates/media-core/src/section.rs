//! A section: one kind of media with its own settings and library. Both live
//! under the section's app name, so it is the same section in its own app and
//! under MediaHub.

use crate::library::Library;
use crate::lock::{Holder, Lock, LockError};
use crate::media::MediaType;
use crate::store::{self, SectionSettings, Store};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::SetOnce;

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

/// The sections a shell hosts. Each has to be opened first, which fails while
/// another app has it.
pub struct Sections {
    me: Holder,
    slots: Vec<Slot>,
}

struct Slot {
    media_type: MediaType,
    state: PathBuf,
    /// Held while the section opens, then for good.
    lock: Mutex<Option<Lock>>,
    section: SetOnce<Section>,
}

impl Sections {
    /// `me` is how other apps see this one when they find a section taken.
    pub fn new(me: Holder, media_types: &[MediaType]) -> Self {
        Self::at(me, media_types.iter().map(|&media| (media, state_file(media))))
    }

    fn at(me: Holder, states: impl Iterator<Item = (MediaType, PathBuf)>) -> Self {
        let slot = |(media_type, state)| Slot { media_type, state, lock: Mutex::default(), section: SetOnce::new() };
        Sections { me, slots: states.map(slot).collect() }
    }

    /// Takes the section for this app and loads it; does nothing when it is open.
    pub fn open(&self, media_type: MediaType) -> Result<(), LockError> {
        let slot = self.slot(media_type).map_err(|e| LockError::Failed(io::Error::other(e)))?;
        let mut lock = slot.lock.lock().unwrap();
        if lock.is_none() {
            *lock = Some(Lock::take(&slot.state.with_extension("lock"), &self.me)?);
            // Read only now: the app that had it may have changed it until it closed.
            let _ = slot.section.set(Section::load(media_type, &slot.state));
        }
        Ok(())
    }

    /// The section of one kind, or an error when this shell doesn't host it or
    /// hasn't opened it.
    pub fn get(&self, media_type: MediaType) -> Result<&Section, String> {
        let section = self.slot(media_type)?.section.get();
        section.ok_or_else(|| format!("{} is not open in this app", media_type.app_name()))
    }

    /// The section once it is open.
    pub async fn opened(&self, media_type: MediaType) -> Result<&Section, String> {
        Ok(self.slot(media_type)?.section.wait().await)
    }

    fn slot(&self, media_type: MediaType) -> Result<&Slot, String> {
        let slot = self.slots.iter().find(|slot| slot.media_type == media_type);
        slot.ok_or_else(|| format!("{} is not part of this app", media_type.app_name()))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn one_app_has_a_section_until_it_ends() {
        let dir = tempfile::tempdir().unwrap();
        let app = |name: &str| {
            let me = Holder { app: name.into(), exe: format!("{name}.exe").into() };
            Sections::at(me, [(MediaType::Video, dir.path().join("vdesk.json"))].into_iter())
        };
        let (first, second) = (app("First"), app("Second"));
        assert!(first.get(MediaType::Video).is_err());
        first.open(MediaType::Video).unwrap();
        first.open(MediaType::Video).unwrap();

        let Err(LockError::Held(Some(holder))) = second.open(MediaType::Video) else { panic!("it is not held") };
        assert_eq!(holder.app, "First");
        assert!(second.get(MediaType::Video).is_err());

        let store = &first.get(MediaType::Video).unwrap().store;
        store.update(|s| s.tray = true);
        store.save().unwrap();
        drop(first);
        second.open(MediaType::Video).unwrap();
        assert!(second.get(MediaType::Video).unwrap().store.read(|s| s.tray));
    }
}
