//! Video metadata through ffprobe: container, codecs, resolution, duration.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub container: Option<String>,
    pub duration_secs: Option<f64>,
    pub size_bytes: Option<u64>,
    pub bit_rate: Option<u64>,
    pub streams: Vec<StreamInfo>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    pub codec_type: String,
    pub codec_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub channels: Option<u32>,
    pub sample_rate: Option<u32>,
    pub language: Option<String>,
}

#[derive(Deserialize)]
struct FfprobeOutput {
    streams: Option<Vec<FfStream>>,
    format: Option<FfFormat>,
}

#[derive(Deserialize)]
struct FfStream {
    codec_type: String,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    channels: Option<u32>,
    sample_rate: Option<String>,
    tags: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize)]
struct FfFormat {
    format_name: Option<String>,
    duration: Option<String>,
    size: Option<String>,
    bit_rate: Option<String>,
}

/// Reads a media file's container, codecs and tracks with ffprobe.
pub fn probe(path: &str) -> Result<VideoInfo, String> {
    let output = ffprobe()
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe is not available: {e}"))?;
    if !output.status.success() {
        return Err("the file can't be read: it may be damaged or still downloading".into());
    }
    let parsed: FfprobeOutput = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    Ok(into_info(parsed))
}

/// The codec of a file's picture, or of its sound when it has no picture, as
/// ffprobe names it.
pub fn read_codec(path: &Path) -> Result<Option<String>, String> {
    // `V` leaves out cover art, which counts as a video stream too.
    match first_codec(path, "V:0")? {
        None => first_codec(path, "a:0"),
        codec => Ok(codec),
    }
}

fn first_codec(path: &Path, streams: &str) -> Result<Option<String>, String> {
    let output = ffprobe()
        .args(["-v", "error", "-select_streams", streams, "-show_entries", "stream=codec_name"])
        .args(["-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe is not available: {e}"))?;
    if !output.status.success() {
        // A file that opens but makes no sense to ffprobe won't until it changes.
        return std::fs::File::open(path).map(|_| None).map_err(|e| e.to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().next().map(|line| line.trim().to_string()))
}

/// ffprobe without the console window Windows would flash for it.
fn ffprobe() -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new("ffprobe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn into_info(parsed: FfprobeOutput) -> VideoInfo {
    let format = parsed.format;
    VideoInfo {
        // "matroska,webm" → the first name.
        container: format
            .as_ref()
            .and_then(|f| f.format_name.clone())
            .map(|n| n.split(',').next().unwrap_or("").trim().to_string()),
        duration_secs: format.as_ref().and_then(|f| f.duration.as_deref()).and_then(|s| s.parse().ok()),
        size_bytes: format.as_ref().and_then(|f| f.size.as_deref()).and_then(|s| s.parse().ok()),
        bit_rate: format.as_ref().and_then(|f| f.bit_rate.as_deref()).and_then(|s| s.parse().ok()),
        streams: parsed.streams.unwrap_or_default().into_iter().map(into_stream).collect(),
    }
}

fn into_stream(stream: FfStream) -> StreamInfo {
    StreamInfo {
        codec_type: stream.codec_type,
        codec_name: stream.codec_name,
        width: stream.width,
        height: stream.height,
        channels: stream.channels,
        sample_rate: stream.sample_rate.and_then(|s| s.parse().ok()),
        language: stream.tags.and_then(|t| t.get("language").cloned()),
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
    fn missing_fields_become_none() {
        let json = r#"{"streams": [{"codec_type": "subtitle"}]}"#;
        let parsed: FfprobeOutput = serde_json::from_str(json).unwrap();
        let info = into_info(parsed);
        assert_eq!(info.container, None);
        assert_eq!(info.streams.len(), 1);
        assert_eq!(info.streams[0].codec_name, None);
    }
}
