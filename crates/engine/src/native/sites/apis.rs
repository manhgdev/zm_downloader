//! Douyin, Weibo, Tencent Video, Mango TV and Pinterest search pins through
//! the public endpoints their own players call (the yt-dlp / f2 approach).
//! Every answer is bound to the requested post id; DRM, VIP-only and
//! preview-only answers are reported, never worked around.
use super::*;
use aes::Aes128;
use base64::Engine;
use cbc::cipher::{Block, BlockModeEncrypt, KeyIvInit};
use serde_json::json;
use std::hash::{BuildHasher, Hasher};
use telluride::http::Method;

/// A result that may still carry a public title for Discover.
pub(super) type Inspected = Result<(Info, Option<&'static str>)>;

/// Douyin only renders the share page data for a mobile browser.
const IPHONE_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";

pub(super) fn playable((info, restriction): (Info, Option<&'static str>)) -> Result<Info> {
    match restriction {
        Some(code) => Err(code),
        None => Ok(info),
    }
}

fn fetch(fetcher: &dyn Fetcher, req: Request) -> Result<(Url, String)> {
    let res = fetcher.fetch(&req).map_err(classify)?;
    net::status(res.status)?;
    let origin = Url::parse(&res.final_url).map_err(|_| "URL")?;
    let asked_passport = Url::parse(&req.url)
        .ok()
        .and_then(|u| u.domain().map(|d| d.starts_with("passport.")))
        .unwrap_or(false);
    if !asked_passport
        && origin
            .domain()
            .is_some_and(|d| d.starts_with("passport.") || d.starts_with("visitor.passport."))
    {
        return Err("ACCESS");
    }
    Ok((origin, String::from_utf8(res.body).map_err(|_| "EXTRACT")?))
}
fn fetch_json(fetcher: &dyn Fetcher, req: Request) -> Result<Value> {
    serde_json::from_str(fetch(fetcher, req)?.1.trim()).map_err(|_| "EXTRACT")
}
fn post_form(url: &str, pairs: &[(&str, &str)]) -> Request {
    let mut form = Url::parse("https://form.invalid/").expect("static URL");
    form.query_pairs_mut().extend_pairs(pairs);
    let mut req = Request::get(url).header("Content-Type", "application/x-www-form-urlencoded");
    req.method = Method::Post;
    req.body = form.query().unwrap_or_default().as_bytes().to_vec();
    req
}
/// `callback({...});` -> `{...}`.
fn jsonp(body: &str) -> Option<Value> {
    let start = body.find('(')?;
    let end = body.rfind(')')?;
    serde_json::from_str(body.get(start + 1..end)?).ok()
}
/// Protocol-relative and `http://` CDN links also answer on https.
fn https(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix("//") {
        format!("https://{rest}")
    } else if let Some(rest) = raw.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        raw.to_owned()
    }
}
fn image(raw: Option<&str>) -> Option<String> {
    let raw = https(raw?);
    let url = Url::parse(&raw).ok()?;
    net::validate(&url).ok()?;
    Some(raw)
}
fn text(raw: &str, limit: usize) -> Option<String> {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let line: String = line.chars().take(limit).collect();
    (!line.is_empty()).then_some(line)
}
fn seconds(v: &Value) -> Option<u64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|s| *s > 0.0)
        .map(|s| s.ceil() as u64)
}
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
/// Random lowercase alphanumerics for per-request client ids (not secrets).
fn nonce(len: usize) -> String {
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = String::with_capacity(len);
    while out.len() < len {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_usize(out.len());
        let mut n = h.finish();
        for _ in 0..8 {
            if out.len() == len {
                break;
            }
            out.push(ALPHABET[(n % 36) as usize] as char);
            n /= 36;
        }
    }
    out
}

// ---------------------------------------------------------------- Douyin

fn douyin_id(url: &Url) -> Option<String> {
    if let Some((_, id)) = url
        .query_pairs()
        .find(|(k, v)| matches!(k.as_ref(), "modal_id" | "vid") && numeric(v))
    {
        return Some(id.into_owned());
    }
    let parts: Vec<_> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        ["video" | "note", id, ..] | ["share", "video" | "note", id, ..] if numeric(id) => {
            Some((*id).to_owned())
        }
        _ => None,
    }
}

