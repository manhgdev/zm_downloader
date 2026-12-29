//! JSON API: sessions, job lifecycle, file download and discovery.
use crate::clipboard;
use crate::jobs::{NewJob, Store, View};
use crate::reveal;
use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, Path, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::IpAddr, net::SocketAddr, sync::Arc};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use zm_core::{State as JobState, source::Route};
use zm_engine::{
    auth,
    discovery::{self, Source},
    integration::{Provider, config::Secret, formats::QUALITY},
    net::{self, Proxy},
    transfer::Control,
};

pub type Shared = Arc<Store>;

#[derive(Clone)]
pub struct Client {
    pub sid: String,
    pub ip: IpAddr,
}

fn err(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "code": code }))).into_response()
}

fn client_ip(store: &Store, addr: SocketAddr, h: &HeaderMap) -> IpAddr {
    if store.cfg.trust_proxy
        && let Some(ip) = h
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse().ok())
    {
        return ip;
    }
    addr.ip()
}

fn cookie(h: &HeaderMap, name: &str) -> Option<String> {
    h.get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
        .filter(|v| v.len() == 36 && v.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
}

/// Attaches the visitor session (cookie), enforces the CSRF header on writes
/// and marks API responses as uncacheable.
pub async fn session(
    State(store): State<Shared>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    let write = !matches!(req.method().as_str(), "GET" | "HEAD" | "OPTIONS");
    if write && req.headers().get("x-zm").is_none() {
        return err(StatusCode::FORBIDDEN, "CSRF");
    }
    let known = cookie(req.headers(), "zm_sid");
    // The app has exactly one user, so its library must not depend on a cookie.
    let sid = if store.cfg.local {
        "local".to_string()
    } else {
        known
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    };
    let https = store.cfg.trust_proxy
        && req
            .headers()
            .get("x-forwarded-proto")
            .is_some_and(|v| v == "https");
    let ip = client_ip(&store, addr, req.headers());
    req.extensions_mut().insert(Client {
        sid: sid.clone(),
        ip,
    });
    let mut res = next.run(req).await;
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if known.is_none() && !store.cfg.local {
        // Long-lived: the library belongs to this browser until the user deletes it.
        let c = format!(
            "zm_sid={sid}; Path=/; HttpOnly; SameSite=Lax; Max-Age=315360000{}",
            if https { "; Secure" } else { "" }
        );
        if let Ok(v) = HeaderValue::from_str(&c) {
            res.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    res
}

fn state_name(s: JobState) -> (&'static str, Option<&'static str>) {
    match s {
        JobState::Queued => ("queued", None),
        JobState::Running => ("running", None),
        JobState::Paused => ("paused", None),
        JobState::Done => ("done", None),
        JobState::Failed(c) => ("failed", Some(c)),
        JobState::Cancelled => ("cancelled", None),
    }
}

fn view(v: &View) -> Value {
    let (state, code) = state_name(v.job.state);
    let file = v.file.as_ref().and_then(|p| {
        Some(json!({
            "name": p.file_name()?.to_str()?,
            "ext": p.extension().and_then(|e| e.to_str()).unwrap_or(""),
            "size": std::fs::metadata(p).ok()?.len(),
        }))
    });
    json!({
        "id": v.job.id,
        "title": v.job.title,
        "source": v.job.source,
        "url": v.job.url.as_str(),
        "quality": v.job.quality,
        "route": v.job.route.to_string(),
        "state": state,
        "code": code,
        "bytes": v.job.bytes,
        "total": v.job.total,
        "speed": v.job.speed,
        "file": file,
        "thumb": v.thumb,
        "createdAt": v.created,
        "expiresAt": v.expires,
        "priority": v.priority,
        "queuePos": v.queue_pos,
    })
}

/// Total and free bytes of the volume holding `dir` (or its nearest existing parent).
fn disk(dir: &std::path::Path) -> Option<Value> {
    let at = dir.ancestors().find(|p| p.exists())?;
    Some(json!({
        "total": fs4::total_space(at).ok()?,
        "free": fs4::available_space(at).ok()?,
    }))
}

pub async fn health(State(store): State<Shared>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "provider": store.cfg.api_key.is_some(),
        "proxy": store.cfg.proxy.as_ref().map(Proxy::label),
        "ttl": store.cfg.ttl.map(|t| t.as_secs()),
        "app": store.cfg.local,
        "dir": store.cfg.local.then(|| store.cfg.data_dir.display().to_string()),
        "reveal": store.cfg.local && reveal::supported(),
        "clipboard": store.cfg.local && clipboard::supported(),
        "cookies": store.cfg.local,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "disk": disk(&store.cfg.data_dir),
        "maxBytes": store.cfg.max_bytes,
        "quota": store.cfg.max_total.map(|max| json!({ "used": store.used(), "max": max })),
        "update": store.cfg.update_url.is_some(),
        "limits": {
            "queue": store.cfg.per_ip_queue,
            "running": store.cfg.max_running,
            "hourly": store.cfg.per_ip_hourly,
        },
    }))
}

/// Compares the running version with the latest GitHub Release (or the
/// operator's custom feed in `ZM_UPDATE_URL`).
pub async fn update(State(store): State<Shared>) -> Response {
    let current = env!("CARGO_PKG_VERSION");
    let Some(feed) = store.cfg.update_url.as_deref() else {
        return Json(json!({ "configured": false, "current": current })).into_response();
    };
    let fetched = async {
        let url = url::Url::parse(feed).map_err(|_| "UPDATE_FEED")?;
        let res = zm_engine::net::get(&url, false)
            .await
            .map_err(|_| "UPDATE_FEED")?;
        let body = zm_engine::net::body(res, 64 * 1024)
            .await
            .map_err(|_| "UPDATE_FEED")?;
        serde_json::from_slice::<Value>(&body).map_err(|_| "UPDATE_FEED")
    }
    .await;
    match fetched {
        Ok(v) => {
            let (latest, page, notes) = release_info(&v);
            if latest.is_empty() {
                return err(StatusCode::BAD_GATEWAY, "UPDATE_FEED");
            }
            Json(json!({
                "configured": true,
                "current": current,
                "latest": latest,
                "newer": newer(latest, current),
                "url": page,
                "notes": notes.map(|n| n.trim().chars().take(400).collect::<String>()),
            }))
            .into_response()
        }
        Err(code) => err(StatusCode::BAD_GATEWAY, code),
    }
}

