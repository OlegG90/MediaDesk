//! Removes sound tracks and subtitles from a video: ffmpeg copies the rest into
//! a new file as it is, without encoding anything again.

use crate::child::{command, Family};
use crate::media::video::{self, FfStream};
use media_core::library::Entry;
use media_core::media::FileKind;
use media_core::programs::{Program, FFMPEG, FFPROBE};
use media_core::tools::{Job, Run, Tool};
use serde::Deserialize;
use serde_json::Value;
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

pub(crate) struct RemoveTracks;

#[derive(Deserialize)]
struct Options {
    /// The numbers of the tracks to leave out, as ffprobe counts them.
    without: Vec<u32>,
}

impl Tool for RemoveTracks {
    fn id(&self) -> &'static str {
        "tool:remove-tracks"
    }

    fn label(&self) -> &'static str {
        "Remove tracks"
    }

    fn doing(&self) -> &'static str {
        "Removing tracks"
    }

    fn what(&self) -> &'static str {
        "Videos: a new file without the sound tracks and subtitles you leave out"
    }

    fn accepts(&self, file: &Entry) -> bool {
        file.kind == FileKind::Video && format_of(&file.name).is_some()
    }

    fn needs(&self) -> &'static [Program] {
        &[FFMPEG, FFPROBE]
    }

    fn extension(&self, file: &Entry, _: &Value) -> String {
        extension(&file.name).to_string()
    }

    fn run(&self, run: &Run) -> Result<Option<String>, String> {
        let [ffmpeg, ffprobe] = run.programs else { return Err("ffmpeg wasn't found".into()) };
        let Options { without } = Options::deserialize(run.options).map_err(|e| e.to_string())?;
        let format = format_of(&run.file.name).ok_or("this type of file can't be written")?;
        let before = video::read(ffprobe, &run.file.path)?;
        let streams = before.streams();
        check(streams, &without)?;

        let covers = Covers::take(ffmpeg, run.file, streams, format, run.job)?;
        let mut arguments: Vec<OsString> = ["-xerror", "-stats_period", "0.25", "-progress", "pipe:1", "-i"].map(Into::into).into();
        arguments.push(run.file.path.clone().into());
        arguments.extend(mapping(streams, &without, format, &covers.0));
        arguments.push(run.output.into());
        let gone: u64 = streams.iter().filter(|stream| without.contains(&stream.index)).filter_map(FfStream::bytes).sum();
        let said = ffmpeg_run(ffmpeg, &arguments, run.file.size.saturating_sub(gone), run.job)?;

        let after = video::read(ffprobe, run.output).map_err(|_| "the new file can't be read")?;
        compare(&kept(streams, &without, format), after.streams())?;
        is_whole(&kept(streams, &without, format), before.seconds(), after.seconds())?;
        Ok(trouble(&said).map(|line| format!("the original may be damaged or still downloading, so it stays (ffmpeg: {line})")))
    }
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

/// What ffmpeg calls the container of a file with this name.
fn format_of(name: &str) -> Option<&'static str> {
    let extension = extension(name).to_lowercase();
    FORMATS.iter().find(|(known, _)| *known == extension).map(|(_, format)| *format)
}

/// Fails unless there is something to leave out, and only sound tracks and subtitles.
fn check(streams: &[FfStream], without: &[u32]) -> Result<(), String> {
    let may_go = |index: &u32| {
        let stream = streams.iter().find(|stream| stream.index == *index);
        stream.is_some_and(|stream| ["audio", "subtitle"].contains(&stream.codec_type.as_str()))
    };
    match without {
        [] => Err("no track was left out".into()),
        _ if without.iter().all(may_go) => Ok(()),
        _ => Err("its tracks aren't those that were shown".into()),
    }
}

/// The tracks that stay. MP4 keeps the names of its chapters in a track too, which
/// ffmpeg writes anew from the chapters.
fn kept<'a>(streams: &'a [FfStream], without: &[u32], format: &str) -> Vec<&'a FfStream> {
    let is_chapters = |stream: &FfStream| {
        ["mp4", "mov"].contains(&format) && stream.codec_type == "data" && stream.codec_tag_string.as_deref() == Some("text")
    };
    streams.iter().filter(|stream| !without.contains(&stream.index) && !is_chapters(stream)).collect()
}

