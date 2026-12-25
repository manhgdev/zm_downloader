//! Map the default ZM Autolink response (and configurable array / URL paths).
//! Keep signed URLs private to the worker and never derive filenames from them.
use super::{Config, clean, number, path, string};
use crate::net::{self, Result};
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Image,
}
#[derive(Clone)]
pub struct Format {
    pub url: Url,
    pub kind: Kind,
    pub quality: String,
    pub height: u64,
    pub bitrate: u64,
    pub with_audio: Option<bool>,
    pub extension: String,
    pub vcodec: String,
    pub acodec: String,
}

/// Bytes declared by the media URL (`clen` on googlevideo, etc.), when present.
pub fn declared_len(url: &Url) -> Option<u64> {
    url.query_pairs()
        .find(|(k, _)| k == "clen")
        .and_then(|(_, v)| v.parse().ok())
        .filter(|&n| n > 0)
}

impl Format {
    /// Prefer broadly decodable H.264/AAC media. A .mp4 suffix alone says
    /// nothing about whether older iPhones can decode the video track.
    pub fn compatibility(&self) -> u8 {
        let video = self.vcodec.to_ascii_lowercase();
        let audio = self.acodec.to_ascii_lowercase();
        let unknown = |s: &str| s.is_empty() || s == "unknown" || s == "none";
        let avc = video.starts_with("avc") || video.starts_with("h264");
        let aac = audio.starts_with("mp4a") || audio.starts_with("aac");
        if (!unknown(&video) && !avc) || (!unknown(&audio) && !aac) {
            return 0;
        }
        if avc || (self.kind == Kind::Audio && aac) {
            return 2;
        }
        1
    }

    /// True when the CDN declares a size within the engine transfer cap, or
    /// when size is unknown (progressive hosts without `clen`).
    pub fn within_limit(&self) -> bool {
        declared_len(&self.url).is_none_or(|n| n <= crate::transfer::MAX)
    }
}
#[derive(Clone)]
pub struct MediaSet {
    pub context: Option<crate::native::PageContext>,
    pub title: String,
    pub thumbnail: Option<Url>,
    pub formats: Vec<Format>,
}
pub const QUALITY: [&str; 8] = [
    "Auto", "4K", "1440p", "1080p", "720p", "480p", "360p", "Audio",
];
pub fn resolution(label: &str) -> u64 {
    let low = label.to_ascii_lowercase();
    if low.contains("4k") {
        return 2160;
    }
    if low.contains("8k") {
        return 4320;
    }
    if let Some((_, h)) = low.split_once('x')
        && let Ok(n) = h
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse::<u64>()
    {
        return n;
    }
    if let Some(n) = low
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse::<u64>().ok())
        .find(|n| (100..=8640).contains(n))
    {
        return n;
    }
    0
}

/// Exclusive lower edge of a named quality rung (`720` for `1080p`, …).
fn band_floor(cap: u64) -> u64 {
    match cap {
        c if c >= 2160 => 1440,
        1440 => 1080,
        1080 => 720,
        720 => 480,
        480 => 360,
        _ => 0,
    }
}

/// How video heights are capped for a user quality choice.
///
/// When the requested rung is present, keep the usual `height <= cap` rule.
/// When it is missing, fall back to the best height strictly below
/// `min(requested, 1080)` instead of promoting a taller stream — that is what
/// surfaces the UI `FORMAT` / “try another quality” failure today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityBound {
    /// Auto: no height cap.
    Auto,
    /// Inclusive max (`height <= n`).
    AtMost(u64),
    /// Exclusive max (`height < n`), used for the below-1080 fallback.
    Below(u64),
}

impl QualityBound {
    pub fn allows(self, height: u64) -> bool {
        match self {
            Self::Auto => true,
            Self::AtMost(n) => height <= n,
            Self::Below(n) => height < n,
        }
    }

    /// Prefer in-bound heights; among them, taller wins. Out-of-bound heights
    /// sort last (and are normally filtered before download).
    pub fn rank(self, height: u64) -> (bool, u64) {
        let within = self.allows(height);
        let score = if within { height } else { u64::MAX - height };
        (within, score)
    }
}

