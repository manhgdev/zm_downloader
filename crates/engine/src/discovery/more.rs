//! Keyword searches for more platforms, read from the public endpoints their own websites use:
//! no account, no key. Each parser works on plain JSON so it is tested without the network.
//! Facebook, Instagram, X, LinkedIn, Snapchat, Reddit, Douyin, Kuaishou,
//! Xiaohongshu, Weibo, Mango TV and a few others offer no public keyword search (login or
//! request signing), so they stay link-only; see `Source::has_keyword_search`.
use super::{Hit, Page, Source};
use crate::{
    integration::clean,
    net::{self, Result},
};
use reqwest::{Url, header::LOCATION};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::OnceLock,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const PAGE: usize = 20;

/// `http://` thumbnails from Chinese CDNs also answer on https; the proxy rules need https.
fn image(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("http://")
        .map_or_else(|| raw.to_owned(), |rest| format!("https://{rest}"));
    Url::parse(&raw).ok().filter(|u| net::validate(u).is_ok())
}

fn page_url(raw: &str, platform: &str) -> Option<Url> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("http://")
        .map_or_else(|| raw.to_owned(), |rest| format!("https://{rest}"));
    Url::parse(&raw)
        .ok()
        .filter(|u| net::validate(u).is_ok() && zm_core::source::platform(u) == Some(platform))
}

/// `1.2万播放` / `777.7万播放` / `3亿` / `12345` -> number.
fn cn_count(raw: &str) -> Option<u64> {
    super::parse_count(raw)
}

fn strip_tags(raw: &str) -> String {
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
    out
}

async fn get_json(url: Url, headers: &[(&str, String)]) -> Result<Value> {
    let mut req = net::client(&url, 15, false).await?.get(url);
    for (k, v) in headers {
        req = req.header(*k, v);
    }
    let res = req.send().await.map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")
}

async fn post_json(url: Url, headers: &[(&str, &str)], body: &Value) -> Result<Value> {
    let mut req = net::client(&url, 15, false).await?.post(url).json(body);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = req.send().await.map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    serde_json::from_slice(&bytes).map_err(|_| "PUBLIC_SEARCH")
}

fn done(items: Vec<Hit>, next: Option<usize>) -> Result<Page> {
    if items.is_empty() {
        return Err("NO_MEDIA");
    }
    Ok(Page { items, next })
}

// ---------------------------------------------------------------- Vimeo

/// Vimeo's website asks for an anonymous token before it searches; reuse it for a while.
fn vimeo_token() -> &'static Mutex<Option<(String, Instant)>> {
    static T: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(None))
}

async fn vimeo_jwt(fresh: bool) -> Result<String> {
    let mut slot = vimeo_token().lock().await;
    if !fresh
        && let Some((jwt, at)) = slot.as_ref()
        && at.elapsed() < Duration::from_secs(20 * 60)
    {
        return Ok(jwt.clone());
    }
    let url = Url::parse("https://vimeo.com/_next/viewer").map_err(|_| "URL")?;
    let v = get_json(url, &[]).await?;
    let jwt = v["jwt"].as_str().ok_or("PUBLIC_SEARCH")?.to_owned();
    *slot = Some((jwt.clone(), Instant::now()));
    Ok(jwt)
}

pub fn parse_vimeo(v: &Value) -> Vec<Hit> {
    let mut seen = HashSet::new();
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let c = &row["clip"];
            // Only videos anyone can open; "password" or "disable" ones cannot be downloaded.
            if c["privacy"]["view"]
                .as_str()
                .is_some_and(|p| p != "anybody")
            {
                return None;
            }
            let url = page_url(c["link"].as_str()?, "Vimeo")?;
            if !seen.insert(url.clone()) {
                return None;
            }
            let mut hit = Hit::new(Source::Vimeo, clean(c["name"].as_str()?, 180), url);
            hit.author = clean(c["user"]["name"].as_str().unwrap_or(""), 80);
            hit.duration = super::parse_duration_value(&c["duration"]);
            hit.views = c["stats"]["plays"].as_u64();
            hit.date = super::normalize_date(c["created_time"].as_str().unwrap_or(""));
            hit.thumbnail = c["pictures"]["sizes"]
                .as_array()
                .and_then(|s| {
                    s.iter()
                        .find(|p| p["width"].as_u64().is_some_and(|w| w >= 300))
                        .or_else(|| s.last())
                })
                .and_then(|p| p["link"].as_str())
                .and_then(image);
            Some(hit)
        })
        .collect()
}

