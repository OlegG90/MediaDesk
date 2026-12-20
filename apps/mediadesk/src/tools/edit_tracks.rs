//! Removes sound tracks and subtitles from a video, and changes the names,
//! languages and marks of those that stay: ffmpeg copies them into a new file as
//! they are, without encoding anything again. When nothing is removed,
//! mkvpropedit can change a Matroska file itself.

use crate::child::{command, Family};
use crate::media::video::{self, FfStream};
use media_core::library::Entry;
use media_core::media::FileKind;
use media_core::programs::{Program, FFMPEG, FFPROBE, MKVPROPEDIT};
use media_core::tools::{Job, Run, Tool};
use serde::Deserialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::File;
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

pub(crate) struct EditTracks;

/// What the window chose. With `inFile` the user was told that the file itself
/// is changed; `is_edit` reads that.
#[derive(Deserialize)]
struct Options {
    /// The numbers of the tracks to leave out, as ffprobe counts them.
    without: Vec<u32>,
    changes: Vec<Change>,
}

/// What is to be different about a track that stays.
#[derive(Default, Deserialize)]
struct Change {
    index: u32,
    /// Empty for none.
    name: Option<String>,
    /// Its code of three letters, `und` for none.
    language: Option<String>,
    default: Option<bool>,
    forced: Option<bool>,
}

impl Tool for EditTracks {
    fn id(&self) -> &'static str {
        "tool:edit-tracks"
    }

    fn label(&self) -> &'static str {
        "Edit tracks"
    }

    fn doing(&self) -> &'static str {
        "Editing tracks"
    }

    fn what(&self) -> &'static str {
        "Videos: leaves out sound tracks and subtitles, or changes their names, languages and marks"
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
        let Options { without, changes } = Options::deserialize(run.options).map_err(|e| e.to_string())?;
        let format = format_of(&run.file.name).ok_or("this type of file can't be written")?;
        let before = video::read(ffprobe, &run.file.path)?;
        let streams = before.streams();
        check(streams, &without, &changes)?;

        let covers = Covers::take(ffmpeg, run.file, streams, format, run.job)?;
        let mut arguments: Vec<OsString> = ["-xerror", "-stats_period", "0.25", "-progress", "pipe:1", "-i"].map(Into::into).into();
        arguments.push(run.file.path.clone().into());
        arguments.extend(mapping(streams, &without, &changes, format, &covers.0));
        arguments.push(run.output.into());
        let gone: u64 = streams.iter().filter(|stream| without.contains(&stream.index)).filter_map(FfStream::bytes).sum();
        let said = ffmpeg_run(ffmpeg, &arguments, run.file.size.saturating_sub(gone), run.job)?;

        let after = video::read(ffprobe, run.output).map_err(|_| "the new file can't be read")?;
        let kept = kept(streams, &without, format);
        compare(&kept, after.streams())?;
        is_whole(&kept, before.seconds(), after.seconds())?;
        // Those left out don't count any more.
        let place = |index: u32| editable(streams).filter(|stream| !without.contains(&stream.index)).position(|stream| stream.index == index);
        if let Some(what) = unmade(&changes, after.streams(), place) {
            return Err(format!("{what} can't be changed in this type of file, so the new file wasn't kept"));
        }
        Ok(trouble(&said).map(|line| format!("the original may be damaged or still downloading, so it stays (ffmpeg: {line})")))
    }

    fn editor(&self, file: &Entry) -> Option<&'static Program> {
        ["matroska", "webm"].contains(&format_of(&file.name)?).then_some(&MKVPROPEDIT)
    }

    fn is_edit(&self, options: &Value) -> bool {
        options["inFile"] == true
    }

    fn edit(&self, run: &Run) -> Result<Option<String>, String> {
        let [mkvpropedit, _, ffprobe] = run.programs else { return Err("mkvpropedit wasn't found".into()) };
        let Options { without, changes } = Options::deserialize(run.options).map_err(|e| e.to_string())?;
        if !without.is_empty() {
            return Err("tracks can't be removed from the file itself".into());
        }
        let before = video::read(ffprobe, &run.file.path)?;
        let streams = before.streams();
        check(streams, &without, &changes)?;
        // For ffprobe these are subtitles; mkvpropedit counts them apart, and would change another track.
        if editable(streams).any(|stream| stream.is("descriptions") || stream.is("metadata")) {
            return Err("left alone, MKVToolNix counts its tracks in another way".into());
        }
        mkvpropedit_run(mkvpropedit, &run.file.path, &edits(streams, &changes))?;

        let Ok(after) = video::read(ffprobe, &run.file.path) else { return Ok(Some("it was changed, but can't be read now".into())) };
        let place = |index: u32| editable(streams).position(|stream| stream.index == index);
        Ok(unmade(&changes, after.streams(), place).map(|what| format!("{what} didn't come out as chosen")))
    }
}

