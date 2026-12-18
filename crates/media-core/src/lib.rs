//! The media library behind MediaHub and its apps, independent of any UI
//! framework: media types, sources and scanning, settings, custom actions.
//! The async functions need a Tokio runtime with time enabled.

pub mod actions;
pub mod busy;
pub mod codecs;
pub mod join;
pub mod library;
pub mod listing;
pub mod lock;
pub mod media;
pub mod programs;
pub mod rename;
pub mod scanner;
pub mod section;
pub mod split;
pub mod store;
pub mod tools;