pub async fn vimeo(query: &str, offset: usize) -> Result<Page> {
    let page = offset / PAGE + 1;
    let mut last = "PUBLIC_SEARCH";
    for fresh in [false, true] {
        let jwt = vimeo_jwt(fresh).await?;
        let mut url = Url::parse("https://api.vimeo.com/search").map_err(|_| "URL")?;
        url.query_pairs_mut().extend_pairs([
            ("query", query),
            ("filter_type", "clip"),
            ("per_page", &PAGE.to_string()),
            ("page", &page.to_string()),
            (
                "fields",
                "clip.name,clip.link,clip.duration,clip.stats,clip.pictures.sizes,clip.user.name,clip.created_time,clip.privacy.view",
            ),
        ]);
        match get_json(url, &[("Authorization", format!("jwt {jwt}"))]).await {
            Ok(v) => {
                let more = v["paging"]["next"].is_string();
                return done(parse_vimeo(&v), more.then_some(page * PAGE));
            }
            Err(code @ ("401" | "403")) => last = code,
            Err(code) => return Err(code),
        }
    }
    Err(last)
}

// ---------------------------------------------------------------- Twitch

/// Clip edges from `user.clips` or `game.clips`; clips are short, public and downloadable
/// without login, unlike most VODs.
pub fn parse_twitch(clips: &Value, seen: &mut HashSet<String>) -> Vec<Hit> {
    clips["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let x = &e["node"];
            let slug = x["slug"].as_str().filter(|s| {
                !s.is_empty()
                    && s.len() <= 100
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            })?;
            if !seen.insert(slug.to_owned()) {
                return None;
            }
            let url = Url::parse(&format!("https://clips.twitch.tv/{slug}")).ok()?;
            let title = clean(x["title"].as_str().unwrap_or(""), 180);
            let mut hit = Hit::new(
                Source::Post("Twitch"),
                if title.is_empty() {
                    format!("Twitch · {slug}")
                } else {
                    title
                },
                url,
            );
            hit.author = clean(
                x["broadcaster"]["displayName"]
                    .as_str()
                    .or_else(|| x["broadcaster"]["login"].as_str())
                    .unwrap_or(""),
                80,
            );
            hit.duration = super::parse_duration_value(&x["durationSeconds"]);
            hit.views = x["viewCount"].as_u64();
            hit.date = super::normalize_date(x["createdAt"].as_str().unwrap_or(""));
            hit.thumbnail = x["thumbnailURL"].as_str().and_then(image);
            Some(hit)
        })
        .collect()
}