/// `(version, release page, notes)` from a GitHub Release (`tag_name`,
/// `html_url`, `body`) or a custom feed (`version`, `url`, `notes`).
fn release_info(v: &Value) -> (&str, Option<&str>, Option<&str>) {
    let github = v["tag_name"].is_string();
    let pick = |gh: &str, feed: &str| if github { &v[gh] } else { &v[feed] };
    let latest = pick("tag_name", "version")
        .as_str()
        .unwrap_or_default()
        .trim()
        .trim_start_matches('v');
    let page = pick("html_url", "url")
        .as_str()
        .filter(|u| u.starts_with("https://"));
    (latest, page, pick("body", "notes").as_str())
}

fn newer(latest: &str, current: &str) -> bool {
    let nums = |v: &str| -> Vec<u64> { v.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    nums(latest) > nums(current)
}

pub async fn list(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
) -> Json<Value> {
    store.backfill_titles(&c.sid);
    Json(json!({ "jobs": store.list(&c.sid).iter().map(view).collect::<Vec<_>>() }))
}

/// Optional per-request provider and proxy settings. Never stored on disk or
/// logged; keys and proxy credentials only live in memory until the transfer
/// ends.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Api {
    api_key: Option<String>,
    api_base: Option<String>,
    api_endpoint: Option<String>,
    api_header: Option<String>,
    proxy: Option<String>,
}

/// The visitor's ZM Autolink (or custom REST) settings; without a key of
/// their own the operator's `ZM_API_KEY` is used when set.
fn provider(store: &Store, api: &Api) -> Result<Option<Provider>, &'static str> {
    let given = api
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    let Some(key) = given.or_else(|| store.cfg.api_key.as_ref().map(|k| k.value())) else {
        return Ok(None);
    };
    let mut cfg = store.cfg.api.clone();
    if given.is_some() {
        let set = |v: &Option<String>, f: &mut String| {
            if let Some(v) = v.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                *f = v.to_string();
            }
        };
        set(&api.api_base, &mut cfg.base);
        set(&api.api_endpoint, &mut cfg.autolink);
        set(&api.api_header, &mut cfg.header);
    }
    Provider::new(cfg, Secret::new(key.to_string())).map(Some)
}

/// The visitor's proxy, or else the operator's.
fn proxy(store: &Store, api: &Api) -> Result<Option<Proxy>, &'static str> {
    match api
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        Some(p) => Proxy::parse(p, false).map(Some),
        None => Ok(store.cfg.proxy.clone()),
    }
}

fn route(name: &str) -> Route {
    match name.to_ascii_lowercase().as_str() {
        "native" => Route::Native,
        "direct" | "https" => Route::Direct,
        "autolink" => Route::Autolink,
        _ => Route::Auto,
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Create {
    #[serde(rename = "allowExternalFallback")]
    allow_external_fallback: bool,
    urls: Vec<String>,
    /// Titles the caller already knows (Discover results), one per entry of `urls` (by index);
    /// missing or empty entries are looked up by the server.
    titles: Vec<String>,
    export: Option<crate::collection_export::Export>,
    quality: String,
    route: String,
    #[serde(flatten)]
    api: Api,
}

pub async fn create(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Json(body): Json<Create>,
) -> Response {
    if body.urls.is_empty() || body.urls.len() > 20 {
        return err(StatusCode::BAD_REQUEST, "URL");
    }
    if body
        .export
        .as_ref()
        .is_some_and(|e| e.channel.len() > 1024 || e.template.len() > 512)
    {
        return err(StatusCode::BAD_REQUEST, "LIMIT");
    }
    let quality = QUALITY
        .iter()
        .find(|q| q.eq_ignore_ascii_case(&body.quality))
        .copied()
        .unwrap_or("Auto");
    let route = route(&body.route);
    let (provider, proxy) = match (provider(&store, &body.api), proxy(&store, &body.api)) {
        (Ok(p), Ok(x)) => (p, x),
        (Err(code), _) | (_, Err(code)) => return err(StatusCode::BAD_REQUEST, code),
    };
    let (mut jobs, mut errors) = (vec![], vec![]);
    for (n, raw) in body.urls.iter().enumerate() {
        let checked = input_url(raw).and_then(|u| {
            store.admit(&c.sid, c.ip, &u)?;
            Ok(u)
        });
        match checked {
            Ok(url) => jobs.push(view(
                &store.create_in_batch(
                    &c.sid,
                    c.ip,
                    NewJob {
                        export: body.export.as_ref().filter(|_| store.cfg.local).cloned(),
                        url: url.clone(),
                        quality,
                        route,
                        provider: if route.can_use_api(&url)
                            || (route == Route::Auto && body.allow_external_fallback)
                        {
                            provider.clone()
                        } else {
                            None
                        },
                        proxy: proxy.clone(),
                        title: body
                            .titles
                            .get(n)
                            .map(|t| t.trim().to_string())
                            .filter(|t| !t.is_empty()),
                    },
                ),
            )),
            Err(code) => errors.push(json!({ "url": raw, "code": code })),
        }
    }
    if !jobs.is_empty() {
        store.persist();
    }
    let status = if jobs.is_empty() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    (status, Json(json!({ "jobs": jobs, "errors": errors }))).into_response()
}

pub async fn act(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Path((id, action)): Path<(usize, String)>,
) -> Response {
    let ok = match action.as_str() {
        "pause" => store.control(&c.sid, id, Control::Pause),
        "resume" => store.control(&c.sid, id, Control::Play),
        "cancel" => store.control(&c.sid, id, Control::Cancel),
        "retry" => store.retry(&c.sid, id),
        "prioritize" => store.prioritize(&c.sid, id, true),
        "deprioritize" => store.prioritize(&c.sid, id, false),
        _ => return err(StatusCode::NOT_FOUND, "NOT_FOUND"),
    };
    match (ok, store.get(&c.sid, id)) {
        (_, None) => err(StatusCode::NOT_FOUND, "NOT_FOUND"),
        (false, _) => err(StatusCode::CONFLICT, "STATE"),
        (true, Some(v)) => Json(json!({ "job": view(&v) })).into_response(),
    }
}

pub async fn remove(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Path(id): Path<usize>,
) -> Response {
    if store.remove(&c.sid, id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        err(StatusCode::NOT_FOUND, "NOT_FOUND")
    }
}

/// Hands the finished file of the caller's job to the OS (app mode only). The path always comes from the
/// job, never from the request, and must lie inside the data directory.
fn on_file(store: &Store, c: &Client, id: usize, action: reveal::Action) -> Response {
    if !store.cfg.local {
        return err(StatusCode::FORBIDDEN, "LOCAL_ONLY");
    }
    let Some(v) = store.get(&c.sid, id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND");
    };
    let Some(path) = v.file.filter(|_| v.job.state == JobState::Done) else {
        return err(StatusCode::CONFLICT, "STATE");
    };
    let Some(real) = reveal::inside(&store.cfg.data_dir, &path) else {
        return err(StatusCode::GONE, "GONE");
    };
    launched(action, &reveal::shown(&path, real))
}

fn launched(action: reveal::Action, path: &std::path::Path) -> Response {
    match reveal::run(action, path) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err("UNSUPPORTED") => err(StatusCode::NOT_IMPLEMENTED, "UNSUPPORTED"),
        Err(code) => err(StatusCode::INTERNAL_SERVER_ERROR, code),
    }
}

/// Shows a finished file in the system file manager.
pub async fn reveal(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Path(id): Path<usize>,
) -> Response {
    on_file(&store, &c, id, reveal::Action::Reveal)
}

/// Opens a finished file with the default player.
pub async fn open(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Path(id): Path<usize>,
) -> Response {
    on_file(&store, &c, id, reveal::Action::Open)
}

/// Opens the download folder itself.
pub async fn reveal_dir(State(store): State<Shared>) -> Response {
    if !store.cfg.local {
        return err(StatusCode::FORBIDDEN, "LOCAL_ONLY");
    }
    let dir = &store.cfg.data_dir;
    if std::fs::create_dir_all(dir).is_err() {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "IO");
    }
    let Ok(real) = dir.canonicalize() else {
        return err(StatusCode::GONE, "GONE");
    };
    launched(reveal::Action::Folder, &reveal::shown(dir, real))
}

