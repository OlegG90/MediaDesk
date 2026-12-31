//! Makes a smaller file of a video: ffmpeg encodes the picture again, in fewer
//! pixels if the user chose so, and the sound tracks that keep every detail.
//! All else is copied as it is.

use super::ffmpeg::{
    compare, extension, ffmpeg_run, format_of, is_whole, kept, mapping, picture_is_whole, trouble, Covers, Temporary, Toward, TELLING,
};
use crate::media::video::{self, FfStream};
use media_core::library::{Entry, PART};
use media_core::media::FileKind;
use media_core::programs::{Program, FFMPEG, FFPROBE};
use media_core::tools::{Run, Tool};
use serde::Deserialize;
use serde_json::Value;
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

pub(crate) struct Convert;

/// What the window chose.
#[derive(Deserialize)]
struct Options {
    /// The lines of the new picture, one of `SIZES`; without it the picture keeps its size.
    lines: Option<u32>,
    codec: Codec,
    quality: Quality,
    /// The bits a second for the graphics chip, which has no quality of its own
    /// to aim at. Without them the processor encodes.
    chip: Option<u64>,
    /// The numbers of the sound tracks to compress, as ffprobe counts them.
    sound: Vec<u32>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Codec {
    Hevc,
    H264,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Quality {
    Small,
    Even,
    Fine,
}

/// The sizes to choose from, as the long and the short side of the picture.
const SIZES: &[(u32, u32)] = &[(1920, 1080), (1280, 720), (854, 480)];
/// The sound a compressed track gets.
const SOUND: &str = "eac3";
/// Less than this isn't a picture, more than this no chip takes.
const CHIP_BITS: std::ops::RangeInclusive<u64> = 100_000..=200_000_000;

impl Tool for Convert {
    fn id(&self) -> &'static str {
        "tool:convert"
    }

    fn label(&self) -> &'static str {
        "Convert to a smaller file"
    }

    fn doing(&self) -> &'static str {
        "Converting"
    }

    fn what(&self) -> &'static str {
        "Encode the picture again to save space, in fewer pixels if you like"
    }

    fn takes(&self) -> &'static [&'static str] {
        &["Video"]
    }

    fn accepts(&self, file: &Entry) -> bool {
        file.kind == FileKind::Video && format_of(&file.name).is_some()
    }

    fn needs(&self) -> &'static [Program] {
        &[FFMPEG, FFPROBE]
    }

    /// WebM and AVI don't take what is written, so those become Matroska.
    fn extension(&self, file: &Entry, _: &Value) -> String {
        if matches!(format_of(&file.name), Some("webm" | "avi")) { "mkv".into() } else { extension(&file.name).into() }
    }

    fn run(&self, run: &Run) -> Result<Option<String>, String> {
        let [ffmpeg, ffprobe] = run.programs else { return Err("ffmpeg wasn't found".into()) };
        let options = Options::deserialize(run.options).map_err(|e| e.to_string())?;
        let from = format_of(&run.file.name).ok_or("this type of file can't be converted")?;
        let format = if is_mp4(from) { from } else { "matroska" };
        let before = video::read(ffprobe, &run.file.path)?;
        let streams = before.streams();
        let picture = check(streams, &options)?;
        let covers = Covers::take(ffmpeg, run.file, streams, from, run.job)?;
        let secs = before.seconds().unwrap_or_default();

        let begin = || TELLING.map(OsString::from).to_vec();
        let mut said = Vec::new();
        let mut arguments = begin();
        arguments.extend(["-i".into(), run.file.path.clone().into()]);
        let plan = Plan { streams, picture, options: &options, format };
        let frames = options.chip.map(|_| Frames::new());
        // The chip leaves out what Matroska needs at the start of a track. MP4
        // does without, and from there the picture can be copied.
        if options.chip.is_some() && format == "matroska" {
            const ENCODED: u8 = 90;
            let only = Part::beside(run.output)?;
            arguments.extend(["-map".into(), format!("0:{}", picture.index).into()]);
            arguments.extend(plan.picture_as(0));
            arguments.extend(frames.iter().flat_map(|frames| frames.counted(0)));
            arguments.extend(["-f", "mp4", "-y"].map(Into::into));
            arguments.push(only.0.clone().into());
            said.extend(ffmpeg_run(ffmpeg, &arguments, Toward::Seconds(secs, 0, ENCODED), run.job)?);
            if let Some(frames) = &frames {
                frames.check()?;
            }

            arguments = begin();
            for input in [&run.file.path, &only.0] {
                arguments.extend(["-i".into(), input.into()]);
            }
            arguments.extend(plan.with_picture_from(1, &covers));
            arguments.push(run.output.into());
            said.extend(ffmpeg_run(ffmpeg, &arguments, Toward::Seconds(secs, ENCODED, 99), run.job)?);
        } else {
            arguments.extend(plan.all(&covers));
            let number = plan.number(picture.index, &covers);
            arguments.extend(frames.iter().flat_map(|frames| frames.counted(number)));
            arguments.push(run.output.into());
            said.extend(ffmpeg_run(ffmpeg, &arguments, Toward::Seconds(secs, 0, 99), run.job)?);
            if let Some(frames) = &frames {
                frames.check()?;
            }
        }

        let after = video::read(ffprobe, run.output).map_err(|_| "the new file can't be read")?;
        let wanted = plan.wanted();
        let wanted: Vec<_> = wanted.iter().collect();
        compare(&wanted, after.streams())?;
        is_whole(&wanted, before.seconds(), after.seconds())?;
        picture_is_whole(picture, before.seconds(), after.streams())?;
        if run.output.metadata().map_err(|e| e.to_string())?.len() >= run.file.size {
            return Err("the new file came out no smaller, so it wasn't kept".into());
        }
        Ok(trouble(&said).map(|line| format!("the original may be damaged or still downloading, so it stays (ffmpeg: {line})")))
    }
}

