//! What the app reads from media files, and the names it makes for them.

mod audio;
pub(crate) mod cmds;
mod names;
mod video;

use crate::CmdResult;
use media_core::desk::Desk;
use media_core::media::has_tags;
use media_core::programs::FFPROBE;
use std::path::{Path, PathBuf};

/// Where ffprobe is, as chosen in the settings or found.
fn ffprobe(desk: &Desk) -> CmdResult<PathBuf> {
    let chosen = desk.store.read(|s| s.programs.get(FFPROBE.id).cloned());
    let found = FFPROBE.find(chosen.as_deref());
    found.ok_or_else(|| "ffprobe, a part of FFmpeg, wasn't found: it can be chosen in System, under Programs".into())
}

/// The codec of a video or a sound file. Those with tags say it themselves;
/// the others need ffprobe.
pub(crate) fn read_codec(desk: &Desk, path: &Path) -> CmdResult<Option<String>> {
    if has_tags(&path.to_string_lossy()) {
        audio::read_codec(path)
    } else {
        video::read_codec(&ffprobe(desk)?, path)
    }
}
