use std::path::Path;

use anyhow::{bail, Context};
use serde_json::Value;

use crate::tools;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct ProbeInfo {
    pub duration_sec: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<i64>,
    pub bitrate: Option<i64>,
    pub json: String,
}

pub fn probe(ffprobe: &Path, file: &str) -> anyhow::Result<ProbeInfo> {
    let out = tools::command(ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams", file])
        .output()
        .context("ffprobe を起動できません")?;
    if !out.status.success() {
        bail!("ffprobe: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub fn parse(json: &str) -> anyhow::Result<ProbeInfo> {
    let v: Value = serde_json::from_str(json).context("ffprobe の出力を解析できません")?;
    let format = &v["format"];
    let streams = v["streams"].as_array().cloned().unwrap_or_default();

    let video = streams.iter().find(|s| {
        s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64().unwrap_or(0) == 0
    });
    let audio = streams.iter().find(|s| s["codec_type"] == "audio");

    let duration = num(&format["duration"])
        .or_else(|| video.and_then(|s| num(&s["duration"])))
        .filter(|d| d.is_finite() && *d > 0.0);

    Ok(ProbeInfo {
        duration_sec: duration,
        width: video.and_then(|s| s["width"].as_i64()),
        height: video.and_then(|s| s["height"].as_i64()),
        video_codec: video.and_then(|s| s["codec_name"].as_str()).map(str::to_string),
        audio_codec: audio.and_then(|s| s["codec_name"].as_str()).map(str::to_string),
        audio_channels: audio.and_then(|s| s["channels"].as_i64()),
        bitrate: num(&format["bit_rate"]).map(|b| b as i64),
        json: json.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mkv_with_cover_art() {
        let json = r#"{
          "streams": [
            {"codec_type":"video","codec_name":"mjpeg","width":600,"height":600,"disposition":{"attached_pic":1}},
            {"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"disposition":{"attached_pic":0}},
            {"codec_type":"audio","codec_name":"ac3","channels":2}
          ],
          "format": {"duration":"1420.5","bit_rate":"5000000","format_name":"matroska,webm"}
        }"#;
        let p = parse(json).unwrap();
        assert_eq!(p.video_codec.as_deref(), Some("h264"));
        assert_eq!(p.width, Some(1920));
        assert_eq!(p.audio_codec.as_deref(), Some("ac3"));
        assert_eq!(p.audio_channels, Some(2));
        assert_eq!(p.duration_sec, Some(1420.5));
        assert_eq!(p.bitrate, Some(5_000_000));
    }

    #[test]
    fn handles_missing_fields() {
        let p = parse(r#"{"streams":[],"format":{"duration":"N/A"}}"#).unwrap();
        assert_eq!(p.duration_sec, None);
        assert_eq!(p.video_codec, None);
    }
}
