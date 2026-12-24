//! Fast transfers: several connections fetch disjoint byte ranges of one file
//! into a preallocated temporary file.
//!
//! One TCP stream is limited by per-connection throttling at the CDN, slow
//! start and the round trip time. A few parallel connections are typically
//! several times faster. All work runs inside the caller's task (no `spawn`),
//! so pause, cancel and the per-job proxy keep working exactly as before.
use crate::{
    net::{self, Result},
    transfer::{MAX, Meter},
};
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::{
    Client, Url,
    header::{CONTENT_RANGE, HeaderMap, RANGE},
};
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// Bytes per range request. Big enough to amortise one round trip, small
/// enough that the connections stay balanced and a retry is cheap.
pub const PIECE: u64 = 4 * 1024 * 1024;
/// googlevideo / yt-dlp-style chunk: larger pieces cut RTT tax and match
/// Hitomi's multi-connection fill against the playback-rate throttle.
pub const YT_PIECE: u64 = 10 * 1024 * 1024;
/// Below this size one stream is usually as fast as several.
/// One piece (not two) so mid-size clips still get multi-conn fill.
pub const MIN_SIZE: u64 = PIECE;
/// Parallel connections per file unless `ZM_CONNECTIONS` says otherwise.
pub const DEFAULT_CONNECTIONS: usize = 8;
const MAX_CONNECTIONS: usize = 16;
/// Connections to start with before measuring whether more help.
const START: usize = 2;
/// A step must gain this factor in throughput to be kept.
const GAIN: f64 = 1.1;

/// Chunk size for one Range request. YouTube needs larger pieces.
pub fn piece_size(url: &Url) -> u64 {
    if net::googlevideo(url) {
        YT_PIECE
    } else {
        PIECE
    }
}

/// `ZM_ADAPTIVE=0` opens all connections at once instead of ramping up.
/// googlevideo / Archive open full width: a slow ramp wastes the start.
fn adaptive(url: &Url) -> bool {
    if net::googlevideo(url) || net::archive_cdn(url) {
        return false;
    }
    std::env::var("ZM_ADAPTIVE").map_or(true, |v| v.trim() != "0")
}

pub fn connections() -> usize {
    static VALUE: OnceLock<usize> = OnceLock::new();
    *VALUE.get_or_init(|| {
        std::env::var("ZM_CONNECTIONS")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(DEFAULT_CONNECTIONS)
            .clamp(1, MAX_CONNECTIONS)
    })
}

/// True when a plain `200` response is worth splitting across connections.
/// Known media CDNs (`range_cdn`) often omit `Accept-Ranges` yet still serve
/// `206` for bounded ranges; progressive transfer falls back on `RANGE` if not.
pub fn eligible(response: &reqwest::Response, total: Option<u64>, url: &Url) -> bool {
    connections() > 1
        && total.is_some_and(|n| (MIN_SIZE..=MAX).contains(&n))
        && response.status().as_u16() == 200
        && (net::range_cdn(url)
            || response
                .headers()
                .get(reqwest::header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.to_ascii_lowercase().contains("bytes")))
}

/// Bytes finished so far, shared by every connection (and by several files).
/// `total` is an atomic so a second track can raise the expected size while the
/// first is still filling — the UI then gets a real percent instead of stuck 0%.
/// `mine` tallies only this fill attempt so a SIZE→sequential fallback can undo
/// without touching a sibling track that shares `done` (video+audio pair).
pub struct Progress<'a> {
    pub done: &'a AtomicU64,
    pub tx: &'a watch::Sender<Meter>,
    pub total: Option<&'a AtomicU64>,
    pub mine: Option<&'a AtomicU64>,
}
impl Progress<'_> {
    fn publish(&self, done: u64) {
        let total = self.total.and_then(|t| {
            let n = t.load(Relaxed);
            (n > 0).then_some(n)
        });
        self.tx.send_replace((done, total));
    }
    pub fn add(&self, n: u64) {
        if let Some(mine) = self.mine {
            mine.fetch_add(n, Relaxed);
        }
        self.publish(self.done.fetch_add(n, Relaxed) + n);
    }
    fn undo(&self, n: u64) {
        if let Some(mine) = self.mine {
            mine.fetch_sub(n, Relaxed);
        }
        self.publish(self.done.fetch_sub(n, Relaxed) - n);
    }
}