/// What tells ffmpeg to copy the tracks that stay, marked as they were, and the
/// chapters and tags. The `covers` of a Matroska file are attached again.
fn mapping(streams: &[FfStream], without: &[u32], format: &str, covers: &[(u32, PathBuf)]) -> Vec<OsString> {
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
        add(format!("-disposition:{number}"), marks(stream).into());
    }
    for (number, (index, path)) in covers.iter().enumerate() {
        add("-attach".into(), path.into());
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

/// How ffmpeg is told the marks of a track. ffprobe calls the cover of an MP4 a
/// set of thumbnails as well, and as such it wouldn't be written as a cover.
fn marks(stream: &FfStream) -> String {
    if stream.is("attached_pic") {
        return "attached_pic".into();
    }
    let marks: Vec<_> = stream.disposition.iter().filter(|(_, set)| **set != 0).map(|(mark, _)| mark.as_str()).collect();
    if marks.is_empty() { "0".into() } else { marks.join("+") }
}

/// The covers of a Matroska file, each in a file of its own while this lives:
/// ffmpeg reads them as pictures, and would write them as one more video track.
struct Covers(Vec<(u32, PathBuf)>);

impl Covers {
    fn take(ffmpeg: &Path, file: &Entry, streams: &[FfStream], format: &str, job: &Job) -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let mut covers = Covers(Vec::new());
        if format != "matroska" {
            return Ok(covers);
        }
        for stream in streams.iter().filter(|stream| stream.is("attached_pic")) {
            let name = format!("mediadesk-{}-{}.cover", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
            let path = std::env::temp_dir().join(name);
            let mut arguments: Vec<OsString> = vec!["-i".into(), file.path.clone().into()];
            arguments.extend(["-map".into(), format!("0:{}", stream.index).into()]);
            arguments.extend(["-c", "copy", "-frames:v", "1", "-f", "image2", "-update", "1", "-y"].map(Into::into));
            arguments.push(path.clone().into());
            covers.0.push((stream.index, path));
            ffmpeg_run(ffmpeg, &arguments, 0, job).map_err(|e| format!("its cover can't be read: {e}"))?;
        }
        Ok(covers)
    }
}

impl Drop for Covers {
    fn drop(&mut self) {
        for (_, path) in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Runs ffmpeg until it ends or the job is cancelled, and returns what it said. `size` is about what it writes.
fn ffmpeg_run(ffmpeg: &Path, arguments: &[OsString], size: u64, job: &Job) -> Result<Vec<String>, String> {
    let mut command = command(ffmpeg);
    command.args(["-hide_banner", "-nostdin", "-v", "error"]).args(arguments);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| format!("ffmpeg can't be started: {e}"))?;
    let family = Family::of(Some(child.as_raw_handle()));
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        scope.spawn(|| follow(stdout, size, job));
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

/// Tells the job how much of the file is written; 100 is for one that is done.
fn follow(stdout: Option<impl Read>, size: u64, job: &Job) {
    let Some(stdout) = stdout else { return };
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let written = line.strip_prefix("total_size=").and_then(|written| written.trim().parse::<u64>().ok());
        if let Some(written) = written.filter(|_| size > 0) {
            job.progress((written.saturating_mul(100) / size).min(99) as u8);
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
fn trouble(said: &[String]) -> Option<&String> {
    const READERS: [&str; 4] = ["[in#", "[matroska,webm @", "[mov,mp4,", "[avi @"];
    said.iter().find(|line| READERS.iter().any(|reader| line.starts_with(reader)) && !line.contains("chapter track"))
}

/// Fails unless the new file has the tracks that were to stay.
fn compare(kept: &[&FfStream], made: &[FfStream]) -> Result<(), String> {
    let looks = |stream: &FfStream| {
        let hdr = stream.color_transfer.clone().filter(|curve| ["smpte2084", "arib-std-b67"].contains(&curve.as_str()));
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
fn is_whole(kept: &[&FfStream], before: Option<f64>, after: Option<f64>) -> Result<(), String> {
    let (Some(before), Some(after)) = (before, after) else { return Ok(()) };
    let timed = kept.iter().filter(|stream| ["video", "audio", "subtitle"].contains(&stream.codec_type.as_str()) && !stream.is("attached_pic"));
    let longest = timed.map(|stream| stream.seconds()).try_fold(0.0, |most: f64, secs| secs.map(|secs| most.max(secs)));
    let expected = longest.map_or(before, |longest| longest.min(before));
    if after + (expected * 0.1).clamp(1.0, 10.0) >= expected {
        return Ok(());
    }
    Err(format!("the new file came out {after:.0} s long instead of {expected:.0} s: the original may be damaged or still downloading"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(index: u32, kind: &str, marks: &[&str], tags: &[(&str, &str)]) -> FfStream {
        let mut stream = FfStream::default();
        (stream.index, stream.codec_type) = (index, kind.into());
        stream.disposition = marks.iter().map(|mark| (mark.to_string(), 1)).collect();
        stream.tags = tags.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect();
        stream
    }

    fn film() -> Vec<FfStream> {
        vec![
            stream(0, "video", &[], &[("DURATION", "00:01:40.0")]),
            stream(1, "audio", &["default"], &[("DURATION", "00:02:00.0")]),
            stream(2, "audio", &[], &[("DURATION", "00:01:40.5")]),
            stream(3, "subtitle", &["forced", "default"], &[("DURATION", "00:01:30.0")]),
            stream(4, "video", &["attached_pic"], &[("filename", "cover.jpg"), ("mimetype", "image/jpeg")]),
        ]
    }

    fn text(arguments: Vec<OsString>) -> String {
        arguments.iter().map(|one| one.to_string_lossy()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn copies_what_stays_with_its_marks() {
        let covers = [(4, PathBuf::from("c.tmp"))];
        assert_eq!(
            text(mapping(&film(), &[1], "matroska", &covers)),
            "-map 0:0 -map 0:2 -map 0:3 -disposition:0 0 -disposition:1 0 -disposition:2 default+forced \
             -attach c.tmp -metadata:s:3 filename=cover.jpg -metadata:s:3 mimetype=image/jpeg \
             -map_metadata 0 -map_chapters 0 -c copy -strict unofficial -f matroska -y"
        );
        let mut mp4 = film();
        mp4.push(stream(5, "data", &[], &[]));
        mp4[5].codec_tag_string = Some("text".into());
        mp4[4].disposition.insert("timed_thumbnails".into(), 1);
        let mapped = text(mapping(&mp4, &[3], "mp4", &[]));
        assert!(mapped.contains("-map 0:4 -disposition:0") && mapped.contains("-disposition:3 attached_pic -map_metadata"));
    }

    #[test]
    fn leaves_out_only_sound_and_subtitles() {
        assert!(check(&film(), &[1, 3]).is_ok());
        for without in [&[][..], &[0], &[1, 4], &[9]] {
            assert!(check(&film(), without).is_err(), "{without:?}");
        }
        assert_eq!(["a.MKV", "b.m4v", "c.ts", "mkv"].map(format_of), [Some("matroska"), Some("mp4"), None, None]);
    }

    #[test]
    fn hears_only_about_the_original() {
        let said = ["[mp4 @ 01] Application provided duration is invalid", "[mov,mp4,m4a @ 02] Referenced QT chapter track not found"];
        let mut said: Vec<String> = said.map(String::from).into();
        assert_eq!(trouble(&said), None);
        said.push("[matroska,webm @ 03] 0x00 at pos 5 invalid as first byte of an EBML number".into());
        assert_eq!(trouble(&said), said.last());
    }

    #[test]
    fn notices_what_is_missing_from_the_new_file() {
        let (film, all) = (film(), |without: &[u32]| kept(&film(), without, "matroska").into_iter().cloned().collect::<Vec<_>>());
        let wanted = kept(&film, &[1], "matroska");
        assert!(compare(&wanted, &all(&[1])).is_ok());
        assert!(compare(&wanted, &all(&[1, 3])).is_err());
        let mut as_video = all(&[1]);
        as_video.last_mut().unwrap().disposition.clear();
        assert!(compare(&wanted, &as_video).is_err());

        // The track that lasted longest is the one that went.
        assert!(is_whole(&wanted, Some(120.0), Some(100.5)).is_ok());
        assert!(is_whole(&wanted, Some(120.0), Some(60.0)).is_err());
        assert!(is_whole(&kept(&film, &[2], "matroska"), Some(120.0), Some(100.5)).is_err());
        assert!(is_whole(&wanted, Some(120.0), None).is_ok());
    }
}
