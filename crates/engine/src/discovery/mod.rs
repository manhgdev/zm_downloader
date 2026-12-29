//! Search results retain their original page URL. API-resolved posts reuse the
//! checked media for one queued download, without a second provider request.
pub mod commons;
mod more;
pub mod nasa;
mod public;
mod social;
mod telegram;
mod threads;

pub const TELEGRAM_SEARCH_MAX_CURSOR: usize = telegram::MAX_CURSOR;

use crate::{
    integration::{Provider, config::Operation},
    net::Result,
};
use reqwest::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Source {
    All,
    YouTube,
    TikTok,
    Bilibili,
    Dailymotion,
    SoundCloud,
    PeerTube,
    Mixcloud,
    Audius,
    Archive,
    #[default]
    Commons,
    Nasa,
    Douyin,
    Vimeo,
    Post(&'static str),
}
impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::YouTube => "YouTube",
            Self::TikTok => "TikTok",
            Self::Bilibili => "Bilibili",
            Self::Dailymotion => "Dailymotion",
            Self::SoundCloud => "SoundCloud",
            Self::PeerTube => "PeerTube",
            Self::Mixcloud => "Mixcloud",
            Self::Audius => "Audius",
            Self::Archive => "Internet Archive",
            Self::Commons => "Wikimedia",
            Self::Nasa => "NASA",
            Self::Douyin => "Douyin",
            Self::Vimeo => "Vimeo",
            Self::Post(name) => name,
        }
    }
    pub fn supports_fallback(self) -> bool {
        matches!(
            self,
            Self::YouTube
                | Self::TikTok
                | Self::Bilibili
                | Self::Dailymotion
                | Self::SoundCloud
                | Self::Douyin
                | Self::Vimeo
                | Self::All
                | Self::Post(_)
        )
    }
    pub fn has_keyword_search(self) -> bool {
        matches!(
            self,
            Self::All
                | Self::YouTube
                | Self::TikTok
                | Self::Bilibili
                | Self::Dailymotion
                | Self::SoundCloud
                | Self::PeerTube
                | Self::Mixcloud
                | Self::Audius
                | Self::Archive
                | Self::Commons
                | Self::Nasa
                | Self::Vimeo
                | Self::Post(
                    "Huangguo"
                        | "Hongguo"
                        | "Twitch"
                        | "Pinterest"
                        | "Bandcamp"
                        | "Bluesky"
                        | "Tencent Video"
                        | "iQIYI"
                        | "Youku"
                        | "TED"
                        | "Telegram"
                        | "Threads"
                )
        )
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance,
    Views,
    Likes,
    Comments,
    Duration,
    Size,
}
#[derive(Clone)]
pub struct Hit {
    pub source: Source,
    pub title: String,
    pub author: String,
    pub url: Url,
    pub page: Option<Url>,
    pub thumbnail: Option<Url>,
    pub duration: Option<u64>,
    pub views: Option<u64>,
    pub likes: Option<u64>,
    pub comments: Option<u64>,
    pub size: Option<u64>,
    pub date: String,
    pub license: String,
    pub prepared: Option<crate::integration::Checked>,
    pub restricted: Option<&'static str>,
}
impl Hit {
    pub fn collection(&self) -> bool {
        if self.source != Source::YouTube || self.prepared.is_some() {
            return false;
        }
        let path = self.url.path();
        path == "/playlist"
            || path.starts_with("/@")
            || path.starts_with("/channel/")
            || path.starts_with("/user/")
            || path.starts_with("/c/")
    }
    fn new(source: Source, title: String, url: Url) -> Self {
        Self {
            source,
            title,
            author: String::new(),
            url,
            page: None,
            thumbnail: None,
            duration: None,
            views: None,
            likes: None,
            comments: None,
            size: None,
            date: String::new(),
            license: String::new(),
            prepared: None,
            restricted: None,
        }
    }
}