fn is_mp4(format: &str) -> bool {
    ["mp4", "mov"].contains(&format)
}

/// The picture to encode, unless the choice doesn't fit the file.
fn check<'a>(streams: &'a [FfStream], options: &Options) -> Result<&'a FfStream, String> {
    let mut pictures = streams.iter().filter(|stream| stream.codec_type == "video" && !stream.is("attached_pic"));
    let picture = pictures.next().ok_or("it has no picture")?;
    if pictures.next().is_some() {
        return Err("left alone, it has more than one picture".into());
    }
    if picture.is_hdr() {
        return Err("left alone, HDR can't be converted yet".into());
    }
    if let Some(lines) = options.lines {
        let (long, short) = size_of_lines(lines)?;
        let (Some(width), Some(height)) = (picture.width, picture.height) else { return Err("the size of its picture isn't known".into()) };
        if width.max(height) <= long && width.min(height) <= short {
            return Err(format!("left alone, its picture isn't bigger than {lines}p"));
        }
    }
    if options.chip.is_some_and(|bits| !CHIP_BITS.contains(&bits)) {
        return Err("this isn't a bitrate for a picture".into());
    }
    let is_sound = |index: &u32| streams.iter().any(|stream| stream.index == *index && stream.codec_type == "audio");
    if !options.sound.iter().all(is_sound) {
        return Err("its tracks aren't those that were shown".into());
    }
    Ok(picture)
}

fn size_of_lines(lines: u32) -> Result<(u32, u32), String> {
    SIZES.iter().find(|(_, short)| *short == lines).copied().ok_or_else(|| "this isn't one of the sizes".into())
}

/// The new file: what of the original goes into it, and how.
struct Plan<'a> {
    streams: &'a [FfStream],
    picture: &'a FfStream,
    options: &'a Options,
    format: &'static str,
}

