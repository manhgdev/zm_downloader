//! Public-page extractors run on the blocking pool. Every network request
//! passes through our HTTPS/DNS policy. Optional user cookies (local/app mode
//! only, via [`crate::auth`]) may be attached; there is no OAuth, external
//! executable or fallback provider in this module.
#[cfg(target_os = "macos")]
mod apple;
mod sites;
use crate::{
    integration::{
        clean,
        formats::{Format, Kind, MediaSet},
    },
    net::{self, Result},
};
use reqwest::{
    Url,
    cookie::{CookieStore, Jar},
    header::{HeaderMap, HeaderValue},
};
use std::sync::Arc;
// Per-extraction, anonymous web session. The jar applies domain, path and
// expiry rules. It is never persisted or shared with provider requests.
#[derive(Clone)]
pub struct PageContext {
    jar: Arc<Jar>,
    referer: Url,
}
impl PageContext {
    /// True when the media host should be fetched with bounded Range (multi-conn).
    pub fn ranged(&self, target: &Url) -> bool {
        target.scheme() == "https" && net::range_cdn(target)
    }
    pub fn headers(&self, target: &Url) -> HeaderMap {
        let mut headers = HeaderMap::new();
        // Bilibili CDN only: browser UA + first-party Referer (otherwise 403).
        // Do not apply these to other range CDNs (e.g. googlevideo).
        if net::bilibili_cdn(target) {
            headers.insert(
                reqwest::header::REFERER,
                HeaderValue::from_static("https://www.bilibili.com/"),
            );
            headers.insert(
                reqwest::header::USER_AGENT,
                HeaderValue::from_static(net::BROWSER_UA),
            );
            if let Some(mut cookies) = self.jar.cookies(target) {
                cookies.set_sensitive(true);
                headers.insert(reqwest::header::COOKIE, cookies);
            } else {
                crate::auth::apply(target, &mut headers);
            }
            return headers;
        }
        let tiktok = is_tiktok(target) && is_tiktok(&self.referer);
        let dailymotion = zm_core::source::platform(&self.referer) == Some("Dailymotion")
            && target.scheme() == "https"
            && target.domain().is_some_and(|d| {
                d == "cdndirector.dailymotion.com"
                    || d.ends_with(".dmcdn.net")
                    || d.ends_with(".dailymotion.com")
            });
        let vimeo = zm_core::source::platform(&self.referer) == Some("Vimeo")
            && target.scheme() == "https"
            && target.domain().is_some_and(|d| {
                d == "player.vimeo.com" || d.ends_with(".vimeocdn.com") || d.ends_with(".vimeo.com")
            });
        // Anonymous jar cookies stay on the first-party hosts that set them.
        if target.scheme() == "https"
            && (tiktok || dailymotion)
            && let Some(mut cookies) = self.jar.cookies(target)
        {
            cookies.set_sensitive(true);
            headers.insert(reqwest::header::COOKIE, cookies);
        }
        // Imported local-mode cookies may apply to any matching HTTPS host.
        if target.scheme() == "https" {
            crate::auth::apply(target, &mut headers);
        }
        if tiktok && let Ok(mut referer) = HeaderValue::from_str(self.referer.as_str()) {
            referer.set_sensitive(true);
            headers.insert(reqwest::header::REFERER, referer);
        }
        // Dailymotion's signed master refuses anonymous GETs without a site
        // Referer/Origin (and the session cookie from metadata).
        if dailymotion {
            headers.insert(
                reqwest::header::REFERER,
                HeaderValue::from_static("https://www.dailymotion.com/"),
            );
            headers.insert(
                reqwest::header::ORIGIN,
                HeaderValue::from_static("https://www.dailymotion.com"),
            );
        }
        headers.extend(self.segment_headers(target));
        if vimeo {
            headers.insert(
                reqwest::header::REFERER,
                HeaderValue::from_static("https://vimeo.com/"),
            );
            headers.insert(
                reqwest::header::USER_AGENT,
                HeaderValue::from_static(net::BROWSER_UA),
            );
        }
        headers
    }
}
impl PageContext {
    /// Non-credential headers every HLS segment needs: Mango TV playlists
    /// and segments answer 403 without the site Referer.
    pub fn segment_headers(&self, target: &Url) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if self.mango(target) {
            headers.insert(
                reqwest::header::REFERER,
                HeaderValue::from_static("https://www.mgtv.com/"),
            );
        }
        headers
    }
    fn mango(&self, target: &Url) -> bool {
        zm_core::source::platform(&self.referer) == Some("Mango TV")
            && target.scheme() == "https"
            && target
                .domain()
                .is_some_and(|d| d == "mgtv.com" || d.ends_with(".mgtv.com"))
    }
}
fn is_tiktok(url: &Url) -> bool {
    url.domain()
        .is_some_and(|d| d == "tiktok.com" || d.ends_with(".tiktok.com"))
}
/// Weibo's anonymous visitor cookies (SUB/SUBP) live in the per-extraction jar.
fn weibo(url: &Url) -> bool {
    url.scheme() == "https"
        && url
            .domain()
            .is_some_and(|d| d == "weibo.com" || d.ends_with(".weibo.com"))
}
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use telluride::{
    Error,
    extractor::{self, Context},
    http::{Fetcher, Method, Request, Response, Stream},
    model::{Extracted, Info, Playlist},
};
use tokio::{runtime::Handle, sync::watch};

