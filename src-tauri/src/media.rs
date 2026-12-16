//! The media kinds MediaHub understands and the file extensions of each.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Video,
    Books,
    Music,
}

impl MediaType {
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
        let lower = name.to_lowercase();
        self.extensions().iter().any(|ext| lower.ends_with(&format!(".{ext}")))
    }
}

#[cfg(test)]
mod tests {
    use super::MediaType;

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
    fn no_false_suffix() {
        assert!(!MediaType::Music.matches("x.mp3.txt"));
    }
}
