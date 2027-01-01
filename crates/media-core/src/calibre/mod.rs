//! Calibre libraries: a folder with books, and a database that says which books
//! there are. This compares the two, and the library with what it was before.
//! A check writes nothing in the library; a fix changes files that the user chose,
//! and never the database. The design is in `docs/calibre.md`.

mod check;
mod files;
mod fixes;
mod ignored;
mod records;
mod report;
#[cfg(test)]
mod sample;
mod snapshots;

pub use check::{check, Checked, Job, Progress};
pub use files::{below, nearest};
pub use fixes::{has_bin, Fixed, Left};
pub use ignored::Ignored;
pub use records::{read, summary, Book, Format, Records, DATABASE};
pub use report::{csv, Finding, Fix, Group, Kind, Report};
pub use snapshots::{Kept, Snapshot, Snapshots};
