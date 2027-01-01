//! Calibre libraries: a folder with books, and a database that says which books
//! there are. This compares the two, and the library with what it was before.
//! Nothing in a library is ever written. The design is in `docs/calibre.md`.

mod check;
mod files;
mod records;
mod report;
#[cfg(test)]
mod sample;
mod snapshots;

pub use check::{check, Checked, Job, Progress};
pub use files::{below, nearest};
pub use records::{read, summary, Book, Format, Records, DATABASE};
pub use report::{csv, Finding, Group, Kind, Report};
pub use snapshots::{Kept, Snapshot, Snapshots};
