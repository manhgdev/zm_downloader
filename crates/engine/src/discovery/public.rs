//! Public searches. A pasted playlist or channel is expanded only when the
//! user asks to browse it. No automatic bulk downloading.
use super::{Hit, Page, Source};
use crate::{
    integration::clean,
    native,
    net::{self, Result},
};
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;

fn page_url(source: Source, input: &str) -> Result<Option<Url>> {
    if !input.starts_with("https://") {
        return Ok(None);
    }
    let url = zm_core::parse(input)?;
    net::validate(&url)?;
    if zm_core::source::platform(&url) != Some(source.name()) {
        return Err("URL");
    }
    Ok(Some(url))
}
pub async fn post(source: Source, url: Url) -> Result<Page> {
    let (list, restricted) = match native::post_listing(url.clone()).await {
        Ok(result) => result,
        Err(code @ ("403" | "401" | "PROTECTED" | "ACCESS")) if source.name() == "Vimeo" => {
            // Vimeo's public oEmbed describes some videos whose player
            // cannot be accessed. Do not pass on query strings or hashes.
            let id = url
                .path()
                .trim_matches('/')
                .strip_prefix("video/")
                .unwrap_or_else(|| url.path().trim_matches('/'));
            if id.is_empty() || id.len() > 20 || !id.bytes().all(|c| c.is_ascii_digit()) {
                return Err(code);
            }
            let endpoint = Url::parse(&format!(
                "https://vimeo.com/api/oembed.json?url=https://vimeo.com/{id}"
            ))
            .map_err(|_| code)?;
            let res = net::client(&endpoint, 12, false)
                .await?
                .get(endpoint)
                .send()
                .await
                .map_err(|_| code)?;
            let payload: Value =
                serde_json::from_slice(&net::body(res, 128 * 1024).await.map_err(|_| code)?)
                    .map_err(|_| code)?;
            if payload["type"] != "video"
                || payload["provider_name"] != "Vimeo"
                || crate::integration::string(&payload["video_id"]).as_deref() != Some(id)
            {
                return Err(code);
            }
            let mut hit = Hit::new(
                source,
                clean(payload["title"].as_str().ok_or(code)?, 180),
                url,
            );
            hit.duration = payload["duration"].as_u64();
            hit.thumbnail = payload["thumbnail_url"]
                .as_str()
                .and_then(|v| Url::parse(v).ok())
                .filter(|u| net::validate(u).is_ok());
            hit.author = clean(payload["author_name"].as_str().unwrap_or(""), 80);
            hit.restricted = Some(code);
            return Ok(Page {
                items: vec![hit],
                next: None,
            });
        }
        Err(code) => return Err(code),
    };
    let single = list.entries.len() == 1;
    let items = list
        .entries
        .into_iter()
        .filter_map(|entry| {
            let address = if single {
                url.clone()
            } else {
                zm_core::parse(&entry.url).ok()?
            };
            if zm_core::source::platform(&address) != Some(source.name())
                || net::validate(&address).is_err()
            {
                return None;
            }
            let mut hit = Hit::new(source, clean(&entry.title, 180), address);
            hit.restricted = restricted;
            hit.duration = entry.duration;
            hit.views = entry.view_count;
            hit.date = entry
                .upload_date
                .as_deref()
                .map(super::normalize_date)
                .unwrap_or_default();
            hit.thumbnail = entry
                .thumbnail
                .and_then(|s| Url::parse(&s).ok())
                .filter(|u| net::validate(u).is_ok());
            Some(hit)
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    Ok(Page { items, next: None })
}

pub async fn youtube(query: &str) -> Result<Page> {
    let mut url = if let Some(url) = page_url(Source::YouTube, query)? {
        url
    } else {
        let mut url = Url::parse("https://www.youtube.com/results").map_err(|_| "URL")?;
        url.query_pairs_mut().append_pair("search_query", query);
        url
    };
    if let Some(list) = url
        .query_pairs()
        .find(|(key, _)| key == "list")
        .map(|(_, value)| value.to_string())
    {
        url = Url::parse("https://www.youtube.com/playlist").map_err(|_| "URL")?;
        url.query_pairs_mut().append_pair("list", &list);
    }
    let listing = native::listing(url).await?;
    let mut seen = HashSet::new();
    let mut items = vec![];
    for entry in listing.entries {
        let Ok(url) = zm_core::parse(&entry.url) else {
            continue;
        };
        if net::validate(&url).is_err()
            || zm_core::source::platform(&url) != Some("YouTube")
            || !seen.insert(url.clone())
        {
            continue;
        }
        let mut hit = Hit::new(Source::YouTube, clean(&entry.title, 180), url);
        hit.duration = entry.duration;
        hit.views = entry.view_count;
        hit.thumbnail = entry
            .thumbnail
            .and_then(|v| Url::parse(&v).ok())
            .filter(|u| net::validate(u).is_ok());
        hit.date = entry
            .upload_date
            .as_deref()
            .map(super::normalize_date)
            .unwrap_or_default();
        items.push(hit)
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    Ok(Page { items, next: None })
}

pub async fn tiktok(query: &str) -> Result<Page> {
    if let Some(url) = page_url(Source::TikTok, query)? {
        let info = native::listing(url).await?;
        let items = info
            .entries
            .into_iter()
            .filter_map(|entry| {
                let url = zm_core::parse(&entry.url).ok()?;
                if zm_core::source::platform(&url) != Some("TikTok") {
                    return None;
                }
                let mut hit = Hit::new(Source::TikTok, clean(&entry.title, 180), url);
                hit.duration = entry.duration;
                hit.views = entry.view_count;
                hit.thumbnail = entry
                    .thumbnail
                    .and_then(|s| Url::parse(&s).ok())
                    .filter(|u| net::validate(u).is_ok());
                hit.author = hit
                    .url
                    .path_segments()?
                    .next()?
                    .trim_start_matches('@')
                    .to_owned();
                Some(hit)
            })
            .collect::<Vec<_>>();
        if items.is_empty() {
            return Err("NO_MEDIA");
        }
        return Ok(Page { items, next: None });
    }
    let mut url = Url::parse("https://www.tiktok.com/api/search/item/full/").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("keyword", query),
        ("count", "12"),
        ("offset", "0"),
        ("aid", "1988"),
    ]);
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let mut page = super::social::parse(Source::TikTok, &json, 0).map_err(|_| "PUBLIC_SEARCH")?;
    if page.items.is_empty() {
        return Err("PUBLIC_SEARCH");
    }
    page.next = None;
    Ok(page)
}

pub(super) fn strip_html_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut inside = false;
    for ch in raw.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn parse_colon_duration(raw: &str) -> Option<u64> {
    super::parse_duration_str(raw)
}

pub async fn bilibili(query: &str, offset: usize) -> Result<Page> {
    let page_num = (offset / 20) + 1;
    let spi_url =
        Url::parse("https://api.bilibili.com/x/frontend/finger/spi").map_err(|_| "URL")?;
    let client = net::client(&spi_url, 15, false).await?;
    let browser_ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

    let spi_res = client
        .get(spi_url)
        .header(reqwest::header::USER_AGENT, browser_ua)
        .header(reqwest::header::REFERER, "https://www.bilibili.com/")
        .send()
        .await
        .map_err(net::request_error)?;
    let spi_bytes = net::body(spi_res, 64 * 1024).await?;
    let spi_json: Value = serde_json::from_slice(&spi_bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let b3 = spi_json["data"]["b_3"]
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic() && b != b';'))
        .ok_or("PUBLIC_SEARCH")?;
    let b4 = spi_json["data"]["b_4"]
        .as_str()
        .filter(|s| s.bytes().all(|b| b.is_ascii_graphic() && b != b';'))
        .unwrap_or("");
    let cookie = if b4.is_empty() {
        format!("buvid3={b3}")
    } else {
        format!("buvid3={b3}; buvid4={b4}")
    };

    let mut search_url =
        Url::parse("https://api.bilibili.com/x/web-interface/search/type").map_err(|_| "URL")?;
    search_url.query_pairs_mut().extend_pairs([
        ("search_type", "video"),
        ("keyword", query),
        ("page", &page_num.to_string()),
    ]);
    let mut cookie_hdr =
        reqwest::header::HeaderValue::from_str(&cookie).map_err(|_| "PUBLIC_SEARCH")?;
    cookie_hdr.set_sensitive(true);

    let res = client
        .get(search_url)
        .header(reqwest::header::USER_AGENT, browser_ua)
        .header(reqwest::header::REFERER, "https://www.bilibili.com/")
        .header(reqwest::header::COOKIE, cookie_hdr)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    if json["code"].as_i64() != Some(0) {
        return Err("PUBLIC_SEARCH");
    }
    let list = json["data"]["result"].as_array().ok_or("NO_MEDIA")?;

    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for v in list {
        let Some(bvid) = v["bvid"].as_str().filter(|s| {
            s.starts_with("BV") && s.len() == 12 && s.bytes().all(|b| b.is_ascii_alphanumeric())
        }) else {
            continue;
        };
        let Ok(url) = Url::parse(&format!("https://www.bilibili.com/video/{bvid}")) else {
            continue;
        };
        if !seen.insert(url.clone()) {
            continue;
        }
        let raw_title = v["title"].as_str().unwrap_or(bvid);
        let title = clean(&strip_html_tags(raw_title), 180);
        if title.is_empty() {
            continue;
        }
        let mut hit = Hit::new(Source::Bilibili, title, url);
        hit.author = clean(v["author"].as_str().unwrap_or(""), 80);
        hit.views = v["play"]
            .as_u64()
            .or_else(|| v["play"].as_str().and_then(super::parse_count));
        hit.likes = v["favorites"].as_u64();
        hit.comments = v["review"].as_u64();
        hit.duration = v["duration"]
            .as_str()
            .and_then(parse_colon_duration)
            .or_else(|| super::parse_duration_value(&v["duration"]));
        hit.date = v["pubdate"]
            .as_i64()
            .map(super::date_from_unix)
            .or_else(|| v["pubdate"].as_str().map(super::normalize_date))
            .or_else(|| v["created"].as_i64().map(super::date_from_unix))
            .unwrap_or_default();
        if let Some(pic) = v["pic"].as_str() {
            let https_pic = if let Some(rest) = pic.strip_prefix("//") {
                format!("https://{rest}")
            } else {
                pic.replacen("http://", "https://", 1)
            };
            hit.thumbnail = Url::parse(&https_pic)
                .ok()
                .filter(|u| net::validate(u).is_ok());
        }
        items.push(hit);
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let num_pages = json["data"]["numPages"].as_u64().unwrap_or(1) as usize;
    let next = (page_num < num_pages).then_some(page_num * 20);
    Ok(Page { items, next })
}

pub async fn dailymotion(query: &str, offset: usize) -> Result<Page> {
    let page_num = (offset / 20) + 1;
    let mut url = Url::parse("https://api.dailymotion.com/videos").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("search", query),
        ("limit", "20"),
        ("page", &page_num.to_string()),
        (
            "fields",
            "id,title,duration,views_total,created_time,thumbnail_360_url,owner.screenname",
        ),
    ]);
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let list = json["list"].as_array().ok_or("NO_MEDIA")?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for v in list {
        let Some(id) = v["id"].as_str().filter(|s| {
            !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric())
        }) else {
            continue;
        };
        let Ok(video_url) = Url::parse(&format!("https://www.dailymotion.com/video/{id}")) else {
            continue;
        };
        if !seen.insert(video_url.clone()) {
            continue;
        }
        let title = clean(v["title"].as_str().unwrap_or(id), 180);
        let mut hit = Hit::new(Source::Dailymotion, title, video_url);
        hit.author = clean(v["owner.screenname"].as_str().unwrap_or(""), 80);
        hit.duration = super::parse_duration_value(&v["duration"]);
        hit.views = v["views_total"].as_u64();
        hit.date = v["created_time"]
            .as_i64()
            .map(super::date_from_unix)
            .or_else(|| v["created_time"].as_str().map(super::normalize_date))
            .unwrap_or_default();
        hit.thumbnail = v["thumbnail_360_url"]
            .as_str()
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| net::validate(u).is_ok());
        items.push(hit);
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let next = (json["has_more"] == true).then_some(page_num * 20);
    Ok(Page { items, next })
}