/// Reads the OS clipboard (app mode). Avoids WebKit's second "Paste" prompt on the Dán button.
pub async fn clipboard(State(store): State<Shared>) -> Response {
    if !store.cfg.local {
        return err(StatusCode::FORBIDDEN, "LOCAL_ONLY");
    }
    match tokio::task::spawn_blocking(clipboard::read_text).await {
        Ok(Ok(text)) => Json(json!({ "text": text })).into_response(),
        Ok(Err("UNSUPPORTED")) => err(StatusCode::NOT_IMPLEMENTED, "UNSUPPORTED"),
        Ok(Err("CLIPBOARD_LIMIT")) => err(StatusCode::PAYLOAD_TOO_LARGE, "CLIPBOARD_LIMIT"),
        Ok(Err(code)) => err(StatusCode::INTERNAL_SERVER_ERROR, code),
        Err(_) => err(StatusCode::INTERNAL_SERVER_ERROR, "CLIPBOARD"),
    }
}

fn mime(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "m4a" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "ogg" | "opus" => "audio/ogg",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// What a `Range` request header asks for, given the file length.
#[derive(Debug, PartialEq)]
enum Span {
    /// No usable header (absent, malformed or several ranges): send the whole file.
    Whole,
    /// First and last byte, both inclusive.
    Part(u64, u64),
    /// Starts past the end: answer 416.
    Unsatisfiable,
}

/// Parses `bytes=a-b`, `bytes=a-` and `bytes=-n` (one range; anything else is ignored, as RFC 9110 allows).
fn span(header: Option<&str>, len: u64) -> Span {
    let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return Span::Whole;
    };
    let Some((a, b)) = spec.trim().split_once('-').filter(|_| !spec.contains(',')) else {
        return Span::Whole;
    };
    let (a, b) = (a.trim(), b.trim());
    let range = match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(start), Ok(end)) if start <= end => Some((start, end.min(len.saturating_sub(1)))),
        (Ok(start), Err(_)) if b.is_empty() => Some((start, len.saturating_sub(1))),
        (Err(_), Ok(n)) if a.is_empty() && n > 0 => {
            Some((len.saturating_sub(n), len.saturating_sub(1)))
        }
        _ => return Span::Whole,
    };
    match range {
        Some((start, end)) if len > 0 && start < len => Span::Part(start, end),
        _ => Span::Unsatisfiable,
    }
}

/// Codec information for an owned finished file, used by the mobile player.
pub async fn probe(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Path(id): Path<usize>,
) -> Response {
    let Some(v) = store.get(&c.sid, id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND");
    };
    let Some(path) = v.file.filter(|_| v.job.state == JobState::Done) else {
        return err(StatusCode::CONFLICT, "STATE");
    };
    match zm_engine::tracks::codecs(&path).await {
        Ok(codecs) => Json(json!({ "codecs": codecs })).into_response(),
        Err(code) => err(StatusCode::UNPROCESSABLE_ENTITY, code),
    }
}

