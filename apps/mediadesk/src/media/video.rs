//! Video metadata through ffprobe: container, codecs, resolution, duration.

use crate::child::command;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<u64>,
    pub streams: Vec<StreamInfo>,
}

/// A track, in ffprobe's own words; the window puts them in people's.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    /// Its number in the file.
    pub index: u32,
    pub codec_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The picture's shape as it is shown, e.g. `16:9`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect: Option<String>,
    /// A fraction, e.g. `24000/1001`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<String>,
    pub interlaced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primaries: Option<String>,
    /// The profile of Dolby Vision, when the track has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dolby_vision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<u64>,
    /// The track's size, when the file states it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the track is marked as, e.g. `Forced`.
    pub marks: Vec<&'static str>,
}

/// What ffprobe tells of a file.
#[derive(Deserialize)]
pub struct FfprobeOutput {
    streams: Option<Vec<FfStream>>,
    format: Option<FfFormat>,
}

impl FfprobeOutput {
    pub fn streams(&self) -> &[FfStream] {
        self.streams.as_deref().unwrap_or_default()
    }

    /// How many seconds the file lasts.
    pub fn seconds(&self) -> Option<f64> {
        self.format.as_ref()?.duration.as_ref()?.parse().ok()
    }

    fn size(&self) -> Option<u64> {
        self.format.as_ref()?.size.as_ref()?.parse().ok()
    }
}

#[derive(Clone, Default, Deserialize)]
pub struct FfStream {
    #[serde(default)]
    pub index: u32,
    pub codec_type: String,
    pub codec_name: Option<String>,
    pub codec_tag_string: Option<String>,
    duration: Option<String>,
    profile: Option<String>,
    level: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    display_aspect_ratio: Option<String>,
    avg_frame_rate: Option<String>,
    pub field_order: Option<String>,
    pub pix_fmt: Option<String>,
    pub color_transfer: Option<String>,
    color_primaries: Option<String>,
    pub channels: Option<u32>,
    channel_layout: Option<String>,
    sample_rate: Option<String>,
    bit_rate: Option<String>,
    #[serde(default)]
    side_data_list: Vec<FfSideData>,
    #[serde(default)]
    pub disposition: BTreeMap<String, i32>,
    #[serde(default)]
    pub tags: BTreeMap<String, String>,
}

#[derive(Clone, Deserialize)]
struct FfSideData {
    dv_profile: Option<u32>,
}

/// The tags where mkvmerge leaves a track's size and bitrate.
const BYTES: &str = "NUMBER_OF_BYTES";
const BITS: &str = "BPS";

/// Whether a tag has this name. mkvmerge once added the language to some, as in `BPS-eng`.
fn is_tag(key: &str, name: &str) -> bool {
    key.split('-').next().is_some_and(|key| key.eq_ignore_ascii_case(name))
}

impl FfStream {
    /// Whether ffprobe marks the track so, e.g. `forced`.
    pub fn is(&self, mark: &str) -> bool {
        self.disposition.get(mark).is_some_and(|set| *set != 0)
    }

    pub fn tag(&self, name: &str) -> Option<&str> {
        let (_, value) = self.tags.iter().find(|(key, _)| is_tag(key, name))?;
        Some(value.trim()).filter(|value| !value.is_empty())
    }

    /// What it takes of the file, when the file states it.
    pub fn bytes(&self) -> Option<u64> {
        self.number(None, BYTES)
    }

    /// The profile of Dolby Vision, when the track has it.
    pub fn dolby_vision(&self) -> Option<u32> {
        self.side_data_list.iter().find_map(|data| data.dv_profile)
    }

    /// The curve of an HDR picture.
    pub fn hdr_curve(&self) -> Option<&str> {
        self.color_transfer.as_deref().filter(|curve| ["smpte2084", "arib-std-b67"].contains(curve))
    }

    pub fn is_hdr(&self) -> bool {
        self.hdr_curve().is_some() || self.dolby_vision().is_some()
    }

    pub fn is_interlaced(&self) -> bool {
        matches!(self.field_order.as_deref(), Some("tt" | "bb" | "tb" | "bt"))
    }

    /// Whether its colours have more than 8 bits.
    pub fn is_deep(&self) -> bool {
        self.pix_fmt.as_deref().is_some_and(|format| ["p10", "p12", "p14", "p16"].iter().any(|bits| format.contains(bits)))
    }

    /// The tags in which mkvmerge notes what a track takes.
    pub fn statistics(&self) -> impl Iterator<Item = &str> {
        const TAGS: [&str; 6] =
            [BYTES, BITS, "NUMBER_OF_FRAMES", "_STATISTICS_TAGS", "_STATISTICS_WRITING_APP", "_STATISTICS_WRITING_DATE_UTC"];
        self.tags.keys().map(String::as_str).filter(|key| TAGS.iter().any(|tag| is_tag(key, tag)))
    }

