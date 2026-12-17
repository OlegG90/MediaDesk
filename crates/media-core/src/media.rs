//! The media kinds MediaHub understands and the file extensions of each.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Video,
    Books,
    Music,
}

/// What a file is to the section that lists it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    /// What the section is about.
    #[default]
    Media,
    /// A sound track kept beside its video.
    Audio,
    Subtitles,
    /// Not media at all.
    Other,
}

/// Sound tracks that come apart from a video, besides what Music lists.
const TRACKS: &[&str] = &["mka", "ac3", "eac3", "dts", "dtshd", "thd"];
const SUBTITLES: &[&str] = &["srt", "ass", "ssa", "sub", "idx", "sup", "vtt", "smi"];

impl MediaType {
    /// What a file is to this section by its name; `None` when it isn't listed.
    pub fn kind_of(self, name: &str) -> Option<FileKind> {
        if self.matches(name) {
            return Some(FileKind::Media);
        }
        match self {
            MediaType::Video if MediaType::Music.matches(name) || has_extension(name, TRACKS) => Some(FileKind::Audio),
            MediaType::Video if has_extension(name, SUBTITLES) => Some(FileKind::Subtitles),
            MediaType::Video | MediaType::Music => Some(FileKind::Other),
            // Book Reader looks after the books' folders.
            MediaType::Books => None,
        }
    }

    /// The file extensions this kind lists.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            MediaType::Video => &[
                "mp4", "mkv", "avi", "mov", "m4v", "webm", "flv", "wmv", "ts", "m2ts", "mpg", "mpeg",
            ],
            MediaType::Music => &["mp3", "flac", "m4a", "ogg", "opus", "wav", "aac", "wma", "aiff"],
            MediaType::Books => &["epub", "fb2", "fbz", "fb2.zip", "pdf", "mobi", "azw3"],
        }
    }

    /// Whether a file name ends in one of this kind's extensions, ignoring case.
    pub fn matches(self, name: &str) -> bool {
        has_extension(name, self.extensions())
    }
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    let lower = name.to_lowercase();
    extensions.iter().any(|ext| lower.strip_suffix(ext).is_some_and(|rest| rest.ends_with('.')))
}

#[cfg(test)]
mod tests {
    use super::{FileKind, MediaType};

    #[test]
    fn matches_case_insensitively() {
        assert!(MediaType::Video.matches("Movie.MKV"));
        assert!(!MediaType::Video.matches("song.mp3"));
    }

    #[test]
    fn double_extension_fb2_zip() {
        assert!(MediaType::Books.matches("book.fb2.zip"));
        assert!(MediaType::Books.matches("book.fbz"));
    }

    #[test]
    fn tells_what_lies_beside_a_video() {
        let kind = |name| MediaType::Video.kind_of(name);
        assert_eq!(kind("Film.mkv"), Some(FileKind::Media));
        assert_eq!(kind("Film.ukr.ac3"), Some(FileKind::Audio));
        assert_eq!(kind("Film.en.SRT"), Some(FileKind::Subtitles));
        assert_eq!(kind("Film.mkv.!qB"), Some(FileKind::Other));
        assert_eq!(MediaType::Music.kind_of("cover.jpg"), Some(FileKind::Other));
        assert_eq!(MediaType::Books.kind_of("cover.jpg"), None);
    }

    #[test]
    fn no_false_suffix() {
        assert!(!MediaType::Music.matches("x.mp3.txt"));
    }
}