/// Streams a finished file. `?inline=1` lets the browser play it in place; `Range` requests make seeking work.
pub async fn file(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Path(id): Path<usize>,
    headers: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let Some(v) = store.get(&c.sid, id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND");
    };
    let Some(path) = v.file.filter(|_| v.job.state == JobState::Done) else {
        return err(StatusCode::CONFLICT, "STATE");
    };
    let Ok(mut f) = tokio::fs::File::open(&path).await else {
        return err(StatusCode::GONE, "GONE");
    };
    let len = f.metadata().await.map(|m| m.len()).unwrap_or(0);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let inline = q.contains_key("inline");
    let disp = format!(
        "{}; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        utf8_percent_encode(name, NON_ALPHANUMERIC)
    );
    let range = span(
        headers.get(header::RANGE).and_then(|v| v.to_str().ok()),
        len,
    );
    let (status, start, size) = match range {
        Span::Whole => (StatusCode::OK, 0, len),
        Span::Part(a, b) => (StatusCode::PARTIAL_CONTENT, a, b - a + 1),
        Span::Unsatisfiable => {
            let mut res = err(StatusCode::RANGE_NOT_SATISFIABLE, "RANGE");
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{len}")) {
                res.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            return res;
        }
    };
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return err(StatusCode::GONE, "GONE");
    }
    let mut res = Response::new(Body::from_stream(ReaderStream::new(f.take(size))));
    *res.status_mut() = status;
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime(ext)));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if status == StatusCode::PARTIAL_CONTENT
        && let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{}/{len}", start + size - 1))
    {
        h.insert(header::CONTENT_RANGE, v);
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    if let Ok(v) = HeaderValue::from_str(&disp) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    res
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Discover {
    source: String,
    q: String,
    offset: usize,
    route: String,
    /// "All" mode paging: the next offset of each source that still has more results.
    #[serde(default)]
    cursors: Option<std::collections::HashMap<String, usize>>,
    #[serde(flatten)]
    api: Api,
}

fn source(name: &str) -> Option<Source> {
    Some(match name {
        "All" => Source::All,
        "YouTube" => Source::YouTube,
        "TikTok" => Source::TikTok,
        "Bilibili" => Source::Bilibili,
        "Douyin" => Source::Douyin,
        "Vimeo" => Source::Vimeo,
        "Dailymotion" => Source::Dailymotion,
        "SoundCloud" => Source::SoundCloud,
        "PeerTube" => Source::PeerTube,
        "Mixcloud" => Source::Mixcloud,
        "Audius" => Source::Audius,
        "Internet Archive" => Source::Archive,
        "Wikimedia" => Source::Commons,
        "NASA" => Source::Nasa,
        // Every other known platform is addressed by name; those without a public keyword search
        // answer `DIRECT_LINK` and are used by pasting a post link.
        other => Source::Post(
            zm_core::source::SOCIAL
                .iter()
                .map(|(name, _)| *name)
                .find(|n| *n == other)?,
        ),
    })
}

fn hit(h: &discovery::Hit) -> Value {
    json!({
        "source": h.source.name(),
        "title": h.title,
        "author": h.author,
        "url": h.page.as_ref().unwrap_or(&h.url).as_str(),
        "thumb": h.thumbnail.as_ref().map(|u| u.as_str()),
        "duration": h.duration,
        "views": h.views,
        "likes": h.likes,
        "size": h.size,
        "date": h.date,
        "license": h.license,
        "restricted": h.restricted,
    })
}

#[derive(Deserialize)]
pub struct Analyze {
    url: String,
    #[serde(flatten)]
    api: Api,
}

fn input_url(text: &str) -> Result<url::Url, &'static str> {
    let text = text.trim();
    let url = if text.contains("://") {
        zm_core::parse(text)?
    } else {
        zm_core::parse(&format!("https://{}", text.trim_start_matches("//")))?
    };
    net::validate_input(&url)?;
    Ok(url)
}