fn soundcloud_client_id() -> &'static tokio::sync::Mutex<Option<String>> {
    static CID: std::sync::OnceLock<tokio::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    CID.get_or_init(|| tokio::sync::Mutex::new(None))
}

async fn resolve_soundcloud_cid() -> Result<String> {
    if let Some(cached) = soundcloud_client_id().lock().await.clone() {
        return Ok(cached);
    }
    let home_url = Url::parse("https://soundcloud.com/").map_err(|_| "URL")?;
    let res = net::client(&home_url, 15, false)
        .await?
        .get(home_url)
        .send()
        .await
        .map_err(net::request_error)?;
    let html =
        String::from_utf8(net::body(res, 2 * 1024 * 1024).await?).map_err(|_| "PUBLIC_SEARCH")?;

    let mut scripts = Vec::new();
    for chunk in html.split("src=\"https://a-v2.sndcdn.com/assets/").skip(1) {
        if let Some((file, _)) = chunk.split_once('"')
            && file.ends_with(".js")
        {
            scripts.push(format!("https://a-v2.sndcdn.com/assets/{file}"));
        }
    }

    for js_raw in scripts.into_iter().rev().take(4) {
        let Ok(js_url) = Url::parse(&js_raw) else {
            continue;
        };
        let Ok(client) = net::client(&js_url, 15, false).await else {
            continue;
        };
        let Ok(resp) = client.get(js_url).send().await else {
            continue;
        };
        let Ok(bytes) = net::body(resp, 4 * 1024 * 1024).await else {
            continue;
        };
        let Ok(js) = String::from_utf8(bytes) else {
            continue;
        };
        for needle in ["client_id:\"", "client_id="] {
            for part in js.split(needle).skip(1) {
                let token: String = part
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                if (28..=36).contains(&token.len()) {
                    *soundcloud_client_id().lock().await = Some(token.clone());
                    return Ok(token);
                }
            }
        }
    }
    Err("PUBLIC_SEARCH")
}