/// `mm:ss` / `h:mm:ss` / plain seconds / ISO-8601 `PT1H2M3S` → seconds.
pub(crate) fn parse_duration_str(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(rest) = raw.strip_prefix("PT").or_else(|| raw.strip_prefix("pt")) {
        let mut secs = 0u64;
        let mut num = 0u64;
        let mut any = false;
        for ch in rest.chars() {
            match ch {
                '0'..='9' => {
                    num = num.checked_mul(10)?.checked_add((ch as u8 - b'0') as u64)?;
                    any = true;
                }
                'H' | 'h' => {
                    secs = secs.checked_add(num.checked_mul(3600)?)?;
                    num = 0;
                }
                'M' | 'm' => {
                    secs = secs.checked_add(num.checked_mul(60)?)?;
                    num = 0;
                }
                'S' | 's' => {
                    secs = secs.checked_add(num)?;
                    num = 0;
                }
                '.' => break, // drop fractional seconds
                _ => return None,
            }
        }
        return any.then_some(secs).filter(|s| *s > 0);
    }
    if raw.contains(':') {
        let mut secs = 0u64;
        let mut any = false;
        for part in raw.split(':') {
            let n: u64 = part.parse().ok()?;
            secs = secs.checked_mul(60)?.checked_add(n)?;
            any = true;
        }
        return any.then_some(secs).filter(|s| *s > 0);
    }
    raw.parse::<f64>()
        .ok()
        .map(|n| n.round() as u64)
        .filter(|s| *s > 0)
}

/// JSON duration as seconds (number or string forms above). Callers that receive
/// milliseconds (SoundCloud, TikTok) convert before or after this helper.
pub(crate) fn parse_duration_value(v: &serde_json::Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(n).filter(|s| *s > 0);
    }
    if let Some(n) = v.as_f64() {
        return Some(n.round() as u64).filter(|s| *s > 0);
    }
    v.as_str().and_then(parse_duration_str)
}

/// Localized play/view counts: `1.2M`, `3,4K`, `1.2万`, `777.7万播放`, `3亿`.
pub(crate) fn parse_count(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let mut chars = raw.chars().peekable();
    let mut int_part = String::new();
    let mut frac = String::new();
    let mut seen_sep = false;
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            if seen_sep {
                frac.push(c);
            } else {
                int_part.push(c);
            }
            chars.next();
        } else if (c == '.' || c == ',') && !seen_sep && !int_part.is_empty() {
            seen_sep = true;
            chars.next();
        } else {
            break;
        }
    }
    if int_part.is_empty() {
        return None;
    }
    let base: f64 = if frac.is_empty() {
        int_part.parse().ok()?
    } else {
        format!("{int_part}.{frac}").parse().ok()?
    };
    let rest: String = chars.collect();
    let rest = rest.trim_start();
    let unit = if rest.starts_with('亿') {
        100_000_000.0
    } else if rest.starts_with('万') || rest.starts_with('萬') {
        10_000.0
    } else {
        let u = rest
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            .unwrap_or('\0');
        match u {
            'B' => 1_000_000_000.0,
            'M' => 1_000_000.0,
            'K' => 1_000.0,
            _ => 1.0,
        }
    };
    Some((base * unit) as u64)
}

/// Unix seconds/ms → `YYYY-MM-DD`. Strings already ISO-like are kept (trimmed).
/// `YYYYMMDD` (yt-dlp) becomes `YYYY-MM-DD`. Relative phrases like `2 days ago` are kept as-is
/// for the UI age parser.
pub(crate) fn normalize_date(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    // yt-dlp / Chinese portals often use YYYYMMDD (8 digits) — not a Unix timestamp.
    if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit()) {
        return format!("{}-{}-{}", &raw[0..4], &raw[4..6], &raw[6..8]);
    }
    if (9..=13).contains(&raw.len())
        && raw.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n) = raw.parse::<i64>()
    {
        return date_from_unix(n);
    }
    crate::integration::clean(raw, 32)
}

pub(crate) fn date_from_unix(n: i64) -> String {
    let secs = if n.abs() >= 1_000_000_000_000 {
        n / 1000
    } else {
        n
    };
    // Civil date via days since Unix epoch (UTC), no chrono dependency.
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Howard Hinnant's `civil_from_days` (UTC calendar date from days since 1970-01-01).
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64 + era * 400) as i32;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