impl Plan<'_> {
    /// Everything out of the original, encoded where it is to be.
    fn all(&self, covers: &Covers) -> Vec<OsString> {
        let mut arguments = mapping(self.streams, &[], &[], self.format, &covers.0);
        arguments.extend(self.picture_as(self.number(self.picture.index, covers)));
        arguments.extend(self.sound(covers));
        arguments
    }

    /// The same with the picture copied out of another input, where it is the only track.
    fn with_picture_from(&self, input: u32, covers: &Covers) -> Vec<OsString> {
        let mut arguments = mapping(self.streams, &[], &[], self.format, &covers.0);
        let there = OsString::from(format!("0:{}", self.picture.index));
        if let Some(from) = arguments.iter_mut().find(|argument| **argument == there) {
            *from = format!("{input}:0").into();
        }
        let number = self.number(self.picture.index, covers);
        // They came with the track. What MP4 calls its writer goes.
        for tag in ["title", "language"] {
            arguments.extend(self.picture.tag(tag).into_iter().flat_map(|value| set(number, tag, value)));
        }
        arguments.extend(["handler_name", "vendor_id"].iter().flat_map(|tag| set(number, tag, "")));
        arguments.extend(self.sound(covers));
        arguments
    }

    /// How the picture is encoded, as the track of this number.
    fn picture_as(&self, number: usize) -> Vec<OsString> {
        let Options { lines, codec, quality, chip, .. } = self.options;
        let mut arguments = Vec::new();
        let mut add = |name: &str, value: String| arguments.extend([format!("-{name}:{number}").into(), value.into()]);
        let mut filters = Vec::new();
        if self.picture.is_interlaced() {
            filters.push("bwdif=mode=send_frame".to_string());
        }
        if let Some((long, short)) = lines.and_then(|lines| size_of_lines(lines).ok()) {
            // ffmpeg turns a film shot upright before this, so only here the sides are certain.
            filters.push(format!(
                "scale=w='if(gte(iw,ih),{long},{short})':h='if(gte(iw,ih),{short},{long})':\
                 force_original_aspect_ratio=decrease:force_divisible_by=2"
            ));
        }
        if !filters.is_empty() {
            add("filter", filters.join(","));
        }
        // Frames keep their times: a phone's film has them at any distance.
        add("fps_mode", "vfr".into());
        match chip {
            Some(bits) => {
                add("c", if *codec == Codec::Hevc { "hevc_mf" } else { "h264_mf" }.into());
                add("hw_encoding", "1".into());
                // The other kinds of control leave out frames to keep to the bitrate.
                add("rate_control", "u_vbr".into());
                add("b", bits.to_string());
                add("pix_fmt", "nv12".into());
            }
            None => {
                let hevc = *codec == Codec::Hevc;
                // H.264 of 10 bits plays hardly anywhere.
                let deep = hevc && self.picture.is_deep();
                add("c", if hevc { "libx265" } else { "libx264" }.into());
                add("preset", "medium".into());
                add("crf", crf(*codec, *quality).to_string());
                add("pix_fmt", if deep { "yuv420p10le" } else { "yuv420p" }.into());
                if hevc {
                    add("x265-params", "log-level=error".into());
                }
            }
        }
        if *codec == Codec::Hevc && is_mp4(self.format) {
            // Apple's players know HEVC only by this name.
            add("tag", "hvc1".into());
        }
        arguments.extend(self.forget(self.picture, number));
        arguments
    }

    /// How the sound tracks are compressed.
    fn sound(&self, covers: &Covers) -> Vec<OsString> {
        let mut arguments = Vec::new();
        for stream in self.streams.iter().filter(|stream| self.options.sound.contains(&stream.index)) {
            let number = self.number(stream.index, covers);
            let channels = stream.channels.unwrap_or(2);
            let bits = match channels {
                1 => "128k",
                2 => "256k",
                _ => "640k",
            };
            let mut add = |name: &str, value: &str| arguments.extend([format!("-{name}:{number}").into(), value.into()]);
            add("c", SOUND);
            add("b", bits);
            if channels > 6 {
                // ffmpeg writes no more of them.
                add("ac", "6");
            }
            if let Some(name) = stream.tag("title") {
                let still = name_without_format(name, channels > 6);
                if still != name.trim() {
                    arguments.extend(set(number, "title", &still));
                }
            }
            arguments.extend(self.forget(stream, number));
        }
        arguments
    }

    /// Takes off a track the sizes that mkvmerge noted of the old one.
    fn forget(&self, stream: &FfStream, number: usize) -> Vec<OsString> {
        stream.statistics().flat_map(|tag| set(number, tag, "")).collect()
    }

    /// The number of a track in the new file, where the attached covers come last.
    fn number(&self, index: u32, covers: &Covers) -> usize {
        let is_cover = |stream: &FfStream| covers.0.iter().any(|(index, _)| *index == stream.index);
        let copied = kept(self.streams, &[], self.format).into_iter().filter(|stream| !is_cover(stream));
        copied.take_while(|stream| stream.index != index).count()
    }

    /// The tracks as they are to come out.
    fn wanted(&self) -> Vec<FfStream> {
        let as_made = |stream: &FfStream| {
            let mut stream = stream.clone();
            if stream.index == self.picture.index {
                stream.codec_name = Some(if self.options.codec == Codec::Hevc { "hevc" } else { "h264" }.into());
            } else if self.options.sound.contains(&stream.index) {
                stream.codec_name = Some(SOUND.into());
            }
            stream
        };
        kept(self.streams, &[], self.format).into_iter().map(as_made).collect()
    }
}

