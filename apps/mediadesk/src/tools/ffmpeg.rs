//! Running ffmpeg for the tools, and checking what it wrote.

use crate::child::{background, Family};
use crate::media::video::FfStream;
use media_core::library::Entry;
use media_core::tools::Job;
use serde::Deserialize;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// The containers ffmpeg writes without losing anything, by extension, with its names for them.
const FORMATS: &[(&str, &str)] =
    &[("mkv", "matroska"), ("webm", "webm"), ("mp4", "mp4"), ("m4v", "mp4"), ("mov", "mov"), ("avi", "avi")];
/// How often it is looked whether the job was cancelled.
const CHECK: Duration = Duration::from_millis(100);

/// What is to be different about a track that stays.
#[derive(Default, Deserialize)]
pub(super) struct Change {
    pub(super) index: u32,
    /// Empty for none.
    pub(super) name: Option<String>,
    /// Its code of three letters, `und` for none.
    pub(super) language: Option<String>,
    pub(super) default: Option<bool>,
    pub(super) forced: Option<bool>,
}

pub(super) fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

/// What ffmpeg calls the container of a file with this name.
pub(super) fn format_of(name: &str) -> Option<&'static str> {
    let extension = extension(name).to_lowercase();
    FORMATS.iter().find(|(known, _)| *known == extension).map(|(_, format)| *format)
}

/// The tracks that stay. MP4 keeps the names of its chapters in a track too, which
/// ffmpeg writes anew from the chapters.
pub(super) fn kept<'a>(streams: &'a [FfStream], without: &[u32], format: &str) -> Vec<&'a FfStream> {
    let is_chapters = |stream: &FfStream| {
        ["mp4", "mov"].contains(&format) && stream.codec_type == "data" && stream.codec_tag_string.as_deref() == Some("text")
    };
    streams.iter().filter(|stream| !without.contains(&stream.index) && !is_chapters(stream)).collect()
}

/// What tells ffmpeg to copy the tracks that stay, as they were but for the
/// changes, and the chapters and tags. The `covers` of a Matroska file are attached again.
pub(super) fn mapping(streams: &[FfStream], without: &[u32], changes: &[Change], format: &str, covers: &[(u32, Temporary)]) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = Vec::new();
    let mut add = |name: String, value: OsString| arguments.extend([name.into(), value]);
    let is_cover = |stream: &FfStream| covers.iter().any(|(index, _)| *index == stream.index);
    let kept = kept(streams, without, format);
    let copied: Vec<_> = kept.iter().filter(|stream| !is_cover(stream)).collect();
    for stream in &copied {
        add("-map".into(), format!("0:{}", stream.index).into());
    }
    for (number, stream) in copied.iter().enumerate() {
        // Left to itself, ffmpeg makes the first track of each kind the default one.
        let change = changes.iter().find(|change| change.index == stream.index);
        add(format!("-disposition:{number}"), marks(stream, change).into());
        // MP4 loses the names it isn't given again.
        let name = change.and_then(|change| change.name.as_deref()).or(stream.tag("title").filter(|_| ["mp4", "mov"].contains(&format)));
        if let Some(name) = name {
            add(format!("-metadata:s:{number}"), format!("title={}", name.trim()).into());
        }
        if let Some(language) = change.and_then(|change| change.language.as_ref()) {
            add(format!("-metadata:s:{number}"), format!("language={language}").into());
        }
    }
    for (number, (index, cover)) in covers.iter().enumerate() {
        add("-attach".into(), cover.0.clone().into());
        let stream = streams.iter().find(|stream| stream.index == *index);
        for tag in ["filename", "mimetype"] {
            if let Some(value) = stream.and_then(|stream| stream.tag(tag)) {
                add(format!("-metadata:s:{}", copied.len() + number), format!("{tag}={value}").into());
            }
        }
    }
    for (name, value) in [("-map_metadata", "0"), ("-map_chapters", "0"), ("-c", "copy")] {
        add(name.into(), value.into());
    }
    // MP4 gets its note about Dolby Vision only so.
    add("-strict".into(), "unofficial".into());
    add("-f".into(), format.into());
    // The file is there already, empty.
    arguments.push("-y".into());
    arguments
}

/// How ffmpeg is told the marks of a track, with the change to them. ffprobe calls the cover of an MP4 a
/// set of thumbnails as well, and as such it wouldn't be written as a cover.
fn marks(stream: &FfStream, change: Option<&Change>) -> String {
    if stream.is("attached_pic") {
        return "attached_pic".into();
    }
    let mut marks: Vec<_> = stream.disposition.iter().filter(|(_, set)| **set != 0).map(|(mark, _)| mark.as_str()).collect();
    for (mark, on) in [("default", change.and_then(|change| change.default)), ("forced", change.and_then(|change| change.forced))] {
        if let Some(on) = on {
            marks.retain(|other| *other != mark);
            marks.extend(on.then_some(mark));
        }
    }
    if marks.is_empty() { "0".into() } else { marks.join("+") }
}