pub async fn soundcloud(query: &str, offset: usize) -> Result<Page> {
    let cid = resolve_soundcloud_cid().await?;
    let mut url = Url::parse("https://api-v2.soundcloud.com/search/tracks").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("q", query),
        ("client_id", &cid),
        ("limit", "20"),
        ("offset", &offset.to_string()),
    ]);
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    if matches!(res.status().as_u16(), 401 | 403) {
        *soundcloud_client_id().lock().await = None;
        return Err("PUBLIC_SEARCH");
    }
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let list = json["collection"].as_array().ok_or("NO_MEDIA")?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for v in list {
        let Some(permalink) = v["permalink_url"]
            .as_str()
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| {
                zm_core::source::platform(u) == Some("SoundCloud") && net::validate(u).is_ok()
            })
        else {
            continue;
        };
        if !seen.insert(permalink.clone()) {
            continue;
        }
        let title = clean(v["title"].as_str().unwrap_or("SoundCloud Track"), 180);
        let mut hit = Hit::new(Source::SoundCloud, title, permalink);
        hit.author = clean(v["user"]["username"].as_str().unwrap_or(""), 80);
        hit.duration = v["duration"].as_u64().map(|ms| ms / 1000);
        hit.views = v["playback_count"].as_u64();
        hit.likes = v["likes_count"].as_u64();
        hit.comments = v["comment_count"].as_u64();
        hit.date = v["created_at"]
            .as_str()
            .or_else(|| v["display_date"].as_str())
            .map(super::normalize_date)
            .unwrap_or_default();
        hit.thumbnail = v["artwork_url"]
            .as_str()
            .or_else(|| v["user"]["avatar_url"].as_str())
            .map(|s| s.replace("-large.", "-t500x500."))
            .and_then(|s| Url::parse(&s).ok())
            .filter(|u| net::validate(u).is_ok());
        items.push(hit);
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let total = json["total_results"].as_u64().unwrap_or(0) as usize;
    let next = (offset + items.len() < total).then_some(offset + 20);
    Ok(Page { items, next })
}