/// Resolve the height bound for `quality` given the heights on offer.
pub fn quality_bound(quality: &str, heights: impl IntoIterator<Item = u64>) -> QualityBound {
    let cap = resolution(quality);
    if cap == 0 {
        return QualityBound::Auto;
    }
    let floor = band_floor(cap);
    let tier_hit = heights.into_iter().any(|h| h > floor && h <= cap);
    if tier_hit {
        QualityBound::AtMost(cap)
    } else {
        // Requested rung missing → best strictly below min(requested, 1080).
        QualityBound::Below(cap.min(1080))
    }
}

/// Correct CDN / extractor lies about whether a progressive file carries audio.
///
/// Wikimedia Commons ships bare video tracks for HLS (`*.video.vp9.mp4`) that must be
/// muxed with a separate audio derivative, while its `mpeg4.mov` type string omits `mp3`
/// even though the file is multiplexed. Prefer the original upload when codecs are unknown.
pub fn refine_audio(url: &Url, extension: &str, kind: Kind, current: Option<bool>) -> Option<bool> {
    if kind != Kind::Video {
        return current;
    }
    let path = url.path().to_ascii_lowercase();
    let host = url.host_str().unwrap_or_default();
    let commons = host.ends_with("upload.wikimedia.org")
        || host.ends_with("wikimedia.org")
        || host.ends_with("wikipedia.org");
    if commons && path.contains("/transcoded/") {
        // Streaming video-only remuxes for HLS/DASH (Phabricator T368333).
        if path.contains(".video.")
            || path.contains("video.vp9")
            || path.contains("video.av1")
            || path.contains("video.mpeg4")
        {
            return Some(false);
        }
        // TimedMediaHandler lists `codecs="mp4v"` only; the MOV still carries MP3.
        if path.contains("mpeg4.mov") || extension == "mov" {
            return Some(true);
        }
    }
    if current.is_some() {
        return current;
    }
    if commons && !path.contains("/transcoded/") {
        return Some(true);
    }
    current
}

