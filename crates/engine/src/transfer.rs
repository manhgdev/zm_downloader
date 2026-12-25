use crate::{
    fast,
    integration::{
        Provider,
        formats::{Kind, MediaSet},
    },
    net,
};
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::time::Duration;
use tokio::{io::AsyncWriteExt, sync::watch};
use zm_core::{Job, source::Route};
/// Extra attempts after a signed CDN URL is refused (401/403) or a prepared
/// extract expires. Each attempt re-resolves formats from the page URL — the
/// same effect as the user hitting Retry. Permanent denials like `ACCESS` are
/// not retried.
const STALE_MEDIA_RETRIES: u32 = 2;
pub type Outcome = Result<PathBuf, &'static str>;
pub type Meter = (u64, Option<u64>);
pub const MAX: u64 = 8 * 1024 * 1024 * 1024;
pub fn folder() -> Option<PathBuf> {
    dirs::download_dir().map(|p| p.join("ZM"))
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Play,
    Pause,
    Cancel,
}
#[cfg(test)]
pub async fn run(
    job: Job,
    provider: Option<Provider>,
    prepared: Option<crate::integration::Checked>,
    destination: Option<PathBuf>,
    tx: watch::Sender<Meter>,
    control: watch::Receiver<Control>,
) -> Outcome {
    run_with_thumb(job, provider, prepared, destination, tx, control)
        .await
        .0
}
pub async fn run_with_thumb(
    job: Job,
    provider: Option<Provider>,
    prepared: Option<crate::integration::Checked>,
    destination: Option<PathBuf>,
    tx: watch::Sender<Meter>,
    control: watch::Receiver<Control>,
) -> (Outcome, Option<Url>) {
    let thumb = std::sync::Arc::new(std::sync::Mutex::new(None));
    let thumb_ref = thumb.clone();
    let work = async move {
        let dir = destination.ok_or("IO")?;
        // Prepared extracts are one-shot: on expiry / CDN refusal the next
        // attempt re-resolves from the page instead of reusing the stale set.
        let mut prepared = prepared;
        let mut attempt = 0u32;
        loop {
            let outcome = transfer_once(
                &job,
                provider.as_ref(),
                prepared.take(),
                dir.clone(),
                tx.clone(),
                &thumb_ref,
            )
            .await;
            match outcome {
                Ok(path) => return Ok(path),
                Err(code)
                    if stale_signed_media(code)
                        && attempt < STALE_MEDIA_RETRIES
                        && job.route != Route::Direct =>
                {
                    attempt += 1;
                    tracing::info!(task_id = job.id, attempt, code, event = "STALE_MEDIA_RETRY");
                    clear_partials(&dir);
                    tx.send_replace((0, None));
                    tokio::time::sleep(Duration::from_millis(400 * u64::from(attempt))).await;
                }
                Err(code) => return Err(code),
            }
        }
    };
    let out = controlled(work, control).await;
    let resolved_thumb = thumb.lock().ok().and_then(|mut g| g.take());
    (out, resolved_thumb)
}

/// CDN signed URLs (googlevideo, etc.) often answer 401/403 once the signature
/// expires; a fresh extract fixes it. Login walls return `ACCESS` instead and
/// must not be retried here.
fn stale_signed_media(code: &str) -> bool {
    matches!(code, "401" | "403" | "MEDIA_EXPIRED")
}

fn clear_partials(dir: &PathBuf) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            };
        }
    }
}

async fn transfer_once(
    job: &Job,
    provider: Option<&Provider>,
    prepared: Option<crate::integration::Checked>,
    dir: PathBuf,
    tx: watch::Sender<Meter>,
    thumb: &std::sync::Mutex<Option<Url>>,
) -> Outcome {
    if let Some(checked) = prepared {
        if checked.url != job.url || !checked.valid() {
            return Err("MEDIA_EXPIRED");
        }
        if let Ok(mut g) = thumb.lock() {
            *g = checked.media.thumbnail.clone();
        }
        return download_resolved(job, &checked.media, dir, tx).await;
    }
    if job.route != Route::Autolink {
        let native = primary(job, dir.clone(), tx.clone(), thumb).await;
        if let Err(code) = &native
            && job.route == Route::Auto
            && job.url.scheme() == "https"
            && provider.is_some()
            && can_fallback(code)
        {
            tracing::info!(task_id = job.id, code = *code, event = "AUTOLINK_FALLBACK");
        } else {
            return native;
        }
    }
    let provider = provider.ok_or("API_KEY")?;
    let media = provider
        .resolve(&job.url)
        .await
        .map_err(|e| if e == "401" { "API_401" } else { e })?;
    if let Ok(mut g) = thumb.lock() {
        *g = media.thumbnail.clone();
    }
    download_resolved(job, &media, dir, tx).await
}