pub async fn peertube(query: &str, offset: usize) -> Result<Page> {
    let mut url = Url::parse("https://sepiasearch.org/api/v1/search/videos").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("search", query),
        ("start", &offset.to_string()),
        ("count", "20"),
        ("nsfw", "false"),
    ]);
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let list = json["data"].as_array().ok_or("NO_MEDIA")?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for v in list {
        let Some(video_url) = v["url"]
            .as_str()
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| net::validate(u).is_ok())
        else {
            continue;
        };
        if !seen.insert(video_url.clone()) {
            continue;
        }
        let title = clean(v["name"].as_str().unwrap_or("PeerTube Video"), 180);
        let mut hit = Hit::new(Source::PeerTube, title, video_url);
        hit.author = clean(
            v["channel"]["displayName"]
                .as_str()
                .or_else(|| v["account"]["displayName"].as_str())
                .unwrap_or(""),
            80,
        );
        hit.duration = super::parse_duration_value(&v["duration"]);
        hit.views = v["views"].as_u64();
        hit.date = v["publishedAt"]
            .as_str()
            .or_else(|| v["createdAt"].as_str())
            .map(super::normalize_date)
            .unwrap_or_default();
        hit.thumbnail = v["thumbnailUrl"]
            .as_str()
            .or_else(|| v["previewUrl"].as_str())
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| net::validate(u).is_ok());
        items.push(hit);
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let total = json["total"].as_u64().unwrap_or(0) as usize;
    let next = (offset + items.len() < total).then_some(offset + 20);
    Ok(Page { items, next })
}