/// A file among the temporary ones, which goes with this.
pub(super) struct Temporary(pub(super) PathBuf);

impl Temporary {
    /// Only makes up the name.
    pub(super) fn new(extension: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("mediadesk-{}-{}.{extension}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        Temporary(std::env::temp_dir().join(name))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The covers of a Matroska file, each in a file of its own while this lives:
/// ffmpeg reads them as pictures, and would write them as one more video track.
pub(super) struct Covers(pub(super) Vec<(u32, Temporary)>);

impl Covers {
    pub(super) fn take(ffmpeg: &Path, file: &Entry, streams: &[FfStream], format: &str, job: &Job) -> Result<Self, String> {
        let mut covers = Covers(Vec::new());
        if format != "matroska" {
            return Ok(covers);
        }
        for stream in streams.iter().filter(|stream| stream.is("attached_pic")) {
            let cover = Temporary::new("cover");
            let mut arguments: Vec<OsString> = vec!["-i".into(), file.path.clone().into()];
            arguments.extend(["-map".into(), format!("0:{}", stream.index).into()]);
            arguments.extend(["-c", "copy", "-frames:v", "1", "-f", "image2", "-update", "1", "-y"].map(Into::into));
            arguments.push(cover.0.clone().into());
            covers.0.push((stream.index, cover));
            ffmpeg_run(ffmpeg, &arguments, Toward::Nothing, job).map_err(|e| format!("its cover can't be read: {e}"))?;
        }
        Ok(covers)
    }
}

/// By what it is told how far ffmpeg is.
#[derive(Clone, Copy)]
pub(super) enum Toward {
    Nothing,
    /// The bytes it writes, about.
    Bytes(u64),
    /// The seconds of film it goes through, and the percent of the job at their start and end.
    Seconds(f64, u8, u8),
}

impl Toward {
    /// The percent of the job at a line of what `-progress` tells.
    fn percent(self, line: &str) -> Option<u8> {
        let (key, value) = line.split_once('=')?;
        match self {
            Toward::Bytes(all) if key == "total_size" && all > 0 => {
                Some((value.trim().parse::<u64>().ok()?.saturating_mul(100) / all).min(99) as u8)
            }
            Toward::Seconds(all, from, to) if key == "out_time_us" && all > 0.0 => {
                let part = (value.trim().parse::<f64>().ok()? / 1e6 / all).clamp(0.0, 1.0);
                Some(from + (f64::from(to - from) * part) as u8)
            }
            _ => None,
        }
    }
}

/// What makes ffmpeg tell how far it is, and stop at the first error.
pub(super) const TELLING: [&str; 5] = ["-xerror", "-stats_period", "0.25", "-progress", "pipe:1"];

/// Runs ffmpeg until it ends or the job is cancelled, and returns what it said.
pub(super) fn ffmpeg_run(ffmpeg: &Path, arguments: &[OsString], toward: Toward, job: &Job) -> Result<Vec<String>, String> {
    let mut command = background(ffmpeg);
    command.args(["-hide_banner", "-nostdin", "-v", "error"]).args(arguments);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("ffmpeg can't be started: {e}"))?;
    let family = Family::of(Some(child.as_raw_handle()));
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        scope.spawn(|| follow(stdout, toward, job));
        let said = scope.spawn(|| words(stderr));
        let ended = loop {
            match child.try_wait() {
                Ok(None) if job.is_cancelled() => {
                    let _ = child.kill();
                    break child.wait();
                }
                Ok(None) => std::thread::sleep(CHECK),
                Ok(Some(status)) => break Ok(status),
                Err(e) => {
                    let _ = child.kill();
                    break Err(e);
                }
            }
        };
        drop(family);
        let said = said.join().unwrap_or_default();
        match ended {
            Ok(status) if status.success() => Ok(said),
            Ok(status) => Err(said.last().map_or(format!("ffmpeg ended with {status}"), |last| format!("ffmpeg: {last}"))),
            Err(e) => Err(e.to_string()),
        }
    })
}

/// Tells the job how far ffmpeg is.
fn follow(stdout: Option<impl Read>, toward: Toward, job: &Job) {
    let Some(stdout) = stdout else { return };
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(percent) = toward.percent(&line) {
            job.progress(percent);
        }
    }
}