struct Session {
    proxy: Option<net::Proxy>,
    runtime: Handle,
    jar: Arc<Jar>,
    remaining: AtomicUsize,
    alive: watch::Sender<()>,
}
// A Vimeo page can be public while the embedded player offers DRM only.
// Check this before the extractor requests any adaptive manifests or
// presents a protected rendition as a downloadable result in Discover.
fn protected_vimeo_config(url: &Url, body: &[u8]) -> bool {
    if url.domain() != Some("player.vimeo.com")
        || !url.path().starts_with("/video/")
        || !url.path().ends_with("/config")
    {
        return false;
    }
    let Ok(data) = serde_json::from_slice::<serde_json::Value>(body) else {
        return false;
    };
    let request = &data["request"];
    let drm = &request["drm"];
    (drm == true || drm["cdms"].as_object().is_some_and(|m| !m.is_empty()))
        && !request["files"]["progressive"]
            .as_array()
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|v| v["url"].is_string() && v["drm"] != true)
            })
}
impl Session {
    async fn response(&self, req: &Request, probe: bool) -> Result<Response> {
        let mut url = Url::parse(&req.url).map_err(|_| "URL")?;
        if req.body.len() > 1024 * 1024 {
            return Err("LIMIT");
        }
        for redirects in 0..=4 {
            if self
                .remaining
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                .is_err()
            {
                return Err("LIMIT");
            }
            let client = net::client(&url, 18, false).await?;
            let mut request = match req.method {
                Method::Get => client.get(url.clone()),
                Method::Head => client.head(url.clone()),
                Method::Post => client.post(url.clone()).body(req.body.clone()),
            };
            if redirects == 0 {
                // Reddit keeps its anonymous jar; local-mode user cookies are
                // attached via auth::apply. Never invent credentials here.
                let host = url.domain().unwrap_or_default();
                if (matches!(host, "www.reddit.com" | "old.reddit.com") || weibo(&url))
                    && let Some(mut cookies) = self.jar.cookies(&url)
                {
                    cookies.set_sensitive(true);
                    request = request.header(reqwest::header::COOKIE, cookies);
                } else {
                    let mut extra = reqwest::header::HeaderMap::new();
                    crate::auth::apply(&url, &mut extra);
                    if let Some(cookie) = extra.remove(reqwest::header::COOKIE) {
                        request = request.header(reqwest::header::COOKIE, cookie);
                    }
                }
                for (key, value) in &req.headers {
                    let name = key.to_ascii_lowercase();
                    let site_header = match (host, name.as_str()) {
                        ("gql.twitch.tv", "client-id") => true,
                        ("player.vimeo.com", "referer") => value == "https://vimeo.com/",
                        ("weibo.com" | "passport.weibo.com", "referer") => {
                            value == "https://weibo.com/"
                        }
                        (
                            "api.x.com" | "api.twitter.com" | "x.com",
                            "authorization" | "x-guest-token",
                        ) => true,
                        _ => false,
                    };
                    if site_header {
                        let mut header = HeaderValue::from_str(value).map_err(|_| "EXTRACT")?;
                        header.set_sensitive(true);
                        request = request.header(&name, header);
                    } else if matches!(
                        name.as_str(),
                        "accept"
                            | "accept-language"
                            | "sec-fetch-mode"
                            | "content-type"
                            | "user-agent"
                            | "origin"
                            | "range"
                            | "x-youtube-client-name"
                            | "x-youtube-client-version"
                            | "x-goog-visitor-id"
                    ) {
                        request = request.header(name, value);
                    }
                }
            }
            let mut r = request.send().await.map_err(net::request_error)?;
            if is_tiktok(&url)
                || matches!(
                    url.domain(),
                    Some("www.reddit.com" | "old.reddit.com" | "www.dailymotion.com")
                )
                || weibo(&url)
            {
                self.jar
                    .set_cookies(&mut r.headers().get_all("set-cookie").iter(), &url);
            }
            let status = r.status().as_u16();
            if r.status().is_redirection() {
                if req.method == Method::Post || redirects == 4 {
                    return Err("REDIRECT");
                }
                let location = r
                    .headers()
                    .get("location")
                    .and_then(|h| h.to_str().ok())
                    .ok_or("REDIRECT")?;
                url = url.join(location).map_err(|_| "REDIRECT")?;
                continue;
            }
            let headers = r
                .headers()
                .iter()
                .filter(|(k, _)| {
                    matches!(
                        k.as_str(),
                        "content-type"
                            | "content-length"
                            | "content-range"
                            | "location"
                            | "last-modified"
                    )
                })
                .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_owned())))
                .collect::<BTreeMap<_, _>>();
            let limit = if probe { 8192 } else { net::JSON_LIMIT };
            let mut body = Vec::new();
            // Twitch explains its refusals (subscriber-only, geo) in the body of a 403.
            let explained = status == 403 && url.domain() == Some("usher.ttvnw.net");
            if req.method != Method::Head && (explained || !(400..=599).contains(&status)) {
                while let Some(chunk) = r.chunk().await.map_err(net::request_error)? {
                    if chunk.len() > limit - body.len() {
                        if !probe {
                            return Err("LIMIT");
                        }
                        body.extend_from_slice(&chunk[..limit - body.len()]);
                        break;
                    }
                    body.extend_from_slice(&chunk);
                    if probe && !body.is_empty() {
                        break;
                    }
                }
            }
            // Debugging aid: `ZM_TRACE_PUBLIC=1` lists every request an extractor makes.
            if std::env::var_os("ZM_TRACE_PUBLIC").is_some() {
                eprintln!(
                    "native {:?} {}{} HTTP {status} • {} bytes",
                    req.method,
                    url.host_str().unwrap_or_default(),
                    url.path(),
                    body.len()
                );
            }
            if protected_vimeo_config(&url, &body) {
                return Err("PROTECTED");
            }
            return Ok(Response {
                status,
                final_url: url.to_string(),
                headers,
                body,
            });
        }
        Err("REDIRECT")
    }
    fn request(&self, req: &Request, probe: bool) -> telluride::Result<Response> {
        let timeout = req
            .timeout
            .unwrap_or(Duration::from_secs(20))
            .min(Duration::from_secs(25));
        self.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = self.alive.closed() => Err(Error::Network("CANCEL".into())),
                result = tokio::time::timeout(timeout, net::with_proxy(self.proxy.clone(), self.response(req, probe))) =>
                    result.unwrap_or(Err("TIMEOUT")).map_err(|e| Error::Network(e.into())),
            }
        })
    }
}
/// The public Vimeo embed page, the only request the system TLS stack may make.
#[cfg(any(target_os = "macos", test))]
fn vimeo_embed(req: &Request) -> Option<Url> {
    let url = Url::parse(&req.url).ok()?;
    let id = url.path().strip_prefix("/video/")?;
    (req.method == Method::Get
        && url.scheme() == "https"
        && url.domain() == Some("player.vimeo.com")
        && url.port().is_none()
        && !id.is_empty()
        && id.len() <= 12
        && id.bytes().all(|b| b.is_ascii_digit()))
    .then_some(url)
}
#[cfg(target_os = "macos")]
impl Session {
    fn system_tls(&self, url: &Url) -> Result<Response> {
        self.remaining
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .map_err(|_| "LIMIT")?;
        let page = apple::get(
            url.as_str(),
            &[
                ("Referer", "https://vimeo.com/"),
                ("Accept", "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8"),
            ],
            Duration::from_secs(20),
        )?;
        let final_url = Url::parse(&page.final_url).map_err(|_| "URL")?;
        if vimeo_embed(&Request::get(final_url.as_str())).is_none() {
            return Err("REDIRECT");
        }
        if std::env::var_os("ZM_TRACE_PUBLIC").is_some() {
            eprintln!(
                "native system-tls {}{} HTTP {} • {} bytes",
                final_url.host_str().unwrap_or_default(),
                final_url.path(),
                page.status,
                page.body.len()
            );
        }
        Ok(Response {
            status: page.status,
            final_url: final_url.to_string(),
            headers: BTreeMap::new(),
            body: page.body,
        })
    }
}
impl Fetcher for Session {
    fn fetch(&self, req: &Request) -> telluride::Result<Response> {
        let response = self.request(req, false)?;
        // A user proxy must never be bypassed by the system stack.
        #[cfg(target_os = "macos")]
        if matches!(response.status, 401 | 403)
            && self.proxy.is_none()
            && let Some(url) = vimeo_embed(req)
        {
            return self.system_tls(&url).map_err(|e| Error::Network(e.into()));
        }
        Ok(response)
    }
    fn open(&self, req: &Request) -> telluride::Result<Stream> {
        let r = self.request(req, true)?;
        Ok(Stream {
            status: r.status,
            headers: r.headers,
            reader: Box::new(std::io::Cursor::new(r.body)),
        })
    }
}
fn classify(err: Error) -> &'static str {
    match err {
        Error::Http { status, .. } => net::status(status).err().unwrap_or("EXTRACT"),
        Error::Network(code) => match code.as_str() {
            "CANCEL" => "CANCEL",
            "TIMEOUT" => "TIMEOUT",
            "PRIVATE" => "PRIVATE",
            "PROTECTED" => "PROTECTED",
            "HTTPS" => "HTTPS",
            "LIMIT" => "LIMIT",
            "REDIRECT" => "REDIRECT",
            "DNS" => "DNS",
            "CONNECT" => "CONNECT",
            _ => "NET",
        },
        Error::Extractor { message, .. } => classify_extractor(&message),
        Error::Unsupported(_) => "NO_SOURCE",
        _ => "EXTRACT",
    }
}