pub async fn mixcloud(query: &str, offset: usize) -> Result<Page> {
    let mut url = Url::parse("https://api.mixcloud.com/search/").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("q", query),
        ("type", "cloudcast"),
        ("limit", "20"),
        ("offset", &offset.to_string()),
    ]);
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let list = json["data"].as_array().ok_or("NO_MEDIA")?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for v in list {
        let Some(cast_url) = v["url"]
            .as_str()
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| {
                zm_core::source::platform(u) == Some("Mixcloud") && net::validate(u).is_ok()
            })
        else {
            continue;
        };
        if !seen.insert(cast_url.clone()) {
            continue;
        }
        let title = clean(v["name"].as_str().unwrap_or("Mixcloud"), 180);
        let mut hit = Hit::new(Source::Mixcloud, title, cast_url);
        hit.author = clean(v["user"]["name"].as_str().unwrap_or(""), 80);
        hit.duration = v["audio_length"].as_u64();
        hit.views = v["play_count"].as_u64();
        hit.likes = v["favorite_count"].as_u64();
        hit.comments = v["comment_count"].as_u64();
        hit.date = v["created_time"]
            .as_str()
            .or_else(|| v["updated_time"].as_str())
            .map(super::normalize_date)
            .unwrap_or_default();
        hit.thumbnail = v["pictures"]["large"]
            .as_str()
            .or_else(|| v["pictures"]["medium"].as_str())
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| net::validate(u).is_ok());
        items.push(hit);
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let next = json["paging"]["next"]
        .as_str()
        .is_some()
        .then_some(offset + 20);
    Ok(Page { items, next })
}

pub async fn audius(query: &str, offset: usize) -> Result<Page> {
    let mut url =
        Url::parse("https://discoveryprovider.audius.co/v1/tracks/search").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("query", query),
        ("offset", &offset.to_string()),
        ("limit", "20"),
        ("app_name", "zm_downloader"),
    ]);
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let list = json["data"].as_array().ok_or("NO_MEDIA")?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for v in list {
        let Some(permalink) = v["permalink"]
            .as_str()
            .filter(|s| s.starts_with('/') && s.len() > 2)
        else {
            continue;
        };
        let Ok(track_url) = Url::parse(&format!("https://audius.co{permalink}")) else {
            continue;
        };
        if net::validate(&track_url).is_err() || !seen.insert(track_url.clone()) {
            continue;
        }
        let title = clean(v["title"].as_str().unwrap_or("Audius Track"), 180);
        let mut hit = Hit::new(Source::Audius, title, track_url);
        hit.author = clean(v["user"]["name"].as_str().unwrap_or(""), 80);
        hit.duration = super::parse_duration_value(&v["duration"]);
        hit.views = v["play_count"].as_u64();
        hit.likes = v["favorite_count"].as_u64();
        hit.date = v["release_date"]
            .as_str()
            .or_else(|| v["created_at"].as_str())
            .map(super::normalize_date)
            .unwrap_or_default();
        hit.thumbnail = v["artwork"]["480x480"]
            .as_str()
            .or_else(|| v["artwork"]["150x150"].as_str())
            .and_then(|s| Url::parse(s).ok())
            .filter(|u| net::validate(u).is_ok());
        items.push(hit);
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let next = (items.len() >= 20).then_some(offset + 20);
    Ok(Page { items, next })
}

pub async fn archive(query: &str, offset: usize) -> Result<Page> {
    let page_num = (offset / 20) + 1;
    let q_expr = format!("({query}) AND mediatype:(movies)");
    let mut url = Url::parse("https://archive.org/advancedsearch.php").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("q", q_expr.as_str()),
        ("fl[]", "identifier"),
        ("fl[]", "title"),
        ("fl[]", "creator"),
        ("fl[]", "downloads"),
        ("fl[]", "runtime"),
        ("fl[]", "publicdate"),
        ("fl[]", "date"),
        ("rows", "20"),
        ("page", &page_num.to_string()),
        ("output", "json"),
    ]);
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    let docs = json["response"]["docs"].as_array().ok_or("NO_MEDIA")?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for v in docs {
        let Some(ident) = v["identifier"].as_str().filter(|s| {
            !s.is_empty()
                && s.len() <= 120
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        }) else {
            continue;
        };
        let Ok(item_url) = Url::parse(&format!("https://archive.org/details/{ident}")) else {
            continue;
        };
        if !seen.insert(item_url.clone()) {
            continue;
        }
        let title = clean(v["title"].as_str().unwrap_or(ident), 180);
        let mut hit = Hit::new(Source::Archive, title, item_url);
        hit.author = clean(
            v["creator"]
                .as_str()
                .or_else(|| v["creator"][0].as_str())
                .unwrap_or(""),
            80,
        );
        hit.views = v["downloads"].as_u64();
        // `runtime` is free text ("1:23:45", "3600" or a list of them); keep it only when it parses.
        hit.duration = v["runtime"]
            .as_str()
            .or_else(|| v["runtime"][0].as_str())
            .and_then(parse_colon_duration)
            .or_else(|| {
                v["runtime"]
                    .as_str()
                    .or_else(|| v["runtime"][0].as_str())
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|s| *s > 0)
            });
        hit.date = v["publicdate"]
            .as_str()
            .or_else(|| v["date"].as_str())
            .or_else(|| v["publicdate"][0].as_str())
            .or_else(|| v["date"][0].as_str())
            .map(super::normalize_date)
            .unwrap_or_default();
        hit.thumbnail = Url::parse(&format!("https://archive.org/services/img/{ident}")).ok();
        items.push(hit);
    }
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let total = json["response"]["numFound"].as_u64().unwrap_or(0) as usize;
    let next = (page_num * 20 < total).then_some(page_num * 20);
    Ok(Page { items, next })
}