/// Native formats may carry account cookies or expiring CDN signatures.
/// Return the original page for native downloads and re-resolve it in the worker.
async fn inspect(store: &Store, api: &Api, raw: &str) -> Response {
    let url = match input_url(raw) {
        Ok(u) => u,
        Err(e) => return err(StatusCode::UNPROCESSABLE_ENTITY, e),
    };
    let proxy = match proxy(store, api) {
        Ok(p) => p,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    let work = async {
        let mut secure = url.clone();
        secure.set_scheme("https").map_err(|_| "URL")?;
        if zm_engine::native::recognized(&secure) || zm_engine::archive::item_id(&secure).is_some()
        {
            let native = async {
                if zm_engine::archive::item_id(&secure).is_some() {
                    zm_engine::archive::resolve(&secure).await
                } else {
                    zm_engine::native::resolve(&secure, "Auto").await
                }
            };
            match auth::with_auth(store.auth_cookies(), native).await {
                Ok(set) => {
                    let mut formats = Vec::new();
                    let mut qualities = Vec::new();
                    for f in &set.formats {
                        if !f.extension.is_empty() && !formats.contains(&f.extension) {
                            formats.push(f.extension.clone());
                        }
                        if !f.quality.is_empty() && !qualities.contains(&f.quality) {
                            qualities.push(f.quality.clone());
                        }
                    }
                    return Ok(vec![zm_engine::webpage::item(
                        &secure,
                        &set.title,
                        set.thumbnail.as_ref().map(url::Url::as_str),
                        &formats.join(", "),
                        &qualities.join(", "),
                    )]);
                }
                Err(e)
                    if !matches!(
                        e,
                        "EXTRACT" | "NO_MEDIA" | "FORMAT" | "PLAYER" | "NO_SOURCE"
                    ) =>
                {
                    return Err(e);
                }
                _ => {}
            }
        }
        let result = zm_engine::webpage::analyze(&secure).await;
        if url.scheme() == "http" && matches!(result, Err("CONNECT" | "NET" | "TIMEOUT" | "404")) {
            zm_engine::webpage::analyze(&url).await
        } else {
            result
        }
    };
    match tokio::time::timeout(
        std::time::Duration::from_secs(50),
        net::with_proxy(proxy, work),
    )
    .await
    {
        Ok(Ok(items)) => Json(json!({"items":items,"errors":[],"next":null})).into_response(),
        Ok(Err(e)) => err(StatusCode::UNPROCESSABLE_ENTITY, e),
        Err(_) => err(StatusCode::GATEWAY_TIMEOUT, "TIMEOUT"),
    }
}

pub async fn analyze(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Json(body): Json<Analyze>,
) -> Response {
    if let Err(code) = store.admit_search(c.ip) {
        return err(StatusCode::TOO_MANY_REQUESTS, code);
    }
    inspect(&store, &body.api, &body.url).await
}

#[derive(Deserialize)]
pub struct Collection {
    url: String,
    limit: usize,
    #[serde(flatten)]
    api: Api,
}

pub async fn collection(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Json(body): Json<Collection>,
) -> Response {
    if let Err(code) = store.admit_search(c.ip) {
        return err(StatusCode::TOO_MANY_REQUESTS, code);
    }
    let url = match input_url(&body.url) {
        Ok(u) => u,
        Err(code) => return err(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    let proxy = match proxy(&store, &body.api) {
        Ok(p) => p,
        Err(code) => return err(StatusCode::BAD_REQUEST, code),
    };
    let scan = discovery::collection(url, body.limit);
    let work = net::with_proxy(proxy, auth::with_auth(store.auth_cookies(), scan));
    match tokio::time::timeout(std::time::Duration::from_secs(50), work).await {
        Ok(Ok((title, hits))) => Json(json!({
            "title": title, "items": hits.iter().map(hit).collect::<Vec<_>>(), "partial": true
        }))
        .into_response(),
        Ok(Err(code)) => err(StatusCode::UNPROCESSABLE_ENTITY, code),
        Err(_) => err(StatusCode::GATEWAY_TIMEOUT, "TIMEOUT"),
    }
}

pub async fn discover(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Json(body): Json<Discover>,
) -> Response {
    if let Err(code) = store.admit_search(c.ip) {
        return err(StatusCode::TOO_MANY_REQUESTS, code);
    }
    let mut query = body.q.trim().to_string();
    if query.contains("://")
        || (!query.contains(char::is_whitespace)
            && query
                .split('/')
                .next()
                .is_some_and(|h| h.contains('.') && !h.ends_with('.')))
    {
        let url = match input_url(&query) {
            Ok(url) => url,
            Err(code) => return err(StatusCode::UNPROCESSABLE_ENTITY, code),
        };
        if zm_core::source::platform(&url).is_none() {
            return inspect(&store, &body.api, &query).await;
        }
        let mut secure = url;
        if secure.set_scheme("https").is_err() {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "URL");
        }
        query = secure.to_string();
    }
    let Some(chosen) = source(&body.source) else {
        return err(StatusCode::BAD_REQUEST, "NO_SOURCE");
    };
    // A pasted post link decides the source, so a link works from any platform.
    let link = match discovery::post_source(&query) {
        Ok(link) => link,
        Err(code) => return err(StatusCode::UNPROCESSABLE_ENTITY, code),
    };
    if link.is_none() && (query.is_empty() || query.chars().count() > 180) {
        return err(StatusCode::BAD_REQUEST, "KEYWORD");
    }
    let (provider, proxy) = match (provider(&store, &body.api), proxy(&store, &body.api)) {
        (Ok(p), Ok(x)) => (p, x),
        (Err(code), _) | (_, Err(code)) => return err(StatusCode::BAD_REQUEST, code),
    };
    let route = route(&body.route);
    let max_offset = if chosen == Source::Post("Telegram") {
        discovery::TELEGRAM_SEARCH_MAX_CURSOR
    } else {
        10_000
    };
    let offset = body.offset.min(max_offset);
    let sources: Vec<Source> = match (link, chosen) {
        (Some(link), _) => vec![link],
        (None, Source::All) => {
            let mut all = vec![
                Source::YouTube,
                Source::Bilibili,
                Source::Post("Huangguo"),
                Source::Post("Hongguo"),
                Source::Dailymotion,
                Source::SoundCloud,
                Source::Commons,
                Source::Nasa,
                Source::Vimeo,
                Source::Post("Twitch"),
                Source::Post("Pinterest"),
                Source::Post("Threads"),
                Source::Post("Bluesky"),
                Source::Post("Bandcamp"),
                Source::Post("Tencent Video"),
                Source::Post("iQIYI"),
                Source::Post("Youku"),
                Source::Post("TED"),
                Source::PeerTube,
                Source::Archive,
                Source::Mixcloud,
                Source::Audius,
            ];
            if provider.is_some() {
                all.insert(1, Source::TikTok);
            }
            // Next pages fan out only to the sources that still reported more results.
            if let Some(c) = &body.cursors {
                all.retain(|s| c.contains_key(s.name()));
            }
            all
        }
        (None, one) => vec![one],
    };
    let all_mode = link.is_none() && chosen == Source::All;
    let single = !all_mode;
    let cursors_in = body.cursors.clone().unwrap_or_default();
    let results = auth::with_auth(
        store.auth_cookies(),
        net::with_proxy(
            proxy,
            futures_util::future::join_all(sources.iter().map(|&s| {
                let key = if s.supports_fallback() && route != Route::Native {
                    provider.clone()
                } else {
                    None
                };
                let q = query.clone();
                let at = if single {
                    offset
                } else {
                    cursors_in.get(s.name()).copied().unwrap_or(0).min(10_000)
                };
                async move {
                    if s.supports_fallback() && route == Route::Autolink && key.is_none() {
                        return Err("API_KEY");
                    }
                    discovery::fetch(s, key, q, at, route).await
                }
            })),
        ),
    )
    .await;
    let (mut pages, mut errors) = (vec![], vec![]);
    let mut cursors = serde_json::Map::new();
    for (s, r) in sources.iter().zip(results) {
        match r {
            Ok(page) => {
                if let (true, Some(n)) = (all_mode, page.next) {
                    cursors.insert(s.name().to_string(), json!(n));
                }
                pages.push(page);
            }
            Err(code) => errors.push((s.name(), code)),
        }
    }
    if pages.iter().all(|p| p.items.is_empty()) && !errors.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, errors[0].1);
    }
    let next = if single {
        pages.first().and_then(|p| p.next)
    } else {
        None
    };
    // Interleave sources so the first screen mixes platforms.
    let mut items = vec![];
    let longest = pages.iter().map(|p| p.items.len()).max().unwrap_or(0);
    for i in 0..longest {
        items.extend(pages.iter().filter_map(|p| p.items.get(i)).map(hit));
    }
    let errors: Vec<_> = errors
        .iter()
        .map(|(s, code)| json!({ "source": s, "code": code }))
        .collect();
    let next = if all_mode && !cursors.is_empty() {
        Some(1)
    } else {
        next
    };
    Json(json!({ "items": items, "next": next, "cursors": cursors, "errors": errors }))
        .into_response()
}