/// The name of a sound track without what it says of the old format, such as
/// `DTS-HD MA 5.1`; `fewer` when it loses channels as well. The rest stays.
fn name_without_format(name: &str, fewer: bool) -> String {
    const FORMATS: [&str; 8] = ["truehd", "true-hd", "flac", "alac", "pcm", "lpcm", "atmos", "lossless"];
    // These say nothing of a format by themselves.
    const DETAILS: [&str; 15] =
        ["ma", "hra", "hd", "master", "audio", "dolby", "kbps", "mbps", "kb", "mb", "s", "khz", "bit", "bits", "ch"];
    let is_format = |word: &str| FORMATS.contains(&word) || word.starts_with("dts");
    let is_layout = |word: &str| matches!(word.trim_end_matches("ch").as_bytes(), [a, b'.', b] if a.is_ascii_digit() && b.is_ascii_digit());
    let is_measure = |word: &str| {
        let unit = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.').trim_start_matches('-');
        let digits = word.len() - unit.len();
        digits > 0 && (DETAILS.contains(&unit) || unit.is_empty() && (digits > 2 || ["16", "24", "48", "96"].contains(&word)))
    };

    // The words, and what is between them.
    let mut parts: Vec<&str> = Vec::new();
    let mut rest = name;
    while let Some(first) = rest.chars().next() {
        let is_word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '.' | '\'' | '’');
        let end = rest.find(|c| is_word(c) != is_word(first)).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        parts.push(part);
        rest = after;
    }
    let words = || parts.iter().map(|part| part.to_lowercase());
    let has_format = words().any(|word| is_format(&word));
    let goes = |word: &str| {
        is_format(word) || is_layout(word) && (has_format || fewer) || has_format && (DETAILS.contains(&word) || is_measure(word))
    };
    if !words().any(|word| goes(&word)) {
        return name.trim().into();
    }
    let mut left: String = words().zip(&parts).map(|(word, part)| if goes(&word) { "" } else { part }).collect();

    // Brackets with nothing in them any more, then what joined the words.
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut from = 0;
        while let Some(start) = left[from..].find(open).map(|at| from + at) {
            let Some(end) = left[start..].find(close).map(|at| start + at) else { break };
            if left[start..end].chars().any(char::is_alphanumeric) {
                from = end;
            } else {
                left.replace_range(start..=end, " ");
                from = start;
            }
        }
    }
    let left = left.split_whitespace().collect::<Vec<_>>().join(" ");
    left.trim_matches(|c: char| c.is_whitespace() || "-–—/|,:;@·+&".contains(c)).into()
}

fn set(number: usize, tag: &str, value: &str) -> [OsString; 2] {
    [format!("-metadata:s:{number}").into(), format!("{tag}={value}").into()]
}

/// How much the encoder may leave out: a lower number keeps more. The two count it differently.
fn crf(codec: Codec, quality: Quality) -> u8 {
    let even = if codec == Codec::Hevc { 22 } else { 21 };
    match quality {
        Quality::Small => even + 3,
        Quality::Even => even,
        Quality::Fine => even - 3,
    }
}

/// The frames that go into the graphics chip and those that come out, a line for
/// each: it may leave some out without a word, and the film is as long all the same.
struct Frames {
    before: Temporary,
    after: Temporary,
}

impl Frames {
    fn new() -> Self {
        Frames { before: Temporary::new("frames"), after: Temporary::new("frames") }
    }

    /// What makes ffmpeg count them for the track of this number.
    fn counted(&self, number: usize) -> [OsString; 4] {
        let [before, after] = [&self.before, &self.after].map(|file| file.0.clone().into());
        [format!("-stats_enc_pre:{number}").into(), before, format!("-stats_enc_post:{number}").into(), after]
    }

    fn check(&self) -> Result<(), String> {
        let count = |file: &Temporary| -> Result<usize, String> {
            let file = File::open(&file.0).map_err(|e| format!("its frames can't be counted: {e}"))?;
            Ok(BufReader::new(file).split(b'\n').map_while(Result::ok).filter(|line| !line.is_empty()).count())
        };
        no_gaps(count(&self.before)?, count(&self.after)?)
    }
}

/// Fails when more than a frame in a thousand is gone.
fn no_gaps(before: usize, after: usize) -> Result<(), String> {
    let gone = before.saturating_sub(after);
    if gone <= before / 1000 {
        return Ok(());
    }
    Err(format!("the graphics chip left out {gone} of {before} frames, so the new file wasn't kept: choose the processor"))
}