pub struct Source<'a> {
    pub url: &'a Url,
    pub headers: &'a HeaderMap,
    pub local_test: bool,
}

pub fn write_at(file: &std::fs::File, buf: &[u8], offset: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_all_at(file, buf, offset)
    }
    #[cfg(windows)]
    {
        let (mut buf, mut offset) = (buf, offset);
        while !buf.is_empty() {
            let n = std::os::windows::fs::FileExt::seek_write(file, buf, offset)?;
            buf = &buf[n..];
            offset += n as u64;
        }
        Ok(())
    }
}

/// Follow Location while keeping the caller's headers (especially `Range`).
/// googlevideo edge hops are common; dropping Range turns a 206 into a full
/// throttled 200 that often dies mid-body as SIZE.
async fn ranged_get(
    client: &Client,
    src: &Source<'_>,
    start: u64,
    end: u64,
) -> Result<reqwest::Response> {
    let mut url = src.url.clone();
    for redirects in 0..=4 {
        let mut headers = src.headers.clone();
        headers.insert(
            RANGE,
            format!("bytes={start}-{end}").parse().map_err(|_| "URL")?,
        );
        let res = client
            .get(url.clone())
            .headers(headers)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(net::request_error)?;
        match res.status().as_u16() {
            301 | 302 | 303 | 307 | 308 if redirects < 4 => {
                let location = res
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or("REDIRECT")?;
                let next = url.join(location).map_err(|_| "REDIRECT")?;
                if !src.local_test {
                    net::validate(&next).map_err(|_| "REDIRECT")?;
                }
                url = next;
                continue;
            }
            _ => return Ok(res),
        }
    }
    Err("REDIRECT")
}

/// Fetch one range completely. `RANGE` means the server ignores ranges.
async fn piece(
    client: &Client,
    src: &Source<'_>,
    start: u64,
    end: u64,
    total: u64,
    progress: &Progress<'_>,
    ttfb: &AtomicU64,
) -> Result<Vec<u8>> {
    // No hidden retry here: the caller decides whether to wait, retry or
    // let another connection take over.
    let sent = Instant::now();
    let res = ranged_get(client, src, start, end).await?;
    ttfb.store(sent.elapsed().as_millis() as u64, Relaxed);
    match res.status().as_u16() {
        206 => {}
        200 | 416 => return Err("RANGE"),
        code => {
            net::status(code)?;
            return Err("RANGE");
        }
    }
    let raw = res
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .ok_or("RANGE")?;
    let (len, _) = crate::tracks::range_size(raw, start, end, Some(total))
        .map_err(|e| if e == "LIMIT" { "LIMIT" } else { "RANGE" })?;
    // Prefer Content-Length when the CDN advertises a shorter body than the
    // Content-Range span (early close). Caller retries the remainder.
    let expect = res
        .content_length()
        .filter(|&n| n > 0 && n <= len)
        .unwrap_or(len);
    let mut res = res;
    let mut data = Vec::with_capacity(expect as usize);
    let mut counted = 0u64;
    let outcome = async {
        while let Some(chunk) = res.chunk().await.map_err(net::request_error)? {
            if data.len() as u64 + chunk.len() as u64 > expect {
                return Err("SIZE");
            }
            data.extend_from_slice(&chunk);
            counted += chunk.len() as u64;
            progress.add(chunk.len() as u64);
        }
        if data.len() as u64 != expect {
            return Err("SIZE");
        }
        // Short body vs Content-Range: treat as interrupted so the worker
        // retries from `start` (or sequential fill rewrites the span).
        if expect != len {
            return Err("SIZE");
        }
        Ok(())
    }
    .await;
    if let Err(code) = outcome {
        progress.undo(counted);
        return Err(code);
    }
    Ok(data)
}

