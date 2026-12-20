//! The title, artist, album and track number in the tags of sound files: read,
//! changed, and put back as they were.

use crate::carry::change;
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{FileType, TaggedFile};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, ItemValue, Tag, TagItem, TagType};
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
fn kind(of: TagType) -> String {
    format!("{of:?}")
}

fn kind_named(name: &str) -> Option<TagType> {
    use TagType::*;
    [Id3v2, Id3v1, Ape, VorbisComments, Mp4Ilst, RiffInfo, AiffText].into_iter().find(|&one| kind(one) == name)
}

impl Tags {
    fn of(file: &TaggedFile) -> Self {
        let values = |tag: &Tag| KEYS.map(|key| tag.get_strings(key).map(str::to_string).collect());
        let mut tags: Vec<_> = file.tags().iter().map(|tag| Fields { kind: kind(tag.tag_type()), values: values(tag) }).collect();
        tags.retain(|fields| fields.values.iter().any(|values: &Vec<String>| !values.is_empty()));
        let usual = kind(file.primary_tag_type());
        tags.sort_by_key(|fields| fields.kind != usual);
        Tags { usual, tags }
    }

    /// Whether the window would show the same. The lesser tags may differ: they
    /// don't hold every text.
    pub(crate) fn is_like(&self, other: &Tags) -> bool {
        self.texts() == other.texts()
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
            let old = fields.values[3].first().cloned();
            let total = old.as_deref().and_then(|track| track.split_once('/'));
            for (values, text) in fields.values.iter_mut().zip(texts) {
                if let Some(text) = text {
                    *values = if text.is_empty() { Vec::new() } else { vec![text.clone()] };
                }
            }
            // A number that says of how many still does.
            if let (Some((_, of)), [track]) = (total, &mut fields.values[3][..]) {
                if !track.contains('/') {
                    track.push_str(&format!("/{of}"));
                }
            }
        }
        tags
    }

    /// Writes them to the file at `path`, which was read into `file`, and
    /// returns what it says then. All else in its tags stays.
    fn save(&self, mut file: TaggedFile, path: &Path, lyrics: Option<&str>) -> io::Result<Tags> {
        for missing in self.tags.iter().filter_map(|fields| kind_named(&fields.kind)) {
            if file.tag(missing).is_some() {
                continue;
            }
            // The usual tag begins with what the others say.
            let others = file.first_tag().filter(|_| missing == file.primary_tag_type()).cloned();
            let mut tag = others.unwrap_or_else(|| Tag::new(missing));
            tag.re_map(missing);
            file.insert_tag(tag);
        }
        if file.tags().is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a file of this type has no tags"));
        }
        for tag_type in file.tags().iter().map(Tag::tag_type).collect::<Vec<_>>() {
            let Some(tag) = file.tag_mut(tag_type) else { continue };
            let name = kind(tag_type);
            let values = self.tags.iter().find(|fields| fields.kind == name).map(|fields| fields.values.clone()).unwrap_or_default();
            for (key, values) in KEYS.into_iter().zip(values) {
                if tag.get_strings(key).eq(values.iter().map(String::as_str)) {
                    continue;
                }
                tag.remove_key(key);
                for value in values {
                    tag.push(TagItem::new(key, ItemValue::Text(value)));
                }
            }
            if let Some(text) = lyrics {
                set_lyrics(tag, text);
            }
        }
        change(path, |part| {
            file.save_to_path(part, WriteOptions::default()).map_err(failed)?;
            // The copy's name doesn't say of which type it is.
            read_as(part, file.file_type())
        })
    }
}

/// The lyrics of a tag. ID3v2, which MP3 files have, keeps them under a name of its own.
pub fn lyrics(tag: &Tag) -> Option<&str> {
    tag.get_string(ItemKey::Lyrics).or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
}

/// Writes the lyrics under the name the tag knows; an empty text takes them out.
fn set_lyrics(tag: &mut Tag, text: &str) {
    tag.remove_key(ItemKey::Lyrics);
    tag.remove_key(ItemKey::UnsyncLyrics);
    if !text.is_empty() && !tag.insert_text(ItemKey::Lyrics, text.into()) {
        tag.insert_text(ItemKey::UnsyncLyrics, text.into());
    }
}

/// Reads the fields. An error that isn't the system's own says that the file
/// makes no sense: it is `InvalidData`.
pub fn read(path: &Path) -> io::Result<Tags> {
    let file_type = FileType::from_path(path);
    read_as(path, file_type.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "its type isn't known"))?)
}

fn read_as(path: &Path, file_type: FileType) -> io::Result<Tags> {
    let options = ParseOptions::new().read_properties(false).read_cover_art(false);
    let probe = Probe::open(path).map_err(failed)?.set_file_type(file_type).options(options);
    Ok(Tags::of(&probe.read().map_err(failed)?))
}

/// The fields as the window shows them, and how many seconds the sound takes.
pub fn describe(path: &Path) -> io::Result<([String; 4], u64)> {
    let probe = Probe::open(path).map_err(failed)?.options(ParseOptions::new().read_cover_art(false));
    let file = probe.read().map_err(failed)?;
    Ok((Tags::of(&file).texts(), file.properties().duration().as_secs_f64().round() as u64))
}

/// Makes the fields in the file what `tags` says, and returns what they are
/// then: not every kind of tag keeps all of a long text.
pub(crate) fn write(path: &Path, tags: &Tags) -> io::Result<Tags> {
    tags.save(lofty::read_from_path(path).map_err(failed)?, path, None)
}

/// Writes the given fields to every tag the file has. A file without the usual
/// tag gets it, with what the others say.
pub fn set_tags(path: &Path, edit: &TagEdit) -> Result<(), String> {
    let file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let tags = Tags::of(&file).with(&edit.texts());
    tags.save(file, path, edit.lyrics.as_deref()).map(|_| ()).map_err(|e| e.to_string())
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

        // One emptied by the change is there again; a tag made for it has nothing left.
        write(&path, &before.with(&edit("", "", 0).texts())).unwrap();
        assert_eq!(write(&path, &before).unwrap(), before);
        assert_eq!(write(&path, &none).unwrap(), none);
        assert_eq!(lofty::read_from_path(&path).unwrap().primary_tag().unwrap().genre().as_deref(), Some("Jazz"));
    }

    #[test]
    fn undoing_keeps_what_was_added_since() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        silence(&path);
        let before = read(&path).unwrap();
        write(&path, &before.with(&edit("X", "Y", 1).texts())).unwrap();
        set_tags(&path, &TagEdit { lyrics: Some("La".into()), ..TagEdit::default() }).unwrap();
        assert_eq!(write(&path, &before).unwrap(), before);
        assert_eq!(lyrics(lofty::read_from_path(&path).unwrap().primary_tag().unwrap()), Some("La"));
    }

    #[test]
    fn the_number_of_tracks_stays() {
        let of = |track: &str| Tags { usual: "X".into(), tags: vec![Fields { kind: "X".into(), values: [vec![], vec![], vec![], vec![track.into()]] }] };
        assert_eq!(of("03/12").texts()[3], "3");
        assert_eq!(of("03/12").with(&edit("", "", 4).texts()).tags[0].values[3], ["4/12"]);
        assert!(of("03/12").with(&edit("", "", 0).texts()).tags[0].values[3].is_empty());
        assert_eq!(of("3").with(&edit("", "", 4).texts()).tags[0].values[3], ["4"]);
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
