//! Music metadata through lofty: tags, tag editing, and template renames.

use media_core::library::Entry;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicInfo {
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

/// The tag fields the window may edit; `None` leaves a field alone.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub lyrics: Option<String>,
}

/// One file's proposed rename, as the preview shows it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameItem {
    pub old_name: String,
    pub new_name: String,
}

/// Reads a file's tags and encoding properties with lofty.
pub fn probe(path: &Path) -> Result<MusicInfo, String> {
    use lofty::prelude::*;
    use lofty::tag::ItemKey;

    let tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let tag = tagged.primary_tag();
    let properties = tagged.properties();
    Ok(MusicInfo {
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

/// The file's codec, from its header alone.
pub fn read_codec(path: &Path) -> Result<Option<String>, String> {
    match lofty::probe::Probe::open(path).and_then(|probe| probe.guess_file_type().map_err(Into::into)) {
        Ok(probe) => Ok(probe.file_type().and_then(|file_type| codec_of(path, file_type))),
        // A file that opens but makes no sense to lofty won't until it changes.
        Err(_) => std::fs::File::open(path).map(|_| None).map_err(|e| e.to_string()),
    }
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

/// Writes the given fields to the file's primary tag.
pub fn set_tags(path: &Path, edit: &TagEdit) -> Result<(), String> {
    use lofty::prelude::*;
    use lofty::tag::ItemKey;

    let mut tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let tag = tagged.primary_tag_mut().ok_or_else(|| "the file has no tag".to_string())?;
    if let Some(title) = &edit.title {
        tag.set_title(title.clone());
    }
    if let Some(artist) = &edit.artist {
        tag.set_artist(artist.clone());
    }
    if let Some(album) = &edit.album {
        tag.set_album(album.clone());
    }
    if let Some(track) = edit.track {
        tag.set_track(track);
    }
    if let Some(lyrics) = &edit.lyrics {
        tag.insert_text(ItemKey::Lyrics, lyrics.clone());
    }
    tagged.save_to_path(path, lofty::config::WriteOptions::default()).map_err(|e| e.to_string())
}

/// Replaces the template placeholders with tag values.
pub fn substitute(template: &str, artist: &str, album: &str, title: &str, track: &str) -> String {
    template
        .replace("%artist%", artist)
        .replace("%album%", album)
        .replace("%title%", title)
        .replace("%track%", track)
}

/// Replaces characters a Windows file name cannot contain.
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c => c,
        })
        .collect();
    cleaned.trim().to_string()
}

/// The new stem for a file, from its tags and a template.
pub fn rename_stem(path: &Path, template: &str) -> Result<String, String> {
    use lofty::prelude::*;

    let tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let tag = tagged.primary_tag();
    let artist = tag.and_then(|t| t.artist()).map(|s| s.into_owned()).unwrap_or_default();
    let album = tag.and_then(|t| t.album()).map(|s| s.into_owned()).unwrap_or_default();
    let title = tag.and_then(|t| t.title()).map(|s| s.into_owned()).unwrap_or_default();
    let track = tag.and_then(|t| t.track()).map(|n| format!("{n:02}")).unwrap_or_default();
    Ok(sanitize(&substitute(template, &artist, &album, &title, &track)))
}

/// The new file name for `path`, or `None` when it would be unchanged.
pub fn rename_name(path: &Path, template: &str) -> Result<Option<String>, String> {
    let stem = rename_stem(path, template)?;
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let new_name = if ext.is_empty() { stem } else { format!("{stem}.{ext}") };
    let old_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok((new_name != old_name).then_some(new_name))
}

/// Renames files by the template, skipping collisions; returns a note per skip.
pub fn apply_renames(entries: &[Entry], template: &str) -> Vec<String> {
    let mut notes = Vec::new();
    for entry in entries {
        let new_name = match rename_name(&entry.path, template) {
            Ok(Some(new_name)) => new_name,
            Ok(None) => continue,
            Err(e) => {
                notes.push(format!("{}: {e}", entry.name));
                continue;
            }
        };
        let new_path = entry.path.with_file_name(&new_name);
        if new_path == entry.path {
            continue;
        }
        // Windows takes a name in other capitals for the same file.
        let is_itself = new_name.to_lowercase() == entry.name.to_lowercase();
        if !is_itself && new_path.exists() {
            notes.push(format!("{}: skipped, the name is taken", entry.name));
            continue;
        }
        if let Err(e) = std::fs::rename(&entry.path, &new_path) {
            notes.push(format!("{}: {e}", entry.name));
        }
    }
    notes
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

    #[test]
    fn substitute_replaces_placeholders() {
        assert_eq!(substitute("%artist% - %title%", "Metallica", "Ride", "Fade", "03"), "Metallica - Fade");
        assert_eq!(substitute("%track% %title%", "A", "B", "Song", "05"), "05 Song");
    }

    #[test]
    fn sanitize_removes_invalid_chars() {
        assert_eq!(sanitize("a/b\\c:d*e?f\"g<h>i|j"), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(sanitize("  spaced  "), "spaced");
    }
}