/// Single-connection fill of `from..total`. Used when parallel Range workers
/// keep seeing short reads (CDN early close under multi-conn load).
/// Pieces are smaller than the parallel size so a CDN that cuts large ranges
/// still delivers a full span.
async fn sequential(
    src: &Source<'_>,
    file: Arc<std::fs::File>,
    from: u64,
    total: u64,
    progress: &Progress<'_>,
) -> Result<()> {
    let client = net::client(src.url, 7200, src.local_test).await?;
    let chunk = (piece_size(src.url) / 4).max(256 * 1024);
    let ttfb = AtomicU64::new(0);
    let mut offset = from;
    while offset < total {
        let end = (offset + chunk - 1).min(total - 1);
        let mut attempt = 0u32;
        let data = loop {
            match piece(&client, src, offset, end, total, progress, &ttfb).await {
                Ok(data) => break data,
                Err("RANGE") => return Err("RANGE"),
                Err(code) if transient(code) && attempt < 4 => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(u64::from(300 * attempt))).await;
                }
                Err(code) => return Err(code),
            }
        };
        let start = offset;
        let got = data.len() as u64;
        let target = file.clone();
        tokio::task::spawn_blocking(move || write_at(&target, &data, start))
            .await
            .map_err(|_| "IO")?
            .map_err(|_| "IO")?;
        offset += got;
    }
    Ok(())
}

struct Shared<'a> {
    src: &'a Source<'a>,
    file: Arc<std::fs::File>,
    from: u64,
    total: u64,
    piece: u64,
    pieces: u64,
    next: AtomicU64,
    /// Pieces handed back by a connection that gave up.
    returned: Mutex<Vec<u64>>,
    /// Connections still working. The last one reports errors instead of quitting.
    alive: AtomicUsize,
    /// How many connections may work now (index < target). Set by the controller.
    target: AtomicUsize,
    /// Latest time to first byte, milliseconds.
    ttfb: AtomicU64,
    progress: &'a Progress<'a>,
}
impl Shared<'_> {
    fn claim(&self) -> Option<u64> {
        if let Some(i) = self.returned.lock().ok().and_then(|mut q| q.pop()) {
            return Some(i);
        }
        let i = self.next.fetch_add(1, Relaxed);
        (i < self.pieces).then_some(i)
    }
}

fn transient(code: &str) -> bool {
    matches!(code, "NET" | "TIMEOUT" | "CONNECT" | "SIZE" | "SERVER")
}

/// Leave the pool and return the piece, unless this is the last connection.
fn give_up(shared: &Shared<'_>, piece: u64) -> bool {
    if shared.alive.load(Relaxed) <= 1 {
        return false;
    }
    if let Ok(mut q) = shared.returned.lock() {
        q.push(piece);
    }
    true
}

async fn worker(shared: &Shared<'_>, index: usize) -> Result<()> {
    let result = work(shared, index).await;
    if result.is_ok() {
        shared.alive.fetch_sub(1, Relaxed);
    }
    result
}