/// Map telluride/yt-dlp-style extractor text to a stable job code.
///
/// YouTube often says "Sign in to confirm you're not a bot" when the IP is
/// rate-limited — that is not a private/members wall (`ACCESS`). Check bot /
/// rate-limit / captcha / geo before any broad "sign in" / "login" match.
fn classify_extractor(message: &str) -> &'static str {
    let t = message.to_ascii_lowercase();
    if t.contains("drm") || t.contains("encrypted") {
        return "PROTECTED";
    }
    // Bot check / consent interstitial / empty player after heavy use.
    if t.contains("not a bot")
        || t.contains("confirm you're not a bot")
        || t.contains("confirm you are not a bot")
        || t.contains("bot check")
        || t.contains("botcheck")
        || (t.contains("consent") && (t.contains("cookie") || t.contains("interstitial")))
    {
        return "BOT";
    }
    if t.contains("captcha") || t.contains("challenge before playback") {
        return "VERIFICATION";
    }
    // Session / IP throttle (YouTube: "try again later … rate-limited").
    if t.contains("rate-limit")
        || t.contains("rate limit")
        || t.contains("rate limited")
        || t.contains("too many requests")
        || (t.contains("try again later") && t.contains("available"))
    {
        return "429";
    }
    // Geo blocks: proxy/VPN is the fix, not cookies.
    if t.contains("not made this video available in your country")
        || t.contains("not available in your country")
        || (t.contains("geo") && (t.contains("restrict") || t.contains("block")))
        || (t.contains("vpn") && t.contains("proxy"))
    {
        return "BLOCKED";
    }
    // True login / private / members / age gate (needs account cookies).
    // Age: "Sign in to confirm your age" — keep ACCESS. Bot phrasing already
    // returned above so a bare "sign in" here is the real wall.
    if t.contains("private")
        || t.contains("members-only")
        || t.contains("members only")
        || t.contains("member-only")
        || t.contains("channel's members")
        || t.contains("channels members")
        || t.contains("subscriber-only")
        || t.contains("subscribers only")
        || t.contains("join this channel")
        || t.contains("age-restricted")
        || t.contains("confirm your age")
        || t.contains("age verification")
        || t.contains("age_verification")
        || t.contains("login")
        || t.contains("log in")
        || t.contains("logged in")
        || t.contains("logged into")
        || t.contains("sign in")
        || t.contains("permission")
    {
        return "ACCESS";
    }
    if t.contains("unavailable") || t.contains("not available") || t.contains("removed") {
        return "UNAVAILABLE";
    }
    "EXTRACT"
}
pub fn recognized(url: &Url) -> bool {
    sites::handles(url)
        || telluride::url::Url::parse(url.as_str())
            .ok()
            .and_then(|url| extractor::find(&url))
            .is_some_and(|e| e.key() != "Generic")
}
struct Extraction {
    content: Extracted,
    context: Option<PageContext>,
    restricted: Option<&'static str>,
}
async fn extract(url: Url, limit: usize, quality: &str) -> Result<Extraction> {
    net::validate(&url)?;
    let (alive, _guard) = watch::channel(());
    let jar = Arc::new(Jar::default());
    if let Some(store) = crate::auth::current() {
        store.seed_jar(&jar, &url);
    }
    // Keep a page context whenever we may need Referer/Cookie on CDN hosts, or
    // when the user imported cookies for this site in local mode.
    let wants_context = is_tiktok(&url)
        || matches!(
            zm_core::source::platform(&url),
            Some("Bilibili" | "Dailymotion" | "Vimeo" | "YouTube" | "Mango TV")
        )
        || crate::auth::current().is_some_and(|s| s.header_for(&url).is_some());
    let context = wants_context.then(|| {
        let mut referer = url.clone();
        referer.set_query(None);
        referer.set_fragment(None);
        PageContext {
            jar: jar.clone(),
            referer,
        }
    });
    let session = Session {
        jar,
        proxy: net::current_proxy(),
        runtime: Handle::current(),
        remaining: AtomicUsize::new(20),
        alive,
    };
    let cap = crate::integration::formats::resolution(quality);
    let job = tokio::task::spawn_blocking(move || {
        if limit > 1
            && let Some(result) = sites::listing(&session, &url)
        {
            return result.map(|(info, code)| (Extracted::Video(Box::new(info)), code));
        }
        if let Some(result) = sites::extract(&session, &url, cap) {
            return result.map(|info| (Extracted::Video(Box::new(info)), None));
        }
        let ctx = Context {
            fetcher: &session,
            max_entries: limit,
        };
        extractor::extract(&ctx, url.as_str())
            .map(|value| (value, None))
            .map_err(classify)
    });
    let (content, restricted) = tokio::time::timeout(Duration::from_secs(45), job)
        .await
        .map_err(|_| "TIMEOUT")?
        .map_err(|_| "EXTRACT")??;
    Ok(Extraction {
        content,
        context,
        restricted,
    })
}
fn public_media(info: Info, source: &Url) -> Result<MediaSet> {
    let title = clean(&info.title, 160);
    let thumbnail = info
        .thumbnail
        .and_then(|s| Url::parse(&s).ok())
        .filter(|u| net::validate(u).is_ok());
    let mut seen = std::collections::HashSet::new();
    let formats = info
        .formats
        .into_iter()
        .rev()
        .filter_map(|f| {
            let url = Url::parse(&f.url).ok()?;
            net::validate(&url).ok()?;
            if url == *source || !seen.insert(url.clone()) {
                return None;
            }
            if f.format_note.as_deref() == Some("UNPLAYABLE") {
                return None;
            }
            let kind = if f.has_video() && !f.format_id.eq_ignore_ascii_case("audio only") {
                Kind::Video
            } else {
                Kind::Audio
            };
            let extension = match f.protocol.as_deref() {
                Some("m3u8" | "m3u8_native") => "m3u8".into(),
                Some("http_dash_segments") => "mpd".into(),
                _ => f.ext.to_ascii_lowercase(),
            };
            // Dedicated audio tracks always carry sound; leave `None` only when
            // a video container's codec tags are genuinely unknown.
            let with_audio = if kind == Kind::Audio {
                Some(true)
            } else if !f.has_audio() {
                Some(false)
            } else if f.acodec == "unknown" {
                None
            } else {
                Some(true)
            };
            let with_audio =
                crate::integration::formats::refine_audio(&url, &extension, kind, with_audio);
            // Quality labels follow the short side, so a 1080x1920 Short is "1080p"
            // (the H.264 rung) instead of "1920p" being skipped for a 1080p request.
            let height = match (f.width, f.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => u64::from(w.min(h)),
                (_, h) => u64::from(h.unwrap_or(0)),
            };
            let quality = if height > 0 {
                format!("{height}p")
            } else {
                clean(f.format_note.as_deref().unwrap_or(&f.ext), 40)
            };
            Some(Format {
                url,
                kind,
                quality,
                height,
                with_audio,
                bitrate: (f.tbr.or(f.abr).unwrap_or_default() * 1000.) as u64,
                extension,
                vcodec: f.vcodec,
                acodec: f.acodec,
            })
        })
        .take(300)
        .collect::<Vec<_>>();
    if formats.is_empty() {
        return Err("NO_MEDIA");
    }
    #[cfg(test)]
    if std::env::var_os("ZM_TRACE_PUBLIC").is_some() {
        for f in formats.iter().take(14) {
            eprintln!(
                "Candidate {:?} {} {}p {:?} {} {}",
                f.kind,
                f.extension,
                f.height,
                f.with_audio,
                f.bitrate,
                f.url.host_str().unwrap_or_default()
            );
        }
    }
    Ok(MediaSet {
        title,
        thumbnail,
        formats,
        context: None,
    })
}
pub async fn resolve(url: &Url, quality: &str) -> Result<MediaSet> {
    let Extraction {
        content,
        context,
        restricted,
    } = extract(url.clone(), 1, quality).await?;
    if let Some(code) = restricted {
        return Err(code);
    }
    match content {
        Extracted::Video(info) => {
            let mut set = public_media(*info, url)?;
            set.context = context;
            Ok(set)
        }
        Extracted::Playlist(_) => Err("PLAYLIST"),
    }
}
pub async fn listing(url: Url) -> Result<Playlist> {
    let (list, restricted) = post_listing(url).await?;
    if let Some(code) = restricted {
        return Err(code);
    }
    Ok(list)
}
pub async fn post_listing(url: Url) -> Result<(Playlist, Option<&'static str>)> {
    collection_listing(url, 24).await
}