pub(super) fn douyin(fetcher: &dyn Fetcher, url: &Url, info: Info) -> Result<Info> {
    let mobile = |target: &str| {
        Request::get(target)
            .header("User-Agent", IPHONE_UA)
            .header("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8")
    };
    let id = match douyin_id(url) {
        Some(id) => id,
        // v.douyin.com short links redirect to the share page of the post.
        None => {
            let (target, _) = fetch(fetcher, mobile(url.as_str()))?;
            if platform(&target) != Some("Douyin") {
                return Err("REDIRECT");
            }
            douyin_id(&target).ok_or("NO_SOURCE")?
        }
    };
    let share = format!("https://www.iesdouyin.com/share/video/{id}/");
    let (_, body) = fetch(fetcher, mobile(&share))?;
    douyin_item(&id, &body, info)
}

/// `?ratio=` picks the rendition of a `play`/`playwm` address.
fn with_ratio(raw: &str, ratio: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    if !url.query_pairs().any(|(k, _)| k == "ratio") {
        return None;
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| {
            let v = if k == "ratio" {
                ratio.to_owned()
            } else {
                v.into_owned()
            };
            (k.into_owned(), v)
        })
        .collect();
    url.query_pairs_mut().clear().extend_pairs(pairs);
    Some(url.into())
}

fn douyin_item(id: &str, body: &str, mut info: Info) -> Result<Info> {
    let Some(data) = pages::assignment(body, "_ROUTER_DATA") else {
        return Err(if body.contains("byted_acrawler") {
            "VERIFICATION"
        } else {
            "PLAYER"
        });
    };
    let results: Vec<&Value> = data["loaderData"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .map(|entry| &entry["videoInfoRes"])
        .filter(|r| r.is_object())
        .collect();
    if results.is_empty() {
        return Err("PLAYER");
    }
    let list = |key: &'static str| {
        results
            .iter()
            .flat_map(move |r| r[key].as_array().into_iter().flatten())
    };
    let Some(item) = list("item_list").find(|v| v["aweme_id"] == id) else {
        return Err(if list("filter_list").any(|v| v["aweme_id"] == id) {
            "UNAVAILABLE"
        } else {
            "NO_MEDIA"
        });
    };
    let video = &item["video"];
    info.id = id.into();
    info.title = item["desc"]
        .as_str()
        .and_then(|s| text(s, 160))
        .unwrap_or_else(|| format!("Douyin {id}"));
    info.uploader = item["author"]["nickname"].as_str().map(str::to_owned);
    info.duration = video["duration"].as_u64().map(|ms| ms.div_ceil(1000));
    let covers = || {
        ["cover", "origin_cover", "dynamic_cover"]
            .into_iter()
            .flat_map(|k| video[k]["url_list"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
    };
    info.thumbnail = covers()
        .find(|u| !u.contains(".webp"))
        .or_else(|| covers().next())
        .and_then(|u| image(Some(u)));
    let sources: Vec<&str> = video["play_addr"]["url_list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(4)
        .collect();
    let short_side = match (video["width"].as_u64(), video["height"].as_u64()) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some(w.min(h)),
        _ => None,
    };
    // Ties are ranked last-pushed-first, so the watermark-free `play` address
    // (preferred by yt-dlp and f2) is pushed after `playwm`.
    for (ratio, height) in [("720p", 720), ("1080p", 1080)] {
        for src in &sources {
            for raw in [(*src).to_owned(), src.replacen("/playwm/", "/play/", 1)] {
                match with_ratio(&raw, ratio) {
                    Some(sized) => push(&mut info, &sized, Some(height)),
                    None => push(&mut info, &raw, short_side),
                }
            }
        }
    }
    if info.formats.is_empty() && item["images"].as_array().is_some_and(|a| !a.is_empty()) {
        return Err("NO_MEDIA");
    }
    checked(info)
}

// ---------------------------------------------------------------- Weibo

#[derive(Debug, PartialEq)]
enum WeiboRef {
    Post(String),
    Tv(String),
}

fn weibo_ref(url: &Url) -> Option<WeiboRef> {
    let tv = |s: &str| {
        let (a, b) = s.split_once(':')?;
        (numeric(a) && numeric(b)).then(|| WeiboRef::Tv(s.to_owned()))
    };
    let post = |s: &str| {
        (s.len() <= 20 && !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            .then(|| WeiboRef::Post(s.to_owned()))
    };
    if let Some((_, v)) = url
        .query_pairs()
        .find(|(k, _)| matches!(k.as_ref(), "fid" | "object_id"))
    {
        return tv(&v);
    }
    let parts: Vec<_> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        ["tv", "show", id] | ["show", id] => tv(id),
        ["detail" | "status", id] => post(id),
        [uid, id] if numeric(uid) => post(id),
        _ => None,
    }
}

pub(super) fn weibo(fetcher: &dyn Fetcher, url: &Url, info: Info) -> Result<Info> {
    if url.domain().is_some_and(|d| d.contains("passport.")) {
        return Err("ACCESS");
    }
    let target = weibo_ref(url).ok_or("NO_SOURCE")?;
    // Imported cookies may already work; otherwise get anonymous visitor
    // cookies (SUB/SUBP) once and retry, as yt-dlp does.
    let status = match weibo_status(fetcher, &target) {
        Ok(v) if v["ok"] == -100 => None,
        Err("ACCESS" | "REDIRECT" | "401" | "403") => None,
        other => Some(other?),
    };
    let status = match status {
        Some(v) => v,
        None => {
            weibo_visitor(fetcher)?;
            weibo_status(fetcher, &target)?
        }
    };
    weibo_post(&status, info)
}

fn weibo_visitor(fetcher: &dyn Fetcher) -> Result<()> {
    let fp = json!({"os": "1", "browser": "Chrome124,0,0,0", "fonts": "undefined",
        "screenInfo": "1920*1080*24", "plugins": ""})
    .to_string();
    let req = post_form(
        "https://passport.weibo.com/visitor/genvisitor",
        &[("cb", "gen_callback"), ("fp", &fp)],
    )
    .header("Referer", "https://weibo.com/");
    let (_, body) = fetch(fetcher, req)?;
    let data = jsonp(&body).ok_or("ACCESS")?;
    let data = &data["data"];
    let tid = data["tid"]
        .as_str()
        .filter(|t| {
            !t.is_empty()
                && t.len() <= 128
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_+/=".contains(&b))
        })
        .ok_or("ACCESS")?;
    let mut url = Url::parse("https://passport.weibo.com/visitor/visitor").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("a", "incarnate"),
        ("t", tid),
        ("w", if data["new_tid"] == true { "3" } else { "2" }),
        (
            "c",
            &format!("{:03}", data["confidence"].as_u64().unwrap_or(100).min(999)),
        ),
        ("gc", ""),
        ("cb", "cross_domain"),
        ("from", "weibo"),
        ("_rand", "0.5"),
    ]);
    let (_, body) = fetch(
        fetcher,
        Request::get(url.as_str()).header("Referer", "https://weibo.com/"),
    )?;
    match jsonp(&body) {
        Some(v) if v["retcode"] == 20000000 => Ok(()),
        _ => Err("ACCESS"),
    }
}