/// Fetches the caller's public IP through the proxy to prove it works and
/// show the address websites will see.
pub async fn proxy_test(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Json(api): Json<Api>,
) -> Response {
    if let Err(code) = store.admit_search(c.ip) {
        return err(StatusCode::TOO_MANY_REQUESTS, code);
    }
    let proxy = match proxy(&store, &api) {
        Ok(Some(p)) => p,
        Ok(None) => return err(StatusCode::BAD_REQUEST, "PROXY"),
        Err(code) => return err(StatusCode::BAD_REQUEST, code),
    };
    let Ok(url) = zm_core::parse("https://api.ipify.org") else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "URL");
    };
    let started = std::time::Instant::now();
    let result = net::with_proxy(Some(proxy), async {
        let response = net::get(&url, false).await?;
        net::status(response.status().as_u16())?;
        net::body(response, 64).await
    })
    .await;
    match result {
        Ok(body) => {
            let ip = String::from_utf8_lossy(&body)
                .trim()
                .parse::<IpAddr>()
                .ok()
                .map(|ip| ip.to_string());
            Json(json!({ "ok": true, "ms": started.elapsed().as_millis() as u64, "ip": ip }))
                .into_response()
        }
        Err(code) => err(StatusCode::UNPROCESSABLE_ENTITY, code),
    }
}