/// A query that could be a channel name (`login`) is also searched as one.
fn twitch_login(query: &str) -> Option<String> {
    let login: String = query.split_whitespace().collect::<String>().to_lowercase();
    (4..=25)
        .contains(&login.len())
        .then_some(login)
        .filter(|l| l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

pub async fn twitch(query: &str) -> Result<Page> {
    // Twitch's own web player uses this public client id and GraphQL endpoint. The old
    // `searchFor` and paging with `after` now need an integrity token; these do not.
    const CLIENT: [(&str, &str); 1] = [("Client-ID", "kimne78kx3ncx6brgo4mv6wki5h1ko")];
    const CLIP: &str = "edges{node{slug title durationSeconds viewCount createdAt thumbnailURL broadcaster{displayName login}}}";
    let url = Url::parse("https://gql.twitch.tv/gql").map_err(|_| "URL")?;
    let login = twitch_login(query);
    let gql = if login.is_some() {
        format!(
            "query($q:String!,$l:String!){{searchCategories(query:$q,first:1){{edges{{node{{id}}}}}} user(login:$l){{clips(first:20,criteria:{{period:LAST_MONTH}}){{{CLIP}}}}}}}"
        )
    } else {
        "query($q:String!){searchCategories(query:$q,first:1){edges{node{id}}}}".to_owned()
    };
    let first = post_json(
        url.clone(),
        &CLIENT,
        &json!({"query": gql, "variables": {"q": query, "l": login.unwrap_or_default()}}),
    )
    .await?;
    let mut seen = HashSet::new();
    let mut items = parse_twitch(&first["data"]["user"]["clips"], &mut seen);
    if let Some(game) = first["data"]["searchCategories"]["edges"][0]["node"]["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
    {
        let gql = format!(
            "query($id:ID!){{game(id:$id){{clips(first:{},criteria:{{period:LAST_WEEK}}){{{CLIP}}}}}}}",
            PAGE * 2
        );
        let v = post_json(
            url,
            &CLIENT,
            &json!({"query": gql, "variables": {"id": game}}),
        )
        .await?;
        items.extend(parse_twitch(&v["data"]["game"]["clips"], &mut seen));
    }
    done(items, None)
}

// ---------------------------------------------------------------- Pinterest

/// `Thu, 10 Apr 2025 05:00:09 +0000` -> `2025-04-10`.
fn rfc2822_day(raw: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parts: Vec<&str> = raw.split_whitespace().collect();
    let (Some(day), Some(month), Some(year)) = (parts.get(1), parts.get(2), parts.get(3)) else {
        return String::new();
    };
    match (
        day.parse::<u8>(),
        MONTHS.iter().position(|m| m == month),
        year.parse::<u16>(),
    ) {
        (Ok(d), Some(m), Ok(y)) if (1..=31).contains(&d) => format!("{y:04}-{:02}-{d:02}", m + 1),
        _ => String::new(),
    }
}

/// Search results only carry an encrypted pin id that anonymous pin pages cannot open, so
/// the hit keeps the public HLS path; the extractor rebuilds the media from it.
pub fn parse_pinterest(v: &Value) -> Vec<Hit> {
    let mut seen = HashSet::new();
    v["resource_response"]["data"]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            let id = x["id"].as_str().filter(|s| {
                !s.is_empty()
                    && s.len() <= 120
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            })?;
            let list = &x["videos"]["video_list"];
            let video = ["V_HLSV4", "V_HLSV3_MOBILE", "V_HLSV3_WEB"]
                .iter()
                .find_map(|k| list[*k]["url"].as_str())?;
            let path = video.strip_prefix("https://v1.pinimg.com/videos/iht/hls/")?;
            if !seen.insert(path.to_owned()) {
                return None;
            }
            let mut url = Url::parse(&format!("https://www.pinterest.com/pin/{id}/")).ok()?;
            url.query_pairs_mut().append_pair("video", path);
            let title = [&x["title"], &x["grid_title"], &x["description"]]
                .iter()
                .filter_map(|t| t.as_str())
                .map(|t| clean(t, 180))
                .find(|t| !t.is_empty())
                .unwrap_or_else(|| "Pinterest video".to_owned());
            let mut hit = Hit::new(Source::Post("Pinterest"), title, url);
            hit.author = clean(
                x["pinner"]["full_name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| x["pinner"]["username"].as_str())
                    .unwrap_or(""),
                80,
            );
            hit.duration = list["V_HLSV4"]["duration"]
                .as_u64()
                .or_else(|| list["V_HLSV3_MOBILE"]["duration"].as_u64())
                .map(|ms| ms.div_ceil(1000));
            hit.date = rfc2822_day(x["created_at"].as_str().unwrap_or(""));
            hit.thumbnail = x["images"]["474x"]["url"]
                .as_str()
                .or_else(|| list["V_HLSV4"]["thumbnail"].as_str())
                .and_then(image);
            Some(hit)
        })
        .collect()
}

pub async fn pinterest(query: &str) -> Result<Page> {
    let mut url = Url::parse("https://www.pinterest.com/resource/BaseSearchResource/get/")
        .map_err(|_| "URL")?;
    let mut source = Url::parse("https://www.pinterest.com/search/videos/").map_err(|_| "URL")?;
    source.query_pairs_mut().append_pair("q", query);
    let source = format!("{}?{}", source.path(), source.query().unwrap_or(""));
    let data = json!({"options": {"query": query, "scope": "videos", "page_size": 25,
        "bookmarks": []}, "context": {}});
    url.query_pairs_mut()
        .append_pair("source_url", &source)
        .append_pair("data", &data.to_string());
    let v = get_json(
        url,
        &[
            (
                "X-Pinterest-PWS-Handler",
                "www/search/[scope].js".to_owned(),
            ),
            ("X-Requested-With", "XMLHttpRequest".to_owned()),
            ("Accept", "application/json".to_owned()),
        ],
    )
    .await?;
    done(parse_pinterest(&v), None)
}

// ---------------------------------------------------------------- Bandcamp

pub fn parse_bandcamp(v: &Value) -> Vec<Hit> {
    let mut seen = HashSet::new();
    v["auto"]["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            // Artists with their own domain cannot be told apart from other sites; keep bandcamp.com.
            let url = page_url(x["item_url_path"].as_str()?, "Bandcamp")?;
            if !seen.insert(url.clone()) {
                return None;
            }
            let mut hit = Hit::new(
                Source::Post("Bandcamp"),
                clean(x["name"].as_str()?, 180),
                url,
            );
            hit.author = clean(x["band_name"].as_str().unwrap_or(""), 80);
            hit.thumbnail = x["img"].as_str().and_then(image);
            Some(hit)
        })
        .collect()
}

pub async fn bandcamp(query: &str) -> Result<Page> {
    let url = Url::parse("https://bandcamp.com/api/bcsearch_public_api/1/autocomplete_elastic")
        .map_err(|_| "URL")?;
    let v = post_json(
        url,
        &[],
        &json!({"search_text": query, "search_filter": "t", "full_page": true, "fan_id": null}),
    )
    .await?;
    done(parse_bandcamp(&v), None)
}

// ---------------------------------------------------------------- Bluesky

pub fn parse_bluesky(v: &Value) -> Vec<Hit> {
    v["posts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            // Keyword search returns every kind of post; keep those that carry a video.
            let embed = &p["embed"];
            if !embed["$type"].as_str()?.starts_with("app.bsky.embed.video") {
                return None;
            }
            let handle = p["author"]["handle"].as_str()?;
            let rkey = p["uri"].as_str()?.rsplit('/').next()?;
            if rkey.is_empty()
                || !rkey.bytes().all(|b| b.is_ascii_alphanumeric())
                || !handle
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            {
                return None;
            }
            let url = Url::parse(&format!("https://bsky.app/profile/{handle}/post/{rkey}")).ok()?;
            let text = clean(p["record"]["text"].as_str().unwrap_or(""), 180);
            let mut hit = Hit::new(
                Source::Post("Bluesky"),
                if text.is_empty() {
                    format!("Bluesky · @{handle}")
                } else {
                    text
                },
                url,
            );
            hit.author = clean(
                p["author"]["displayName"]
                    .as_str()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or(handle),
                80,
            );
            hit.likes = p["likeCount"].as_u64();
            hit.views = p["likeCount"].as_u64(); // Bluesky search has no play count; likes rank popularity.
            hit.comments = p["replyCount"].as_u64();
            hit.date = super::normalize_date(p["record"]["createdAt"].as_str().unwrap_or(""));
            hit.duration = embed.get("duration").and_then(super::parse_duration_value);
            hit.thumbnail = embed["thumbnail"].as_str().and_then(image);
            Some(hit)
        })
        .collect()
}