fn to_format(v: &Value, cfg: &Config) -> Option<Format> {
    let raw = path(v, &cfg.url_path)?.as_str()?;
    let url = Url::parse(raw).ok()?;
    net::validate(&url).ok()?;
    if v["drm"] == true
        || v["isDrm"] == true
        || v["hasDrm"] == true
        || v["is_preview"] == true
        || v["preview"] == true
    {
        return None;
    }
    let mime = v["mimeType"].as_str().unwrap_or("").to_ascii_lowercase();
    let extension = string(&v["extension"])
        .or_else(|| string(&v["ext"]))
        .or_else(|| url.path().rsplit_once('.').map(|(_, e)| e.to_string()))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let ty = v["type"].as_str().unwrap_or("").to_ascii_lowercase();
    if matches!(
        ty.as_str(),
        "subtitle" | "thumbnail" | "preview" | "captions" | "storyboard"
    ) || matches!(extension.as_str(), "mpd" | "srt" | "vtt" | "ass")
        || mime.contains("dash+xml")
    {
        return None;
    }
    let kind = match ty.as_str() {
        "image" | "photo" | "picture" => Kind::Image,
        "audio" | "music" | "audio_only" => Kind::Audio,
        "video" | "video_with_audio" | "video_only" => Kind::Video,
        _ if mime.starts_with("audio/")
            || matches!(
                extension.as_str(),
                "mp3" | "m4a" | "wav" | "flac" | "opus" | "ogg" | "aac"
            ) =>
        {
            Kind::Audio
        }
        _ if mime.starts_with("image/")
            || matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif") =>
        {
            Kind::Image
        }
        _ => Kind::Video,
    };
    let quality = ["quality", "label", "qualityLabel", "resolution"]
        .iter()
        .find_map(|k| string(&v[k]))
        .unwrap_or_default();
    let itag = number(&v["formatId"]).or_else(|| number(&v["itag"]));
    let with_audio = if kind == Kind::Audio
        || matches!(itag, Some(17 | 18 | 22 | 37 | 38 | 43 | 44 | 45 | 46))
        || ty == "video_with_audio"
        || mime.contains("mp4a.")
        || v["audioQuality"].is_string()
        || v["audioChannels"].is_number()
    {
        Some(true)
    } else if ty == "video_only" || v["vcodec"] == "none" || v["acodec"] == "none" {
        Some(false)
    } else {
        ["is_audio", "hasAudio", "has_audio", "audioIncluded"]
            .iter()
            .find_map(|k| v[k].as_bool())
            .or_else(|| itag.map(|_| false))
    };
    let with_audio = refine_audio(&url, &extension, kind, with_audio);
    let height = if kind == Kind::Video {
        number(&v["height"]).unwrap_or_else(|| resolution(&quality))
    } else {
        0
    };
    let bitrate = number(&v["bitrate"])
        .or_else(|| number(&v["averageBitrate"]))
        .unwrap_or_default();
    Some(Format {
        url,
        kind,
        quality: clean(&quality, 48),
        height,
        bitrate,
        with_audio,
        extension,
        vcodec: string(&v["vcodec"])
            .or_else(|| string(&v["videoCodec"]))
            .unwrap_or_default(),
        acodec: string(&v["acodec"])
            .or_else(|| string(&v["audioCodec"]))
            .unwrap_or_default(),
    })
}
pub fn parse(data: &Value, cfg: &Config, original: &Url) -> Result<MediaSet> {
    let nested = &data["data"];
    let array = path(data, &cfg.media_path)
        .or_else(|| path(nested, &cfg.media_path))
        .and_then(Value::as_array);
    let mut seen = HashSet::new();
    let mut formats = vec![];
    if let Some(array) = array {
        for entry in array.iter().take(300) {
            if let Some(f) = to_format(entry, cfg)
                && f.url != *original
                && seen.insert(f.url.clone())
            {
                formats.push(f);
            }
        }
    } else if let Some(link) = data.get("link_download").and_then(Value::as_str) {
        if let Some(f) = to_format(
            &serde_json::json!({"url":link,"extension":data["extension"],"quality":data["quality"]}),
            &Config::default(),
        ) && f.url != *original
        {
            formats.push(f)
        }
    } else {
        return Err("API_MAP");
    }
    if formats.is_empty() {
        return Err("NO_MEDIA");
    }
    let title = string(&data["title"])
        .or_else(|| string(&nested["title"]))
        .or_else(|| string(&data["author"]))
        .unwrap_or_else(|| original.host_str().unwrap_or("Media").to_owned());
    let thumbnail = ["thumbnail", "cover", "image", "picture"]
        .into_iter()
        .find_map(|k| string(&data[k]).or_else(|| string(&nested[k])))
        .or_else(|| {
            array.and_then(|items| {
                items.iter().find_map(|v| {
                    matches!(
                        v["type"]
                            .as_str()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .as_str(),
                        "thumbnail" | "cover"
                    )
                    .then(|| {
                        path(v, &cfg.url_path)
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .flatten()
                })
            })
        })
        .and_then(|s| Url::parse(&s).ok())
        .filter(|u| net::validate(u).is_ok());
    Ok(MediaSet {
        context: None,
        title: clean(&title, 160),
        thumbnail,
        formats,
    })
}
impl MediaSet {
    // Only pair explicit adaptive tracks. Prefer a complete rendition at
    // the same height and use matching container families where available.
    pub fn adaptive(&self, quality: &str) -> Vec<(&Format, &Format)> {
        if quality == "Audio" {
            return vec![];
        }
        let bound = quality_bound(quality, self.formats.iter().map(|f| f.height));
        let complete = self
            .choices(quality)
            .ok()
            .and_then(|items| items.into_iter().next())
            .filter(|f| f.kind == Kind::Video);
        let mut videos = self
            .formats
            .iter()
            .filter(|f| {
                f.kind == Kind::Video
                    && f.with_audio == Some(false)
                    && f.within_limit()
                    && bound.allows(f.height)
                    && matches!(
                        f.extension.as_str(),
                        "mp4" | "m4v" | "webm" | "mov" | "m3u8"
                    )
                    && complete.is_none_or(|c| {
                        (c.compatibility(), bound.rank(c.height))
                            < (f.compatibility(), bound.rank(f.height))
                    })
            })
            .collect::<Vec<_>>();
        // Prefer progressive/DASH (mp4/webm) over HLS: googlevideo Range fill is
        // far faster than m3u8 segment download on YouTube.
        videos.sort_by_key(|f| {
            std::cmp::Reverse((
                f.compatibility(),
                bound.rank(f.height),
                f.extension != "m3u8",
                f.extension == "mp4",
                f.bitrate,
            ))
        });
        videos
            .into_iter()
            .filter_map(|video| {
                let audio = self
                    .formats
                    .iter()
                    .filter(|f| {
                        f.kind == Kind::Audio
                            && f.within_limit()
                            && matches!(
                                f.extension.as_str(),
                                "mp4" | "m4a" | "webm" | "opus" | "m3u8"
                            )
                            && (video.extension == "m3u8") == (f.extension == "m3u8")
                            // Pair must fit under the same per-transfer byte cap.
                            && declared_len(&video.url)
                                .zip(declared_len(&f.url))
                                .is_none_or(|(v, a)| v.saturating_add(a) <= crate::transfer::MAX)
                    })
                    .max_by_key(|f| {
                        let matched = (video.extension == "webm")
                            == matches!(f.extension.as_str(), "webm" | "opus");
                        (
                            !f.quality.to_ascii_lowercase().contains("dub"),
                            !f.quality.to_ascii_lowercase().contains("drc"),
                            f.compatibility(),
                            matched,
                            video.url.origin() == f.url.origin(),
                            f.bitrate,
                        )
                    })?;
                Some((video, audio))
            })
            .take(3)
            .collect()
    }
    // Do not present a silent adaptive format as a complete video.
    pub fn choices(&self, quality: &str) -> Result<Vec<&Format>> {
        if quality == "Audio" {
            // A number of public posts expose only a multiplexed MP4. Prefer
            // dedicated audio, then extract the original audio from the
            // smallest suitable video without re-encoding.
            let mut sources = self
                .formats
                .iter()
                .filter(|f| {
                    f.kind == Kind::Audio || (f.kind == Kind::Video && f.with_audio != Some(false))
                })
                .collect::<Vec<_>>();
            sources.sort_by_key(|f| {
                (
                    f.kind != Kind::Audio,
                    f.kind == Kind::Video && f.with_audio != Some(true),
                    if f.height == 0 { u64::MAX } else { f.height },
                    std::cmp::Reverse(f.compatibility()),
                    std::cmp::Reverse(f.bitrate),
                )
            });
            return if sources.is_empty() {
                Err("NO_AUDIO")
            } else {
                Ok(sources)
            };
        }
        let kind = if self.formats.iter().any(|f| f.kind == Kind::Video) {
            Kind::Video
        } else if self.formats.iter().any(|f| f.kind == Kind::Image) {
            Kind::Image
        } else {
            Kind::Audio
        };
        let available: Vec<_> = self
            .formats
            .iter()
            .filter(|f| f.kind == kind && (kind != Kind::Video || f.with_audio != Some(false)))
            .collect();
        if available.is_empty() {
            return Err(if kind == Kind::Video {
                "SEPARATE_AV"
            } else {
                "NO_AUDIO"
            });
        }
        if kind == Kind::Image {
            return Ok(available);
        }
        let bound = quality_bound(quality, available.iter().map(|f| f.height));
        // Drop streams above the bound so a missing 1080p/4K rung falls back to
        // the best height below 1080 instead of promoting a taller file — or
        // fails with FORMAT when nothing below the bound exists.
        let mut available: Vec<_> = available
            .into_iter()
            .filter(|f| f.height == 0 || bound.allows(f.height))
            .collect();
        if available.is_empty() {
            return Err("FORMAT");
        }
        available.sort_by_key(|f| {
            let (within, resolution) = bound.rank(f.height);
            // Confirmed audio beats a taller unknown/silent guess: otherwise DASH
            // video-only tracks without codec tags win Auto and download mute.
            // Prefer progressive/DASH containers over HLS when both exist.
            std::cmp::Reverse((
                within,
                f.with_audio == Some(true),
                f.compatibility(),
                resolution,
                f.extension != "m3u8",
                f.quality.to_ascii_lowercase().contains("hd"),
                f.bitrate,
                matches!(f.extension.as_str(), "mp4" | "m4a" | "webm"),
            ))
        });
        Ok(available)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn set(v: Value) -> MediaSet {
        parse(
            &v,
            &Config::default(),
            &Url::parse(super::super::config::YOUTUBE_EXAMPLE).unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn prefer_h264_aac_over_av1_and_hevc_in_mp4() {
        let media = set(json!({"medias":[
            {"url":"https://cdn.example/av1.mp4","type":"video_with_audio","height":2160,"vcodec":"av01.0.08M.08","acodec":"mp4a.40.2"},
            {"url":"https://cdn.example/hevc.mp4","type":"video_with_audio","height":1080,"vcodec":"h265","acodec":"aac"},
            {"url":"https://cdn.example/avc.mp4","type":"video_with_audio","height":1080,"vcodec":"avc1.640028","acodec":"mp4a.40.2"}
        ]}));
        assert!(media.choices("Auto").unwrap()[0].url.path().contains("avc"));
        assert!(media.adaptive("Auto").is_empty());
        let adaptive = set(json!({"medias":[
            {"url":"https://cdn.example/av1.mp4","type":"video_only","height":2160,"vcodec":"av1"},
            {"url":"https://cdn.example/h264.mp4","type":"video_only","height":1080,"vcodec":"h264"},
            {"url":"https://cdn.example/a.opus","type":"audio","acodec":"opus","extension":"webm","bitrate":192000},
            {"url":"https://cdn.example/a.m4a","type":"audio","acodec":"aac","extension":"m4a","bitrate":128000}
        ]}));
        let pairs = adaptive.adaptive("Auto");
        assert!(pairs[0].0.url.path().contains("h264"));
        assert_eq!(pairs[0].1.acodec, "aac");
    }
    #[test]
    fn avoid_silent_and_choose_audio() {
        let data = json!({"title":"test","medias":[
            {"url":"https://cdn.test/4k.mp4","type":"video","quality":"2160p","is_audio":false},
            {"url":"https://cdn.test/360.mp4","type":"video","quality":"360p","itag":18},
            {"url":"https://cdn.test/720.mp4","type":"video","quality":"720p","formatId":"22"},
            {"url":"https://cdn.test/dub.m4a","type":"audio","bitrate":92000,"is_audio":false},
            {"url":"https://cdn.test/full.m4a","type":"audio","bitrate":192000,"is_audio":false}
        ]});
        let set = set(data);
        assert_eq!(set.choices("Auto").unwrap()[0].height, 720);
        assert_eq!(set.choices("480p").unwrap()[0].height, 360);
        assert_eq!(set.choices("Audio").unwrap()[0].bitrate, 192000);
    }
    #[test]
    fn audio_only_lists_accept_auto_audio_and_video_rungs() {
        // Audius / SoundCloud / Bandcamp / Mixcloud: progressive audio with no
        // height ladder. Auto and Audio pick the best bitrate; a leftover video
        // quality setting must not raise FORMAT.
        let media = set(json!({"medias":[
            {"url":"https://cdn.example/lo.mp3","type":"audio","bitrate":128000,"extension":"mp3"},
            {"url":"https://cdn.example/hi.mp3","type":"audio","bitrate":320000,"extension":"mp3"}
        ]}));
        assert!(media.formats.iter().all(|f| f.kind == Kind::Audio));
        assert!(media.formats.iter().all(|f| f.with_audio == Some(true)));
        assert_eq!(media.choices("Auto").unwrap()[0].bitrate, 320000);
        assert_eq!(media.choices("Audio").unwrap()[0].bitrate, 320000);
        assert_eq!(media.choices("1080p").unwrap()[0].bitrate, 320000);
        assert_eq!(media.choices("720p").unwrap()[0].url.path(), "/hi.mp3");
        assert!(media.adaptive("Auto").is_empty());
    }
    #[test]
    fn missing_rung_falls_back_below_1080() {
        // No 1080p rung: pick the best height strictly below 1080 (720), not 4K.
        let mixed = set(json!({"medias":[
            {"url":"https://cdn.example/4k.mp4","type":"video_with_audio","height":2160},
            {"url":"https://cdn.example/720.mp4","type":"video_with_audio","height":720},
            {"url":"https://cdn.example/360.mp4","type":"video_with_audio","height":360}
        ]}));
        assert_eq!(mixed.choices("1080p").unwrap()[0].height, 720);
        assert_eq!(mixed.choices("4K").unwrap()[0].height, 2160);
        // 4K rung missing → skip 1080 and take the best height below 1080.
        let no_4k = set(json!({"medias":[
            {"url":"https://cdn.example/1080.mp4","type":"video_with_audio","height":1080},
            {"url":"https://cdn.example/720.mp4","type":"video_with_audio","height":720},
            {"url":"https://cdn.example/360.mp4","type":"video_with_audio","height":360}
        ]}));
        assert_eq!(no_4k.choices("4K").unwrap()[0].height, 720);
        assert_eq!(no_4k.choices("1080p").unwrap()[0].height, 1080);
        // 720p rung missing → next lower under the fallback bound, not 1080+.
        let low = set(json!({"medias":[
            {"url":"https://cdn.example/1080.mp4","type":"video_with_audio","height":1080},
            {"url":"https://cdn.example/480.mp4","type":"video_with_audio","height":480},
            {"url":"https://cdn.example/360.mp4","type":"video_with_audio","height":360}
        ]}));
        assert_eq!(low.choices("720p").unwrap()[0].height, 480);
        // Nothing below the bound → clear FORMAT (do not promote taller-only ladders).
        let tall = set(json!({"medias":[
            {"url":"https://cdn.example/4k.mp4","type":"video_with_audio","height":2160},
            {"url":"https://cdn.example/1440.mp4","type":"video_with_audio","height":1440}
        ]}));
        assert_eq!(tall.choices("1080p").err(), Some("FORMAT"));
        assert_eq!(tall.choices("720p").err(), Some("FORMAT"));
    }
    #[test]
    fn audio_uses_complete_clip_if_there_is_no_separate_track() {
        let clips = set(json!({"medias":[
            {"url":"https://cdn.example/silent.mp4","type":"video_only","height":240},
            {"url":"https://cdn.example/big.mp4","type":"video_with_audio","height":1080},
            {"url":"https://cdn.example/small.mp4","type":"video_with_audio","height":360},
            {"url":"https://cdn.example/art.png","type":"image"}
        ]}));
        let sources = clips.choices("Audio").unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].url.path(), "/small.mp4");
        assert_eq!(clips.choices("Auto").unwrap()[0].height, 1080);
    }
    #[test]
    fn tiktok_feed_ignores_bad_links() {
        let results = set(json!({"data":{"title":"Sample","medias":[
            {"url":"https://cdn.example/1","type":"video","quality":"watermark"},
            {"url":"https://cdn.example/2","type":"video","quality":"hd_no_watermark"},
            {"url":"https://cdn.example/2","type":"video"},
            {"url":"https://127.0.0.1/x","type":"video"},
            {"url":"https://cdn.example/preview.mp4","is_preview":true},
            {"url":"https://cdn.example/locked.mp4","drm":true},
            {"url":"https://cdn.example/a.mp3","type":"audio"}
        ]}}));
        assert_eq!(results.formats.len(), 3);
        assert_eq!(results.choices("Auto").unwrap()[0].url.path(), "/2");
    }
    #[test]
    fn custom_mapping_and_unusable_formats() {
        let data = json!({"result":{"offers":[{"file":{"href":"https://cdn.test/test.mp4"},"type":"video_only"}]}});
        let cfg = Config {
            media_path: "result.offers".into(),
            url_path: "file.href".into(),
            ..Config::default()
        };
        let r = parse(&data, &cfg, &Url::parse("https://example.org").unwrap()).unwrap();
        assert_eq!(r.choices("Auto").err(), Some("SEPARATE_AV"));
        assert_eq!(r.choices("Audio").err(), Some("NO_AUDIO"));
    }
    #[test]
    fn prefer_known_audio_over_taller_unknown() {
        let media = set(json!({"medias":[
            {"url":"https://cdn.example/guess-1080.mp4","type":"video","height":1080},
            {"url":"https://cdn.example/ok-720.mp4","type":"video_with_audio","height":720},
            {"url":"https://cdn.example/a.m4a","type":"audio","bitrate":128000}
        ]}));
        assert_eq!(media.choices("Auto").unwrap()[0].url.path(), "/ok-720.mp4");
        let pairs = media.adaptive("Auto");
        assert!(
            pairs.is_empty(),
            "complete 720p should beat adaptive of unknown 1080p"
        );
    }
    #[test]
    fn commons_original_and_streaming_tracks() {
        let original = Url::parse(
            "https://upload.wikimedia.org/wikipedia/commons/c/c4/Short_video_of_native_cock_and_hens.webm",
        )
        .unwrap();
        let silent = Url::parse(
            "https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.720p.video.vp9.mp4",
        )
        .unwrap();
        let mov = Url::parse(
            "https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.360p.mpeg4.mov",
        )
        .unwrap();
        assert_eq!(
            refine_audio(&original, "webm", Kind::Video, None),
            Some(true)
        );
        assert_eq!(
            refine_audio(&silent, "mp4", Kind::Video, Some(true)),
            Some(false)
        );
        assert_eq!(
            refine_audio(&mov, "mov", Kind::Video, Some(false)),
            Some(true)
        );
        let media = set(json!({"medias":[
            {"url":"https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.720p.video.vp9.mp4","type":"video","height":720,"acodec":"none"},
            {"url":"https://upload.wikimedia.org/wikipedia/commons/c/c4/clip.webm","type":"video","height":1280},
            {"url":"https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.360p.mpeg4.mov","type":"video","height":360,"acodec":"none"},
            {"url":"https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.480p.vp9.webm","type":"video_with_audio","height":480},
            {"url":"https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.audio.opus","type":"audio","extension":"webm","bitrate":96000}
        ]}));
        let best = media.choices("Auto").unwrap()[0];
        assert_eq!(best.url.path(), "/wikipedia/commons/c/c4/clip.webm");
        assert_eq!(best.with_audio, Some(true));
        let silent = media
            .formats
            .iter()
            .find(|f| f.url.path().contains("video.vp9"))
            .unwrap();
        assert_eq!(silent.with_audio, Some(false));
        let mov = media
            .formats
            .iter()
            .find(|f| f.url.path().contains("mpeg4.mov"))
            .unwrap();
        assert_eq!(mov.with_audio, Some(true));
        // Original (1280p) already beats the silent 720p track, so adaptive stays empty.
        assert!(media.adaptive("Auto").is_empty());
        // Without a taller complete clip, pair the bare video track with Commons audio.
        let dash_only = set(json!({"medias":[
            {"url":"https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.720p.video.vp9.mp4","type":"video","height":720,"acodec":"none"},
            {"url":"https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/clip.webm/clip.webm.audio.opus","type":"audio","extension":"webm","bitrate":96000}
        ]}));
        assert_eq!(dash_only.choices("Auto").err(), Some("SEPARATE_AV"));
        let pairs = dash_only.adaptive("Auto");
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0].0.url.path().contains("video.vp9"));
        assert_eq!(pairs[0].1.kind, Kind::Audio);
    }
    #[test]
    fn youtube_style_dash_still_merges_when_taller() {
        let media = set(json!({"medias":[
            {"url":"https://cdn.example/v-1080.mp4","type":"video_only","height":1080,"extension":"mp4"},
            {"url":"https://cdn.example/v-720.mp4","type":"video_with_audio","height":720,"extension":"mp4"},
            {"url":"https://cdn.example/a.m4a","type":"audio","extension":"m4a","bitrate":128000}
        ]}));
        assert_eq!(media.choices("Auto").unwrap()[0].height, 720);
        let pairs = media.adaptive("Auto");
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].0.height, 1080);
        assert_eq!(pairs[0].1.extension, "m4a");
    }
    #[test]
    fn skip_dash_tracks_over_transfer_max() {
        // YouTube long VODs expose multiple 1080p itags; the fattest AVC can
        // exceed the 8 GiB engine cap and used to surface as a false SIZE.
        let over = crate::transfer::MAX + 100;
        let under = crate::transfer::MAX / 2;
        let media = set(json!({"medias":[
            {"url":format!("https://cdn.example/fat.mp4?clen={over}"),"type":"video_only","height":1080,"extension":"mp4","bitrate":9000000},
            {"url":format!("https://cdn.example/ok.mp4?clen={under}"),"type":"video_only","height":1080,"extension":"mp4","bitrate":2000000},
            {"url":"https://cdn.example/a.m4a?clen=1000","type":"audio","extension":"m4a","bitrate":128000}
        ]}));
        let pairs = media.adaptive("1080p");
        assert_eq!(pairs.len(), 1);
        assert!(pairs[0].0.url.as_str().contains("ok.mp4"));
        assert!(!pairs[0].0.url.as_str().contains("fat.mp4"));
    }
    #[test]
    fn prefer_dash_over_hls_at_same_height() {
        let media = set(json!({"medias":[
            {"url":"https://cdn.example/hls.m3u8","type":"video_only","height":1080,"extension":"m3u8","bitrate":5000000},
            {"url":"https://cdn.example/dash.mp4","type":"video_only","height":1080,"extension":"mp4","bitrate":4000000},
            {"url":"https://cdn.example/a.m4a","type":"audio","extension":"m4a","bitrate":128000},
            {"url":"https://cdn.example/a.m3u8","type":"audio","extension":"m3u8","bitrate":128000}
        ]}));
        let pairs = media.adaptive("Auto");
        assert!(!pairs.is_empty());
        assert_eq!(pairs[0].0.extension, "mp4");
        assert_eq!(pairs[0].1.extension, "m4a");
    }
}
