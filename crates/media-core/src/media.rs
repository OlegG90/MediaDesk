//! The kinds of files Media Desk understands, told by their extensions.

use serde::{Deserialize, Serialize};

/// What a file in the library is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    /// Called `media` in the files of the apps before Media Desk.
    #[default]
    #[serde(alias = "media")]
    Video,
    Audio,
    Subtitles,
    /// An EPUB or an FB2, which may be in a zip.
    Book,
    /// Not media at all.
    Other,
}

const VIDEO: &[&str] = &["mp4", "mkv", "avi", "mov", "m4v", "webm", "flv", "wmv", "ts", "m2ts", "mpg", "mpeg"];
/// Sound files whose tags can be read and written.
const TAGGED: &[&str] = &["mp3", "flac", "m4a", "ogg", "opus", "wav", "aac", "aiff"];
/// The other sound files: mostly tracks that come apart from a video.
const SOUND: &[&str] = &["wma", "mka", "ac3", "eac3", "dts", "dtshd", "thd"];
const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "sub", "idx", "sup", "vtt", "smi"];
const BOOKS: &[&str] = &["epub", "fb2", "fb2.zip"];

impl FileKind {
    /// What a file is by its name.
    pub fn of(name: &str) -> Self {
        if has_extension(name, VIDEO) {
            FileKind::Video
        } else if has_extension(name, TAGGED) || has_extension(name, SOUND) {
            FileKind::Audio
        } else if has_extension(name, SUBTITLES) {
            FileKind::Subtitles
        } else if has_extension(name, BOOKS) {
            FileKind::Book
        } else {
            FileKind::Other
        }
    }

    /// Whether it plays by itself: a video or a sound file.
    pub fn plays(self) -> bool {
        matches!(self, FileKind::Video | FileKind::Audio)
    }
}

/// Whether the file is of a kind whose tags the app reads and writes.
pub fn has_tags(name: &str) -> bool {
    has_extension(name, TAGGED)
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    let lower = name.to_lowercase();
    extensions.iter().any(|ext| lower.strip_suffix(ext).is_some_and(|rest| rest.ends_with('.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_files_by_their_extension() {
        for (name, kind) in [
            ("Film.MKV", FileKind::Video),
            ("Film.ukr.ac3", FileKind::Audio),
            ("song.mp3", FileKind::Audio),
            ("Film.en.SRT", FileKind::Subtitles),
            ("Book.EPUB", FileKind::Book),
            ("Book.fb2", FileKind::Book),
            ("Book.fb2.zip", FileKind::Book),
            ("Book.zip", FileKind::Other),
            ("Film.mkv.!qB", FileKind::Other),
            ("x.mp3.txt", FileKind::Other),
            ("mp3", FileKind::Other),
        ] {
            assert_eq!(FileKind::of(name), kind, "{name}");
        }
        assert!(has_tags("song.FLAC") && !has_tags("Film.ukr.ac3"));
    }
}