pub async fn bluesky(query: &str, offset: usize) -> Result<Page> {
    let mut url =
        Url::parse("https://api.bsky.app/xrpc/app.bsky.feed.searchPosts").map_err(|_| "URL")?;
    {
        let mut q = url.query_pairs_mut();
        q.extend_pairs([("q", query), ("limit", "100"), ("sort", "top")]);
        if offset > 0 {
            q.append_pair("cursor", &offset.to_string());
        }
    }
    let v = get_json(url, &[]).await?;
    let next = v["cursor"].as_str().and_then(|c| c.parse::<usize>().ok());
    done(parse_bluesky(&v), next)
}

// ---------------------------------------------------------------- Tencent Video

pub fn parse_tencent(v: &Value) -> Vec<Hit> {
    let mut seen = HashSet::new();
    v["data"]["normalList"]["itemList"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|it| {
            let info = it.get("videoInfo").filter(|i| i.is_object())?;
            let id = it["doc"]["id"].as_str().filter(|s| {
                !s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_alphanumeric())
            })?;
            // Short videos play on /x/page, series and films on /x/cover.
            let kind = if info["videoDoc"].is_object() {
                "page"
            } else if info["coverDoc"].is_object() {
                "cover"
            } else {
                return None;
            };
            let url = Url::parse(&format!("https://v.qq.com/x/{kind}/{id}.html")).ok()?;
            if !seen.insert(url.clone()) {
                return None;
            }
            let title = clean(&strip_tags(info["title"].as_str()?), 180);
            if title.is_empty() {
                return None;
            }
            let mut hit = Hit::new(Source::Post("Tencent Video"), title, url);
            hit.author = clean(info["videoDoc"]["uploader"].as_str().unwrap_or(""), 80);
            hit.duration = info["videoDoc"]["timeLong"]
                .as_u64()
                .or_else(|| info["coverDoc"]["timeLong"].as_u64());
            hit.views = info["views"]
                .as_str()
                .and_then(cn_count)
                .or_else(|| info["views"].as_u64());
            hit.date = super::normalize_date(info["checkupTime"].as_str().unwrap_or(""));
            hit.thumbnail = info["imgUrl"].as_str().and_then(image);
            Some(hit)
        })
        .collect()
}

pub async fn tencent(query: &str, offset: usize) -> Result<Page> {
    let url = Url::parse(
        "https://pbaccess.video.qq.com/trpc.videosearch.mobile_search.MultiTerminalSearch/MbSearch?vplatform=2",
    )
    .map_err(|_| "URL")?;
    let page = offset / 30;
    let v = post_json(
        url,
        &[
            ("Origin", "https://v.qq.com"),
            ("Referer", "https://v.qq.com/"),
        ],
        &json!({
            "version": "25021101", "clientType": 1, "filterValue": "", "retry": 0,
            "uuid": "A8F2A4E8-0000-0000-0000-000000000001", "query": query, "pagenum": page,
            "isneedQc": true, "preQid": "", "adClientInfo": "",
            "extraInfo": {"isNewMarkLabel": "1", "multi_terminal_pc": "1"},
        }),
    )
    .await?;
    let items = parse_tencent(&v);
    let total = v["data"]["normalList"]["totalNum"].as_u64().unwrap_or(0) as usize;
    let next = (total > (page + 1) * 30).then_some((page + 1) * 30);
    done(items, next)
}

// ---------------------------------------------------------------- iQIYI

