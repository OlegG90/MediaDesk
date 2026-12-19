//! Sound files through lofty: tags, tag editing and the codec.

use media_core::library::Content;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A sound file's tags and encoding.
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub lyrics: Option<String>,
    pub codec: Option<String>,
    pub duration_secs: Option<f64>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub bit_rate: Option<u32>,
}

/// The tag fields the window may edit; `None` leaves a field alone, an empty
/// one or a track 0 is taken out.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub lyrics: Option<String>,
}

/// Reads a file's tags and encoding properties with lofty.
pub fn probe(path: &Path) -> Result<AudioInfo, String> {
    use lofty::prelude::*;
    use lofty::tag::ItemKey;

    let tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    // A file may have only tags of an older kind.
    let tag = tagged.primary_tag().or(tagged.first_tag());
    let properties = tagged.properties();
    Ok(AudioInfo {
        title: tag.and_then(|t| t.title().map(|s| s.into_owned())),
        artist: tag.and_then(|t| t.artist().map(|s| s.into_owned())),
        album: tag.and_then(|t| t.album().map(|s| s.into_owned())),
        track: tag.and_then(|t| t.track()),
        lyrics: tag.and_then(|t| t.get_string(ItemKey::Lyrics).map(|s| s.to_owned())),
        codec: codec_of(path, tagged.file_type()),
        duration_secs: Some(properties.duration().as_secs_f64()),
        sample_rate: properties.sample_rate(),
        channels: properties.channels(),
        bit_rate: properties.audio_bitrate(),
    })
}

/// The file's codec, and the title, artist and album in its tags.
pub fn read_content(path: &Path) -> Result<Content, String> {
    use lofty::config::ParseOptions;
    use lofty::prelude::*;

    // A file that opens but makes no sense to lofty won't until it changes.
    std::fs::File::open(path).map_err(|e| e.to_string())?;
    let nothing = || Content { codec: None, words: Some(String::new()) };
    let Ok(probe) = lofty::probe::Probe::open(path).and_then(|probe| probe.guess_file_type().map_err(Into::into)) else {
        return Ok(nothing());
    };
    let codec = probe.file_type().and_then(|file_type| codec_of(path, file_type));
    let Ok(tagged) = probe.options(ParseOptions::new().read_properties(false).read_cover_art(false)).read() else {
        return Ok(Content { codec, ..nothing() });
    };
    let words = tagged.primary_tag().or(tagged.first_tag()).map(|tag| {
        [tag.title(), tag.artist(), tag.album()].into_iter().flatten().collect::<Vec<_>>().join(" ")
    });
    Ok(Content { codec, words: Some(words.unwrap_or_default()) })
}

/// The codec of a file of the given type; an MP4 container can hold several.
fn codec_of(path: &Path, file_type: lofty::file::FileType) -> Option<String> {
    use lofty::file::{AudioFile, FileType};

    match file_type {
        FileType::Mpeg => Some("MP3".into()),
        FileType::Aac => Some("AAC".into()),
        FileType::Flac => Some("FLAC".into()),
        FileType::Mp4 => {
            let mut file = std::fs::File::open(path).ok()?;
            let mp4 = lofty::mp4::Mp4File::read_from(&mut file, lofty::config::ParseOptions::new()).ok()?;
            mp4.properties().codec().map(|codec| format!("{codec:?}"))
        }
        other => Some(format!("{other:?}")),
    }
}

/// Writes the given fields to every tag the file has, so that no player shows
/// the old ones. A file without the usual tag gets it, with what the others say.
pub fn set_tags(path: &Path, edit: &TagEdit) -> Result<(), String> {
    use lofty::prelude::*;
    use lofty::tag::Tag;

    let mut tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let usual = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        let mut tag = tagged.first_tag().cloned().unwrap_or_else(|| Tag::new(usual));
        tag.re_map(usual);
        tagged.insert_tag(tag);
    }
    if tagged.primary_tag().is_none() {
        return Err("a file of this type has no tags".into());
    }
    let kinds: Vec<_> = tagged.tags().iter().map(Tag::tag_type).collect();
    for kind in kinds {
        if let Some(tag) = tagged.tag_mut(kind) {
            change(tag, edit);
        }
    }
    tagged.save_to_path(path, lofty::config::WriteOptions::default()).map_err(|e| e.to_string())
}

/// Changes the given fields of one tag.
fn change(tag: &mut lofty::tag::Tag, edit: &TagEdit) {
    use lofty::prelude::*;
    use lofty::tag::ItemKey;

    let texts = [
        (ItemKey::TrackTitle, &edit.title),
        (ItemKey::TrackArtist, &edit.artist),
        (ItemKey::AlbumTitle, &edit.album),
        (ItemKey::Lyrics, &edit.lyrics),
    ];
    for (key, text) in texts {
        match text.as_deref() {
            Some("") => drop(tag.take(key).count()),
            Some(text) => drop(tag.insert_text(key, text.into())),
            None => {}
        }
    }
    match edit.track {
        Some(0) => tag.remove_track(),
        Some(track) => tag.set_track(track),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn probe_rejects_a_non_audio_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, b"not audio").unwrap();
        assert!(probe(&path).is_err());
    }

    /// A second of silence: a WAV file without tags.
    fn silence(path: &Path) {
        let data = vec![0u8; 16_000];
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + data.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1u16, 1].iter().flat_map(|n| n.to_le_bytes()));
        wav.extend([8_000u32, 16_000].iter().flat_map(|n| n.to_le_bytes()));
        wav.extend([2u16, 16].iter().flat_map(|n| n.to_le_bytes()));
        wav.extend(b"data");
        wav.extend((data.len() as u32).to_le_bytes());
        wav.extend(data);
        fs::write(path, wav).unwrap();
    }

    #[test]
    fn tags_are_written_changed_and_taken_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        silence(&path);
        assert_eq!(probe(&path).unwrap().title, None);

        let text = |text: &str| Some(text.to_string());
        set_tags(&path, &TagEdit { title: text("Ріка"), artist: text("Band"), track: Some(3), ..TagEdit::default() }).unwrap();
        let info = probe(&path).unwrap();
        assert_eq!((info.title, info.artist, info.track), (text("Ріка"), text("Band"), Some(3)));
        assert_eq!(read_content(&path).unwrap(), Content { codec: text("Wav"), words: text("Ріка Band") });

        set_tags(&path, &TagEdit { artist: text(""), track: Some(0), ..TagEdit::default() }).unwrap();
        let info = probe(&path).unwrap();
        assert_eq!((info.title, info.artist, info.track), (text("Ріка"), None, None));
        assert_eq!(info.sample_rate, Some(8_000));
    }

    #[test]
    fn an_edit_reaches_every_tag_in_the_file() {
        use lofty::prelude::*;
        use lofty::tag::{Tag, TagType};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        silence(&path);
        let mut old = Tag::new(TagType::RiffInfo);
        old.set_title("Old".into());
        old.set_artist("Band".into());
        old.save_to_path(&path, lofty::config::WriteOptions::default()).unwrap();

        set_tags(&path, &TagEdit { title: Some("New".into()), ..TagEdit::default() }).unwrap();

        let tagged = lofty::read_from_path(&path).unwrap();
        assert_eq!(tagged.tags().len(), 2);
        for tag in tagged.tags() {
            assert_eq!((tag.title().as_deref(), tag.artist().as_deref()), (Some("New"), Some("Band")));
        }
    }
}
