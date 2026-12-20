//! The title, artist, album and track number in the tags of sound files: read,
//! changed, and put back as they were.

use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::TaggedFile;
use lofty::prelude::*;
use lofty::tag::{ItemKey, ItemValue, Tag, TagItem};
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::io;
use std::path::Path;

/// The fields kept in `Tags`, in this order.
const KEYS: [ItemKey; 4] = [ItemKey::TrackTitle, ItemKey::TrackArtist, ItemKey::AlbumTitle, ItemKey::TrackNumber];
/// Their names for the window.
pub(crate) const NAMES: [&str; 4] = ["Title", "Artist", "Album", "Track"];

/// The tag fields that may be changed; `None` leaves a field alone, an empty
/// one or a track 0 is taken out.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
    pub lyrics: Option<String>,
}

impl TagEdit {
    /// The new texts, in the order of `KEYS`.
    pub(crate) fn texts(&self) -> [Option<String>; 4] {
        let track = self.track.map(|track| if track == 0 { String::new() } else { track.to_string() });
        [self.title.clone(), self.artist.clone(), self.album.clone(), track]
    }
}

/// What the fields say in each tag of a file: it may have several, of different
/// kinds. The usual kind for the file comes first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tags {
    usual: String,
    tags: Vec<Fields>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Fields {
    kind: String,
    /// In the order of `KEYS`. A field may have several values.
    values: [Vec<String>; 4],
}

/// The name of a tag's kind, as the record for undoing keeps it.
fn kind(tag: &Tag) -> String {
    format!("{:?}", tag.tag_type())
}

impl Tags {
    fn of(file: &TaggedFile) -> Self {
        let values = |tag: &Tag| KEYS.map(|key| tag.get_strings(key).map(str::to_string).collect());
        let mut tags: Vec<_> = file.tags().iter().map(|tag| Fields { kind: kind(tag), values: values(tag) }).collect();
        let usual = format!("{:?}", file.primary_tag_type());
        tags.sort_by_key(|fields| fields.kind != usual);
        Tags { usual, tags }
    }

    /// The fields as the window shows them; empty where there is nothing.
    pub(crate) fn texts(&self) -> [String; 4] {
        let mut texts = self.tags.first().map(|fields| fields.values.clone().map(|values| values.join("; "))).unwrap_or_default();
        // `3`, `03` and `3/12` are the same track.
        let digits: String = texts[3].trim().chars().take_while(char::is_ascii_digit).collect();
        if let Ok(track) = digits.parse::<u32>() {
            texts[3] = if track == 0 { String::new() } else { track.to_string() };
        }
        texts
    }

    /// The same with the new texts, in every tag, so that no player shows the
    /// old ones. Without the usual tag there is one now, with what the first says.
    pub(crate) fn with(&self, texts: &[Option<String>; 4]) -> Self {
        let mut tags = self.clone();
        if tags.tags.first().is_none_or(|first| first.kind != tags.usual) {
            let values = tags.tags.first().map(|first| first.values.clone()).unwrap_or_default();
            tags.tags.insert(0, Fields { kind: tags.usual.clone(), values });
        }
        for fields in &mut tags.tags {
            for (values, text) in fields.values.iter_mut().zip(texts) {
                if let Some(text) = text {
                    *values = if text.is_empty() { Vec::new() } else { vec![text.clone()] };
                }
            }
        }
        tags
    }

    /// Writes them to the file, whose tags were read from `path`. A tag that
    /// isn't among them is removed; all else in the file stays.
    fn save(&self, mut file: TaggedFile, path: &Path, lyrics: Option<&str>) -> io::Result<()> {
        let usual = file.primary_tag_type();
        if self.tags.iter().any(|fields| fields.kind == self.usual) && file.primary_tag().is_none() {
            let mut tag = file.first_tag().cloned().unwrap_or_else(|| Tag::new(usual));
            tag.re_map(usual);
            file.insert_tag(tag);
            if file.primary_tag().is_none() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "a file of this type has no tags"));
            }
        }
        let mut gone = Vec::new();
        for kind_of in file.tags().iter().map(Tag::tag_type).collect::<Vec<_>>() {
            let Some(tag) = file.tag_mut(kind_of) else { continue };
            let name = kind(tag);
            let Some(fields) = self.tags.iter().find(|fields| fields.kind == name) else {
                gone.push(kind_of);
                continue;
            };
            for (key, values) in KEYS.into_iter().zip(&fields.values) {
                if tag.get_strings(key).eq(values.iter().map(String::as_str)) {
                    continue;
                }
                tag.remove_key(key);
                for value in values {
                    tag.push(TagItem::new(key, ItemValue::Text(value.clone())));
                }
            }
            match lyrics {
                Some("") => tag.remove_key(ItemKey::Lyrics),
                Some(text) => drop(tag.insert_text(ItemKey::Lyrics, text.into())),
                None => {}
            }
        }
        for &kind in &gone {
            file.remove(kind);
        }
        file.save_to_path(path, WriteOptions::default()).map_err(failed)?;
        gone.iter().try_for_each(|kind| kind.remove_from_path(path, WriteOptions::default()).map_err(failed))
    }
}