/// Lists imported platform cookies (domains and counts only — never values).
pub async fn cookies_list(State(store): State<Shared>) -> Response {
    match store.cookie_statuses() {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(code) => err(StatusCode::FORBIDDEN, code),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieImport {
    domain: String,
    /// Netscape `cookies.txt` text, or a browser `Cookie` header (`a=1; b=2`).
    text: String,
    /// When true, `text` is treated as a Cookie header for `domain`.
    #[serde(default)]
    header: bool,
}

/// Imports cookies for one domain (local/app mode only). Values stay on disk.
pub async fn cookies_put(State(store): State<Shared>, Json(body): Json<CookieImport>) -> Response {
    if body.text.len() > 512 * 1024 {
        return err(StatusCode::BAD_REQUEST, "COOKIE_LIMIT");
    }
    let parsed = if body.header {
        auth::parse_header(&body.domain, &body.text)
    } else if body.text.contains('\t') || body.text.contains("Netscape") {
        auth::parse_netscape(&body.text)
    } else {
        auth::parse_header(&body.domain, &body.text)
    };
    let cookies = match parsed {
        Ok(c) => c,
        Err(code) => return err(StatusCode::BAD_REQUEST, code),
    };
    let domain = body.domain.trim().to_owned();
    match store.set_cookies(&domain, cookies) {
        Ok(()) => match store.cookie_statuses() {
            Ok(items) => Json(json!({ "ok": true, "items": items })).into_response(),
            Err(code) => err(StatusCode::FORBIDDEN, code),
        },
        Err(code) => err(
            if code == "LOCAL_ONLY" {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            },
            code,
        ),
    }
}

/// Clears cookies for one domain, or every domain when `domain` is omitted.
pub async fn cookies_delete(State(store): State<Shared>, body: Option<Json<Value>>) -> Response {
    let domain = body
        .as_ref()
        .and_then(|Json(v)| v["domain"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match store.clear_cookies(domain) {
        Ok(()) => match store.cookie_statuses() {
            Ok(items) => Json(json!({ "ok": true, "items": items })).into_response(),
            Err(code) => err(StatusCode::FORBIDDEN, code),
        },
        Err(code) => err(
            if code == "LOCAL_ONLY" {
                StatusCode::FORBIDDEN
            } else if code == "NOT_FOUND" {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            },
            code,
        ),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieProbe {
    domain: String,
}

/// GETs a public authenticated-ish URL with the stored cookies (local only).
/// Reports HTTP status only — never echoes cookie values.
pub async fn cookies_test(State(store): State<Shared>, Json(body): Json<CookieProbe>) -> Response {
    if store.auth_cookies().is_none() {
        return err(StatusCode::FORBIDDEN, "LOCAL_ONLY");
    }
    let Some(url) = auth::probe_url(&body.domain) else {
        return err(StatusCode::BAD_REQUEST, "COOKIE_DOMAIN");
    };
    let started = std::time::Instant::now();
    let result = auth::with_auth(store.auth_cookies(), async {
        let response = net::get(&url, false).await?;
        Ok::<_, &'static str>(response.status().as_u16())
    })
    .await;
    match result {
        Ok(status) => Json(json!({
            "ok": (200..400).contains(&status),
            "status": status,
            "ms": started.elapsed().as_millis() as u64,
            "url": url.host_str(),
        }))
        .into_response(),
        Err(code) => err(StatusCode::UNPROCESSABLE_ENTITY, code),
    }
}

/// Resolves a well-known public sample through the provider (and the proxy,
/// when one is set) to prove that the URL, endpoint and key work.
pub async fn provider_test(
    State(store): State<Shared>,
    axum::Extension(c): axum::Extension<Client>,
    Json(api): Json<Api>,
) -> Response {
    if let Err(code) = store.admit_search(c.ip) {
        return err(StatusCode::TOO_MANY_REQUESTS, code);
    }
    let (p, proxy) = match (provider(&store, &api), proxy(&store, &api)) {
        (Ok(Some(p)), Ok(x)) => (p, x),
        (Ok(None), _) => return err(StatusCode::BAD_REQUEST, "API_KEY"),
        (Err(code), _) | (_, Err(code)) => return err(StatusCode::BAD_REQUEST, code),
    };
    let Ok(sample) = zm_core::parse(zm_engine::integration::config::YOUTUBE_EXAMPLE) else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "URL");
    };
    let started = std::time::Instant::now();
    match net::with_proxy(proxy, p.resolve(&sample)).await {
        Ok(m) => Json(json!({
            "ok": true,
            "ms": started.elapsed().as_millis() as u64,
            "formats": m.formats.len(),
        }))
        .into_response(),
        Err(code) => err(
            StatusCode::UNPROCESSABLE_ENTITY,
            if code == "401" { "API_401" } else { code },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{Span, newer, release_info, span};
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn byte_ranges_follow_rfc_9110() {
        assert_eq!(span(None, 100), Span::Whole);
        assert_eq!(span(Some("items=0-5"), 100), Span::Whole);
        assert_eq!(span(Some("bytes=0-9"), 100), Span::Part(0, 9));
        assert_eq!(span(Some("bytes=90-"), 100), Span::Part(90, 99));
        assert_eq!(span(Some("bytes=-10"), 100), Span::Part(90, 99));
        assert_eq!(span(Some("bytes=-500"), 100), Span::Part(0, 99));
        assert_eq!(span(Some("bytes=50-5000"), 100), Span::Part(50, 99));
        assert_eq!(span(Some("bytes=100-"), 100), Span::Unsatisfiable);
        assert_eq!(span(Some("bytes=0-0"), 0), Span::Unsatisfiable);
        // malformed, reversed or multi-range headers are ignored: the whole file is sent
        assert_eq!(span(Some("bytes=9-3"), 100), Span::Whole);
        assert_eq!(span(Some("bytes=a-b"), 100), Span::Whole);
        assert_eq!(span(Some("bytes=0-1,5-6"), 100), Span::Whole);
        assert_eq!(span(Some("bytes=-"), 100), Span::Whole);
    }

    /// One raw HTTP/1.1 request; returns the status line + headers (lower-cased) and the body.
    async fn get(addr: std::net::SocketAddr, path: &str, extra: &str) -> (String, Vec<u8>) {
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n{extra}\r\n");
        s.write_all(req.as_bytes()).await.unwrap();
        let mut raw = vec![];
        s.read_to_end(&mut raw).await.unwrap();
        let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (
            String::from_utf8_lossy(&raw[..at]).to_ascii_lowercase(),
            raw[at + 4..].to_vec(),
        )
    }

    #[tokio::test]
    async fn the_file_endpoint_serves_ranges_for_playback() {
        let dir = std::env::temp_dir().join(format!("zm-test-range-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("7").join("1");
        std::fs::create_dir_all(&folder).unwrap();
        let bytes: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        std::fs::write(folder.join("ZM-clip-Audio-0123456789.m4a"), &bytes).unwrap();
        let cfg = crate::config::Config::local(std::path::PathBuf::from("."), dir.clone());
        let router = crate::router(cfg);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(crate::serve_on(listener, router, std::future::pending()));

        let (head, body) = get(addr, "/api/jobs/7/file?inline=1", "").await;
        assert!(head.starts_with("http/1.1 200"), "{head}");
        assert!(head.contains("content-type: audio/mp4"), "{head}");
        assert!(head.contains("accept-ranges: bytes"), "{head}");
        assert!(head.contains("content-disposition: inline;"), "{head}");
        assert_eq!(body, bytes);

        let (head, body) = get(addr, "/api/jobs/7/file", "").await;
        assert!(head.contains("content-disposition: attachment;"), "{head}");
        assert_eq!(body.len(), 1000);

        let (head, body) = get(
            addr,
            "/api/jobs/7/file?inline=1",
            "Range: bytes=100-199\r\n",
        )
        .await;
        assert!(head.starts_with("http/1.1 206"), "{head}");
        assert!(head.contains("content-range: bytes 100-199/1000"), "{head}");
        assert!(head.contains("content-length: 100"), "{head}");
        assert_eq!(body, bytes[100..200]);

        let (head, body) = get(addr, "/api/jobs/7/file?inline=1", "Range: bytes=-24\r\n").await;
        assert!(head.contains("content-range: bytes 976-999/1000"), "{head}");
        assert_eq!(body, bytes[976..]);

        let (head, _) = get(addr, "/api/jobs/7/file?inline=1", "Range: bytes=1000-\r\n").await;
        assert!(head.starts_with("http/1.1 416"), "{head}");
        assert!(head.contains("content-range: bytes */1000"), "{head}");

        let (head, _) = get(addr, "/api/jobs/8/file", "").await;
        assert!(head.starts_with("http/1.1 404"), "{head}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    async fn post(addr: std::net::SocketAddr, path: &str, csrf: bool) -> (String, String) {
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        let x = if csrf { "X-ZM: 1\r\n" } else { "" };
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\nContent-Length: 0\r\n{x}\r\n"
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut raw = vec![];
        s.read_to_end(&mut raw).await.unwrap();
        let text = String::from_utf8_lossy(&raw).to_string();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head.to_ascii_lowercase(), body.to_string())
    }

    async fn serve(local: bool, tag: &str) -> (std::net::SocketAddr, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("zm-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = crate::config::Config::local(std::path::PathBuf::from("."), dir.clone());
        cfg.local = local;
        let router = crate::router(cfg);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(crate::serve_on(listener, router, std::future::pending()));
        (addr, dir)
    }

    async fn post_json(addr: std::net::SocketAddr, path: &str, json: &str) -> (String, String) {
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-ZM: 1\r\n\r\n{json}",
            json.len()
        );
        s.write_all(req.as_bytes()).await.unwrap();
        let mut raw = vec![];
        s.read_to_end(&mut raw).await.unwrap();
        let text = String::from_utf8_lossy(&raw).to_string();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head.to_ascii_lowercase(), body.to_string())
    }

    #[tokio::test]
    async fn reveal_is_refused_outside_app_mode() {
        let (addr, dir) = serve(false, "reveal-web").await;
        for path in ["/api/jobs/1/reveal", "/api/jobs/1/open", "/api/reveal-dir"] {
            let (head, body) = post(addr, path, true).await;
            assert!(head.starts_with("http/1.1 403"), "{path}: {head}");
            assert!(body.contains("LOCAL_ONLY"), "{path}: {body}");
        }
        let (head, body) = get(addr, "/api/cookies", "").await;
        assert!(head.starts_with("http/1.1 403"), "{head}");
        assert!(
            String::from_utf8_lossy(&body).contains("LOCAL_ONLY"),
            "{:?}",
            String::from_utf8_lossy(&body)
        );
        for (path, json) in [
            (
                "/api/cookies",
                r#"{"domain":"youtube.com","text":"SID=x","header":true}"#,
            ),
            ("/api/cookies/clear", "{}"),
            ("/api/cookies/test", r#"{"domain":"youtube.com"}"#),
        ] {
            let (head, body) = post_json(addr, path, json).await;
            assert!(head.starts_with("http/1.1 403"), "{path}: {head}");
            assert!(body.contains("LOCAL_ONLY"), "{path}: {body}");
        }
        let (head, body) = get(addr, "/api/health", "").await;
        assert!(head.starts_with("http/1.1 200"), "{head}");
        let health: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let (head, body) = get(addr, "/api/clipboard", "").await;
        assert!(head.starts_with("http/1.1 403"), "{head}");
        assert!(
            String::from_utf8_lossy(&body).contains("LOCAL_ONLY"),
            "{:?}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(
            (
                health["app"].clone(),
                health["reveal"].clone(),
                health["clipboard"].clone(),
                health["cookies"].clone()
            ),
            (false.into(), false.into(), false.into(), false.into())
        );
        assert!(health["dir"].is_null());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn local_mode_imports_cookies_without_echoing_secrets() {
        let (addr, dir) = serve(true, "cookies-app").await;
        let (head, body) = get(addr, "/api/health", "").await;
        assert!(head.starts_with("http/1.1 200"), "{head}");
        let health: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(health["cookies"], true);
        assert_eq!(health["clipboard"], crate::clipboard::supported());
        let (head, body) = get(addr, "/api/clipboard", "").await;
        assert!(head.starts_with("http/1.1 200"), "{head}");
        let clip: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(clip["text"].is_string(), "{clip}");

        let (head, body) = post_json(
            addr,
            "/api/cookies",
            r#"{"domain":"youtube.com","text":"SID=super-secret; HSID=also-secret","header":true}"#,
        )
        .await;
        assert!(head.starts_with("http/1.1 200"), "{head} {body}");
        assert!(body.contains("youtube.com"), "{body}");
        assert!(!body.contains("super-secret"), "{body}");
        assert!(!body.contains("also-secret"), "{body}");

        let (head, body) = get(addr, "/api/cookies", "").await;
        assert!(head.starts_with("http/1.1 200"), "{head}");
        let list: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(list["items"][0]["domain"], "youtube.com");
        assert_eq!(list["items"][0]["count"], 2);
        assert!(
            list["items"][0]["platforms"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p == "YouTube")
        );

        let (head, body) =
            post_json(addr, "/api/cookies/clear", r#"{"domain":"youtube.com"}"#).await;
        assert!(head.starts_with("http/1.1 200"), "{head} {body}");
        let (head, body) = get(addr, "/api/cookies", "").await;
        assert!(head.starts_with("http/1.1 200"), "{head}");
        let list: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(list["items"].as_array().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn reveal_needs_csrf_and_a_finished_job_in_app_mode() {
        let (addr, dir) = serve(true, "reveal-app").await;
        let (head, _) = post(addr, "/api/jobs/1/reveal", false).await;
        assert!(head.starts_with("http/1.1 403"), "{head}");
        // no such job: nothing is launched, whatever the id
        let (head, body) = post(addr, "/api/jobs/99/reveal", true).await;
        assert!(head.starts_with("http/1.1 404"), "{head}");
        assert!(body.contains("NOT_FOUND"), "{body}");
        let (head, _) = post(addr, "/api/jobs/99/open", true).await;
        assert!(head.starts_with("http/1.1 404"), "{head}");
        let (head, body) = get(addr, "/api/health", "").await;
        assert!(head.starts_with("http/1.1 200"), "{head}");
        let health: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(health["app"], true);
        assert_eq!(health["reveal"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(newer("0.10.0", "0.9.3"));
        assert!(newer("1.0", "0.2.0"));
        assert!(!newer("0.2.0", "0.2.0"));
        assert!(!newer("", "0.2.0"));
    }

    #[test]
    fn reads_github_release_and_custom_feed() {
        let gh = json!({
            "tag_name": "v0.3.1",
            "url": "https://api.github.com/repos/manhgdev/zm_downloader/releases/1",
            "html_url": "https://github.com/manhgdev/zm_downloader/releases/tag/v0.3.1",
            "body": "Fixes",
        });
        assert_eq!(
            release_info(&gh),
            (
                "0.3.1",
                Some("https://github.com/manhgdev/zm_downloader/releases/tag/v0.3.1"),
                Some("Fixes")
            )
        );
        let feed = json!({ "version": "v1.0.0", "url": "https://example.com/dl", "notes": "N" });
        assert_eq!(
            release_info(&feed),
            ("1.0.0", Some("https://example.com/dl"), Some("N"))
        );
    }
}
