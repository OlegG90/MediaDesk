//! The core of Media Desk, independent of any UI framework: kinds
//! of files, sources and scanning, settings, custom actions.
//! The async functions need a Tokio runtime with time enabled.

pub mod actions;
pub mod busy;
pub mod books;
pub mod calibre;
pub mod carry;
pub mod catalogs;
pub mod checks;
pub mod codecs;
pub mod desk;
pub mod join;
pub mod library;
pub mod listing;
pub mod lookups;
pub mod media;
pub mod modules;
pub mod placing;
pub mod programs;
pub mod rename;
pub mod scanner;
pub mod settings;
pub mod split;
pub mod store;
pub mod tags;
pub mod tools;