fn weibo_status(fetcher: &dyn Fetcher, target: &WeiboRef) -> Result<Value> {
    let mid = match target {
        WeiboRef::Post(id) => id.clone(),
        WeiboRef::Tv(fid) => {
            let mut api = Url::parse("https://weibo.com/tv/api/component").map_err(|_| "URL")?;
            api.query_pairs_mut()
                .append_pair("page", &format!("/tv/show/{fid}"));
            let data = json!({"Component_Play_Playinfo": {"oid": fid}}).to_string();
            let v = fetch_json(
                fetcher,
                post_form(api.as_str(), &[("data", &data)]).header("Referer", "https://weibo.com/"),
            )?;
            match &v["data"]["Component_Play_Playinfo"]["mid"] {
                Value::Number(n) => n.to_string(),
                Value::String(s) if numeric(s) => s.clone(),
                _ => return Err("UNAVAILABLE"),
            }
        }
    };
    fetch_json(
        fetcher,
        Request::get(format!("https://weibo.com/ajax/statuses/show?id={mid}"))
            .header("Referer", "https://weibo.com/")
            .header("Accept", "application/json, text/plain, */*"),
    )
}

fn weibo_post(status: &Value, mut info: Info) -> Result<Info> {
    if status["ok"] == 0 || status["ok"] == -100 {
        return Err(match status["error_code"].as_i64() {
            Some(20112 | 20130) => "ACCESS",
            _ if status["ok"] == -100 => "ACCESS",
            _ => "UNAVAILABLE",
        });
    }
    let posts = [status, &status["retweeted_status"]];
    let media = posts
        .iter()
        .flat_map(|p| {
            let page = &p["page_info"];
            let direct = (page["object_type"] == "video" || page["type"] == "video")
                .then_some((&page["media_info"], page));
            let mixed = p["mix_media_info"]["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|m| m["type"] == "video")
                .map(|m| (&m["data"]["media_info"], &m["data"]));
            direct.into_iter().chain(mixed)
        })
        .find(|(m, _)| m.is_object());
    let Some((media, page)) = media else {
        return Err("NO_MEDIA");
    };
    info.id = status["idstr"]
        .as_str()
        .or_else(|| status["mblogid"].as_str())
        .unwrap_or("weibo")
        .to_owned();
    info.title = ["kol_title", "next_title", "title"]
        .iter()
        .find_map(|k| media[k].as_str().and_then(|s| text(s, 160)))
        .or_else(|| status["text_raw"].as_str().and_then(|s| text(s, 160)))
        .unwrap_or_else(|| format!("Weibo {}", info.id));
    info.uploader = status["user"]["screen_name"].as_str().map(str::to_owned);
    info.duration = seconds(&media["duration"]);
    info.thumbnail = image(
        page["page_pic"]
            .as_str()
            .or_else(|| page["page_pic"]["url"].as_str())
            .or_else(|| media["big_pic_info"]["pic_big"]["url"].as_str()),
    );
    for entry in media["playback_list"]
        .as_array()
        .into_iter()
        .flatten()
        .take(16)
    {
        let play = &entry["play_info"];
        if !play["mime"]
            .as_str()
            .is_some_and(|m| m.starts_with("video/"))
        {
            continue;
        }
        if let Some(raw) = play["url"].as_str() {
            push(&mut info, &https(raw), play["height"].as_u64());
        }
    }
    for (key, height) in [
        ("mp4_720p_mp4", Some(720)),
        ("mp4_hd_url", None),
        ("stream_url_hd", None),
        ("mp4_sd_url", None),
        ("stream_url", None),
    ] {
        if let Some(raw) = media[key].as_str().filter(|s| !s.is_empty()) {
            push(&mut info, &https(raw), height);
        }
    }
    checked(info)
}

// ---------------------------------------------------------------- Tencent Video

const TENCENT_APP: &str = "3.5.57";
const TENCENT_PLATFORM: &str = "10901";
const TENCENT_KEY: [u8; 16] = *b"Ok\xda\xa3\x9e/\x8c\xb0\x7f^r-\x9e\xde\xf3\x14";
const TENCENT_IV: [u8; 16] = *b"\x01PJ\xf3V\xe6\x19\xcf.B\xbb\xa6\x8c?p\xf9";

/// `cKey` for `getvinfo?encryptVer=8.1`: AES-128-CBC of the request summary,
/// whitespace padded, upper-case hex (yt-dlp `TencentBaseIE._get_ckey`).
fn tencent_ckey(vid: &str, ts: u64, page: &str, ua: &str, guid: &str) -> String {
    let head = |s: &str| s.chars().take(48).collect::<String>();
    let payload = format!(
        "{vid}|{ts}|mg3c3b04ba|{TENCENT_APP}|{guid}|{TENCENT_PLATFORM}|{}|{}||Mozilla|Netscape|Windows x86_64|00|",
        head(page),
        head(&ua.to_lowercase())
    );
    let sum: u64 = payload.chars().map(|c| u64::from(u32::from(c))).sum();
    let mut data = format!("|{sum}|{payload}").into_bytes();
    data.resize(data.len().next_multiple_of(16), b' ');
    let mut enc = cbc::Encryptor::<Aes128>::new(&TENCENT_KEY.into(), &TENCENT_IV.into());
    for chunk in data.as_chunks_mut::<16>().0 {
        enc.encrypt_block(<&mut Block<Aes128>>::from(chunk));
    }
    data.iter().map(|b| format!("{b:02X}")).collect()
}

fn tencent_ids(url: &Url) -> Option<(Option<String>, Option<String>)> {
    let ok = |s: &str| {
        (!s.is_empty() && s.len() <= 24 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            .then(|| s.to_owned())
    };
    let query = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| ok(&v))
    };
    let parts: Vec<_> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    let html = |s: &str| s.strip_suffix(".html").and_then(ok);
    let (cid, vid) = match parts.as_slice() {
        ["x", "page", vid] => (None, html(vid)),
        ["x", "cover", cid] => (html(cid), None),
        ["x", "cover", cid, vid] => (ok(cid), html(vid)),
        _ => (None, None),
    };
    let cid = cid.or_else(|| query("cid"));
    let vid = vid.or_else(|| query("vid"));
    (cid.is_some() || vid.is_some()).then_some((cid, vid))
}

