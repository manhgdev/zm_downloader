//! Public post pages and player metadata. Parse data bound to the requested
//! post only. Never run scripts or borrow recommendations, ads or previews.
mod apis;
mod pages;
use super::classify;
use crate::net::{self, Result};
use reqwest::Url;
use serde_json::Value;
use telluride::{
    html,
    http::{Fetcher, Request},
    model::Info,
    scrape::{format_from_url, new_info},
};
use zm_core::source::platform;

pub(super) fn handles(u: &Url) -> bool {
    matches!(
        platform(u),
        Some(
            "Kuaishou"
                | "Dailymotion"
                | "Vimeo"
                | "Telegram"
                | "Bilibili"
                | "Pinterest"
                | "Reddit"
                | "Douyin"
                | "Xigua Video"
                | "Weibo"
                | "Xiaohongshu"
                | "Youku"
                | "iQIYI"
                | "Hongguo"
                | "Huangguo"
                | "Tencent Video"
                | "Mango TV"
        )
    )
}

pub(super) fn listing(
    fetcher: &dyn Fetcher,
    url: &Url,
) -> Option<Result<(Info, Option<&'static str>)>> {
    let site = platform(url)?;
    let info = new_info(site, site, "", site, url.as_str());
    match site {
        "Tencent Video" => return Some(apis::tencent(fetcher, url, info, 0)),
        "Mango TV" => return Some(apis::mgtv(fetcher, url, info, 0)),
        "Youku" | "Hongguo" | "iQIYI" | "Huangguo" => {}
        _ => return None,
    }
    Some(pages::inspect(fetcher, url, info))
}

pub(super) fn extract(fetcher: &dyn Fetcher, url: &Url, cap: u64) -> Option<Result<Info>> {
    let site = platform(url)?;
    let info = new_info(site, site, "", site, url.as_str());
    Some(match site {
        "Douyin" => apis::douyin(fetcher, url, info),
        "Weibo" => apis::weibo(fetcher, url, info),
        "Tencent Video" => apis::tencent(fetcher, url, info, cap).and_then(apis::playable),
        "Mango TV" => apis::mgtv(fetcher, url, info, cap).and_then(apis::playable),
        "Xigua Video" | "Xiaohongshu" | "Youku" | "iQIYI" | "Hongguo" | "Huangguo" => {
            pages::extract(fetcher, url, info)
        }
        "Kuaishou" => kuaishou(fetcher, url, info),
        "Dailymotion" => dailymotion(fetcher, url, info),
        "Vimeo" => vimeo(fetcher, url, info, cap),
        "Telegram" => telegram(fetcher, url, info),
        "Bilibili" => bilibili(fetcher, url, info, cap),
        "Pinterest" => match apis::pinterest_search_pin(url, info.clone()) {
            Some(result) => result,
            None => match pinterest(fetcher, url, info) {
                Err("NO_SOURCE" | "NO_MEDIA") => return None,
                result => result,
            },
        },
        "Reddit" => match reddit(fetcher, url, info) {
            Err("NO_SOURCE" | "NO_MEDIA") => return None,
            result => result,
        },
        _ => return None,
    })
}

fn page(fetcher: &dyn Fetcher, url: &str) -> Result<(Url, String)> {
    let req = Request::get(url).header("Accept", "text/html,application/json;q=0.9,*/*;q=0.8");
    let res = fetcher.fetch(&req).map_err(classify)?;
    net::status(res.status)?;
    let origin = Url::parse(&res.final_url).map_err(|_| "URL")?;
    let html = String::from_utf8(res.body).map_err(|_| "EXTRACT")?;
    if origin.path().contains("/website-login/")
        || origin.path().starts_with("/login/")
        || origin
            .domain()
            .is_some_and(|s| s.starts_with("passport.") || s.starts_with("visitor.passport."))
    {
        return Err("ACCESS");
    }
    if html.contains("byted_acrawler") && html.contains("_ac_nonce") && !html.contains("<title>") {
        return Err("VERIFICATION");
    }
    Ok((origin, html))
}
fn json(fetcher: &dyn Fetcher, url: &str) -> Result<Value> {
    serde_json::from_str(&page(fetcher, url)?.1).map_err(|_| "EXTRACT")
}
fn json_prefix(raw: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(raw.trim_start())
        .into_iter()
        .next()?
        .ok()
}
fn id_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn numeric(s: &str) -> bool {
    !s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_digit())
}
fn push(info: &mut Info, raw: &str, height: Option<u64>) {
    let Ok(url) = Url::parse(raw) else { return };
    if net::validate(&url).is_err() || info.formats.iter().any(|f| f.url == raw) {
        return;
    }
    let mut f = format_from_url("public", raw);
    f.height = height.and_then(|h| u32::try_from(h).ok());
    info.formats.push(f);
}
fn checked(info: Info) -> Result<Info> {
    if info.formats.is_empty() {
        Err("NO_MEDIA")
    } else {
        Ok(info)
    }
}