pub(crate) async fn collection_listing(
    url: Url,
    limit: usize,
) -> Result<(Playlist, Option<&'static str>)> {
    let result = extract(url, limit.clamp(2, 1000), "Auto").await?;
    let playlist = match result.content {
        Extracted::Playlist(list) => list,
        Extracted::Video(info) => Playlist {
            title: info.title.clone(),
            entries: vec![telluride::model::Entry {
                url: info.webpage_url.clone(),
                title: info.title,
                duration: info.duration,
                thumbnail: info.thumbnail,
                upload_date: info.upload_date,
                view_count: info.view_count,
                ..Default::default()
            }],
            ..Default::default()
        },
    };
    Ok((playlist, result.restricted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integration::config::{TIKTOK_EXAMPLE, YOUTUBE_EXAMPLE};
    #[test]
    fn youtube_bot_and_rate_limit_are_not_access() {
        let cases = [
            (
                "dQw4w9WgXcQ: Sign in to confirm you're not a bot. Use --cookies-from-browser or --cookies for the authentication",
                "BOT",
            ),
            ("abc: Sign in to confirm you are not a bot", "BOT"),
            (
                "abc: This content isn't available, try again later. The current session has been rate-limited by YouTube for up to an hour",
                "429",
            ),
            (
                "abc: Video unavailable. YouTube is requiring a captcha challenge before playback",
                "VERIFICATION",
            ),
            (
                "abc: The uploader has not made this video available in your country. You might want to use a VPN or a proxy server to work around the geo restriction",
                "BLOCKED",
            ),
            (
                "abc: Sign in to confirm your age. This video may be inappropriate for some users. Use --cookies-from-browser or --cookies for the authentication",
                "ACCESS",
            ),
            (
                "abc: Private video. Sign in if you've been granted access",
                "ACCESS",
            ),
            (
                "abc: This video is available to this channel's members on level …",
                "ACCESS",
            ),
            (
                "abc: Join this channel to get access to members-only content",
                "ACCESS",
            ),
            (
                "abc: This video is age-restricted and requires authentication",
                "ACCESS",
            ),
            ("abc: Please sign in", "ACCESS"),
        ];
        for (message, want) in cases {
            let got = classify(Error::extractor("youtube", message));
            assert_eq!(got, want, "{message}");
            assert_eq!(classify_extractor(message), want, "{message}");
        }
    }
    #[test]
    fn protected_vimeo_player_is_not_a_downloadable_result() {
        let url = Url::parse("https://player.vimeo.com/video/123/config").unwrap();
        let body = br#"{"request":{"drm":{"cdms":{"example":{}}},"files":{"progressive":[]}}}"#;
        assert!(protected_vimeo_config(&url, body));
        assert!(!protected_vimeo_config(
            &Url::parse("https://example.org/video/123/config").unwrap(),
            body
        ));
        assert!(!protected_vimeo_config(
            &url,
            br#"{"request":{"drm":false}}"#
        ));
        assert!(!protected_vimeo_config(&url, br#"{"request":{"drm":true,"files":{"progressive":[{"url":"https://cdn.example/sample.mp4"}]}}}"#));
        let code = classify(Error::Network("PROTECTED".into()));
        assert_eq!(code, "PROTECTED");
        assert!(!crate::transfer::can_fallback(code));
    }
    #[test]
    fn only_the_public_vimeo_embed_page_may_use_the_system_tls_stack() {
        let get = |url: &str| vimeo_embed(&Request::get(url)).is_some();
        assert!(get("https://player.vimeo.com/video/124319825"));
        assert!(get("https://player.vimeo.com/video/160743502?h=abd0e13fb4"));
        for url in [
            "https://player.vimeo.com/video/124319825/config",
            "https://player.vimeo.com/video/",
            "https://player.vimeo.com/video/12a",
            "http://player.vimeo.com/video/1",
            "https://player.vimeo.com:8443/video/1",
            "https://vimeo.com/video/1",
            "https://player.vimeo.com.example.org/video/1",
            "https://vod-adaptive-ak.vimeocdn.com/video/1",
        ] {
            assert!(!get(url), "{url}");
        }
        let mut post = Request::get("https://player.vimeo.com/video/1");
        post.method = Method::Post;
        assert!(vimeo_embed(&post).is_none());
    }
    #[test]
    fn public_player_session_is_only_sent_to_the_first_party_manifest_host() {
        let jar = Arc::new(Jar::default());
        let referer = Url::parse("https://www.dailymotion.com/video/test").unwrap();
        jar.add_cookie_str(
            "v1st=anonymous; Domain=.dailymotion.com; Secure; Path=/",
            &referer,
        );
        let context = PageContext { jar, referer };
        let headers =
            context.headers(&Url::parse("https://cdndirector.dailymotion.com/main.m3u8").unwrap());
        let cookie = &headers[reqwest::header::COOKIE];
        assert!(cookie.is_sensitive());
        assert_eq!(cookie, "v1st=anonymous");
        assert_eq!(
            &headers[reqwest::header::REFERER],
            "https://www.dailymotion.com/"
        );
        assert_eq!(
            &headers[reqwest::header::ORIGIN],
            "https://www.dailymotion.com"
        );
        assert_eq!(headers.len(), 3);
        let edge = context.headers(&Url::parse("https://vod2.cf.dmcdn.net/seg.ts").unwrap());
        assert!(edge.contains_key(reqwest::header::REFERER));
        assert!(!edge.contains_key(reqwest::header::COOKIE));
        for url in [
            "https://cdndirector.dailymotion.com.example.org/",
            "https://api.zm.io.vn/",
            "http://cdndirector.dailymotion.com/",
        ] {
            assert!(context.headers(&Url::parse(url).unwrap()).is_empty());
        }
        let vimeo = PageContext {
            jar: Arc::new(Jar::default()),
            referer: Url::parse("https://vimeo.com/123").unwrap(),
        };
        let vimeo_headers =
            vimeo.headers(&Url::parse("https://vod-adaptive-ak.vimeocdn.com/master.m3u8").unwrap());
        assert_eq!(
            &vimeo_headers[reqwest::header::REFERER],
            "https://vimeo.com/"
        );
        assert_eq!(&vimeo_headers[reqwest::header::USER_AGENT], net::BROWSER_UA);
    }
    #[tokio::test]
    #[ignore = "Live native extraction with no ZM account"]
    async fn native_examples() {
        for sample in [YOUTUBE_EXAMPLE, TIKTOK_EXAMPLE] {
            let url = Url::parse(sample).unwrap();
            let media = resolve(&url, "Auto").await;
            match media {
                Err(e) => println!("{sample} • {e}"),
                Ok(set) => {
                    println!("{sample} • {} formats", set.formats.len());
                    for f in set.formats.iter().take(8) {
                        println!(
                            "{:?} {} {} {:?} {}",
                            f.kind,
                            f.extension,
                            f.height,
                            f.with_audio,
                            f.url.host_str().unwrap_or_default()
                        );
                    }
                }
            }
        }
        let search =
            Url::parse("https://www.youtube.com/results?search_query=blender+open+movie").unwrap();
        match listing(search).await {
            Ok(list) => println!("YouTube Search {} results", list.entries.len()),
            Err(e) => println!("YouTube Search {e}"),
        }
    }
}

#[cfg(test)]
mod live_dm_vimeo {
    use super::*;
    #[tokio::test]
    #[ignore = "live network"]
    async fn dailymotion_and_vimeo_resolve() {
        let dm = Url::parse("https://www.dailymotion.com/video/x9ccqau").unwrap();
        let set = resolve(&dm, "1080p").await.expect("dm");
        assert!(!set.formats.is_empty());
        assert!(set.formats.iter().any(|f| f.extension == "m3u8"));
        assert!(set.context.is_some());
        // Ladder tops out below 1080 on this title; height still set so Auto/1080p fall back.
        assert!(set.formats.iter().any(|f| f.height > 0));

        // Official Vimeo sample is DRM-only in the player config.
        let vm = Url::parse("https://vimeo.com/76979871").unwrap();
        assert_eq!(resolve(&vm, "1080p").await.err(), Some("PROTECTED"));
        // Cloudflare refuses rustls on this embed; the system stack reads it.
        #[cfg(target_os = "macos")]
        for page in [
            "https://vimeo.com/124319825",
            "https://vimeo.com/160743502/abd0e13fb4",
        ] {
            let set = resolve(&Url::parse(page).unwrap(), "720p")
                .await
                .expect(page);
            assert!(set.formats.iter().any(|f| f.extension == "m3u8"), "{page}");
            assert!(set.context.is_some());
        }
    }
}