pub fn can_fallback(code: &str) -> bool {
    matches!(
        code,
        "EXTRACT"
            | "PLAYER"
            | "PUBLIC_SEARCH"
            | "NO_MEDIA"
            | "NO_SOURCE"
            | "NO_AUDIO"
            | "SEPARATE_AV"
            | "FORMAT"
            | "MUX"
            | "CODEC"
            | "CONNECT"
            | "NET"
            | "DNS"
            | "SERVER"
            | "TIMEOUT"
            | "HLS_LAYOUT"
            | "DASH_LAYOUT"
            | "410"
            | "404"
    )
}
async fn primary(
    job: &Job,
    dir: PathBuf,
    tx: watch::Sender<Meter>,
    thumb: &std::sync::Mutex<Option<Url>>,
) -> Outcome {
    net::validate_input(&job.url)?;
    let mut upgraded = job.url.clone();
    upgraded.set_scheme("https").map_err(|_| "URL")?;
    let url = &upgraded;
    if crate::discovery::nasa::handles(url) {
        let url = crate::discovery::nasa::resolve(url.clone(), job.quality).await?;
        return download(url, dir, tx, false, None, job.quality).await;
    }
    if job.route != Route::Direct && crate::archive::item_id(url).is_some() {
        let media = crate::archive::resolve(url).await?;
        if let Ok(mut g) = thumb.lock() {
            *g = media.thumbnail.clone();
        }
        return download_resolved(job, &media, dir, tx).await;
    }
    if job.route != Route::Direct && crate::native::recognized(url) {
        match crate::native::resolve(url, job.quality).await {
            Ok(media) => {
                if let Ok(mut g) = thumb.lock() {
                    *g = media.thumbnail.clone();
                }
                return download_resolved(job, &media, dir, tx).await;
            }
            Err(code) if !matches!(code, "EXTRACT" | "NO_MEDIA" | "FORMAT" | "PLAYER") => {
                return Err(code);
            }
            Err(_) => {}
        }
    }
    let mut target = url.clone();
    let mut result = download(
        target.clone(),
        dir.clone(),
        tx.clone(),
        false,
        None,
        job.quality,
    )
    .await;
    if job.url.scheme() == "http" && matches!(result, Err("CONNECT" | "TIMEOUT" | "NET" | "404")) {
        target = job.url.clone();
        result = download(
            target.clone(),
            dir.clone(),
            tx.clone(),
            false,
            None,
            job.quality,
        )
        .await;
    }
    if job.route == Route::Direct || !matches!(result, Err("FORMAT" | "REDIRECT")) {
        return result;
    }
    let mut items = crate::webpage::analyze(&target).await?;
    let height =
        |item: &crate::webpage::Item| crate::integration::formats::resolution(&item.quality);
    let bound = crate::integration::formats::quality_bound(job.quality, items.iter().map(height));
    items.sort_by_key(|item| {
        std::cmp::Reverse((
            job.quality == "Audio"
                && matches!(item.format.as_str(), "mp3" | "m4a" | "flac" | "ogg" | "wav"),
            bound.rank(height(item)),
        ))
    });
    let mut last = "NO_MEDIA";
    for candidate in items.into_iter().take(4) {
        let next = zm_core::parse(&candidate.url)?;
        if let Ok(mut g) = thumb.lock() {
            *g = candidate.thumb.as_deref().and_then(|s| Url::parse(s).ok());
        }
        if candidate.format == "page" && next != target {
            let media = crate::native::resolve(&next, job.quality).await?;
            return download_resolved(job, &media, dir, tx).await;
        }
        tx.send_replace((0, None));
        match crate::auth::with_auth(
            None,
            download(next, dir.clone(), tx.clone(), false, None, job.quality),
        )
        .await
        {
            Err(e) if can_fallback(e) => last = e,
            other => return other,
        }
    }
    Err(last)
}
struct Selected<'a> {
    context: Option<&'a crate::native::PageContext>,
    title: &'a str,
    hint: &'a str,
    kind: Kind,
}
async fn download_resolved(
    job: &Job,
    media: &MediaSet,
    dir: PathBuf,
    tx: watch::Sender<Meter>,
) -> Outcome {
    let mut last = "NO_MEDIA";
    let hash = format!("{:x}", Sha256::digest(job.url.as_str().as_bytes()));
    let label = stem(&media.title, 48);
    for (video, audio) in media.adaptive(job.quality) {
        tx.send_replace((0, None));
        let name = format!("{label}-{}p-{}", video.height, &hash[..10]);
        let result = if video.extension == "m3u8" {
            crate::hls::pair(&dir, &name, &video.url, &audio.url, &tx).await
        } else {
            crate::tracks::pair(
                &dir,
                &name,
                &video.url,
                &audio.url,
                media.context.as_ref(),
                &tx,
            )
            .await
        };
        match result {
            Err(code) if can_fallback(code) || code == "403" => last = code,
            other => return other,
        }
    }
    let formats = match media.choices(job.quality) {
        Err(_) if last != "NO_MEDIA" => return Err(last),
        result => result?,
    };
    for f in formats.iter().take(3) {
        let suffix = if job.quality == "Audio" || f.kind == Kind::Audio {
            "audio".to_string()
        } else if f.kind == Kind::Video && f.height > 0 {
            format!("{}p", f.height)
        } else {
            stem(&f.quality, 18)
        };
        let name = format!("{label}-{suffix}-{}", &hash[..10]);
        let chosen = Selected {
            context: media.context.as_ref(),
            title: &name,
            hint: &f.extension,
            kind: f.kind,
        };
        tx.send_replace((0, None));
        match download(
            f.url.clone(),
            dir.clone(),
            tx.clone(),
            false,
            Some(chosen),
            job.quality,
        )
        .await
        {
            Err(
                e @ ("404" | "410" | "FORMAT" | "CONNECT" | "NET" | "SIZE" | "SERVER" | "TIMEOUT"
                | "NO_AUDIO" | "MUX" | "CODEC" | "401" | "403"),
            ) if f.kind != Kind::Image => last = e,
            other => return other,
        }
    }
    Err(last)
}
fn stem(name: &str, max: usize) -> String {
    let safe: String = name
        .chars()
        .take(max)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim_matches([' ', '_']);
    if safe.is_empty() {
        "media".into()
    } else {
        safe.to_owned()
    }
}
// Keep the same stream and partial file while paused. Server-side timeouts still apply.
async fn controlled(
    work: impl Future<Output = Outcome>,
    mut control: watch::Receiver<Control>,
) -> Outcome {
    tokio::pin!(work);
    loop {
        let state = *control.borrow_and_update();
        if state == Control::Cancel {
            return Err("CANCEL");
        }
        tokio::select! {
        biased;
        changed=control.changed()=>if changed.is_err(){return Err("CANCEL")},
        out=&mut work, if state==Control::Play=>return out,
        }
    }
}
async fn download(
    url: Url,
    dir: PathBuf,
    tx: watch::Sender<Meter>,
    local_test: bool,
    selected: Option<Selected<'_>>,
    quality: &str,
) -> Outcome {
    #[cfg(test)]
    if crate::sample::enabled() && selected.is_none() && url.path().ends_with(".mp4") {
        let part = crate::sample::fetch(&dir, &url, None, &tx).await?;
        crate::tracks::verify(&part.file, Kind::Video).await?;
        return part.finish(&dir, "public-preview-10s", "mp4", &tx).await;
    }
    #[cfg(test)]
    if crate::sample::enabled()
        && let Some(chosen) = &selected
        && chosen.hint != "m3u8"
        && !url.path().ends_with(".m3u8")
    {
        let part = crate::sample::fetch(&dir, &url, chosen.context, &tx).await?;
        crate::tracks::verify(&part.file, chosen.kind).await?;
        if quality == "Audio" && chosen.kind == Kind::Video {
            let (audio, ext) =
                crate::tracks::process(&dir, part, crate::tracks::Operation::Audio).await?;
            return audio.finish(&dir, chosen.title, ext, &tx).await;
        }
        let ext = if chosen.kind == Kind::Audio {
            "m4a"
        } else {
            "mp4"
        };
        return part.finish(&dir, chosen.title, ext, &tx).await;
    }
    // Manifest URLs often live on the same Range CDN hosts as progressive MP4s
    // (Dailymotion's cdndirector, Vimeo CDN, …). Never treat .m3u8 as a ranged
    // file — that downloads the playlist text and fails verify with FORMAT.
    // Raw progressive audio (Audius/SoundCloud MP3, …) also must not use the
    // container-sniff Range path: `tracks::fetch` only accepts MP4/WebM and
    // would surface FORMAT on an ID3/MPEG frame, then mis-label the file .m4a.
    let manifest = selected
        .as_ref()
        .is_some_and(|s| s.hint.eq_ignore_ascii_case("m3u8"))
        || url.path().to_ascii_lowercase().ends_with(".m3u8");
    let raw_audio = selected.as_ref().is_some_and(|s| {
        matches!(
            s.hint.to_ascii_lowercase().as_str(),
            "mp3" | "ogg" | "opus" | "flac" | "wav" | "aac"
        )
    });
    if let Some(chosen) = &selected
        && !manifest
        && !raw_audio
        && (net::range_cdn(&url) || chosen.context.is_some_and(|ctx| ctx.ranged(&url)))
    {
        let part = crate::tracks::fetch(
            &dir,
            &url,
            chosen.context,
            &tx,
            &Default::default(),
            &Default::default(),
        )
        .await?;
        crate::tracks::verify(&part.file, chosen.kind).await?;
        if quality == "Audio" && chosen.kind == Kind::Video {
            let (out, ext) =
                crate::tracks::process(&dir, part, crate::tracks::Operation::Audio).await?;
            return out.finish(&dir, chosen.title, ext, &tx).await;
        }
        let ext = if chosen.kind == Kind::Audio {
            "m4a"
        } else {
            "mp4"
        };
        return part.finish(&dir, chosen.title, ext, &tx).await;
    }
    let context = selected.as_ref().and_then(|s| s.context);
    let (response, url) = open(url, context, selected.is_some(), local_test).await?;
    let name = url
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("media");
    let (stem, hint) = name.rsplit_once('.').unwrap_or((name, ""));
    let name = percent_encoding::percent_decode_str(stem).decode_utf8_lossy();
    let stem = selected
        .as_ref()
        .map(|f| f.title.to_owned())
        .unwrap_or_else(|| self::stem(&name, 48));
    let hint = selected.as_ref().map_or(hint, |f| f.hint);
    #[cfg(test)]
    if std::env::var_os("ZM_TRACE_PUBLIC").is_some() {
        eprintln!(
            "Media GET {} status {} • length {:?}",
            url.host_str().unwrap_or_default(),
            response.status(),
            response.content_length()
        );
    }
    net::status(response.status().as_u16())?;
    if response.status().as_u16() != 200 {
        return Err("HTTP");
    }
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|s| s.to_str().ok())
        .unwrap_or("");
    let mime = mime.to_owned();
    #[cfg(test)]
    if std::env::var_os("ZM_TRACE_PUBLIC").is_some() {
        eprintln!(
            "MIME {} • ext hint {}",
            mime.split(';').next().unwrap_or(""),
            hint.chars().take(8).collect::<String>()
        );
    }
    if mime.to_ascii_lowercase().contains("text/html") {
        return Err("FORMAT");
    }
    if hint.eq_ignore_ascii_case("mpd") || mime.to_ascii_lowercase().contains("dash+xml") {
        let xml = net::body(response, 4 * 1024 * 1024).await?;
        use crate::webpage::Dash;
        let (track, kind) = match crate::webpage::dash(
            &url,
            std::str::from_utf8(&xml).map_err(|_| "DASH_LAYOUT")?,
            quality,
        )? {
            Dash::Pair(track, audio) => {
                return crate::tracks::pair(&dir, &stem, &track, &audio, None, &tx).await;
            }
            Dash::Single(track, kind) => (track, kind),
        };
        let part = crate::tracks::fetch(
            &dir,
            &track,
            None,
            &tx,
            &Default::default(),
            &Default::default(),
        )
        .await?;
        crate::tracks::verify(&part.file, kind).await?;
        return part
            .finish(
                &dir,
                &stem,
                if kind == Kind::Audio { "m4a" } else { "mp4" },
                &tx,
            )
            .await;
    }
    if hint.eq_ignore_ascii_case("m3u8")
        || url.path().to_ascii_lowercase().ends_with(".m3u8")
        || mime.to_ascii_lowercase().contains("mpegurl")
    {
        let segment_headers = context.map(|c| c.segment_headers(&url)).unwrap_or_default();
        return crate::hls::download(
            response,
            url,
            dir,
            stem,
            quality,
            selected.as_ref().map(|s| s.kind),
            tx,
            segment_headers,
        )
        .await;
    }
    // Never fall through to a complete progressive transfer in a sample run.
    #[cfg(test)]
    if crate::sample::enabled() {
        return Err("SAMPLE_RANGE");
    }
    let mut prefix = Vec::with_capacity(512);
    let total = response.content_length();
    if total.is_some_and(|n| n > MAX) {
        return Err("LIMIT");
    }
    let (mut file, mut path) = temporary(dir.clone()).await?;
    let mut bytes = 0;
    let mut stream = Some(response);
    if let Some(first) = stream.as_ref()
        && (local_test || url.scheme() == "https")
        && fast::eligible(first, total, &url)
    {
        let size = total.unwrap_or_default();
        let headers = net::with_policy(&url, context.map(|c| c.headers(&url)).unwrap_or_default());
        let work = parallel(
            stream.take().ok_or("NET")?,
            &url,
            &headers,
            &file,
            size,
            &tx,
            (&mime, hint),
            &mut prefix,
            local_test,
        );
        match work.await {
            Ok(()) => bytes = size,
            // The server ignores byte ranges after all: start over, one stream.
            Err("RANGE") => {
                // Windows seek_write moves the shared file cursor. Cancelled
                // blocking writes can also finish after try_join! returns.
                // Isolate the retry from every handle to the abandoned file.
                (file, path) = temporary(dir.clone()).await?;
                prefix.clear();
                tx.send_replace((0, total));
                let (again, _) = open(url.clone(), context, selected.is_some(), local_test).await?;
                net::status(again.status().as_u16())?;
                if again.status().as_u16() != 200 {
                    return Err("HTTP");
                }
                stream = Some(again);
            }
            Err(code) => return Err(code),
        }
    }
    while let Some(chunk) = match stream.as_mut() {
        Some(response) => response.chunk().await.map_err(|_| "NET")?,
        None => None,
    } {
        bytes += chunk.len() as u64;
        if bytes > MAX {
            return Err("LIMIT");
        }
        if prefix.len() < 512 {
            prefix.extend_from_slice(&chunk[..chunk.len().min(512 - prefix.len())]);
            if prefix.len() == 512 {
                crate::media::extension(&prefix, &mime, hint)?;
            }
        }
        file.write_all(&chunk).await.map_err(|_| "IO")?;
        tx.send_replace((bytes, total));
    }
    if bytes == 0 || total.is_some_and(|n| n != bytes) {
        return Err("SIZE");
    }
    let ext = crate::media::extension(&prefix, &mime, hint)?;
    let expected_kind = selected.as_ref().map(|s| s.kind);
    if let Some(chosen) = selected {
        let valid = match chosen.kind {
            Kind::Video => matches!(ext, "mp4" | "webm" | "mov"),
            Kind::Audio => matches!(ext, "mp4" | "m4a" | "mp3" | "wav" | "ogg" | "flac" | "webm"),
            Kind::Image => matches!(ext, "png" | "jpg" | "webp" | "gif"),
        };
        if !valid {
            return Err("FORMAT");
        }
    }
    if let Some(kind) = expected_kind
        && matches!(ext, "mp4" | "mov" | "webm" | "m4a")
    {
        file.flush().await.map_err(|_| "IO")?;
        crate::tracks::verify(&file, kind).await?;
    }
    if quality == "Audio" && matches!(ext, "jpg" | "png" | "gif" | "webp") {
        return Err("NO_AUDIO");
    }
    if quality == "Audio" && matches!(ext, "mp4" | "mov" | "webm") {
        file.flush().await.map_err(|_| "IO")?;
        let raw = crate::tracks::Part { file, path };
        let (audio, ext) =
            crate::tracks::process(&dir, raw, crate::tracks::Operation::Audio).await?;
        let name = if expected_kind.is_some() {
            stem
        } else {
            format!("{stem}-audio")
        };
        return audio.finish(&dir, &name, ext, &tx).await;
    }
    let target = dir.join(format!("ZM-{stem}.{ext}"));
    publish(file, path, target).await
}
async fn open(
    url: Url,
    context: Option<&crate::native::PageContext>,
    allow_cdn: bool,
    local_test: bool,
) -> net::Result<(reqwest::Response, Url)> {
    if !local_test && url.scheme() == "http" {
        return net::public_get(&url).await;
    }
    let response = if let Some(context) = context {
        let client = net::client(&url, 7200, local_test).await?;
        net::get_with_headers(&client, &url, local_test, context.headers(&url)).await?
    } else {
        net::get(&url, local_test).await?
    };
    if !local_test && !allow_cdn && response.status().is_redirection() {
        return net::public_follow(url, Some(response)).await;
    }
    follow(response, url, allow_cdn, local_test).await
}