fn attr_val<'a>(fragment: &'a str, key: &str) -> Option<&'a str> {
    let pattern = format!("{key}=\"");
    let (_, after) = fragment.split_once(&pattern)?;
    let (val, _) = after.split_once('"')?;
    Some(val)
}

fn parse_huangguo_search_html(html: &str) -> Vec<Hit> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for seg in html.split("<article").skip(1) {
        let Some((open_tag, rest)) = seg.split_once('>') else {
            continue;
        };
        let Some(card_id) = attr_val(open_tag, "data-drama-card")
            .filter(|s| !s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let body = rest.split("</article>").next().unwrap_or(rest);
        let has_video_route = body.contains(&format!("\"/video/{card_id}/\""));
        let path = if has_video_route {
            format!("https://huangguodrama.ai/video/{card_id}/")
        } else {
            format!("https://huangguodrama.ai/detail/{card_id}/")
        };
        let Ok(url) = Url::parse(&path) else {
            continue;
        };
        if !seen.insert(url.clone()) {
            continue;
        }
        let raw_title = attr_val(body, "aria-label")
            .filter(|s| !s.trim().is_empty())
            .map(strip_html_tags)
            .or_else(|| {
                let (_, h3) = body.split_once("hg-poster__title")?;
                let (_, inner) = h3.split_once('>')?;
                let (h3_body, _) = inner.split_once("</h3>")?;
                Some(strip_html_tags(h3_body))
            })
            .unwrap_or_else(|| format!("Huangguo #{card_id}"));
        let title = clean(&raw_title, 180);
        if title.is_empty() {
            continue;
        }

        let mut hit = Hit::new(Source::Post("Huangguo"), title, url);
        hit.author = "黄果短剧 (Huangguo)".into();
        if let Some((_, ep_after)) = body.split_once("hg-drama-card__episode\">")
            && let Some((ep_txt, _)) = ep_after.split_once('<')
        {
            hit.date = clean(&strip_html_tags(ep_txt), 24);
        }
        if let Some((_, img_seg)) = body.split_once("<img")
            && let Some((img_tag, _)) = img_seg.split_once('>')
            && let Some(raw_src) = attr_val(img_tag, "src")
        {
            let unescaped = raw_src.replace("&amp;", "&");
            let resolved_thumb = if unescaped.starts_with("/_next/image/") {
                Url::parse(&format!("https://huangguodrama.ai{unescaped}"))
                    .ok()
                    .and_then(|u| {
                        u.query_pairs()
                            .find(|(k, _)| k == "url")
                            .map(|(_, v)| v.into_owned())
                    })
                    .and_then(|s| Url::parse(&s).ok())
            } else if unescaped.starts_with("https://") {
                Url::parse(&unescaped).ok()
            } else if unescaped.starts_with('/') {
                Url::parse(&format!("https://huangguodrama.ai{unescaped}")).ok()
            } else {
                None
            };
            hit.thumbnail = resolved_thumb.filter(|u| net::validate(u).is_ok());
        }
        items.push(hit);
    }
    items
}