fn kuaishou(fetcher: &dyn Fetcher, url: &Url, mut info: Info) -> Result<Info> {
    let (final_url, body) = page(fetcher, url.as_str())?;
    if platform(&final_url) != Some("Kuaishou") {
        return Err("REDIRECT");
    }
    if let Some(error) = body.trim().strip_prefix('{')
        && error.contains("error_msg")
    {
        return Err("UNAVAILABLE");
    }
    let (_, state) = body.split_once("window.INIT_STATE").ok_or("NO_SOURCE")?;
    let data =
        json_prefix(state.trim_start().strip_prefix('=').ok_or("EXTRACT")?).ok_or("EXTRACT")?;
    let id = final_url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .ok_or("URL")?;
    let photo = data
        .as_object()
        .ok_or("EXTRACT")?
        .values()
        .filter_map(|v| v.get("photo"))
        .find(|p| {
            p["photoId"] == id
                || p["mainMvUrls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| Url::parse(v["url"].as_str()?).ok())
                    .any(|u| {
                        u.query_pairs().any(|(key, v)| {
                            key == "clientCacheKey"
                                && v.strip_prefix(id)
                                    .is_some_and(|s| s.starts_with(['_', '.']))
                        })
                    })
        })
        .ok_or("NO_MEDIA")?;
    info.id = id.into();
    info.title = photo["caption"].as_str().unwrap_or(id).to_owned();
    info.thumbnail = photo["coverUrls"][0]["url"].as_str().map(str::to_owned);
    info.duration = photo["duration"].as_u64().map(|ms| ms.div_ceil(1000));
    info.uploader = photo["userName"].as_str().map(str::to_owned);
    for v in photo["mainMvUrls"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .take(8)
    {
        if let Some(raw) = v["url"].as_str() {
            push(&mut info, raw, photo["height"].as_u64());
        }
    }
    checked(info)
}
fn dailymotion(fetcher: &dyn Fetcher, url: &Url, mut info: Info) -> Result<Info> {
    let path = url.path().trim_matches('/');
    let id = if url.domain() == Some("dai.ly") {
        path
    } else {
        path.strip_prefix("video/")
            .or_else(|| path.strip_prefix("embed/video/"))
            .ok_or("NO_SOURCE")?
    };
    let id = id.split('_').next().filter(|id| id_part(id)).ok_or("URL")?;
    // Neon app id matches the public web player and still returns qualities
    // when the bare metadata path is sparse. Referer keeps the anonymous
    // jar cookies that cdndirector later requires on the master playlist.
    let meta =
        format!("https://www.dailymotion.com/player/metadata/video/{id}?app=com.dailymotion.neon");
    let req = Request::get(&meta)
        .header("Accept", "application/json")
        .header("Referer", "https://www.dailymotion.com/");
    let res = fetcher.fetch(&req).map_err(classify)?;
    net::status(res.status)?;
    let data: Value = serde_json::from_slice(&res.body).map_err(|_| "EXTRACT")?;
    if data["protected_delivery"] == true || data["drm"] == true {
        return Err("PROTECTED");
    }
    if !data["error"].is_null() || data["private"] == true {
        return Err("UNAVAILABLE");
    }
    if data["is_live"] == true || data["mode"] == "live" {
        return Err("HLS_LIVE");
    }
    info.id = id.into();
    info.title = data["title"].as_str().unwrap_or(id).into();
    info.duration = data["duration"].as_u64();
    info.thumbnail = ["thumbnails", "posters"]
        .into_iter()
        .find_map(|group| {
            ["360", "240", "180", "480"]
                .into_iter()
                .find_map(|size| data[group][size].as_str())
        })
        .map(str::to_owned);
    // `qualities` often only lists `auto` (HLS). `stream_formats` still names
    // the ladder (380/480/720/1080) so 1080p requests can fall back cleanly.
    let ladder_max = data["stream_formats"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, _)| k.parse::<u64>().ok())
        .max();
    for (key, values) in data["qualities"].as_object().ok_or("NO_MEDIA")? {
        for v in values.as_array().into_iter().flatten() {
            let Some(raw) = v["url"].as_str() else {
                continue;
            };
            let media_type = v["type"].as_str().unwrap_or("");
            if media_type.contains("lumberjack") {
                continue;
            }
            let hls = media_type.to_ascii_lowercase().contains("mpegurl");
            let mp4 = media_type == "video/mp4" || media_type.is_empty() && raw.contains(".mp4");
            if !hls && !mp4 {
                continue;
            }
            let height = key
                .parse()
                .ok()
                .or_else(|| {
                    // /H264-1920x1080/ style progressive URLs.
                    raw.split("/H264-")
                        .nth(1)
                        .and_then(|rest| rest.split('/').next())
                        .and_then(|dim| dim.split('x').nth(1))
                        .and_then(|h| h.parse().ok())
                })
                .or(ladder_max);
            push(&mut info, raw, height);
        }
    }
    checked(info)
}

/// `(id, unlisted hash)` for public / player / channel video URLs.
fn vimeo_ids(url: &Url) -> Result<(String, Option<String>)> {
    let host = url.domain().unwrap_or_default();
    if !matches!(host, "vimeo.com" | "www.vimeo.com" | "player.vimeo.com") {
        return Err("NO_SOURCE");
    }
    let path = url.path().trim_matches('/');
    if path.starts_with("event/") || path.starts_with("ondemand/") || path.contains("/review/") {
        return Err("NO_SOURCE");
    }
    let clip = |s: &str| !s.is_empty() && s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<_> = path.split('/').collect();
    // Containers name the clip after a `video(s)` segment; their own numeric
    // ids (showcase/album/group) must never be taken for the clip.
    let at = match parts.first().copied() {
        Some("showcase" | "album" | "groups" | "channels" | "manage") => parts
            .iter()
            .position(|p| matches!(*p, "video" | "videos"))
            .map(|i| i + 1)
            .or_else(|| {
                (parts[0] == "channels" && parts.len() >= 3 && clip(parts[2])).then_some(2)
            }),
        Some("video" | "videos") => Some(1),
        _ => Some(0),
    }
    .filter(|&i| parts.get(i).is_some_and(|p| clip(p)))
    .ok_or("NO_SOURCE")?;
    let id = parts[at].to_owned();
    let mut hash = parts
        .get(at + 1)
        .filter(|h| h.len() == 10 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|h| (*h).to_owned());
    if hash.is_none() {
        hash = url
            .query_pairs()
            .find(|(k, _)| k == "h")
            .map(|(_, v)| v.into_owned())
            .filter(|h| h.len() == 10 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    Ok((id, hash))
}

fn vimeo_config_drm(data: &Value) -> bool {
    let request = &data["request"];
    let drm = &request["drm"];
    let locked = drm == true || drm["cdms"].as_object().is_some_and(|m| !m.is_empty());
    if !locked {
        return false;
    }
    !request["files"]["progressive"]
        .as_array()
        .is_some_and(|items| {
            items
                .iter()
                .any(|v| v["url"].is_string() && v["drm"] != true)
        })
}

fn vimeo_player_html(fetcher: &dyn Fetcher, player: &str) -> Result<Value> {
    // Cloudflare on player.vimeo.com refuses the app UA; send a browser UA
    // like the JS crawler does for window.playerConfig.
    let req = Request::get(player)
        .header("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8")
        .header("Referer", "https://vimeo.com/")
        .header("User-Agent", net::BROWSER_UA);
    let res = fetcher.fetch(&req).map_err(classify)?;
    let html = String::from_utf8_lossy(&res.body);
    // Domain-restricted embeds and password walls answer with a page, not a config.
    if html.contains("Because of its privacy settings")
        || html.contains("This video is private")
        || html.contains("id=\"password\"")
    {
        return Err("ACCESS");
    }
    if res.status != 200 && html.contains("/cdn-cgi/challenge-platform/") {
        return Err("VERIFICATION");
    }
    net::status(res.status)?;
    let (_, rest) = html
        .split_once("window.playerConfig = ")
        .ok_or("NO_MEDIA")?;
    let raw = rest
        .split("</script>")
        .next()
        .ok_or("EXTRACT")?
        .trim()
        .trim_end_matches(';');
    serde_json::from_str(raw).map_err(|_| "EXTRACT")
}

fn vimeo_player_config(fetcher: &dyn Fetcher, id: &str, hash: Option<&str>) -> Result<Value> {
    let mut config = format!("https://player.vimeo.com/video/{id}/config");
    if let Some(h) = hash {
        config.push_str(&format!("?h={h}"));
    }
    let req = Request::get(&config)
        .header("Accept", "application/json")
        .header("Referer", "https://vimeo.com/")
        .header("User-Agent", net::BROWSER_UA);
    let res = fetcher.fetch(&req).map_err(classify)?;
    net::status(res.status)?;
    serde_json::from_slice(&res.body).map_err(|_| "EXTRACT")
}

fn vimeo(fetcher: &dyn Fetcher, url: &Url, info: Info, cap: u64) -> Result<Info> {
    let (id, hash) = vimeo_ids(url)?;
    // HTML first: Cloudflare often allows the embed page while /config 403s
    // (same order as the JS crawler's playerConfig path).
    let mut player = format!("https://player.vimeo.com/video/{id}");
    if let Some(h) = &hash {
        player.push_str(&format!("?h={h}"));
    }
    let data = match vimeo_player_html(fetcher, &player) {
        Ok(data) => data,
        Err("ACCESS") => return Err("ACCESS"),
        Err(code) => vimeo_player_config(fetcher, &id, hash.as_deref())
            .map_err(|e| if code == "VERIFICATION" { code } else { e })?,
    };
    let mut info = vimeo_formats(&data, &id, info, cap)?;
    if let Some(f) = info.formats.iter_mut().find(|f| f.url.contains(".m3u8"))
        && let Some(height) = hls_rung(&hls_heights(fetcher, &f.url), cap)
    {
        f.height = u32::try_from(height).ok();
    }
    Ok(info)
}

/// Video heights of a master playlist; empty when it cannot be read.
fn hls_heights(fetcher: &dyn Fetcher, master: &str) -> Vec<u64> {
    let req = Request::get(master).header("User-Agent", net::BROWSER_UA);
    match fetcher.fetch(&req) {
        Ok(res) if res.status == 200 => String::from_utf8_lossy(&res.body)
            .lines()
            .filter_map(|line| line.strip_prefix("#EXT-X-STREAM-INF:"))
            .filter_map(|attrs| {
                let (_, size) = attrs.split_once("RESOLUTION=")?;
                size.split(',')
                    .next()?
                    .split_once('x')?
                    .1
                    .trim()
                    .parse()
                    .ok()
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The rung the HLS downloader will take for `cap`, so the adaptive entry
/// competes with progressive files at its real height.
fn hls_rung(ladder: &[u64], cap: u64) -> Option<u64> {
    let bound =
        crate::integration::formats::quality_bound(&format!("{cap}p"), ladder.iter().copied());
    ladder.iter().copied().filter(|&h| bound.allows(h)).max()
}

/// Title, thumbnail and downloadable renditions of one player config.
fn vimeo_formats(data: &Value, id: &str, mut info: Info, cap: u64) -> Result<Info> {
    if vimeo_config_drm(data) {
        return Err("PROTECTED");
    }
    // view 4: password wall; 2/3: login or private.
    if matches!(data["view"].as_u64(), Some(2..=4)) {
        return Err("ACCESS");
    }
    if let Some(message) = data["message"].as_str().filter(|s| !s.is_empty()) {
        let t = message.to_ascii_lowercase();
        if t.contains("password") || t.contains("private") || t.contains("login") {
            return Err("ACCESS");
        }
        return Err("UNAVAILABLE");
    }
    let video = data
        .get("video")
        .filter(|v| v.is_object())
        .ok_or("NO_MEDIA")?;
    let files = video
        .get("files")
        .filter(|f| f.is_object())
        .or_else(|| data.pointer("/request/files"))
        .ok_or("NO_MEDIA")?;
    info.id = match video.get("id") {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => id.to_owned(),
    };
    info.title = video["title"].as_str().unwrap_or(id).into();
    info.duration = video["duration"].as_u64();
    info.thumbnail = video["thumbnail_url"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| {
            video["thumbs"]
                .as_object()
                .into_iter()
                .flatten()
                .max_by_key(|(k, _)| k.parse::<u32>().unwrap_or(0))
                .and_then(|(_, v)| v.as_str().map(str::to_owned))
        });
    for f in files["progressive"].as_array().into_iter().flatten() {
        if f["drm"] == true {
            continue;
        }
        if let Some(raw) = f["url"].as_str() {
            push(&mut info, raw, f["height"].as_u64());
        }
    }
    let hls = &files["hls"];
    let hls_url = hls["cdns"][hls["default_cdn"].as_str().unwrap_or("")]["url"]
        .as_str()
        .or_else(|| {
            hls["cdns"]
                .as_object()
                .into_iter()
                .flatten()
                .find_map(|(_, cdn)| cdn["url"].as_str())
        });
    if let Some(raw) = hls_url {
        // The adaptive ladder reaches the source height and the HLS
        // downloader picks the rung for the requested quality itself, so a
        // progressive set that stops at 360p must not hide a 720p rung.
        let height = video["height"]
            .as_u64()
            .filter(|&h| h > 0)
            .map(|h| if cap > 0 { h.min(cap) } else { h })
            .or_else(|| {
                files["progressive"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|f| f["height"].as_u64())
                    .max()
            });
        push(&mut info, raw, height.filter(|&h| h > 0));
    }
    checked(info)
}

fn telegram(fetcher: &dyn Fetcher, url: &Url, mut info: Info) -> Result<Info> {
    let post = url.path().trim_matches('/');
    let post = post.strip_prefix("s/").unwrap_or(post);
    let (channel, id) = post.split_once('/').ok_or("NO_SOURCE")?;
    if channel == "c" || channel == "joinchat" || !id_part(channel) || !numeric(id) {
        return Err("ACCESS");
    }
    let (final_url, body) = page(fetcher, &format!("https://t.me/{post}?embed=1&mode=tme"))?;
    if final_url.domain() != Some("t.me") {
        return Err("REDIRECT");
    }
    let (_, widget) = body
        .split_once(&format!("data-post=\"{post}\""))
        .ok_or("UNAVAILABLE")?;
    let widget = widget.split("data-post=").next().ok_or("NO_MEDIA")?;
    info.title = format!("{channel}-{id}");
    info.id = id.into();
    info.thumbnail = widget
        .split("<i ")
        .skip(1)
        .filter_map(|raw| raw.split_once('>').map(|(tag, _)| tag))
        .find_map(|tag| {
            let class = html::attr(tag, "class")?;
            if !class
                .split_whitespace()
                .any(|name| name.ends_with("_video_thumb"))
            {
                return None;
            }
            let style = html::attr(tag, "style")?;
            let (_, image) = style.split_once("background-image:url(")?;
            let (image, _) = image.split_once(')')?;
            let url = Url::parse(image.trim().trim_matches(['\'', '"'])).ok()?;
            net::validate(&url).ok()?;
            Some(url.to_string())
        });
    for tag in widget
        .split("<video ")
        .skip(1)
        .filter_map(|s| s.split_once('>').map(|pair| pair.0))
    {
        if html::attr(tag, "class")
            .is_some_and(|c| c.split_whitespace().any(|s| s == "js-message_video"))
            && let Some(src) = html::attr(tag, "src")
        {
            push(&mut info, &src, None);
            break;
        }
    }
    checked(info)
}

fn bilibili(fetcher: &dyn Fetcher, url: &Url, mut info: Info, cap: u64) -> Result<Info> {
    let resolved;
    let url = if url.domain() == Some("b23.tv") {
        resolved = page(fetcher, url.as_str())?.0;
        if platform(&resolved) != Some("Bilibili") {
            return Err("REDIRECT");
        }
        &resolved
    } else {
        url
    };
    let id = url
        .path()
        .strip_prefix("/video/")
        .and_then(|p| p.split('/').next())
        .ok_or("NO_SOURCE")?;
    let query = if id.starts_with("BV") && id.len() == 12 && id_part(id) {
        format!("bvid={id}")
    } else if let Some(number) = id.strip_prefix("av").filter(|s| numeric(s)) {
        format!("aid={number}")
    } else {
        return Err("NO_SOURCE");
    };
    let index = url
        .query_pairs()
        .find(|(k, _)| k == "p")
        .map_or(Some(0), |(_, v)| v.parse::<usize>().ok()?.checked_sub(1))
        .ok_or("URL")?;
    let view = json(
        fetcher,
        &format!("https://api.bilibili.com/x/web-interface/view?{query}"),
    )?;
    let video = bili_data(&view)?;
    if video["rights"]["pay"] == 1
        || video["rights"]["ugc_pay"] == 1
        || video["rights"]["arc_pay"] == 1
    {
        return Err("ACCESS");
    }
    let aid = video["aid"].as_u64().ok_or("EXTRACT")?;
    let part = &video["pages"][index];
    let cid = part["cid"].as_u64().ok_or("UNAVAILABLE")?;
    let qn = match cap {
        1..=360 => 16,
        361..=480 => 32,
        481..=720 => 64,
        _ => 80,
    };
    let play = json(
        fetcher,
        &format!("https://api.bilibili.com/x/player/playurl?avid={aid}&cid={cid}&qn={qn}&fnval=16"),
    )?;
    let data = bili_data(&play)?;
    if data["is_preview"] == true || data["is_preview"] == 1 || data["is_drm"] == true {
        return Err("PROTECTED");
    }
    info.id = id.into();
    info.duration = part["duration"].as_u64();
    info.title = video["title"].as_str().unwrap_or(id).to_owned();
    if video["pages"].as_array().is_some_and(|a| a.len() > 1) {
        info.title.push_str(&format!(" - P{}", index + 1))
    }
    info.thumbnail = video["pic"]
        .as_str()
        .map(|v| v.replacen("http://", "https://", 1));
    info.uploader = video["owner"]["name"].as_str().map(str::to_owned);
    info.view_count = video["stat"]["view"].as_u64();
    if let Some(dash) = data["dash"].as_object() {
        for kind in ["video", "audio"] {
            let Some(entries) = dash.get(kind).and_then(Value::as_array) else {
                continue;
            };
            for v in entries.iter().take(32) {
                if v["drm"] == true || v["ContentProtection"].is_object() {
                    continue;
                }
                let Some(raw) = v["baseUrl"].as_str().or_else(|| v["base_url"].as_str()) else {
                    continue;
                };
                let mut f = format_from_url("dash", raw);
                f.tbr = v["bandwidth"].as_f64().map(|v| v / 1000.);
                if kind == "video" {
                    f.ext = "mp4".into();
                    f.acodec = "none".into();
                    f.height = match v["id"].as_u64() {
                        Some(16) => Some(360),
                        Some(32) => Some(480),
                        Some(64) => Some(720),
                        Some(80) => Some(1080),
                        _ => v["height"].as_u64().and_then(|h| u32::try_from(h).ok()),
                    };
                } else {
                    f.ext = "m4a".into();
                    f.vcodec = "none".into();
                }
                info.formats.push(f);
            }
        }
        if !info.formats.iter().any(|f| f.has_video()) {
            return Err("NO_MEDIA");
        }
    } else {
        let files = data["durl"].as_array().ok_or("NO_MEDIA")?;
        if files.len() != 1 {
            return Err("DASH_LAYOUT");
        }
        let file = &files[0];
        for raw in file["backup_url"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(file["url"].as_str())
        {
            push(&mut info, raw, None);
        }
    }
    checked(info)
}
fn bili_data(v: &Value) -> Result<&Value> {
    match v["code"].as_i64() {
        Some(0) => Ok(&v["data"]),
        Some(-101 | -403) => Err("ACCESS"),
        Some(-404 | -400 | 62002) => Err("UNAVAILABLE"),
        Some(-352 | -412) => Err("VERIFICATION"),
        _ => Err("EXTRACT"),
    }
}

fn pinterest(fetcher: &dyn Fetcher, url: &Url, mut info: Info) -> Result<Info> {
    let (origin, body) = page(fetcher, url.as_str())?;
    if platform(&origin) != Some("Pinterest") {
        return Err("REDIRECT");
    }
    let id = origin
        .path()
        .strip_prefix("/pin/")
        .and_then(|p| p.split('/').next())
        .and_then(|s| s.rsplit("--").next())
        .filter(|id| numeric(id))
        .ok_or("NO_SOURCE")?;
    for script in body
        .split("window.__PWS_RELAY_REGISTER_COMPLETED_REQUEST__(")
        .skip(1)
    {
        let Some((_, raw)) = script.split_once("\",") else {
            continue;
        };
        let Some(data) = json_prefix(raw) else {
            continue;
        };
        let pin = &data["data"]["v3GetPinQueryv2"]["data"];
        if pin["entityId"] != id {
            continue;
        }
        info.id = id.into();
        info.title = ["title", "gridTitle", "seoTitle", "description"]
            .iter()
            .find_map(|k| pin[k].as_str().filter(|s| !s.trim().is_empty()))
            .unwrap_or(id)
            .into();
        info.thumbnail = pin["images_736x"]["url"].as_str().map(str::to_owned);
        let blocks = pin["storyPinData"]["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|p| p["blocks"].as_array().into_iter().flatten())
            .map(|b| &b["videoDataV2"]);
        for group in std::iter::once(&pin["videos"]).chain(blocks) {
            for key in ["videoList", "videoListMobile", "videoList720P"] {
                for video in group[key].as_object().into_iter().flat_map(|m| m.values()) {
                    if let Some(raw) = video["url"].as_str() {
                        push(&mut info, raw, video["height"].as_u64());
                        info.duration = video["duration"].as_u64().map(|ms| ms.div_ceil(1000));
                    }
                }
            }
            if !info.formats.is_empty() {
                break;
            }
        }
        return checked(info);
    }
    Err("NO_SOURCE")
}

fn reddit(fetcher: &dyn Fetcher, url: &Url, mut info: Info) -> Result<Info> {
    let parts: Vec<_> = url.path().trim_matches('/').split('/').collect();
    let id = parts
        .windows(2)
        .find(|p| p[0] == "comments")
        .map(|v| v[1])
        .filter(|s| id_part(s))
        .ok_or("NO_SOURCE")?;
    let mut embed = Url::parse("https://embed.reddit.com/").map_err(|_| "URL")?;
    embed.set_path(url.path());
    let (origin, body) = page(fetcher, embed.as_str())?;
    if origin.domain() != Some("embed.reddit.com") {
        return Err("REDIRECT");
    }
    let post = format!("t3_{id}");
    for tag in body
        .split("<shreddit-player ")
        .skip(1)
        .filter_map(|p| p.split_once('>').map(|pair| pair.0))
    {
        if html::attr(tag, "post-id").as_deref() != Some(&post) {
            continue;
        }
        if let Some(src) = html::attr(tag, "src")
            && Url::parse(&src)
                .is_ok_and(|u| u.domain() == Some("v.redd.it") && u.path().ends_with(".m3u8"))
        {
            info.id = id.into();
            info.title = format!("Reddit-{id}");
            info.thumbnail = html::attr(tag, "poster");
            push(&mut info, &src, None);
            break;
        }
    }
    checked(info)
}

#[cfg(test)]
mod tests;
