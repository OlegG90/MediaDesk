//! Where a Matroska file has its list of tracks. mkvpropedit writes the list
//! anew, and when it doesn't fit before the picture and sound any more, puts it
//! at the end of the file. ffmpeg leaves no room for it to grow. The file
//! follows the rules even then, but a player that reads it from the start finds
//! no tracks and can't play it.

use std::fs::File;
use std::io::{BufReader, ErrorKind, Read, Result, Seek};
use std::path::Path;

const EBML: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const TRACKS: u32 = 0x1654_AE6B;
const CLUSTER: u32 = 0x1F43_B675;
const VOID: u32 = 0xEC;

/// What comes before the picture and sound.
#[derive(Debug, PartialEq)]
pub(super) struct Head {
    /// The bytes of the list of tracks; none when it isn't here.
    tracks: Option<u64>,
    /// The longest place the list could have here, its own with what is free after it included.
    room: u64,
}

impl Head {
    pub(super) fn read(path: &Path) -> Result<Self> {
        Self::of(BufReader::new(File::open(path)?))
    }

    /// Whether the list of tracks is where players look for it.
    pub(super) fn has_tracks(&self) -> bool {
        self.tracks.is_some()
    }

    /// Whether the list stays here when it gets `more` bytes.
    pub(super) fn has_room(&self, more: u64) -> bool {
        self.tracks.is_some_and(|tracks| tracks.saturating_add(more) <= self.room)
    }

    fn of(mut file: impl Read + Seek) -> Result<Self> {
        let (id, size, _) = element(&mut file)?;
        if id != EBML {
            return Err(ErrorKind::InvalidData.into());
        }
        skip(&mut file, size)?;
        if element(&mut file)?.0 != SEGMENT {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut head = Head { tracks: None, room: 0 };
        // The bytes in one piece, up to here, that the list could have.
        let mut piece = 0;
        loop {
            let (id, size, header) = match element(&mut file) {
                Ok(element) => element,
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(head),
                Err(e) => return Err(e),
            };
            if id == CLUSTER {
                return Ok(head);
            }
            let whole = size.saturating_add(header);
            match id {
                TRACKS => {
                    head.tracks = Some(whole);
                    piece = whole;
                }
                VOID => piece += whole,
                _ => piece = 0,
            }
            head.room = head.room.max(piece);
            skip(&mut file, size)?;
        }
    }
}

/// The id of the element that starts here, the bytes in it, and those of its header.
fn element(file: &mut impl Read) -> Result<(u32, u64, u64)> {
    let (id, id_length) = number(file, 4, true)?;
    let (size, size_length) = number(file, 8, false)?;
    Ok((id as u32, size, id_length + size_length))
}

/// A number whose first byte tells how long it is, and that length. An id keeps the bit that tells it.
fn number(file: &mut impl Read, most: u32, is_id: bool) -> Result<(u64, u64)> {
    let mut first = [0];
    file.read_exact(&mut first)?;
    let length = first[0].leading_zeros() + 1;
    if length > most {
        return Err(ErrorKind::InvalidData.into());
    }
    let start = if is_id { first[0] } else { first[0] & (0xFF_u32 >> length) as u8 };
    let mut value = u64::from(start);
    for _ in 1..length {
        let mut next = [0];
        file.read_exact(&mut next)?;
        value = value << 8 | u64::from(next[0]);
    }
    Ok((value, u64::from(length)))
}

/// Goes past what isn't read.
fn skip(file: &mut impl Seek, bytes: u64) -> Result<()> {
    file.seek_relative(i64::try_from(bytes).map_err(|_| ErrorKind::InvalidData)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A file with these elements, given by their ids and the bytes in them.
    fn head(elements: &[(u32, usize)]) -> Result<Head> {
        let mut file = vec![0x1A, 0x45, 0xDF, 0xA3, 0x82, 0, 0];
        // As long as it happens to be, which a recording says of itself.
        file.extend([0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        for (id, size) in elements {
            file.extend(id.to_be_bytes().into_iter().skip_while(|byte| *byte == 0));
            file.extend([0x40 | (size >> 8) as u8, *size as u8]);
            file.resize(file.len() + size, 0);
        }
        Head::of(Cursor::new(file))
    }

    const INFO: u32 = 0x1549_A966;

    #[test]
    fn finds_the_room_the_list_of_tracks_has() {
        // As ffmpeg writes it: what is free is before the list, and too short.
        let tight = head(&[(VOID, 80), (INFO, 70), (TRACKS, 394), (CLUSTER, 500), (VOID, 5000)]).unwrap();
        assert_eq!(tight, Head { tracks: Some(400), room: 400 });
        assert!(tight.has_tracks() && !tight.has_room(1));
        // As mkvmerge does.
        let after = head(&[(INFO, 70), (TRACKS, 394), (VOID, 1000), (CLUSTER, 500)]).unwrap();
        assert!(after.has_room(1003) && !after.has_room(1004));
        let before = head(&[(VOID, 4000), (INFO, 70), (TRACKS, 394), (CLUSTER, 500)]).unwrap();
        assert!(before.has_room(3603) && !before.has_room(3604));
    }

    #[test]
    fn notices_a_list_of_tracks_at_the_end() {
        let moved = head(&[(VOID, 4000), (CLUSTER, 500), (TRACKS, 394)]).unwrap();
        assert!(!moved.has_tracks() && !moved.has_room(0));
        assert!(head(&[(INFO, 70)]).is_ok_and(|head| !head.has_tracks()));
        assert!(Head::of(Cursor::new(b"not a film")).is_err());
    }
}