/// One connection streams the first piece (and validates it) while the others
/// fetch the rest by range into the same preallocated file.
#[allow(clippy::too_many_arguments)]
async fn parallel(
    mut response: reqwest::Response,
    url: &Url,
    headers: &reqwest::header::HeaderMap,
    file: &tokio::fs::File,
    total: u64,
    tx: &watch::Sender<Meter>,
    (mime, hint): (&str, &str),
    prefix: &mut Vec<u8>,
    local_test: bool,
) -> net::Result<()> {
    let std_file = std::sync::Arc::new(file.try_clone().await.map_err(|_| "IO")?.into_std().await);
    std_file.set_len(total).map_err(|_| "IO")?;
    let done = std::sync::atomic::AtomicU64::new(0);
    let expected = std::sync::atomic::AtomicU64::new(total);
    let progress = fast::Progress {
        done: &done,
        tx,
        total: Some(&expected),
        mine: None,
    };
    // On Range CDNs, keep the open GET tiny (sniff only) so multi-conn fill
    // owns nearly the whole file from the start — a full 4 MiB first stream
    // wastes the ramp on throttle-prone hosts (Archive, etc.).
    let first_len = if net::range_cdn(url) {
        (256 * 1024).min(total)
    } else {
        fast::PIECE.min(total)
    };
    let head = async {
        let mut first = Vec::with_capacity(first_len as usize);
        while (first.len() as u64) < first_len {
            let Some(chunk) = response.chunk().await.map_err(|_| "NET")? else {
                break;
            };
            let take = chunk.len().min(first_len as usize - first.len());
            if prefix.len() < 512 {
                prefix.extend_from_slice(&chunk[..take.min(512 - prefix.len())]);
                if prefix.len() == 512 {
                    crate::media::extension(prefix, mime, hint)?;
                }
            }
            first.extend_from_slice(&chunk[..take]);
            progress.add(take as u64);
        }
        if first.len() as u64 != first_len {
            return Err("SIZE");
        }
        let target = std_file.clone();
        tokio::task::spawn_blocking(move || fast::write_at(&target, &first, 0))
            .await
            .map_err(|_| "IO")?
            .map_err(|_| "IO")?;
        drop(response);
        Ok(())
    };
    let src = fast::Source {
        url,
        headers,
        local_test,
    };
    let rest = fast::fill(&src, std_file.clone(), first_len, total, &progress);
    tokio::try_join!(head, rest)?;
    Ok(())
}