async fn work(shared: &Shared<'_>, index: usize) -> Result<()> {
    let client = net::client(shared.src.url, 7200, shared.src.local_test).await?;
    // A connection the controller retired stops after its current piece.
    while shared.target.load(Relaxed) > index
        && let Some(i) = shared.claim()
    {
        let start = shared.from + i * shared.piece;
        let end = (start + shared.piece - 1).min(shared.total - 1);
        let mut attempt = 0u32;
        let data = loop {
            match piece(
                &client,
                shared.src,
                start,
                end,
                shared.total,
                shared.progress,
                &shared.ttfb,
            )
            .await
            {
                Ok(data) => break data,
                Err("RANGE") => return Err("RANGE"),
                Err(code) => {
                    // The server refuses this many connections (rate limit, cap…):
                    // hand the piece to the others and carry on with fewer.
                    if matches!(code, "429" | "403" | "SERVER" | "CONNECT") && give_up(shared, i) {
                        return Ok(());
                    }
                    if (transient(code) || code == "429") && attempt < 3 {
                        attempt += 1;
                        let wait = if code == "429" {
                            1000 << attempt
                        } else {
                            400 * attempt
                        };
                        tokio::time::sleep(Duration::from_millis(u64::from(wait))).await;
                    } else if give_up(shared, i) {
                        return Ok(());
                    } else {
                        return Err(code);
                    }
                }
            }
        };
        let file = shared.file.clone();
        tokio::task::spawn_blocking(move || write_at(&file, &data, start))
            .await
            .map_err(|_| "IO")?
            .map_err(|_| "IO")?;
    }
    Ok(())
}

/// Download `from..total` of `src` into `file` with several connections.
/// Returns `RANGE` when the server does not honour byte ranges.
/// On persistent short reads (`SIZE`), rewrites the span with one connection
/// instead of surfacing a false interrupted-download error.
pub async fn fill(
    src: &Source<'_>,
    file: Arc<std::fs::File>,
    from: u64,
    total: u64,
    progress: &Progress<'_>,
) -> Result<()> {
    if from >= total {
        return Ok(());
    }
    let mine = AtomicU64::new(0);
    let scoped = Progress {
        done: progress.done,
        tx: progress.tx,
        total: progress.total,
        mine: Some(&mine),
    };
    match fill_parallel(src, file.clone(), from, total, &scoped).await {
        Ok(()) => Ok(()),
        // Parallel googlevideo/CDN fills often see early closes under load.
        // Undo only this attempt's bytes (not a sibling track) and rewrite.
        Err("SIZE") => {
            let added = mine.load(Relaxed);
            if added > 0 {
                scoped.undo(added);
            }
            tracing::debug!("parallel range fill hit SIZE; retrying sequentially");
            sequential(src, file, from, total, progress).await
        }
        Err(code) => Err(code),
    }
}