/// The tracks that can be left out or changed.
fn editable(streams: &[FfStream]) -> impl Iterator<Item = &FfStream> {
    streams.iter().filter(|stream| ["audio", "subtitle"].contains(&stream.codec_type.as_str()))
}

fn is_editable(streams: &[FfStream], index: u32) -> bool {
    editable(streams).any(|stream| stream.index == index)
}

/// What of the changes isn't there. `place` tells which of the sound tracks and
/// subtitles of the file a track is now.
fn unmade(changes: &[Change], after: &[FfStream], place: impl Fn(u32) -> Option<usize>) -> Option<&'static str> {
    changes.iter().find_map(|change| {
        let Some(stream) = place(change.index).and_then(|place| editable(after).nth(place)) else { return Some("a track") };
        let differs = |wanted: Option<bool>, mark: &str| wanted.is_some_and(|wanted| wanted != stream.is(mark));
        if change.name.as_ref().is_some_and(|name| name.trim() != stream.tag("title").unwrap_or_default()) {
            return Some("the name of a track");
        }
        if change.language.as_ref().is_some_and(|language| language != stream.tag("language").unwrap_or("und")) {
            return Some("the language of a track");
        }
        (differs(change.default, "default") || differs(change.forced, "forced")).then_some("the marks of a track")
    })
}

/// The changes as mkvpropedit is told them. It counts the tracks of each kind from one.
fn edits(streams: &[FfStream], changes: &[Change]) -> Vec<String> {
    let mut arguments = Vec::new();
    for change in changes {
        let Some(stream) = streams.iter().find(|stream| stream.index == change.index) else { continue };
        let number = streams.iter().filter(|other| other.codec_type == stream.codec_type && other.index <= stream.index).count();
        arguments.extend(["--edit".into(), format!("track:{}{number}", &stream.codec_type[..1])]);
        match change.name.as_deref().map(str::trim) {
            Some("") => arguments.extend(["--delete".into(), "name".into()]),
            Some(name) => arguments.extend(["--set".into(), format!("name={name}")]),
            None => {}
        }
        if let Some(language) = &change.language {
            arguments.extend(["--set".into(), format!("language={language}")]);
        }
        for (flag, on) in [("flag-default", change.default), ("flag-forced", change.forced)] {
            arguments.extend(on.into_iter().flat_map(|on| ["--set".into(), format!("{flag}={}", on as u8)]));
        }
    }
    arguments
}

/// Runs mkvpropedit to its end, also when the app closes meanwhile: a file
/// written half way would be lost. So what it says goes to a file, not to the app.
fn mkvpropedit_run(mkvpropedit: &Path, file: &Path, edits: &[String]) -> Result<(), String> {
    let said = Temporary::new("txt");
    let output = File::create(&said.0).map_err(|e| e.to_string())?;
    let mut command = command(mkvpropedit);
    command.args(["--ui-language", "en", "--output-charset", "UTF-8"]).arg(file).args(edits);
    command.stdin(Stdio::null()).stdout(output).stderr(Stdio::null());
    let status = command.status().map_err(|e| format!("mkvpropedit can't be started: {e}"))?;
    // 1 means that it warned of something.
    if matches!(status.code(), Some(0 | 1)) {
        return Ok(());
    }
    let said = std::fs::read(&said.0).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    if said.contains("could not be opened for writing") {
        return Err("it can't be changed: it is open in another program, or write-protected".into());
    }
    let error = said.lines().find_map(|line| line.strip_prefix("Error: "));
    Err(error.map_or(format!("mkvpropedit ended with {status}"), |error| format!("mkvpropedit: {error}")))
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

/// What ffmpeg calls the container of a file with this name.
fn format_of(name: &str) -> Option<&'static str> {
    let extension = extension(name).to_lowercase();
    FORMATS.iter().find(|(known, _)| *known == extension).map(|(_, format)| *format)
}

/// Fails unless there is something to do, and only with sound tracks and subtitles.
fn check(streams: &[FfStream], without: &[u32], changes: &[Change]) -> Result<(), String> {
    if without.is_empty() && changes.is_empty() {
        return Err("no track was left out or changed".into());
    }
    let stays = |change: &Change| is_editable(streams, change.index) && !without.contains(&change.index);
    if without.iter().all(|index| is_editable(streams, *index)) && changes.iter().all(stays) {
        return Ok(());
    }
    Err("its tracks aren't those that were shown".into())
}