    /// How many seconds it lasts, when the file states it. Matroska does in a tag,
    /// as `1:02:03.5`; ffprobe's own number may be that of the whole file there.
    pub fn seconds(&self) -> Option<f64> {
        let text = self.tag("DURATION").or(self.duration.as_deref())?;
        text.split(':').try_fold(0.0, |secs, part| part.parse::<f64>().ok().map(|part| secs * 60.0 + part))
    }

    /// A number above zero, from ffprobe or from a tag.
    fn number(&self, read: Option<&str>, tag: &str) -> Option<u64> {
        let number = |text: &str| text.parse().ok().filter(|n| *n > 0);
        read.and_then(number).or_else(|| self.tag(tag).and_then(number))
    }
}

#[derive(Deserialize)]
struct FfFormat {
    format_name: Option<String>,
    duration: Option<String>,
    size: Option<String>,
    bit_rate: Option<String>,
}

/// Reads a media file's container, codecs and tracks with ffprobe.
pub fn probe(ffprobe: &Path, path: &str) -> Result<VideoInfo, String> {
    Ok(into_info(read(ffprobe, Path::new(path))?))
}

/// Reads what ffprobe tells of a file, its covers and attachments too. Sizes
/// that can't be this file's are left out.
pub fn read(ffprobe: &Path, path: &Path) -> Result<FfprobeOutput, String> {
    let output = command(ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe is not available: {e}"))?;
    if !output.status.success() {
        return Err("the file can't be read: it may be damaged or still downloading".into());
    }
    let mut parsed: FfprobeOutput = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let size = parsed.size();
    let is_mp4 = parsed.format.as_ref().and_then(|format| format.format_name.as_ref()).is_some_and(|name| name.contains("mp4"));
    let streams = parsed.streams.get_or_insert_default();
    forget_old_sizes(streams, size);
    if is_mp4 {
        streams.iter_mut().for_each(name_as_title);
    }
    Ok(parsed)
}

/// In MP4 ffprobe calls `name` what is the `title` of a track elsewhere, and
/// what ffmpeg wants to be given as the `title` there too.
fn name_as_title(stream: &mut FfStream) {
    if stream.tag("title").is_none() {
        if let Some(name) = stream.tag("name").map(String::from) {
            stream.tags.insert("title".into(), name);
        }
    }
}

/// The codec of a file's picture, or of its sound when it has no picture, as
/// ffprobe names it.
pub fn read_codec(ffprobe: &Path, path: &Path) -> Result<Option<String>, String> {
    // `V` leaves out cover art, which counts as a video stream too.
    match first_codec(ffprobe, path, "V:0")? {
        None => first_codec(ffprobe, path, "a:0"),
        codec => Ok(codec),
    }
}

fn first_codec(ffprobe: &Path, path: &Path, streams: &str) -> Result<Option<String>, String> {
    let output = command(ffprobe)
        .args(["-v", "error", "-select_streams", streams, "-show_entries", "stream=codec_name"])
        .args(["-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe is not available: {e}"))?;
    if !output.status.success() {
        // ffprobe ends with 1 when it can't read a file; anything else is its own trouble.
        if output.status.code() != Some(1) {
            return Err(format!("ffprobe doesn't work: {}", output.status));
        }
        // A file that opens but makes no sense to ffprobe won't until it changes.
        return std::fs::File::open(path).map(|_| None).map_err(|e| e.to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().next().map(|line| line.trim().to_string()))
}

fn into_info(parsed: FfprobeOutput) -> VideoInfo {
    let (size_bytes, duration_secs) = (parsed.size(), parsed.seconds());
    let format = parsed.format;
    let streams = parsed.streams.unwrap_or_default();
    VideoInfo {
        // "matroska,webm" → the first name.
        container: format
            .as_ref()
            .and_then(|f| f.format_name.clone())
            .map(|n| n.split(',').next().unwrap_or("").trim().to_string()),
        duration_secs,
        size_bytes,
        bit_rate: format.as_ref().and_then(|f| f.bit_rate.as_deref()).and_then(|s| s.parse().ok()),
        // Cover art counts as a video stream, but is no part of the film.
        streams: streams.into_iter().filter(|stream| !stream.is("attached_pic")).map(into_stream).collect(),
    }
}

/// Forgets the sizes and bitrates in the tags when they can't be this file's:
/// a film that was cut may keep those of the whole one.
fn forget_old_sizes(streams: &mut [FfStream], file: Option<u64>) {
    let stated = streams.iter().filter_map(FfStream::bytes).fold(0, u64::saturating_add);
    if file.is_some_and(|file| stated > file) {
        for stream in streams {
            stream.tags.retain(|key, _| !is_tag(key, BYTES) && !is_tag(key, BITS));
        }
    }
}

/// The marks of a track the details show, by ffprobe's names for them.
const MARKS: [(&str, &str); 5] = [
    ("default", "Default"),
    ("forced", "Forced"),
    ("hearing_impaired", "SDH"),
    ("visual_impaired", "Described"),
    ("comment", "Commentary"),
];

fn into_stream(stream: FfStream) -> StreamInfo {
    StreamInfo {
        index: stream.index,
        interlaced: stream.is_interlaced(),
        dolby_vision: stream.dolby_vision(),
        bit_rate: stream.number(stream.bit_rate.as_deref(), BITS),
        size_bytes: stream.bytes(),
        language: stream.tag("language").map(String::from),
        title: stream.tag("title").map(String::from),
        marks: MARKS.iter().filter(|(name, _)| stream.is(name)).map(|(_, mark)| *mark).collect(),
        codec_type: stream.codec_type,
        codec_name: stream.codec_name,
        profile: stream.profile,
        level: stream.level,
        width: stream.width,
        height: stream.height,
        aspect: stream.display_aspect_ratio,
        frame_rate: stream.avg_frame_rate,
        pixel_format: stream.pix_fmt,
        transfer: stream.color_transfer,
        primaries: stream.color_primaries,
        channels: stream.channels,
        channel_layout: stream.channel_layout,
        sample_rate: stream.sample_rate.and_then(|s| s.parse().ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_sample_probe() {
        let json = r#"{
            "streams": [
                {"codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080, "tags": {"language": "eng"}},
                {"codec_type": "audio", "codec_name": "aac", "channels": 6, "sample_rate": "48000"}
            ],
            "format": {"format_name": "matroska,webm", "duration": "3600.500000", "size": "1234567890", "bit_rate": "2743233"}
        }"#;
        let parsed: FfprobeOutput = serde_json::from_str(json).unwrap();
        let info = into_info(parsed);
        assert_eq!(info.container.as_deref(), Some("matroska"));
        assert_eq!(info.duration_secs, Some(3600.5));
        assert_eq!(info.size_bytes, Some(1234567890));
        assert_eq!(info.bit_rate, Some(2743233));
        assert_eq!(info.streams.len(), 2);
        assert_eq!(info.streams[0].codec_name.as_deref(), Some("h264"));
        assert_eq!(info.streams[0].width, Some(1920));
        assert_eq!(info.streams[0].language.as_deref(), Some("eng"));
        assert_eq!(info.streams[1].sample_rate, Some(48000));
    }

    #[test]
    fn reads_what_a_track_is_marked_as_and_takes() {
        let json = r#"{"streams": [
            {"codec_type": "video", "field_order": "tt", "side_data_list": [{"side_data_type": "x"}, {"dv_profile": 8}]},
            {"codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}},
            {"codec_type": "audio", "bit_rate": "448000", "disposition": {"default": 1, "forced": 0, "comment": 1},
             "tags": {"title": " ", "BPS-eng": "1", "NUMBER_OF_BYTES-eng": "5000"}},
            {"codec_type": "subtitle", "tags": {"BPS": "52", "NUMBER_OF_BYTES": "0", "Title": "Signs"}}
        ]}"#;
        let streams = into_info(serde_json::from_str(json).unwrap()).streams;
        assert_eq!(streams.len(), 3);
        assert_eq!((streams[0].interlaced, streams[0].dolby_vision), (true, Some(8)));
        assert_eq!(streams[1].marks, ["Default", "Commentary"]);
        assert_eq!((streams[1].bit_rate, streams[1].size_bytes, &streams[1].title), (Some(448000), Some(5000), &None));
        assert_eq!((streams[2].bit_rate, streams[2].size_bytes), (Some(52), None));
        assert_eq!(streams[2].title.as_deref(), Some("Signs"));
    }

    #[test]
    fn forgets_the_sizes_of_the_film_a_file_was_cut_from() {
        let json = r#"{"format": {"size": "900"}, "streams": [
            {"codec_type": "video", "tags": {"BPS": "40000", "NUMBER_OF_BYTES": "800"}},
            {"codec_type": "audio", "bit_rate": "64", "tags": {"BPS": "70", "NUMBER_OF_BYTES": "200"}}
        ]}"#;
        let sizes = |json: &str| {
            let mut parsed: FfprobeOutput = serde_json::from_str(json).unwrap();
            let size = parsed.size();
            forget_old_sizes(parsed.streams.as_mut().unwrap(), size);
            into_info(parsed).streams.iter().map(|s| (s.bit_rate, s.size_bytes)).collect::<Vec<_>>()
        };
        assert_eq!(sizes(json), [(None, None), (Some(64), None)]);
        assert_eq!(sizes(&json.replace("900", "1000")), [(Some(40000), Some(800)), (Some(64), Some(200))]);
    }

    #[test]
    fn missing_fields_become_none() {
        let json = r#"{"streams": [{"codec_type": "subtitle"}]}"#;
        let parsed: FfprobeOutput = serde_json::from_str(json).unwrap();
        let info = into_info(parsed);
        assert_eq!(info.container, None);
        assert_eq!(info.streams.len(), 1);
        assert_eq!(info.streams[0].codec_name, None);
    }
}