pub fn parse_iqiyi(v: &Value) -> Vec<Hit> {
    let mut seen = HashSet::new();
    v["data"]["docinfos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let a = &d["albumDocInfo"];
            if a["siteId"].as_str().is_some_and(|s| s != "iqiyi") {
                return None;
            }
            let url = page_url(a["albumLink"].as_str()?, "iQIYI")?;
            if !seen.insert(url.clone()) {
                return None;
            }
            let title = clean(&strip_tags(a["albumTitle"].as_str()?), 180);
            if title.is_empty() {
                return None;
            }
            let mut hit = Hit::new(Source::Post("iQIYI"), title, url);
            hit.author = clean(a["tvFocus"].as_str().unwrap_or(""), 80);
            hit.date = super::normalize_date(a["releaseDate"].as_str().unwrap_or(""));
            hit.views = a["playCount"]
                .as_u64()
                .or_else(|| a["playCount"].as_str().and_then(cn_count))
                .or_else(|| a["vv"].as_u64())
                .or_else(|| a["hot"].as_str().and_then(cn_count));
            hit.duration = a["len"]
                .as_u64()
                .or_else(|| a["videoLength"].as_u64())
                .or_else(|| a["timeLength"].as_str().and_then(colon_duration));
            hit.thumbnail = a["albumHImage"]
                .as_str()
                .or_else(|| a["albumImg"].as_str())
                .and_then(image);
            Some(hit)
        })
        .collect()
}

pub async fn iqiyi(query: &str, offset: usize) -> Result<Page> {
    let page = offset / PAGE + 1;
    let mut url = Url::parse("https://search.video.iqiyi.com/o").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("if", "html5"),
        ("key", query),
        ("pageNum", &page.to_string()),
        ("pageSize", &PAGE.to_string()),
        ("site", "iqiyi"),
    ]);
    let v = get_json(url, &[]).await?;
    let items = parse_iqiyi(&v);
    let more = items.len() >= PAGE / 2;
    done(items, more.then_some(page * PAGE))
}

// ---------------------------------------------------------------- Youku

fn colon_duration(raw: &str) -> Option<u64> {
    super::parse_duration_str(raw)
}

fn youku_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 24
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"=+/".contains(&b))
}

fn youku_title(raw: &str) -> String {
    let t = clean(&strip_tags(raw), 180);
    t.split("(别名:").next().unwrap_or(&t).trim().to_owned()
}

pub fn parse_youku(v: &Value) -> Vec<Hit> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for node in v["pageComponentList"].as_array().into_iter().flatten() {
        let Some(map) = node["componentMap"].as_object() else {
            continue;
        };
        for block in map.values() {
            let Some(rows) = block["data"].as_array() else {
                continue;
            };
            for row in rows {
                if row["isYouku"].as_u64().is_some_and(|n| n == 1)
                    && let Some(id) = row["showId"].as_str().filter(|id| youku_id_ok(id))
                {
                    let url = Url::parse(&format!("https://www.youku.com/show/id_{id}.html")).ok();
                    push_youku(
                        &mut seen,
                        &mut out,
                        url,
                        youku_title(
                            row["action"]["report"]["trackInfo"]["object_title"]
                                .as_str()
                                .unwrap_or(""),
                        ),
                        row["posterDTO"]["vThumbUrl"].as_str(),
                        YoukuMeta {
                            duration: None,
                            views: row["heat"].as_str().and_then(cn_count),
                            date: row["releaseDate"].as_str().unwrap_or(""),
                            author: "",
                        },
                    );
                }
                let Some(vid) = row["videoId"].as_str().filter(|id| youku_id_ok(id)) else {
                    continue;
                };
                let title = row["titleDTO"]["displayName"]
                    .as_str()
                    .or_else(|| row["title"].as_str())
                    .unwrap_or("");
                let url = Url::parse(&format!("https://v.youku.com/v_show/id_{vid}.html")).ok();
                let dur = row["screenShotDTO"]["rightBottomText"]
                    .as_str()
                    .and_then(colon_duration);
                let views = row["heat"]
                    .as_str()
                    .and_then(cn_count)
                    .or_else(|| row["playTimes"].as_u64())
                    .or_else(|| row["totalVV"].as_str().and_then(cn_count));
                let date = row["publishTime"]
                    .as_str()
                    .or_else(|| row["releaseDate"].as_str())
                    .unwrap_or("");
                push_youku(
                    &mut seen,
                    &mut out,
                    url,
                    youku_title(title),
                    row["screenShotDTO"]["thumbUrl"]
                        .as_str()
                        .or_else(|| row["sourceImg"].as_str()),
                    YoukuMeta {
                        duration: dur,
                        views,
                        date,
                        author: row["userName"].as_str().unwrap_or(""),
                    },
                );
            }
        }
    }
    out
}

struct YoukuMeta<'a> {
    duration: Option<u64>,
    views: Option<u64>,
    date: &'a str,
    author: &'a str,
}

fn push_youku(
    seen: &mut HashSet<Url>,
    out: &mut Vec<Hit>,
    url: Option<Url>,
    title: String,
    thumb: Option<&str>,
    meta: YoukuMeta<'_>,
) {
    let Some(url) = url.filter(|u| zm_core::source::platform(u) == Some("Youku")) else {
        return;
    };
    if title.is_empty() || !seen.insert(url.clone()) {
        return;
    }
    let mut hit = Hit::new(Source::Post("Youku"), title, url);
    hit.author = clean(meta.author, 80);
    hit.duration = meta.duration;
    hit.views = meta.views;
    hit.date = super::normalize_date(meta.date);
    hit.thumbnail = thumb.and_then(image);
    out.push(hit);
}

