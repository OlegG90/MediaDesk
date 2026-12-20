//! What the app reads from media files, and the names it makes for them.

pub(crate) mod audio;
pub(crate) mod cmds;
mod names;
pub(crate) mod video;

use crate::CmdResult;
use media_core::desk::Desk;
use media_core::library::Content;
use media_core::media::has_tags;
use media_core::programs::FFPROBE;
use std::path::{Path, PathBuf};

/// Where ffprobe is, as chosen in the settings or found.
fn ffprobe(desk: &Desk) -> CmdResult<PathBuf> {
    desk.find(&FFPROBE).ok_or_else(|| "ffprobe, a part of FFmpeg, wasn't found: it can be chosen in System, under Programs".into())
}

/// The codec of a video or a sound file, and the words of its tags. Those with
/// tags say it themselves; the others need ffprobe.
pub(crate) fn read_content(desk: &Desk, path: &Path) -> CmdResult<Content> {
    if has_tags(&path.to_string_lossy()) {
        audio::read_content(path)
    } else {
        Ok(Content { codec: video::read_codec(&ffprobe(desk)?, path)?, words: None })
    }
}