pub async fn huangguo(query: &str, offset: usize) -> Result<Page> {
    let page_num = (offset / 24) + 1;
    let mut url = Url::parse("https://huangguodrama.ai/search/").map_err(|_| "URL")?;
    url.query_pairs_mut().append_pair("q", query);
    if page_num > 1 {
        url.query_pairs_mut()
            .append_pair("page", &page_num.to_string());
    }
    let res = net::client(&url, 15, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let html =
        String::from_utf8(net::body(res, 2 * 1024 * 1024).await?).map_err(|_| "PUBLIC_SEARCH")?;
    let items = parse_huangguo_search_html(&html);
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let next = (items.len() >= 24).then_some(page_num * 24);
    Ok(Page { items, next })
}

fn parse_hongguo_router_json(html: &str) -> Option<Value> {
    for chunk in html.split("_ROUTER_DATA").skip(1) {
        let Some(after_eq) = chunk.trim_start().strip_prefix('=') else {
            continue;
        };
        if let Some(Ok(val)) = serde_json::Deserializer::from_str(after_eq.trim_start())
            .into_iter()
            .next()
        {
            return Some(val);
        }
    }
    None
}

fn collect_hongguo_hits(data: &Value, query: &str, seen: &mut HashSet<Url>, out: &mut Vec<Hit>) {
    let q_low = query.trim().to_lowercase();
    let wildcard = matches!(
        q_low.as_str(),
        "hongguo"
            | "红果"
            | "红果短剧"
            | "duanju"
            | "短剧"
            | "drama"
            | "short"
            | "ai"
            | "anime"
            | "漫剧"
    );
    let tokens: Vec<&str> = q_low.split_whitespace().filter(|s| !s.is_empty()).collect();

    let mut push_item = |v: &Value, section_tag: &str| {
        let Some(sid) = v["series_id"]
            .as_str()
            .or_else(|| v["seriesId"].as_str())
            .filter(|s| !s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_digit()))
        else {
            return;
        };
        let raw_title = v["series_title"]
            .as_str()
            .or_else(|| v["series_name"].as_str())
            .unwrap_or("");
        let title = clean(raw_title, 180);
        if title.is_empty() {
            return;
        }
        let mut cats = String::from(section_tag);
        for c in v["category_list"].as_array().into_iter().flatten() {
            if let Some(cn) = c["name"].as_str() {
                cats.push(' ');
                cats.push_str(cn);
            }
        }
        for tag in v["tags"].as_array().into_iter().flatten() {
            if let Some(tag) = tag.as_str() {
                cats.push(' ');
                cats.push_str(tag);
            }
        }
        let intro = v["series_intro"].as_str().unwrap_or("");
        let haystack = format!("{title} {cats} {intro}").to_lowercase();
        let matched = if q_low == "ai" || q_low == "anime" || q_low == "漫剧" {
            haystack.contains("ai")
                || haystack.contains("漫")
                || haystack.contains("奇幻")
                || haystack.contains(&q_low)
        } else {
            wildcard
                || haystack.contains(&q_low)
                || (!tokens.is_empty() && tokens.iter().all(|t| haystack.contains(t)))
        };
        if !matched {
            return;
        }
        let Ok(url) = Url::parse(&format!("https://hongguoduanju.com/player/{sid}")) else {
            return;
        };
        if !seen.insert(url.clone()) {
            return;
        }
        let mut hit = Hit::new(Source::Post("Hongguo"), title, url);
        hit.author = "红果短剧 (Hongguo)".into();
        if let Some(ep_txt) = v["episode_right_text"].as_str().filter(|s| !s.is_empty()) {
            hit.date = clean(ep_txt, 24);
        } else if let Some(cnt) = v["episode_cnt"].as_u64().filter(|n| *n > 0) {
            hit.date = format!("全{cnt}集");
        }
        hit.likes = v["series_like_count"]
            .as_u64()
            .or_else(|| v["series_like_count"].as_str().and_then(|s| s.parse().ok()));
        hit.thumbnail = v["series_cover"]
            .as_str()
            .or_else(|| v["cover"].as_str())
            .map(|s| s.replacen("http://", "https://", 1))
            .and_then(|s| Url::parse(&s).ok())
            .filter(|u| net::validate(u).is_ok());
        out.push(hit);
    };

    for sec in data["loaderData"]["page"]["homeSections"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let tag = sec["tab_name"].as_str().unwrap_or("");
        for item in sec["video_list"].as_array().into_iter().flatten() {
            push_item(item, tag);
        }
    }
    let cat_node = &data["loaderData"]["category_$"];
    let cat_tag = cat_node["categoryRoute"]["displayName"]
        .as_str()
        .unwrap_or("");
    for item in cat_node["recommendList"].as_array().into_iter().flatten() {
        push_item(item, cat_tag);
    }
}

/// Search a bounded set of public catalog pages, not the entire Hongguo index.
async fn hongguo_catalog_page(raw_url: &str) -> Option<Value> {
    let url = Url::parse(raw_url).ok()?;
    let client = net::client(&url, 8, false).await.ok()?;
    let response = client.get(url).send().await.ok()?;
    let bytes = net::body(response, 2 * 1024 * 1024).await.ok()?;
    parse_hongguo_router_json(std::str::from_utf8(&bytes).ok()?)
}