pub async fn temporary(dir: PathBuf) -> net::Result<(tokio::fs::File, tempfile::TempPath)> {
    tokio::fs::create_dir_all(&dir).await.map_err(|_| "IO")?;
    let tmpdir = dir.clone();
    let tmp = tokio::task::spawn_blocking(move || {
        tempfile::Builder::new().suffix(".part").tempfile_in(tmpdir)
    })
    .await
    .map_err(|_| "IO")?
    .map_err(|_| "IO")?;
    let (file, path) = tmp.into_parts();
    let file = tokio::fs::File::from_std(file);
    Ok((file, path))
}
pub async fn publish(file: tokio::fs::File, path: tempfile::TempPath, target: PathBuf) -> Outcome {
    file.sync_all().await.map_err(|_| "IO")?;
    drop(file);
    path.persist_noclobber(&target).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            "EXISTS"
        } else {
            "IO"
        }
    })?;
    Ok(target)
}
pub async fn follow(
    mut res: reqwest::Response,
    mut url: Url,
    allow_cdn: bool,
    local_test: bool,
) -> net::Result<(reqwest::Response, Url)> {
    for count in 0..=4 {
        if !matches!(res.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok((res, url));
        }
        if count == 4 {
            return Err("REDIRECT");
        }
        let location = res
            .headers()
            .get("location")
            .and_then(|h| h.to_str().ok())
            .ok_or("REDIRECT")?;
        url = if allow_cdn {
            let next = url.join(location).map_err(|_| "REDIRECT")?;
            net::validate(&next).map_err(|_| "REDIRECT")?;
            next
        } else {
            redirect(&url, location)?
        };
        res = net::get(&url, local_test).await?;
    }
    Err("REDIRECT")
}
fn redirect(base: &Url, location: &str) -> Result<Url, &'static str> {
    let next = base.join(location).map_err(|_| "REDIRECT")?;
    if next.scheme() != "https"
        || next.origin() != base.origin()
        || !next.username().is_empty()
        || next.password().is_some()
    {
        return Err("REDIRECT");
    }
    Ok(next)
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    #[test]
    fn redirect_scope() {
        let base = Url::parse("https://example.org/a").unwrap();
        assert!(redirect(&base, "/b").is_ok());
        for location in [
            "//other.invalid/a",
            "http://example.org/a",
            "https://example.org:8443/a",
            "https://user@example.org/a",
        ] {
            assert!(redirect(&base, location).is_err())
        }
    }
    #[tokio::test]
    async fn pause_and_cancel() {
        let (tx, rx) = watch::channel(Control::Pause);
        let work = controlled(async { Ok(PathBuf::new()) }, rx);
        tokio::pin!(work);
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut work)
                .await
                .is_err()
        );
        tx.send_replace(Control::Play);
        assert!(work.await.is_ok());
        let (_tx, rx) = watch::channel(Control::Cancel);
        assert_eq!(controlled(std::future::pending(), rx).await, Err("CANCEL"));
    }
    #[tokio::test]
    async fn loopback() {
        let dir = tempfile::tempdir().unwrap();
        for (status, err) in [
            (200, None),
            (200, Some("EXISTS")),
            (302, Some("REDIRECT")),
            (401, Some("401")),
            (429, Some("429")),
            (500, Some("SERVER")),
        ] {
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url =
                Url::parse(&format!("http://{}/a.mp4", socket.local_addr().unwrap())).unwrap();
            tokio::spawn(async move {
                let (mut s, _) = socket.accept().await.unwrap();
                let mut buf = [0; 4096];
                s.read_exact(&mut buf[..4]).await.unwrap();
                let _ = s.read(&mut buf).await;
                s.write_all(format!("HTTP/1.1 {status} Test\r\nContent-Length: 12\r\nContent-Type: video/mp4\r\n\r\n0000ftypisom").as_bytes()).await.unwrap();
            });
            let result = download(
                url,
                dir.path().into(),
                watch::channel((0, None)).0,
                true,
                None,
                "Auto",
            )
            .await;
            assert_eq!(result.err(), err);
            assert_eq!(
                std::fs::read(dir.path().join("ZM-a.mp4")).unwrap(),
                b"0000ftypisom"
            );
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[tokio::test]
    async fn parallel_download_matches_single_stream() {
        let mut body = b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2".to_vec();
        let filler = crate::fast::testing::sample(crate::fast::PIECE as usize * 4 + 777);
        body.extend_from_slice(&filler);
        let body = std::sync::Arc::new(body);
        use crate::fast::testing::{Mode, serve};
        for mode in [Mode::Ranges, Mode::None, Mode::Lying] {
            let addr = serve(body.clone(), Duration::from_millis(20), mode).await;
            let url = Url::parse(&format!("http://{addr}/clip.mp4")).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let (tx, rx) = watch::channel((0, None));
            let path = download(url, dir.path().into(), tx, true, None, "Auto")
                .await
                .unwrap();
            let saved = std::fs::read(path).unwrap();
            assert_eq!(saved.len(), body.len(), "length for {mode:?}");
            assert!(saved == *body, "content for {mode:?}");
            assert_eq!(rx.borrow().0, body.len() as u64);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[tokio::test]
    async fn auto_is_native_first_and_fallback_is_opt_in() {
        use crate::integration::{
            Provider,
            config::{Config, Secret},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        const UNSUPPORTED: &str = "https://www.bilibili.com/video/invalid";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut provider =
            Provider::new(Config::default(), Secret::new("fixture-only".into())).unwrap();
        provider.test_origin =
            Some(Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap());
        let folder = tempfile::tempdir().unwrap();
        let invoke = |url: &str, route: Route, provider: Option<Provider>| {
            let job = Job {
                id: 1,
                title: String::new(),
                quality: "Auto",
                route,
                source: String::new(),
                url: zm_core::parse(url).unwrap(),
                state: zm_core::State::Queued,
                bytes: 0,
                total: None,
                speed: 0,
            };
            let dest = folder.path().to_owned();
            async move {
                let (_control, receiver) = watch::channel(Control::Play);
                run(
                    job,
                    provider,
                    None,
                    Some(dest),
                    watch::channel((0, None)).0,
                    receiver,
                )
                .await
            }
        };
        for (url, route, p, code) in [
            (UNSUPPORTED, Route::Auto, None, "NO_SOURCE"),
            (
                UNSUPPORTED,
                Route::Native,
                Some(provider.clone()),
                "NO_SOURCE",
            ),
            (
                "https://t.me/c/123/456",
                Route::Auto,
                Some(provider.clone()),
                "ACCESS",
            ),
            (UNSUPPORTED, Route::Autolink, None, "API_KEY"),
        ] {
            tokio::select! {
                _=listener.accept()=>panic!("ineligible request reached the fallback"),
                outcome=invoke(url,route,p)=>assert_eq!(outcome.err(),Some(code))
            }
        }
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let json = serde_json::json!({"url":UNSUPPORTED}).to_string();
            while !bytes.ends_with(json.as_bytes()) {
                let mut buffer = [0; 2048];
                let count = socket.read(&mut buffer).await.unwrap();
                assert!(count > 0 && bytes.len() < 16384);
                bytes.extend_from_slice(&buffer[..count]);
            }
            let request = String::from_utf8(bytes).unwrap().to_lowercase();
            assert!(request.starts_with("post /v1/social/autolink http/1.1\r\n"));
            assert!(request.contains("apikey: fixture-only\r\n"));
            let body = r#"{"status":401,"error":true}"#;
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        };
        let result = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(server, invoke(UNSUPPORTED, Route::Auto, Some(provider))).1
        })
        .await
        .unwrap();
        assert_eq!(result.err(), Some("API_401"));
        assert!(std::fs::read_dir(folder.path()).unwrap().next().is_none());
    }

    #[test]
    fn do_not_forward_denials_or_local_failures() {
        for code in [
            "PROTECTED",
            "PREVIEW_ONLY",
            "VERIFICATION",
            "BOT",
            "BLOCKED",
            "ACCESS",
            "UNAVAILABLE",
            "401",
            "402",
            "403",
            "429",
            "IO",
            "EXISTS",
            "CANCEL",
            "LIMIT",
            "PRIVATE",
            "REDIRECT",
        ] {
            assert!(!can_fallback(code), "{code}");
        }
        for code in [
            "NO_SOURCE",
            "EXTRACT",
            "PLAYER",
            "NO_MEDIA",
            "FORMAT",
            "NO_AUDIO",
        ] {
            assert!(can_fallback(code), "{code}");
        }
    }

    #[test]
    fn stale_signed_media_is_refreshable_not_login_wall() {
        for code in ["401", "403", "MEDIA_EXPIRED"] {
            assert!(stale_signed_media(code), "{code}");
        }
        for code in ["ACCESS", "API_401", "PROTECTED", "BLOCKED", "429", "404"] {
            assert!(!stale_signed_media(code), "{code}");
        }
    }
}