pub async fn youku(query: &str, offset: usize) -> Result<Page> {
    let page = offset / PAGE + 1;
    let mut url = Url::parse("https://search.youku.com/api/search").map_err(|_| "URL")?;
    url.query_pairs_mut()
        .extend_pairs([("keyword", query), ("pg", &page.to_string())]);
    let v = get_json(url, &[]).await?;
    let items = parse_youku(&v);
    let more = v["more"].as_bool().unwrap_or(false);
    done(items, more.then_some(page * PAGE))
}

// ---------------------------------------------------------------- TED

fn ted_speaker(v: &Value) -> String {
    v["speakers"]["nodes"]
        .as_array()
        .and_then(|nodes| nodes.first())
        .map(|s| {
            format!(
                "{} {}",
                s["firstname"].as_str().unwrap_or_default(),
                s["lastname"].as_str().unwrap_or_default()
            )
        })
        .map(|n| clean(&n, 80))
        .unwrap_or_default()
}

fn ted_talk_url(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if !raw.starts_with("https://www.ted.com/talks/") {
        return None;
    }
    let slug = raw.trim_start_matches("https://www.ted.com/talks/");
    if slug.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    page_url(raw, "TED")
}

fn ted_collect(v: &Value, seen: &mut HashSet<String>, out: &mut Vec<Hit>) {
    match v {
        Value::Object(map) => {
            if let (Some(url), Some(title)) = (
                map.get("canonicalUrl").and_then(|u| u.as_str()),
                map.get("title").and_then(|t| t.as_str()),
            ) && let Some(page) = ted_talk_url(url)
            {
                let title = clean(title, 180);
                if !title.is_empty() && seen.insert(url.to_owned()) {
                    let mut hit = Hit::new(Source::Post("TED"), title, page);
                    hit.author = ted_speaker(v);
                    hit.duration = map.get("duration").and_then(super::parse_duration_value);
                    hit.views = map
                        .get("viewedCount")
                        .and_then(|d| d.as_u64())
                        .or_else(|| map.get("viewCount").and_then(|d| d.as_u64()));
                    hit.date = map
                        .get("publishedAt")
                        .and_then(|d| d.as_str())
                        .map(super::normalize_date)
                        .or_else(|| {
                            map.get("publishedAt")
                                .and_then(|d| d.as_i64())
                                .map(super::date_from_unix)
                        })
                        .unwrap_or_default();
                    hit.thumbnail = map
                        .get("primaryImageSet")
                        .and_then(|s| s.as_array())
                        .and_then(|a| a.first())
                        .and_then(|i| i["url"].as_str())
                        .or_else(|| map.get("imageUrl").and_then(|u| u.as_str()))
                        .and_then(image);
                    out.push(hit);
                }
            }
            for child in map.values() {
                ted_collect(child, seen, out);
            }
        }
        Value::Array(list) => {
            for child in list {
                ted_collect(child, seen, out);
            }
        }
        _ => {}
    }
}

pub fn parse_ted_page(v: &Value) -> Vec<Hit> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    ted_collect(&v["props"]["pageProps"], &mut seen, &mut out);
    out
}

async fn get_html(mut url: Url, limit: usize) -> Result<String> {
    for redirects in 0..5 {
        let res = net::client(&url, 20, false)
            .await?
            .get(url.clone())
            .send()
            .await
            .map_err(net::request_error)?;
        if res.status().is_redirection() {
            if redirects == 4 {
                return Err("REDIRECT");
            }
            let location = res
                .headers()
                .get(LOCATION)
                .and_then(|h| h.to_str().ok())
                .ok_or("REDIRECT")?;
            url = url.join(location).map_err(|_| "REDIRECT")?;
            net::validate(&url).map_err(|_| "REDIRECT")?;
            continue;
        }
        return String::from_utf8(net::body(res, limit).await?).map_err(|_| "PUBLIC_SEARCH");
    }
    Err("REDIRECT")
}