pub(super) fn tencent(fetcher: &dyn Fetcher, url: &Url, mut info: Info, cap: u64) -> Inspected {
    let (cid, vid) = tencent_ids(url).ok_or("NO_SOURCE")?;
    let vid = match (vid, &cid) {
        (Some(vid), _) => vid,
        // A series page names no episode; its first public video is the default.
        (None, Some(cid)) => {
            let v = fetch_json(
                fetcher,
                Request::get(format!(
                    "https://node.video.qq.com/x/api/float_vinfo2?cid={cid}"
                )),
            )?;
            let c = &v["c"];
            info.title = c["title"].as_str().unwrap_or(cid).to_owned();
            c["vid"]
                .as_str()
                .or_else(|| c["video_ids"][0].as_str())
                .filter(|s| id_part(s))
                .ok_or("NO_MEDIA")?
                .to_owned()
        }
        (None, None) => return Err("NO_SOURCE"),
    };
    let page = match &cid {
        Some(cid) => format!("https://v.qq.com/x/cover/{cid}/{vid}.html"),
        None => format!("https://v.qq.com/x/page/{vid}.html"),
    };
    let guid = nonce(16);
    let defn = match cap {
        1..=360 => "sd",
        361..=480 => "hd",
        481..=720 => "shd",
        _ => "fhd",
    };
    let mut api = Url::parse("https://h5vv6.video.qq.com/getvinfo").map_err(|_| "URL")?;
    api.query_pairs_mut().extend_pairs([
        ("vid", vid.as_str()),
        ("cid", cid.as_deref().unwrap_or("")),
        (
            "cKey",
            &tencent_ckey(&vid, unix_now(), &page, net::BROWSER_UA, &guid),
        ),
        ("encryptVer", "8.1"),
        ("spcaptiontype", "0"),
        ("sphls", "0"),
        ("dtype", "0"),
        ("defn", defn),
        ("spsrt", "2"),
        ("sphttps", "1"),
        ("otype", "json"),
        ("spwm", "1"),
        ("hevclv", "0"),
        ("drm", "40"),
        ("spvideo", "0"),
        ("host", "v.qq.com"),
        ("referer", "v.qq.com"),
        ("ehost", &page),
        ("appVer", TENCENT_APP),
        ("platform", TENCENT_PLATFORM),
        ("guid", &guid),
        ("flowid", &nonce(32)),
    ]);
    let (_, body) = fetch(
        fetcher,
        Request::get(api.as_str()).header("User-Agent", net::BROWSER_UA),
    )?;
    let raw = body
        .trim()
        .strip_prefix("QZOutputJson=")
        .ok_or("EXTRACT")?
        .trim_end_matches(';');
    let v: Value = serde_json::from_str(raw).map_err(|_| "EXTRACT")?;
    tencent_vinfo(&v, &vid, info)
}