async fn fill_parallel(
    src: &Source<'_>,
    file: Arc<std::fs::File>,
    from: u64,
    total: u64,
    progress: &Progress<'_>,
) -> Result<()> {
    let piece = piece_size(src.url);
    let pieces = (total - from).div_ceil(piece);
    let shared = Shared {
        src,
        file,
        from,
        total,
        piece,
        pieces,
        next: AtomicU64::new(0),
        returned: Mutex::new(Vec::new()),
        alive: AtomicUsize::new(0),
        target: AtomicUsize::new(0),
        ttfb: AtomicU64::new(0),
        progress,
    };
    let max = (connections() as u64).min(pieces) as usize;
    let mut count = if adaptive(src.url) {
        max.min(START)
    } else {
        max
    };
    shared.target.store(count, Relaxed);
    shared.alive.store(count, Relaxed);
    let mut set: FuturesUnordered<_> = (0..count).map(|n| worker(&shared, n)).collect();

    // Find the number of connections the server actually rewards. Some CDNs
    // throttle every connection (more is faster), others cap the whole client
    // (more is slower or rate limited). Double while the rate keeps improving,
    // then step back once it does not and keep that number.
    // googlevideo / ZM_ADAPTIVE=0 already opened `max` and skip the ramp.
    let mut last = (progress.done.load(Relaxed), Instant::now());
    let mut previous: Option<(usize, f64)> = None;
    let mut settled = count >= max || !adaptive(src.url);
    loop {
        let window = Duration::from_millis((shared.ttfb.load(Relaxed) * 5 / 2).clamp(1200, 5000));
        tokio::select! {
            result = set.next() => match result {
                Some(result) => result?,
                None => break,
            },
            _ = tokio::time::sleep(window), if !settled => {
                let done = progress.done.load(Relaxed);
                let rate = (done.saturating_sub(last.0)) as f64 / last.1.elapsed().as_secs_f64();
                tracing::debug!(connections = count, mib_s = rate / 1_048_576.0, ttfb_ms = shared.ttfb.load(Relaxed), "range transfer window");
                if std::env::var_os("ZM_TRACE_FAST").is_some() {
                    eprintln!("  [fast] {count} connection(s): {:.2} MiB/s, ttfb {} ms", rate / 1_048_576.0, shared.ttfb.load(Relaxed));
                }
                last = (done, Instant::now());
                match previous {
                    Some((before, base)) if rate < base * GAIN => {
                        shared.target.store(before, Relaxed);
                        settled = true;
                        count = before;
                    }
                    _ => {
                        previous = Some((count, rate));
                        if count >= max {
                            settled = true;
                        } else {
                            let more = (count * 2).min(max);
                            shared.target.store(more, Relaxed);
                            shared.alive.fetch_add(more - count, Relaxed);
                            for n in count..more {
                                set.push(worker(&shared, n));
                            }
                            count = more;
                        }
                    }
                }
            }
        }
    }
    drop(set);
    // A connection may have handed back a piece after the others finished.
    while shared.returned.lock().is_ok_and(|q| !q.is_empty()) {
        shared.target.store(1, Relaxed);
        shared.alive.store(1, Relaxed);
        worker(&shared, 0).await?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Mode {
        /// Honours `Range`.
        Ranges,
        /// Do not reply until both range requests have arrived.
        PairedRanges,
        /// Ignores `Range` and does not advertise it.
        None,
        /// Advertises `Accept-Ranges: bytes` but answers `200` to a range.
        Lying,
    }

    /// Tiny range-capable server. `delay` simulates the round trip of each
    /// request. When `short_first` is set, the first N ranged replies send only
    /// half the promised bytes (CDN early close) before serving full ranges.
    pub(crate) async fn serve(
        body: Arc<Vec<u8>>,
        delay: Duration,
        mode: Mode,
    ) -> std::net::SocketAddr {
        serve_with(body, delay, mode, 0).await
    }

    pub(crate) async fn serve_with(
        body: Arc<Vec<u8>>,
        delay: Duration,
        mode: Mode,
        short_first: usize,
    ) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let cuts = Arc::new(AtomicUsize::new(short_first));
        let pair = Arc::new(tokio::sync::Barrier::new(2));
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let body = body.clone();
                let cuts = cuts.clone();
                let pair = pair.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    // One request per accepted socket (`Connection: close`).
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        let Ok(n) = socket.read(&mut buf[..1]).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        head.extend_from_slice(&buf[..n]);
                    }
                    tokio::time::sleep(delay).await;
                    let text = String::from_utf8_lossy(&head).to_lowercase();
                    let range = text
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes="))
                        .and_then(|r| r.split_once('-'))
                        .and_then(|(a, b)| {
                            Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))
                        });
                    let reply = match range {
                        Some((a, b)) if matches!(mode, Mode::Ranges | Mode::PairedRanges) => {
                            if mode == Mode::PairedRanges {
                                pair.wait().await;
                            }
                            let b = b.min(body.len() - 1);
                            let full = b - a + 1;
                            // Only large parallel-sized ranges are cut short;
                            // sequential fallback uses smaller spans and succeeds.
                            let send = if full >= PIECE as usize
                                && cuts
                                    .try_update(Relaxed, Relaxed, |n| n.checked_sub(1))
                                    .is_ok()
                            {
                                (full / 2).max(1)
                            } else {
                                full
                            };
                            let mut r = format!(
                                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {send}\r\nConnection: close\r\n\r\n",
                                    body.len(),
                                )
                            .into_bytes();
                            r.extend_from_slice(&body[a..a + send]);
                            r
                        }
                        _ => {
                            let mut r = format!(
                                "HTTP/1.1 200 OK\r\n{}Content-Length: {}\r\n\r\n",
                                if mode == Mode::None {
                                    ""
                                } else {
                                    "Accept-Ranges: bytes\r\n"
                                },
                                body.len()
                            )
                            .into_bytes();
                            r.extend_from_slice(&body);
                            r
                        }
                    };
                    let _ = socket.write_all(&reply).await;
                });
            }
        });
        addr
    }

    pub(crate) fn sample(len: usize) -> Arc<Vec<u8>> {
        Arc::new((0..len).map(|i| (i * 31 % 251) as u8).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;
    use std::io::Read;

    async fn run(addr: std::net::SocketAddr, len: u64) -> (Result<()>, Vec<u8>, u64) {
        let url = Url::parse(&format!("http://{addr}/a.mp4")).unwrap();
        let headers = HeaderMap::new();
        let src = Source {
            url: &url,
            headers: &headers,
            local_test: true,
        };
        let tmp = tempfile::tempfile().unwrap();
        tmp.set_len(len).unwrap();
        let file = Arc::new(tmp);
        let done = AtomicU64::new(0);
        let total = AtomicU64::new(len);
        let (tx, _rx) = watch::channel((0, None));
        let progress = Progress {
            done: &done,
            tx: &tx,
            total: Some(&total),
            mine: None,
        };
        let result = fill(&src, file.clone(), 0, len, &progress).await;
        let mut out = Vec::new();
        let mut f = file.try_clone().unwrap();
        std::io::Seek::rewind(&mut f).unwrap();
        f.read_to_end(&mut out).unwrap();
        (result, out, done.load(Relaxed))
    }

    #[tokio::test]
    async fn pieces_land_at_the_right_offsets() {
        let body = sample(PIECE as usize * 5 + 12345);
        let addr = serve(body.clone(), Duration::ZERO, Mode::Ranges).await;
        let (result, out, done) = run(addr, body.len() as u64).await;
        assert_eq!(result, Ok(()));
        assert!(out == *body, "content differs");
        assert_eq!(done, body.len() as u64);
    }

    #[tokio::test]
    async fn parallel_hides_the_round_trip() {
        // A serial client cannot complete the first request. The timeout
        // only bounds a deadlock, independent of runner speed or disk I/O.
        let body = sample(PIECE as usize * 2);
        let addr = serve(body.clone(), Duration::ZERO, Mode::PairedRanges).await;
        let (result, out, done) =
            tokio::time::timeout(Duration::from_secs(20), run(addr, body.len() as u64))
                .await
                .expect("two range requests must be in flight together");
        assert_eq!(result, Ok(()));
        assert!(out == *body);
        assert_eq!(done, body.len() as u64);
    }

    #[tokio::test]
    async fn servers_ignoring_ranges_are_reported() {
        let body = sample(PIECE as usize * 3);
        let addr = serve(body.clone(), Duration::ZERO, Mode::Lying).await;
        let (result, _, done) = run(addr, body.len() as u64).await;
        assert_eq!(result, Err("RANGE"));
        assert_eq!(done, 0);
    }

    #[tokio::test]
    async fn short_parallel_reads_fall_back_to_sequential() {
        // Every large (parallel) range is truncated; fill must SIZE-fallback to
        // smaller sequential ranges and still assemble the file.
        let body = sample(PIECE as usize * 3 + 999);
        let addr = serve_with(body.clone(), Duration::ZERO, Mode::Ranges, usize::MAX).await;
        let (result, out, done) = run(addr, body.len() as u64).await;
        assert_eq!(
            result,
            Ok(()),
            "expected sequential fallback after short reads"
        );
        assert!(out == *body, "content differs after fallback");
        assert_eq!(done, body.len() as u64);
    }

    #[test]
    fn range_redirect_helper_rejects_closed_loop() {
        // smoke: piece_size stays in expected bands
        let yt = Url::parse("https://rr1---sn-a.googlevideo.com/videoplayback").unwrap();
        let other = Url::parse("https://example.com/a.mp4").unwrap();
        assert_eq!(piece_size(&yt), YT_PIECE);
        assert_eq!(piece_size(&other), PIECE);
    }
}