#[cfg(test)]
mod meta_tests {
    use super::*;
    #[test]
    fn duration_forms() {
        assert_eq!(parse_duration_str("14:26"), Some(866));
        assert_eq!(parse_duration_str("1:02:05"), Some(3725));
        assert_eq!(parse_duration_str("PT1H2M3S"), Some(3723));
        assert_eq!(parse_duration_str("PT90S"), Some(90));
        assert_eq!(parse_duration_str("61"), Some(61));
        assert_eq!(parse_duration_str(""), None);
        assert_eq!(parse_duration_value(&serde_json::json!(3725)), Some(3725));
        assert_eq!(parse_duration_value(&serde_json::json!("03:42")), Some(222));
    }
    #[test]
    fn count_and_date_forms() {
        assert_eq!(parse_count("1.2M"), Some(1_200_000));
        assert_eq!(parse_count("3,4K"), Some(3_400));
        assert_eq!(parse_count("777.7万播放"), Some(7_777_000));
        assert_eq!(parse_count("3亿"), Some(300_000_000));
        assert_eq!(parse_count("12345"), Some(12345));
        assert_eq!(normalize_date("20240115"), "2024-01-15");
        assert_eq!(normalize_date("1700000000"), "2023-11-14");
        assert_eq!(normalize_date("2 days ago"), "2 days ago");
        assert_eq!(date_from_unix(0), "1970-01-01");
    }
}
#[derive(Clone, Default)]
pub struct Page {
    pub items: Vec<Hit>,
    pub next: Option<usize>,
}
// A pasted URL must never be fanned out as a keyword to unrelated services.
fn post_url(input: &str) -> Result<Option<Url>> {
    if !input.contains("://") {
        return Ok(None);
    }
    let url = zm_core::parse(input)?;
    crate::net::validate(&url)?;
    zm_core::source::platform(&url).ok_or("NO_SOURCE")?;
    Ok(Some(url))
}
pub fn post_source(input: &str) -> Result<Option<Source>> {
    let Some(url) = post_url(input)? else {
        return Ok(None);
    };
    Ok(Some(
        match zm_core::source::platform(&url).ok_or("NO_SOURCE")? {
            "YouTube" => Source::YouTube,
            "TikTok" => Source::TikTok,
            "Bilibili" => Source::Bilibili,
            "Dailymotion" => Source::Dailymotion,
            "SoundCloud" => Source::SoundCloud,
            "Mixcloud" => Source::Mixcloud,
            "Audius" => Source::Audius,
            "Internet Archive" => Source::Archive,
            name => Source::Post(name),
        },
    ))
}
fn needs_fallback(result: &Result<Page>) -> bool {
    let reason = match result {
        Err(code) => Some(*code),
        Ok(page) => match page.items.as_slice() {
            [hit] => hit.restricted,
            _ => None,
        },
    };
    reason.is_some_and(crate::transfer::can_fallback)
}
pub async fn fetch(
    source: Source,
    provider: Option<Provider>,
    query: String,
    offset: usize,
    route: zm_core::source::Route,
) -> Result<Page> {
    use zm_core::source::Route;
    if let Some(url) = post_url(&query)? {
        if offset != 0 || zm_core::source::platform(&url) != Some(source.name()) {
            return Err("URL");
        }
        if route != Route::Autolink {
            let result = match source {
                Source::YouTube => public::youtube(&query).await,
                Source::TikTok => public::tiktok(&query).await,
                _ => public::post(source, url.clone()).await,
            };
            if route != Route::Auto || provider.is_none() || !needs_fallback(&result) {
                return result;
            }
        }
        let media = provider
            .ok_or("API_KEY")?
            .resolve(&url)
            .await
            .map_err(|code| if code == "401" { "API_401" } else { code })?;
        let mut hit = Hit::new(source, media.title.clone(), url.clone());
        hit.thumbnail = media.thumbnail.clone();
        hit.prepared = Some(crate::integration::Checked {
            url,
            media: std::sync::Arc::new(media),
            at: std::time::Instant::now(),
        });
        return Ok(Page {
            items: vec![hit],
            next: None,
        });
    }
    match source {
        Source::Commons => return commons::search(&query, offset).await,
        Source::Nasa => return nasa::search(&query, offset).await,
        Source::Bilibili => return public::bilibili(&query, offset).await,
        Source::Dailymotion => return public::dailymotion(&query, offset).await,
        Source::SoundCloud => return public::soundcloud(&query, offset).await,
        Source::PeerTube => return public::peertube(&query, offset).await,
        Source::Mixcloud => return public::mixcloud(&query, offset).await,
        Source::Audius => return public::audius(&query, offset).await,
        Source::Archive => return public::archive(&query, offset).await,
        Source::Vimeo => return more::vimeo(&query, offset).await,
        Source::Post("Twitch") => return more::twitch(&query).await,
        Source::Post("Pinterest") => return more::pinterest(&query).await,
        Source::Post("Bandcamp") => return more::bandcamp(&query).await,
        Source::Post("Bluesky") => return more::bluesky(&query, offset).await,
        Source::Post("Tencent Video") => return more::tencent(&query, offset).await,
        Source::Post("iQIYI") => return more::iqiyi(&query, offset).await,
        Source::Post("Youku") => return more::youku(&query, offset).await,
        Source::Post("TED") => return more::ted(&query).await,
        Source::Post("Telegram") => return telegram::search(&query, offset).await,
        Source::Post("Threads") => return threads::search(&query, offset).await,
        Source::Post("Huangguo") => return public::huangguo(&query, offset).await,
        Source::Post("Hongguo") => return public::hongguo(&query, offset).await,
        _ if !source.has_keyword_search() => return Err("DIRECT_LINK"),
        _ => {}
    }
    if offset == 0 && route != Route::Autolink {
        let primary = match source {
            Source::YouTube => public::youtube(&query).await,
            Source::TikTok => public::tiktok(&query).await,
            _ => return Err("NO_SOURCE"),
        };
        if !matches!(&primary, Err(code) if crate::transfer::can_fallback(code))
            || provider.is_none()
            || route != Route::Auto
        {
            return primary;
        }
    }
    let op = match source {
        Source::YouTube => Operation::YouTube,
        Source::TikTok => Operation::TikTok,
        _ => return Err("NO_SOURCE"),
    };
    let data = provider
        .ok_or("API_KEY")?
        .search(op, &query, offset)
        .await
        .map_err(|e| if e == "401" { "API_401" } else { e })?;
    social::parse(source, &data, offset)
}
#[cfg(test)]
mod routing_tests {
    use super::*;
    #[test]
    fn public_metadata_does_not_change_the_fallback_policy() {
        let url = Url::parse("https://www.iq.com/short/example-123").unwrap();
        let mut hit = Hit::new(Source::Post("iQIYI"), "Example".into(), url);
        for (restriction, expected) in [
            (None, false),
            (Some("PLAYER"), true),
            (Some("ACCESS"), false),
            (Some("403"), false),
            (Some("PREVIEW_ONLY"), false),
            (Some("PROTECTED"), false),
        ] {
            hit.restricted = restriction;
            assert_eq!(
                needs_fallback(&Ok(Page {
                    items: vec![hit.clone()],
                    next: None
                })),
                expected
            );
        }
    }
    #[test]
    fn a_video_in_a_playlist_is_still_a_video() {
        for (path, expected) in [
            ("/watch?v=test&list=series", false),
            ("/playlist?list=series", true),
            ("/@example/videos", true),
            ("/shorts/123", false),
        ] {
            let url = Url::parse(&format!("https://www.youtube.com{path}")).unwrap();
            assert_eq!(
                Hit::new(Source::YouTube, "title".into(), url).collection(),
                expected
            );
        }
    }
    #[test]
    fn post_links_are_never_sent_to_unrelated_search_engines() {
        assert_eq!(post_source("nhạc Việt"), Ok(None));
        let url = format!(
            "https://huangguo.com/videos/my-show?share={}",
            "a".repeat(300)
        );
        assert_eq!(post_source(&url), Ok(Some(Source::Post("Huangguo"))));
        assert_eq!(
            post_source("https://hongguoduanju.com/player/123"),
            Ok(Some(Source::Post("Hongguo")))
        );
        assert_eq!(
            post_source("https://youtu.be/ys_iaP5KNdg"),
            Ok(Some(Source::YouTube))
        );
        assert_eq!(
            post_source("https://www.youtube.com.example.org/x"),
            Err("NO_SOURCE")
        );
        assert_eq!(post_source("https://127.0.0.1/"), Err("PRIVATE"));
        assert_eq!(
            post_source("https://name:secret@www.tiktok.com/x"),
            Err("URL")
        );
        assert_eq!(post_source("http://www.tiktok.com/x"), Err("HTTPS"));
    }
}

mod collection;
pub use collection::collection;
mod bili_collection;
pub use bili_collection::bilibili_subtitle;