fn tencent_vinfo(v: &Value, vid: &str, mut info: Info) -> Inspected {
    if v["code"].as_str().is_some_and(|c| c != "0.0") || v["em"].as_i64().is_some_and(|e| e != 0) {
        let msg = v["msg"].as_str().unwrap_or("");
        return Err(
            if v["em"] == 80 || msg.contains("区域") || msg.contains("your area") {
                "BLOCKED"
            } else if ["付费", "会员", "VIP", "登录", "购买"]
                .iter()
                .any(|w| msg.contains(w))
            {
                "ACCESS"
            } else {
                "PLAYER"
            },
        );
    }
    let vi = &v["vl"]["vi"][0];
    if vi["vid"].as_str().is_some_and(|id| id != vid) {
        return Err("NO_MEDIA");
    }
    info.id = vid.into();
    if let Some(title) = vi["ti"].as_str().filter(|s| !s.trim().is_empty()) {
        info.title = title.trim().to_owned();
    } else if info.title == "Tencent Video" {
        info.title = format!("Tencent Video {vid}");
    }
    info.thumbnail = Some(format!(
        "https://puui.qpic.cn/vpic_cover/{vid}/{vid}_hz.jpg/496"
    ));
    let total = seconds(&vi["td"]);
    info.duration = total;
    let level = vi["br"].clone();
    let rendition = v["fl"]["fi"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["br"] == level);
    if vi["drm"].as_i64().is_some_and(|d| d != 0)
        || rendition.is_some_and(|f| f["drm"].as_i64().is_some_and(|d| d != 0))
    {
        return Ok((info, Some("PROTECTED")));
    }
    // Paid titles answer with a short preview of the full length.
    if let (Some(preview), Some(total)) = (seconds(&v["preview"]), total)
        && preview + 2 < total
    {
        return Ok((info, Some("PREVIEW_ONLY")));
    }
    let (Some(name), Some(key)) = (
        vi["fn"].as_str().filter(|s| id_part(&s.replace('.', ""))),
        vi["fvkey"].as_str().filter(|s| !s.is_empty()),
    ) else {
        return Ok((info, Some("PLAYER")));
    };
    let height = match (vi["vw"].as_u64(), vi["vh"].as_u64()) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some(w.min(h)),
        (_, h) => h,
    };
    for ui in vi["ul"]["ui"].as_array().into_iter().flatten().take(6) {
        let Some(base) = ui["url"].as_str().filter(|u| u.ends_with('/')) else {
            continue;
        };
        if let Some(pt) = ui["hls"]["pt"].as_str() {
            push(&mut info, &format!("{base}{pt}"), height);
        } else {
            push(&mut info, &format!("{base}{name}?vkey={key}"), height);
        }
    }
    if info.formats.is_empty() {
        return Ok((info, Some("PLAYER")));
    }
    Ok((info, None))
}