/// Reads the fields. An error that isn't the system's own says that the file
/// makes no sense: it is `InvalidData`.
pub fn read(path: &Path) -> io::Result<Tags> {
    let options = ParseOptions::new().read_properties(false).read_cover_art(false);
    let file = lofty::probe::Probe::open(path).map_err(failed)?.options(options).read().map_err(failed)?;
    Ok(Tags::of(&file))
}

/// Makes the fields in the file what `tags` says, and returns what they are
/// then: not every kind of tag keeps all of a long text.
pub(crate) fn write(path: &Path, tags: &Tags) -> io::Result<Tags> {
    tags.save(lofty::read_from_path(path).map_err(failed)?, path, None)?;
    read(path)
}

/// Writes the given fields to every tag the file has. A file without the usual
/// tag gets it, with what the others say.
pub fn set_tags(path: &Path, edit: &TagEdit) -> Result<(), String> {
    let file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let tags = Tags::of(&file).with(&edit.texts());
    tags.save(file, path, edit.lyrics.as_deref()).map_err(|e| e.to_string())
}

/// The system's own error behind one of lofty's, if there is one: only those
/// have a number, not the ones lofty makes.
pub fn system_error<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a io::Error> {
    let causes = std::iter::successors(Some(error), |&error| error.source());
    causes.filter_map(|error| error.downcast_ref::<io::Error>()).find(|io| io.raw_os_error().is_some())
}

fn failed(error: impl Error + 'static) -> io::Error {
    match system_error(&error).and_then(io::Error::raw_os_error) {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(io::ErrorKind::InvalidData, error.to_string()),
    }
}

/// A second of silence: a WAV file without tags.
#[cfg(test)]
pub(crate) fn silence(path: &Path) {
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
    std::fs::write(path, wav).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::tag::TagType;

    fn edit(title: &str, artist: &str, track: u32) -> TagEdit {
        TagEdit { title: Some(title.into()), artist: Some(artist.into()), track: Some(track), ..TagEdit::default() }
    }

    #[test]
    fn puts_every_tag_back_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        silence(&path);
        let none = read(&path).unwrap();
        assert_eq!(none.texts(), ["", "", "", ""]);

        // Two artists, and another kind of tag that says something else.
        let mut two = Tag::new(TagType::Id3v2);
        two.push(TagItem::new(ItemKey::TrackArtist, ItemValue::Text("A".into())));
        two.push(TagItem::new(ItemKey::TrackArtist, ItemValue::Text("B".into())));
        two.insert_text(ItemKey::Genre, "Jazz".into());
        two.save_to_path(&path, WriteOptions::default()).unwrap();
        let mut old = Tag::new(TagType::RiffInfo);
        old.set_artist("Other".into());
        old.save_to_path(&path, WriteOptions::default()).unwrap();
        let before = read(&path).unwrap();
        assert_eq!(before.texts(), ["", "A; B", "", ""]);

        let after = write(&path, &before.with(&edit("Ріка", "C", 3).texts())).unwrap();
        assert_eq!(after.texts(), ["Ріка", "C", "", "3"]);
        assert!(after.tags.iter().all(|tag| tag.values[1] == ["C"]));
        assert_eq!(write(&path, &before).unwrap(), before);
        let file = lofty::read_from_path(&path).unwrap();
        assert_eq!(file.primary_tag().unwrap().genre().as_deref(), Some("Jazz"));

        // A tag made for the fields goes again.
        assert_eq!(write(&path, &none).unwrap(), none);
        write(&path, &none.with(&edit("X", "Y", 1).texts())).unwrap();
        assert_eq!(write(&path, &none).unwrap(), none);
    }

    #[test]
    fn a_file_that_makes_no_sense_is_told_from_one_that_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.flac");
        assert_eq!(read(&path).unwrap_err().kind(), io::ErrorKind::NotFound);
        std::fs::write(&path, b"not audio").unwrap();
        assert_eq!(read(&path).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}