pub async fn ted(query: &str) -> Result<Page> {
    let mut url = Url::parse("https://www.ted.com/search").map_err(|_| "URL")?;
    url.query_pairs_mut().append_pair("q", query);
    let html = get_html(url, 12 * 1024 * 1024).await?;
    let needle = "<script id=\"__NEXT_DATA__\"";
    let start = html.find(needle).ok_or("PUBLIC_SEARCH")?;
    let json = html[start..]
        .split_once('>')
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map(|(body, _)| body)
        .ok_or("PUBLIC_SEARCH")?;
    let v: Value = serde_json::from_str(json).map_err(|_| "PUBLIC_SEARCH")?;
    done(parse_ted_page(&v), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_view_counts_are_read() {
        assert_eq!(cn_count("777.7万播放"), Some(7_777_000));
        assert_eq!(cn_count("3亿"), Some(300_000_000));
        assert_eq!(cn_count("1播放"), Some(1));
        assert_eq!(cn_count("暂无"), None);
    }

    #[test]
    fn vimeo_results_keep_public_videos_only() {
        let v = json!({"data": [
            {"clip": {"name": "CAT", "link": "https://vimeo.com/124319825", "duration": 4,
              "stats": {"plays": 99}, "created_time": "2015-04-07T16:04:02+00:00",
              "privacy": {"view": "anybody"}, "user": {"name": "Ann"},
              "pictures": {"sizes": [{"width": 100, "link": "https://i.vimeocdn.com/a"},
                                     {"width": 640, "link": "https://i.vimeocdn.com/b"}]}}},
            {"clip": {"name": "Locked", "link": "https://vimeo.com/1", "privacy": {"view": "password"}}},
            {"clip": {"name": "Elsewhere", "link": "https://example.com/2", "privacy": {"view": "anybody"}}},
        ]});
        let hits = parse_vimeo(&v);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "CAT");
        assert_eq!(hits[0].views, Some(99));
        assert_eq!(hits[0].thumbnail.as_ref().unwrap().path(), "/b");
        assert_eq!(hits[0].source, Source::Vimeo);
    }

    #[test]
    fn twitch_results_become_clip_links() {
        let v = json!({"edges": [
            {"cursor": null, "node": {"slug": "EnjoyableSpotlessDragonMoreCowbell-XwkPDtEP2qVKh4xn",
             "title": "everyone say meow", "durationSeconds": 29, "viewCount": 8272,
             "createdAt": "2026-12-12T00:22:00Z",
             "thumbnailURL": "https://static-cdn.jtvnw.net/twitch-video-assets/x/preview.jpg",
             "broadcaster": {"displayName": "SquChan", "login": "squchan"}}},
            {"node": {"slug": "../evil", "title": "bad"}},
        ]});
        let mut seen = HashSet::new();
        let hits = parse_twitch(&v, &mut seen);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].url.as_str(),
            "https://clips.twitch.tv/EnjoyableSpotlessDragonMoreCowbell-XwkPDtEP2qVKh4xn"
        );
        assert_eq!(hits[0].author, "SquChan");
        assert_eq!(hits[0].duration, Some(29));
        assert_eq!(hits[0].views, Some(8272));
        assert!(parse_twitch(&v, &mut seen).is_empty());
        assert_eq!(twitch_login("Shroud").as_deref(), Some("shroud"));
        assert_eq!(twitch_login("cat videos").as_deref(), Some("catvideos"));
        assert_eq!(twitch_login("mèo"), None);
        assert_eq!(twitch_login("abc"), None);
    }

    #[test]
    fn pinterest_results_keep_video_pins_with_their_playlist() {
        let v: Value =
            serde_json::from_str(include_str!("fixtures/pinterest_search.json")).unwrap();
        let hits = parse_pinterest(&v);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "Floating Cat Live Wallpaper");
        assert_eq!(hits[0].author, "複 | E Z I O");
        assert_eq!(hits[0].duration, Some(34));
        assert_eq!(hits[0].date, "2025-04-10");
        assert_eq!(hits[0].source, Source::Post("Pinterest"));
        assert_eq!(
            hits[1].url.as_str(),
            "https://www.pinterest.com/pin/e1_AfqPShwtVh6Du9EEN3lHyWUfMHCY9DKyPUJKCvX3Wk_UWUj2-3sF5A/?video=61%2Fb7%2F69%2F61b769d4b88ae6d4d39e3b3d1ca84553.m3u8"
        );
        assert!(
            hits[0]
                .thumbnail
                .as_ref()
                .unwrap()
                .as_str()
                .starts_with("https://i.pinimg.com/474x/")
        );
        assert_eq!(rfc2822_day("garbage"), "");
    }

    #[test]
    fn bandcamp_results_keep_bandcamp_pages() {
        let v = json!({"auto": {"results": [
            {"name": "Feed The Cat 2", "band_name": "monstercat", "img": "https://f4.bcbits.com/img/1_3.jpg",
             "item_url_path": "https://artist.bandcamp.com/track/feed-the-cat-2"},
            {"name": "Custom domain", "item_url_path": "https://ephixa.com/track/feed-the-cat-2"},
        ]}});
        let hits = parse_bandcamp(&v);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].author, "monstercat");
    }

    #[test]
    fn bluesky_results_keep_posts_with_a_video() {
        let v = json!({"posts": [
            {"uri": "at://did:plc:abc/app.bsky.feed.post/3n4thrgx7v22v", "likeCount": 5, "replyCount": 1,
             "author": {"handle": "velma.bsky.social", "displayName": "Velma"},
             "record": {"text": "Kawaii cats", "createdAt": "2026-12-16T10:00:00Z"},
             "embed": {"$type": "app.bsky.embed.video#view", "thumbnail": "https://video.bsky.app/t.jpg"}},
            {"uri": "at://did:plc:abc/app.bsky.feed.post/3n4tk4mx7zk2z",
             "author": {"handle": "x.bsky.social"}, "record": {"text": "link"},
             "embed": {"$type": "app.bsky.embed.external#view"}},
            {"uri": "at://did:plc:abc/app.bsky.feed.post/3n4tk4mx7zk2y",
             "author": {"handle": "y.bsky.social"}, "record": {"text": "text only"}},
        ]});
        let hits = parse_bluesky(&v);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].url.as_str(),
            "https://bsky.app/profile/velma.bsky.social/post/3n4thrgx7v22v"
        );
        assert_eq!(
            (hits[0].likes, hits[0].views, hits[0].author.as_str()),
            (Some(5), Some(5), "Velma")
        );
        assert!(hits[0].date.starts_with("2026-12-16"));
    }

    #[test]
    fn tencent_results_split_videos_and_series() {
        let v = json!({"data": {"normalList": {"totalNum": 400, "itemList": [
            {"doc": {"id": "b0018vw819h"}, "videoInfo": {"title": "纯享版：<em>周杰伦</em>战队", "views": "777.7万播放",
              "imgUrl": "http://puui.qpic.cn/vpic_cover/b0018vw819h/x.jpg", "checkupTime": "2026-05-19",
              "videoDoc": {"timeLong": 62, "uploader": "程程吖"}, "coverDoc": null}},
            {"doc": {"id": "mzc003cff73nug9"}, "videoInfo": {"title": "周杰伦", "videoDoc": null,
              "coverDoc": {"timeLong": 122}, "imgUrl": "https://puui.qpic.cn/vcover_vt_pic/0/x.jpg"}},
            {"doc": {"id": "72868"}, "videoInfo": null},
        ]}}});
        let hits = parse_tencent(&v);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "纯享版：周杰伦战队");
        assert_eq!(
            hits[0].url.as_str(),
            "https://v.qq.com/x/page/b0018vw819h.html"
        );
        assert_eq!(hits[0].views, Some(7_777_000));
        assert_eq!(hits[0].thumbnail.as_ref().unwrap().scheme(), "https");
        assert_eq!(
            hits[1].url.as_str(),
            "https://v.qq.com/x/cover/mzc003cff73nug9.html"
        );
    }

    #[test]
    fn iqiyi_albums_become_https_pages() {
        let v = json!({"data": {"docinfos": [
            {"albumDocInfo": {"siteId": "iqiyi", "albumTitle": "妙脆角猫荒野求生",
              "albumLink": "http://www.iqiyi.com/a_11xyv9iwrkl.html", "releaseDate": "20261120",
              "albumHImage": "http://pic0.iqiyipic.com/image/a.jpg"}},
            {"albumDocInfo": {"siteId": "other", "albumTitle": "x", "albumLink": "http://www.iqiyi.com/a_1.html"}},
        ]}});
        let hits = parse_iqiyi(&v);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].url.as_str(),
            "https://www.iqiyi.com/a_11xyv9iwrkl.html"
        );
    }

    #[test]
    fn colon_duration_parses_mm_ss() {
        assert_eq!(colon_duration("03:42"), Some(222));
        assert_eq!(colon_duration("1:05:09"), Some(3909));
        assert_eq!(colon_duration(""), None);
    }

    #[test]
    fn youku_ugc_and_show_links() {
        let v = json!({
            "pageComponentList": [{
                "componentMap": {
                    "common": {"data": [
                        {"videoId": "XNDEzOTE4Nzk3Mg==", "titleDTO": {"displayName": "CAT <b>clip</b>"},
                         "screenShotDTO": {"thumbUrl": "https://pic.youku.com/a.jpg", "rightBottomText": "03:42"},
                         "userName": "uploader"},
                        {"isYouku": 1, "showId": "edba49145f8e4ee9", "posterDTO": {"vThumbUrl": "https://pic.youku.com/b.jpg"},
                         "action": {"report": {"trackInfo": {"object_title": "Series (别名: X)"}}}},
                        {"videoId": "https://evil.com", "titleDTO": {"displayName": "bad"}},
                    ]}
                }
            }]
        });
        let hits = parse_youku(&v);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].url.as_str().contains("v_show/id_XNDEz"));
        assert_eq!(hits[0].duration, Some(222));
        assert!(hits[1].url.as_str().contains("youku.com/show/id_edba"));
        assert!(!hits[0].title.contains('<'));
    }

    #[test]
    fn ted_next_data_collects_slug_talks_only() {
        let v = json!({"props": {"pageProps": {"results": [
            {"canonicalUrl": "https://www.ted.com/talks/jane_doe_cool_cat", "title": "Cool Cat",
             "duration": 600, "publishedAt": "2020-01-02",
             "speakers": {"nodes": [{"firstname": "Jane", "lastname": "Doe"}]}},
            {"canonicalUrl": "https://www.ted.com/talks/99999", "title": "numeric id skip"},
            {"canonicalUrl": "https://example.com/x", "title": "off domain"},
        ]}}});
        let hits = parse_ted_page(&v);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Cool Cat");
        assert_eq!(hits[0].author, "Jane Doe");
        assert_eq!(hits[0].duration, Some(600));
    }
}