/// The last lines ffmpeg says that tell something.
fn words(stderr: Option<impl Read>) -> Vec<String> {
    const MOST: usize = 100;
    let mut said = VecDeque::new();
    for line in stderr.into_iter().flat_map(|stderr| BufReader::new(stderr).split(b'\n').map_while(Result::ok)) {
        let line = String::from_utf8_lossy(&line).trim().to_string();
        if !line.is_empty() && line != "Conversion failed!" {
            said.push_back(line);
            if said.len() > MOST {
                said.pop_front();
            }
        }
    }
    said.into()
}

/// What ffmpeg had against the file it read. It goes past a hole in it without
/// failing; what it says about the file it writes comes to nothing once that was checked.
pub(super) fn trouble(said: &[String]) -> Option<&String> {
    const READERS: [&str; 4] = ["[in#", "[matroska,webm @", "[mov,mp4,", "[avi @"];
    said.iter().find(|line| READERS.iter().any(|reader| line.starts_with(reader)) && !line.contains("chapter track"))
}

/// Fails unless the new file has the tracks that were to stay.
pub(super) fn compare(kept: &[&FfStream], made: &[FfStream]) -> Result<(), String> {
    let looks = |stream: &FfStream| {
        let hdr = stream.hdr_curve().map(String::from);
        let codec = stream.codec_name.clone();
        (stream.codec_type.clone(), codec, stream.is("attached_pic"), stream.dolby_vision(), hdr)
    };
    let sorted = |streams: &mut dyn Iterator<Item = &FfStream>| {
        // ffmpeg adds a track of its own for the chapters of an MP4.
        let mut all: Vec<_> = streams.filter(|stream| stream.codec_type != "data").map(looks).collect();
        all.sort();
        all
    };
    if sorted(&mut kept.iter().copied()) == sorted(&mut made.iter()) {
        return Ok(());
    }
    Err("the new file didn't get all that was to stay, so it wasn't kept".into())
}

/// Fails when the new file is shorter than what stays: ffmpeg is content with a
/// file that breaks off.
pub(super) fn is_whole(kept: &[&FfStream], before: Option<f64>, after: Option<f64>) -> Result<(), String> {
    let (Some(before), Some(after)) = (before, after) else { return Ok(()) };
    let timed = kept.iter().filter(|stream| ["video", "audio", "subtitle"].contains(&stream.codec_type.as_str()) && !stream.is("attached_pic"));
    let longest = timed.map(|stream| stream.seconds()).try_fold(0.0, |most: f64, secs| secs.map(|secs| most.max(secs)));
    lasts(longest.map_or(before, |longest| longest.min(before)), after)
}

/// Fails when the picture is shorter than it was, which sound that goes on would hide.
pub(super) fn picture_is_whole(picture: &FfStream, before: Option<f64>, made: &[FfStream]) -> Result<(), String> {
    let made = made.iter().find(|stream| stream.codec_type == "video" && !stream.is("attached_pic"));
    let (Some(wanted), Some(after)) = (picture.seconds(), made.and_then(FfStream::seconds)) else { return Ok(()) };
    // The tag may be of a longer film that this was cut from.
    lasts(before.map_or(wanted, |before| before.min(wanted)), after)
}

fn lasts(expected: f64, after: f64) -> Result<(), String> {
    if after + (expected * 0.1).clamp(1.0, 10.0) >= expected {
        return Ok(());
    }
    Err(format!("the new file came out {after:.0} s long instead of {expected:.0} s: the original may be damaged or still downloading"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_how_far_ffmpeg_is() {
        let half = Toward::Seconds(100.0, 10, 90);
        assert_eq!(half.percent("out_time_us=50000000"), Some(50));
        assert_eq!((half.percent("out_time_us=900000000"), half.percent("out_time_us=N/A")), (Some(90), None));
        assert_eq!(half.percent("total_size=50"), None);
        assert_eq!((Toward::Bytes(200).percent("total_size=50"), Toward::Bytes(10).percent("total_size=50")), (Some(25), Some(99)));
        assert_eq!((Toward::Bytes(0).percent("total_size=50"), Toward::Seconds(0.0, 0, 99).percent("out_time_us=5")), (None, None));
    }

    #[test]
    fn notices_a_picture_that_breaks_off() {
        let stream = |secs: &str| -> FfStream {
            serde_json::from_value(serde_json::json!({"codec_type": "video", "tags": {"DURATION": secs}})).unwrap()
        };
        assert!(picture_is_whole(&stream("00:10:00"), Some(600.0), &[stream("00:09:55")]).is_ok());
        assert!(picture_is_whole(&stream("00:10:00"), Some(600.0), &[stream("00:05:00")]).is_err());
        // Cut from a longer film, whose tag it still has.
        assert!(picture_is_whole(&stream("02:00:00"), Some(600.0), &[stream("00:10:00")]).is_ok());
    }
}
