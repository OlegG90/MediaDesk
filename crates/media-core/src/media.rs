//! The media kinds MediaHub understands and the file extensions of each.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaType {
    Video,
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
    /// The app this kind belongs to. Its state files carry the name, whichever
    /// shell the section runs in.
    pub fn app_name(self) -> &'static str {
        match self {
            MediaType::Video => "vdesk",
            MediaType::Music => "mdesk",
        }
    }

    /// What a file is to this section by its name.
    pub fn kind_of(self, name: &str) -> FileKind {
        if self.matches(name) {
            return FileKind::Media;
        }
        match self {
            MediaType::Video if MediaType::Music.matches(name) || has_extension(name, TRACKS) => FileKind::Audio,
            MediaType::Video if has_extension(name, SUBTITLES) => FileKind::Subtitles,
            _ => FileKind::Other,
        }
    }

    /// The file extensions this kind lists.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            MediaType::Video => &[
                "mp4", "mkv", "avi", "mov", "m4v", "webm", "flv", "wmv", "ts", "m2ts", "mpg", "mpeg",
            ],
            MediaType::Music => &["mp3", "flac", "m4a", "ogg", "opus", "wav", "aac", "wma", "aiff"],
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
    fn tells_what_lies_beside_a_video() {
        let kind = |name| MediaType::Video.kind_of(name);
        assert_eq!(kind("Film.mkv"), FileKind::Media);
        assert_eq!(kind("Film.ukr.ac3"), FileKind::Audio);
        assert_eq!(kind("Film.en.SRT"), FileKind::Subtitles);
        assert_eq!(kind("Film.mkv.!qB"), FileKind::Other);
        assert_eq!(MediaType::Music.kind_of("cover.jpg"), FileKind::Other);
    }

    #[test]
    fn no_false_suffix() {
        assert!(!MediaType::Music.matches("x.mp3.txt"));
    }
}