/// The picture on its way into the new file; it goes with this.
struct Part(PathBuf);

impl Part {
    /// Beside the new file, where the room was looked at.
    fn beside(output: &Path) -> Result<Self, String> {
        let mut name = output.as_os_str().to_owned();
        name.push(format!(".picture{PART}"));
        File::create_new(&name).map_err(|e| e.to_string())?;
        Ok(Part(name.into()))
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn film() -> Vec<FfStream> {
        serde_json::from_value(json!([
            {"index": 0, "codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}},
            {"index": 1, "codec_type": "video", "codec_name": "h264", "width": 1920, "height": 800, "pix_fmt": "yuv420p",
             "tags": {"language": "eng", "BPS-eng": "5000000", "NUMBER_OF_BYTES-eng": "9"}},
            {"index": 2, "codec_type": "audio", "codec_name": "truehd", "channels": 8, "disposition": {"default": 1}},
            {"index": 3, "codec_type": "audio", "codec_name": "ac3", "channels": 6},
            {"index": 4, "codec_type": "subtitle", "codec_name": "subrip"},
        ]))
        .unwrap()
    }

    fn options(options: Value) -> Options {
        let mut all = json!({"lines": null, "codec": "hevc", "quality": "even", "chip": null, "sound": []});
        all.as_object_mut().unwrap().extend(options.as_object().unwrap().clone());
        serde_json::from_value(all).unwrap()
    }

    fn text(arguments: Vec<OsString>) -> String {
        arguments.iter().map(|one| one.to_string_lossy()).collect::<Vec<_>>().join(" ")
    }

    fn plan<'a>(streams: &'a [FfStream], options: &'a Options, format: &'static str) -> Plan<'a> {
        Plan { streams, picture: check(streams, options).unwrap(), options, format }
    }

    #[test]
    fn encodes_the_picture_and_the_chosen_sound_and_copies_the_rest() {
        let (streams, options) = (film(), options(json!({"lines": 720, "sound": [2]})));
        let covers = Covers(vec![(0, Temporary("c.tmp".into()))]);
        let all = text(plan(&streams, &options, "matroska").all(&covers));
        assert!(all.starts_with("-map 0:1 -map 0:2 -map 0:3 -map 0:4 -disposition:0 0 -disposition:1 default"), "{all}");
        // What names a track counts only after the copying of all.
        let (_, encoded) = all.split_once("-c copy ").unwrap();
        assert_eq!(
            encoded,
            "-strict unofficial -f matroska -y \
             -filter:0 scale=w='if(gte(iw,ih),1280,720)':h='if(gte(iw,ih),720,1280)':force_original_aspect_ratio=decrease:force_divisible_by=2 \
             -fps_mode:0 vfr -c:0 libx265 -preset:0 medium -crf:0 22 -pix_fmt:0 yuv420p -x265-params:0 log-level=error \
             -metadata:s:0 BPS-eng= -metadata:s:0 NUMBER_OF_BYTES-eng= -c:1 eac3 -b:1 640k -ac:1 6"
        );
    }

    #[test]
    fn copies_the_picture_the_chip_made() {
        let (streams, options) = (film(), options(json!({"chip": 3_000_000, "codec": "h264"})));
        let covers = Covers(vec![(0, Temporary("c.tmp".into()))]);
        let plan = plan(&streams, &options, "matroska");
        assert!(text(plan.picture_as(0)).contains("-c:0 h264_mf -hw_encoding:0 1 -rate_control:0 u_vbr -b:0 3000000 -pix_fmt:0 nv12"));
        let copied = text(plan.with_picture_from(1, &covers));
        assert!(copied.starts_with("-map 1:0 -map 0:2 ") && copied.contains("-metadata:s:0 language=eng"), "{copied}");
        assert!(!copied.contains("h264_mf"));
    }

    #[test]
    fn keeps_ten_bits_and_untangles_the_lines() {
        let mut streams = film();
        streams[1].pix_fmt = Some("yuv420p10le".into());
        streams[1].field_order = Some("tt".into());
        let hevc = options(json!({}));
        let encoded = text(plan(&streams, &hevc, "mp4").picture_as(1));
        assert!(encoded.contains("-filter:1 bwdif=mode=send_frame ") && encoded.contains("yuv420p10le") && encoded.contains("-tag:1 hvc1"));
        let h264 = options(json!({"codec": "h264", "quality": "small"}));
        let encoded = text(plan(&streams, &h264, "mp4").picture_as(1));
        assert!(encoded.contains("-c:1 libx264 -preset:1 medium -crf:1 24 -pix_fmt:1 yuv420p") && !encoded.contains("hvc1"));
    }