/// The tracks that stay. MP4 keeps the names of its chapters in a track too, which
/// ffmpeg writes anew from the chapters.
fn kept<'a>(streams: &'a [FfStream], without: &[u32], format: &str) -> Vec<&'a FfStream> {
    let is_chapters = |stream: &FfStream| {
        ["mp4", "mov"].contains(&format) && stream.codec_type == "data" && stream.codec_tag_string.as_deref() == Some("text")
    };
    streams.iter().filter(|stream| !without.contains(&stream.index) && !is_chapters(stream)).collect()
}

/// What tells ffmpeg to copy the tracks that stay, as they were but for the
/// changes, and the chapters and tags. The `covers` of a Matroska file are attached again.
fn mapping(streams: &[FfStream], without: &[u32], changes: &[Change], format: &str, covers: &[(u32, Temporary)]) -> Vec<OsString> {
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
struct Temporary(PathBuf);

impl Temporary {
    /// Only makes up the name.
    fn new(extension: &str) -> Self {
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
struct Covers(Vec<(u32, Temporary)>);

impl Covers {
    fn take(ffmpeg: &Path, file: &Entry, streams: &[FfStream], format: &str, job: &Job) -> Result<Self, String> {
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
            ffmpeg_run(ffmpeg, &arguments, 0, job).map_err(|e| format!("its cover can't be read: {e}"))?;
        }
        Ok(covers)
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
        let covers = [(4, Temporary("c.tmp".into()))];
        assert_eq!(
            text(mapping(&film(), &[1], &[], "matroska", &covers)),
            "-map 0:0 -map 0:2 -map 0:3 -disposition:0 0 -disposition:1 0 -disposition:2 default+forced \
             -attach c.tmp -metadata:s:3 filename=cover.jpg -metadata:s:3 mimetype=image/jpeg \
             -map_metadata 0 -map_chapters 0 -c copy -strict unofficial -f matroska -y"
        );
        let mut mp4 = film();
        mp4.push(stream(5, "data", &[], &[]));
        mp4[5].codec_tag_string = Some("text".into());
        mp4[4].disposition.insert("timed_thumbnails".into(), 1);
        let mapped = text(mapping(&mp4, &[3], &[], "mp4", &[]));
        assert!(mapped.contains("-map 0:4 -disposition:0") && mapped.contains("-disposition:3 attached_pic -map_metadata"));
    }

    /// The second sound track gets a name and is the default one, the subtitles lose theirs.
    fn changes() -> [Change; 2] {
        let (name, language) = (Some(" Дубляж ".into()), Some("ukr".into()));
        [
            Change { index: 2, name, language, default: Some(true), forced: None },
            Change { index: 3, name: Some(String::new()), default: Some(false), ..Default::default() },
        ]
    }

    #[test]
    fn changes_names_languages_and_marks() {
        let streams = film();
        assert_eq!(
            edits(&streams, &changes()).join(" "),
            "--edit track:a2 --set name=Дубляж --set language=ukr --set flag-default=1 \
             --edit track:s1 --delete name --set flag-default=0"
        );
        let mut mp4 = film();
        mp4[1].tags.insert("title".into(), "Original".into());
        assert!(text(mapping(&mp4, &[], &changes(), "mp4", &[])).contains(
            "-disposition:1 default -metadata:s:1 title=Original -disposition:2 default -metadata:s:2 title=Дубляж \
             -metadata:s:2 language=ukr -disposition:3 forced -metadata:s:3 title= "
        ));
    }

    #[test]
    fn notices_a_change_that_is_not_there() {
        // The first sound track went, so the second one is the first now.
        let place = |index: u32| index.checked_sub(2).map(|place| place as usize);
        let mut after = film();
        after.remove(1);
        after[1] = stream(1, "audio", &["default"], &[("title", "Дубляж"), ("language", "ukr")]);
        after[2] = stream(2, "subtitle", &["forced"], &[]);
        assert_eq!(unmade(&changes(), &after, place), None);
        after[2].tags.insert("title".into(), "Still".into());
        assert_eq!(unmade(&changes(), &after, place), Some("the name of a track"));
        after[1].disposition.clear();
        assert_eq!(unmade(&changes(), &after, place), Some("the marks of a track"));
        assert_eq!(unmade(&changes(), &after[..1], place), Some("a track"));
    }

    #[test]
    fn leaves_out_only_sound_and_subtitles() {
        assert!(check(&film(), &[1, 3], &[]).is_ok());
        for without in [&[][..], &[0], &[1, 4], &[9]] {
            assert!(check(&film(), without, &[]).is_err(), "{without:?}");
        }
        let change = |index| [Change { index, ..Default::default() }];
        assert!(check(&film(), &[1], &change(2)).is_ok());
        assert!([0, 1, 4].iter().all(|index| check(&film(), &[1], &change(*index)).is_err()));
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