// ---------------------------------------------------------------- Mango TV

/// yt-dlp `MGTVIE`: url-safe base64 of the client summary, reversed.
fn mgtv_tk2(did: &str, ts: u64) -> String {
    let raw = format!("did={did}|pno=1030|ver=0.3.0301|clit={ts}");
    base64::engine::general_purpose::URL_SAFE
        .encode(raw)
        .chars()
        .rev()
        .collect()
}
fn mgtv_id(url: &Url) -> Option<String> {
    let last = url.path().trim_end_matches('/').rsplit('/').next()?;
    let id = last.strip_suffix(".html").unwrap_or(last);
    numeric(id).then(|| id.to_owned())
}
fn mgtv_height(stream: &Value) -> Option<u64> {
    match stream["name"].as_str().unwrap_or_default() {
        "标清" => Some(480),
        "高清" => Some(540),
        "超清" => Some(720),
        "蓝光" => Some(1080),
        _ => match stream["def"].as_str().and_then(|d| d.parse::<u8>().ok()) {
            Some(1) => Some(480),
            Some(2) => Some(540),
            Some(3) => Some(720),
            Some(4) => Some(1080),
            _ => None,
        },
    }
}

pub(super) fn mgtv(fetcher: &dyn Fetcher, url: &Url, mut info: Info, cap: u64) -> Inspected {
    let id = mgtv_id(url).ok_or("NO_SOURCE")?;
    let did = {
        let hex = nonce(32)
            .bytes()
            .map(|b| char::from(b"0123456789abcdef"[usize::from(b) % 16]))
            .collect::<String>();
        format!(
            "{}-{}-4{}-8{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[13..16],
            &hex[17..20],
            &hex[20..32]
        )
    };
    let tk2 = mgtv_tk2(&did, unix_now());
    let api = |path: &str, query: &[(&str, &str)]| -> Result<Value> {
        let mut u =
            Url::parse(&format!("https://pcweb.api.mgtv.com/player/{path}")).map_err(|_| "URL")?;
        u.query_pairs_mut().extend_pairs(query);
        fetch_json(
            fetcher,
            Request::get(u.as_str()).header("User-Agent", net::BROWSER_UA),
        )
    };
    let video = api(
        "video",
        &[("tk2", &tk2), ("video_id", &id), ("type", "pch5")],
    )?;
    let data = mgtv_data(&video)?;
    let meta = &data["info"];
    info.id = id.clone();
    if let Some(title) = meta["title"].as_str().filter(|s| !s.trim().is_empty()) {
        info.title = title.trim().to_owned();
    }
    info.thumbnail = image(meta["thumb"].as_str());
    info.duration = seconds(&meta["duration"]);
    let pm2 = data["atc"]["pm2"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("PLAYER")?;
    let source = api(
        "getSource",
        &[
            ("tk2", &tk2),
            ("pm2", pm2),
            ("video_id", &id),
            ("type", "pch5"),
            ("src", "intelmgtv"),
        ],
    )?;
    let source = mgtv_data(&source)?;
    let domain = source["stream_domain"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(https)
        .find(|d| {
            Url::parse(d).is_ok_and(|u| {
                u.domain()
                    .is_some_and(|h| h == "mgtv.com" || h.ends_with(".mgtv.com"))
            })
        })
        .ok_or("PLAYER")?;
    let mut streams: Vec<(&str, Option<u64>)> = source["stream"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let path = s["url"].as_str().filter(|p| p.starts_with('/'))?;
            Some((path, mgtv_height(s)))
        })
        .collect();
    if streams.is_empty() {
        // Every rendition is reserved for members.
        return Ok((info, Some("ACCESS")));
    }
    // Best first, but never past the requested height (saves requests).
    streams.sort_by_key(|(_, h)| std::cmp::Reverse(h.unwrap_or(0)));
    if cap > 0
        && let Some(i) = streams
            .iter()
            .position(|(_, h)| h.is_some_and(|h| h <= cap))
    {
        streams.drain(..i);
    }
    for (path, height) in streams.into_iter().take(2).rev() {
        let Ok(v) = fetch_json(
            fetcher,
            Request::get(format!("{domain}{path}")).header("User-Agent", net::BROWSER_UA),
        ) else {
            continue;
        };
        if let Some(m3u8) = v["info"].as_str() {
            push(&mut info, &https(m3u8), height);
        }
    }
    if info.formats.is_empty() {
        return Ok((info, Some("PLAYER")));
    }
    Ok((info, None))
}

fn mgtv_data(v: &Value) -> Result<&Value> {
    match v["code"].as_i64() {
        Some(200) => Ok(&v["data"]),
        Some(40005) => Err("BLOCKED"),
        Some(40001 | 40003) => Err("UNAVAILABLE"),
        _ => {
            let msg = v["msg"].as_str().unwrap_or("");
            Err(
                if ["付费", "会员", "VIP", "登录"]
                    .iter()
                    .any(|w| msg.contains(w))
                {
                    "ACCESS"
                } else if msg.contains("地区") || msg.contains("区域") {
                    "BLOCKED"
                } else {
                    "UNAVAILABLE"
                },
            )
        }
    }
}

// ---------------------------------------------------------------- Pinterest search pins

/// Logged-out Pinterest search returns encrypted pin ids (`e1_…`) that no
/// anonymous endpoint resolves. Discover keeps the playlist path it already
/// read in `?video=`; the media and poster are rebuilt from it here.
pub(super) fn pinterest_search_pin(url: &Url, mut info: Info) -> Option<Result<Info>> {
    let id = url
        .path()
        .strip_prefix("/pin/")?
        .trim_end_matches('/')
        .strip_prefix("e1_")?;
    if !id_part(id) {
        return Some(Err("URL"));
    }
    let (_, path) = url.query_pairs().find(|(k, _)| k == "video")?;
    let Some((dir, sig)) = pinterest_video_path(&path) else {
        return Some(Err("URL"));
    };
    info.id = format!("e1_{id}");
    info.title = format!("Pinterest {}", &sig[..12]);
    info.thumbnail = Some(format!(
        "https://i.pinimg.com/videos/thumbnails/originals/{dir}/{sig}.0000000.jpg"
    ));
    push(
        &mut info,
        &format!("https://v1.pinimg.com/videos/iht/hls/{path}"),
        None,
    );
    Some(checked(info))
}

/// `ab/cd/ef/<32 hex>[_v2].m3u8` -> (`ab/cd/ef`, `<32 hex>`).
fn pinterest_video_path(path: &str) -> Option<(&str, &str)> {
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    let (dir, file) = path.rsplit_once('/')?;
    let stem = file.strip_suffix(".m3u8")?;
    let sig = stem.strip_suffix("_v2").unwrap_or(stem);
    (dir.split('/').count() == 3
        && dir.split('/').all(|p| hex(p, 2))
        && hex(sig, 32)
        && sig.starts_with(&dir.replace('/', "")))
    .then_some((dir, sig))
}

#[cfg(test)]
mod tests;