    #[test]
    fn leaves_alone_what_it_is_not_for() {
        let streams = film();
        let refuses = |streams: &[FfStream], chosen: Value| check(streams, &options(chosen)).err().unwrap_or_default();
        assert_eq!(refuses(&streams, json!({"lines": 720, "sound": [2, 3]})), "");
        // Wide films have fewer lines than their name says.
        assert!(refuses(&streams, json!({"lines": 1080})).contains("isn't bigger than 1080p"));
        assert!(refuses(&streams, json!({"lines": 700})).contains("sizes"));
        assert!(refuses(&streams, json!({"sound": [4]})).contains("tracks"));
        assert!(refuses(&streams, json!({"chip": 1})).contains("bitrate"));
        assert!(refuses(&streams[2..], json!({})).contains("no picture"));
        let mut hdr = film();
        hdr[1].color_transfer = Some("smpte2084".into());
        assert!(refuses(&hdr, json!({})).contains("HDR"));
        let mut two = film();
        two[0].disposition.clear();
        assert!(refuses(&two, json!({})).contains("more than one"));
    }

    #[test]
    fn knows_how_the_new_file_is_to_be() {
        let (streams, options) = (film(), options(json!({"sound": [2]})));
        let wanted = plan(&streams, &options, "matroska").wanted();
        let codecs: Vec<_> = wanted.iter().map(|stream| stream.codec_name.as_deref().unwrap()).collect();
        assert_eq!(codecs, ["mjpeg", "hevc", "eac3", "ac3", "subrip"]);
        let wanted: Vec<_> = wanted.iter().collect();
        assert!(compare(&wanted, &streams).is_err());
    }

    #[test]
    fn becomes_matroska_where_the_container_takes_no_hevc() {
        let file = |name: &str| Entry {
            key: name.into(),
            path: name.into(),
            folder: String::new(),
            name: name.into(),
            size: 1,
            mtime: 1,
            source_id: "s".into(),
            kind: FileKind::Video,
        };
        let new = ["a.avi", "b.webm", "c.mkv", "d.M4V"].map(|name| Convert.extension(&file(name), &Value::Null));
        assert_eq!(new, ["mkv", "mkv", "mkv", "M4V"]);
        assert!(!Convert.accepts(&file("e.ts")));
    }

    #[test]
    fn notices_frames_that_are_gone() {
        assert_eq!((no_gaps(480, 480), no_gaps(5000, 4995)), (Ok(()), Ok(())));
        assert!(no_gaps(480, 469).unwrap_err().contains("11 of 480"));

        let frames = Frames::new();
        std::fs::write(&frames.before.0, "0 0 0 0\n0 0 1 1\n").unwrap();
        std::fs::write(&frames.after.0, "0 0 0 0\n").unwrap();
        assert!(frames.check().unwrap_err().contains("1 of 2"));
    }

    #[test]
    fn takes_the_old_format_out_of_the_name() {
        for (name, still) in [
            ("DTS-HD MA 5.1", ""),
            ("Dolby TrueHD 7.1 Atmos", ""),
            ("DTS-HD Master Audio / 5.1 / 48 kHz / 3500 kbps / 24-bit", ""),
            ("Lossless", ""),
            ("English DTS-HD MA 5.1", "English"),
            ("Дубляж [DTS-HD MA 5.1 @ 3500 kb/s]", "Дубляж"),
            ("FLAC 2.0 - Commentary 2 (with the director)", "Commentary 2 (with the director)"),
            // Nothing in these is wrong now.
            ("Director's commentary", "Director's commentary"),
            ("Original audio 5.1", "Original audio 5.1"),
        ] {
            assert_eq!(name_without_format(name, false), still, "{name}");
        }
        assert_eq!(name_without_format("Surround 7.1", true), "Surround");
    }

    #[test]
    fn names_only_the_compressed_sound_anew() {
        let mut streams = film();
        for index in [2, 3] {
            streams[index].tags.insert("title".into(), "English FLAC".into());
        }
        let options = options(json!({"sound": [2]}));
        let all = text(plan(&streams, &options, "matroska").all(&Covers(Vec::new())));
        assert_eq!(all.matches("title=English").count(), 1, "{all}");
        assert!(!all.contains("title=English FLAC"), "{all}");
    }
}