pub async fn hongguo(query: &str, offset: usize) -> Result<Page> {
    let pages = [
        "https://hongguoduanju.com/",
        "https://hongguoduanju.com/category/real-drama",
        "https://hongguoduanju.com/category/ai-drama",
        "https://hongguoduanju.com/category/comic-drama",
    ];
    let mut all_hits = Vec::new();
    let mut seen = HashSet::new();
    let first =
        futures_util::future::join_all(pages.iter().map(|url| hongguo_catalog_page(url))).await;
    let had_catalog = first.iter().any(Option::is_some);
    for data in first.into_iter().flatten() {
        collect_hongguo_hits(&data, query, &mut seen, &mut all_hits);
    }
    // A narrow Chinese-language query may be absent from the front pages.
    // Consult just the next public page of each category, never crawl the whole index.
    if all_hits.is_empty()
        && query
            .chars()
            .any(|ch| ('\u{3400}'..='\u{9fff}').contains(&ch))
    {
        let more = pages[1..]
            .iter()
            .map(|url| format!("{url}?page=2"))
            .collect::<Vec<_>>();
        for data in futures_util::future::join_all(more.iter().map(|url| hongguo_catalog_page(url)))
            .await
            .into_iter()
            .flatten()
        {
            collect_hongguo_hits(&data, query, &mut seen, &mut all_hits);
        }
    }
    if !had_catalog && all_hits.is_empty() {
        return Err("PUBLIC_SEARCH");
    }
    let total = all_hits.len();
    let items: Vec<Hit> = all_hits.into_iter().skip(offset).take(20).collect();
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    let next = (offset + items.len() < total).then_some(offset + 20);
    Ok(Page { items, next })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_strip_and_duration_parsing() {
        assert_eq!(
            strip_html_tags("Epic <em class=\"keyword\">Anime</em> &amp; OST"),
            "Epic Anime & OST"
        );
        assert_eq!(parse_colon_duration("14:26"), Some(866));
        assert_eq!(parse_colon_duration("1:02:05"), Some(3725));
        assert_eq!(parse_colon_duration(""), None);
    }

    #[test]
    fn hongguo_matches_synopsis_and_tags_without_ignoring_words() {
        let catalog = serde_json::json!({"loaderData":{"category_$":{"recommendList":[
            {"series_id":"12345","series_name":"一鉴千金","series_intro":"这是主角逆袭的故事。","tags":["都市"]}
        ]}}});
        for (query, expected) in [("逆袭", 1), ("都市 逆袭", 1), ("都市 咖啡", 0)] {
            let mut results = Vec::new();
            collect_hongguo_hits(&catalog, query, &mut HashSet::new(), &mut results);
            assert_eq!(results.len(), expected, "{query}");
        }
    }

    #[test]
    fn huangguo_and_hongguo_catalog_parsers() {
        let hg_html = r#"<article class="hg-drama-card" data-drama-card="163010">
            <a href="/video/163010/" aria-label="囚爱：无法逃离"><img src="/_next/image/?url=https%3A%2F%2Fhuangguo.chat%2Fmotion%2Fcover.jpg&amp;w=640"/>
            <span class="hg-drama-card__episode">已上线 51 集</span></a>
            <h3 class="hg-poster__title"><a href="/detail/163010/">囚爱：无法逃离</a></h3>
        </article>"#;
        let hg_hits = parse_huangguo_search_html(hg_html);
        assert_eq!(hg_hits.len(), 1);
        assert_eq!(
            hg_hits[0].url.as_str(),
            "https://huangguodrama.ai/video/163010/"
        );
        assert_eq!(hg_hits[0].title, "囚爱：无法逃离");
        assert_eq!(hg_hits[0].date, "已上线 51 集");
        assert_eq!(
            hg_hits[0].thumbnail.as_ref().map(Url::as_str),
            Some("https://huangguo.chat/motion/cover.jpg")
        );

        let router_html = r#"<script>window._ROUTER_DATA = {"loaderData":{"page":{"homeSections":[{"tab_name":"热播漫剧","video_list":[{"series_id":"7717682679008742424","series_title":"公路求生榜一","episode_right_text":"全191集","series_cover":"https://p6-novel.byteimg.com/cover.jpg"}]}]}}};</script>"#;
        let json = parse_hongguo_router_json(router_html).unwrap();
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        collect_hongguo_hits(&json, "anime", &mut seen, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].url.as_str(),
            "https://hongguoduanju.com/player/7717682679008742424"
        );
        assert_eq!(out[0].date, "全191集");
    }
}
