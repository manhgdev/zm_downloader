//! Outbound policy shared by API requests, search, thumbnails and downloads.
//! Requests never inherit headers from a previous origin.
use reqwest::{Client, Response, Url, redirect::Policy};
use std::{net::IpAddr, time::Duration};
use tokio::{net::lookup_host, time::timeout};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const JSON_LIMIT: usize = 8 * 1024 * 1024;
const WINDOW_STREAM: u32 = 16 * 1024 * 1024;
const WINDOW_CONNECTION: u32 = 64 * 1024 * 1024;
pub const USER_AGENT: &str = concat!("ZM-Universal-Downloader/", env!("CARGO_PKG_VERSION"));
/// Some media CDNs (Bilibili's `upos-*` hosts) answer `403` to any client that does not look like
/// a browser, even with a valid signed URL and Referer. Only sent to the hosts that need it.
pub const BROWSER_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_multicast()
                || ip.is_documentation()
                || a == 0
                || a >= 240
                || (a == 100 && (64..=127).contains(&b))
                || (a == 198 && matches!(b, 18 | 19))
                || (a == 192 && b == 0 && c == 0))
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b == 0xdb8 || b < 0x200))
        }
    }
}
pub fn validate(url: &Url) -> Result<()> {
    if url.scheme() != "https" {
        return Err("HTTPS");
    }
    validate_host(url)
}

/// Plain HTTP is opt-in by explicit URL, on port 80 only. Provider calls,
/// signed streams and authenticated requests still require HTTPS.
pub fn validate_input(url: &Url) -> Result<()> {
    if url.scheme() == "http" && url.port().is_none() {
        return validate_host(url);
    }
    validate(url)
}

fn validate_host(url: &Url) -> Result<()> {
    if url.as_str().len() > 32768 || !url.username().is_empty() || url.password().is_some() {
        return Err("URL");
    }
    let host = url.host_str().ok_or("URL")?.trim_end_matches('.');
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| !public(ip))
    {
        return Err("PRIVATE");
    }
    if url.domain().is_some() && !host.contains('.') {
        return Err("URL");
    }
    Ok(())
}

/// Outbound proxy for one job or search. `http`, `https`, `socks5` and
/// `socks5h` proxies are accepted; credentials may be embedded in the URL.
///
/// A proxy reached through a public web server (`allow_private = false`) must
/// resolve to public addresses only, otherwise a visitor could point the
/// server at its own network. Desktop users may use a local proxy.
#[derive(Clone, PartialEq, Eq)]
pub struct Proxy {
    url: Url,
    allow_private: bool,
}
impl Proxy {
    pub fn parse(input: &str, allow_private: bool) -> Result<Self> {
        let input = input.trim();
        if input.is_empty() || input.len() > 2048 {
            return Err("PROXY");
        }
        let url = if input.contains("://") {
            Url::parse(input)
        } else {
            Url::parse(&format!("http://{input}"))
        }
        .map_err(|_| "PROXY")?;
        if !matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h")
            || url.host().is_none()
            || url.port_or_known_default().is_none()
            || url.query().is_some()
            || url.fragment().is_some()
            || !matches!(url.path(), "" | "/")
        {
            return Err("PROXY");
        }
        Ok(Self { url, allow_private })
    }
    /// `scheme://host:port` without credentials, safe to show or log.
    pub fn label(&self) -> String {
        format!(
            "{}://{}:{}",
            self.url.scheme(),
            self.url.host_str().unwrap_or_default(),
            self.url.port_or_known_default().unwrap_or_default()
        )
    }
    /// Resolve the proxy host once, refuse private addresses when required and
    /// pin the connection to the addresses that were checked.
    async fn resolved(&self) -> Result<Url> {
        let mut url = self.url.clone();
        if self.allow_private {
            return Ok(url);
        }
        let port = url.port_or_known_default().ok_or("PROXY")?;
        let host = url.host_str().ok_or("PROXY")?.trim_matches(['[', ']']);
        let addresses: Vec<_> = match host.parse::<IpAddr>() {
            Ok(ip) => vec![ip],
            Err(_) => timeout(Duration::from_secs(10), lookup_host((host, port)))
                .await
                .map_err(|_| "TIMEOUT")?
                .map_err(|_| "DNS")?
                .map(|a| a.ip())
                .collect(),
        };
        if addresses.is_empty() {
            return Err("DNS");
        }
        if addresses.iter().any(|ip| !public(*ip)) {
            return Err("PROXY_PRIVATE");
        }
        if url.scheme() == "https" {
            // The connection must keep the hostname for TLS verification, so it
            // cannot be pinned to the checked address. A rebinding to a private
            // host still has to present a valid certificate for that name.
            return Ok(url);
        }
        let ip = addresses[0];
        url.set_host(Some(&match ip {
            IpAddr::V4(ip) => ip.to_string(),
            IpAddr::V6(ip) => format!("[{ip}]"),
        }))
        .map_err(|_| "PROXY")?;
        Ok(url)
    }
}
tokio::task_local! {
    static PROXY: Option<Proxy>;
}
/// Run `work` with every request it makes routed through `proxy`.
pub async fn with_proxy<F: std::future::Future>(proxy: Option<Proxy>, work: F) -> F::Output {
    PROXY.scope(proxy, work).await
}
/// The proxy of the surrounding `with_proxy` scope, for code that hops to
/// another thread (task-locals do not follow `spawn_blocking`).
pub fn current_proxy() -> Option<Proxy> {
    PROXY.try_with(Clone::clone).ok().flatten()
}

pub async fn client(url: &Url, seconds: u64, local_test: bool) -> Result<Client> {
    build_client(url, seconds, local_test, false).await
}

async fn build_client(
    url: &Url,
    seconds: u64,
    local_test: bool,
    public_input: bool,
) -> Result<Client> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .no_proxy()
        .redirect(Policy::none())
        // Throughput tuning. hyper's default HTTP/2 flow-control window is
        // 64 KiB, which caps one stream at (64 KiB / RTT): ~640 KB/s at 100 ms.
        .http2_initial_stream_window_size(Some(WINDOW_STREAM))
        .http2_initial_connection_window_size(Some(WINDOW_CONNECTION))
        .http2_max_frame_size(Some(1 << 20))
        .tcp_nodelay(true)
        .tcp_keepalive(Some(Duration::from_secs(30)))
        .pool_idle_timeout(Duration::from_secs(60))
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(seconds));
    if let Some(proxy) = current_proxy() {
        // The proxy resolves the destination, so only the literal checks apply.
        validate(url)?;
        let target = proxy.resolved().await?;
        builder = builder.proxy(reqwest::Proxy::all(target).map_err(|_| "PROXY")?);
        return builder.build().map_err(|_| "NET");
    }
    if !(cfg!(test) && local_test && url.host_str() == Some("127.0.0.1") && url.scheme() == "http")
    {
        if public_input {
            validate_input(url)?;
        } else {
            validate(url)?;
        }
        if let Some(host) = url.domain() {
            let port = url.port_or_known_default().ok_or("URL")?;
            let addresses: Vec<_> = timeout(Duration::from_secs(10), lookup_host((host, port)))
                .await
                .map_err(|_| "TIMEOUT")?
                .map_err(|_| "DNS")?
                .collect();
            if addresses.is_empty() {
                return Err("DNS");
            }
            if addresses.iter().any(|a| !public(a.ip())) {
                return Err("PRIVATE");
            }
            // Use exactly the IPs we checked while retaining hostname-based TLS.
            builder = builder.resolve_to_addrs(host, &addresses);
        }
    }
    builder.build().map_err(|_| "NET")
}
// Only retry idempotent media GETs. Provider POSTs have their own quota
// and are never retried behind the user's back.
fn retry_delay(raw: Option<&str>, attempt: u32) -> Option<Duration> {
    let delay = match raw {
        None => Duration::from_secs(3 << attempt),
        Some(raw) => match raw.trim().parse::<u64>() {
            Ok(n) => Duration::from_secs(n),
            Err(_) => httpdate::parse_http_date(raw)
                .ok()?
                .duration_since(std::time::SystemTime::now())
                .unwrap_or_default(),
        },
    };
    (delay <= Duration::from_secs(65)).then_some(delay.max(Duration::from_secs(1)))
}
/// Wikimedia throttles (`429`) generic clients; its robot policy asks for a descriptive agent
/// with a way to reach the operator.
const WIKIMEDIA_UA: &str = concat!(
    "ZM-Universal-Downloader/",
    env!("CARGO_PKG_VERSION"),
    " (https://zm.io.vn)"
);

fn on_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// YouTube media hosts. A single full-file GET is throttled to roughly the
/// playback bitrate (~0.2–0.5 MiB/s for 1080p); bounded `Range` requests are not.
pub fn googlevideo(url: &Url) -> bool {
    url.domain()
        .is_some_and(|d| on_domain(d.trim_end_matches('.'), "googlevideo.com"))
}

/// Internet Archive item / derivative hosts (`archive.org`, `*.us.archive.org`, …).
pub fn archive_cdn(url: &Url) -> bool {
    url.domain()
        .is_some_and(|d| on_domain(d.trim_end_matches('.'), "archive.org"))
}

/// Bilibili DASH CDN. Needs browser UA + bilibili.com Referer; honours Range.
pub fn bilibili_cdn(url: &Url) -> bool {
    url.domain().is_some_and(|d| {
        let d = d.trim_end_matches('.');
        on_domain(d, "bilivideo.com")
            || on_domain(d, "bilivideo.cn")
            || (d.starts_with("upos-") && on_domain(d, "akamaized.net"))
    })
}

/// Media CDNs that honour bounded `Range` well enough for multi-connection fill,
/// even when they omit `Accept-Ranges`. Progressive single-stream GETs leave
/// bandwidth on the table (and YouTube actively throttles them).
pub fn range_cdn(url: &Url) -> bool {
    if googlevideo(url) || bilibili_cdn(url) {
        return true;
    }
    let Some(host) = url.domain() else {
        return false;
    };
    let host = host.trim_end_matches('.');
    // Suffix match keeps regional edges (e.g. video-*.xx.fbcdn.net) covered.
    const SUFFIXES: &[&str] = &[
        "vimeocdn.com",
        "fbcdn.net",
        "cdninstagram.com",
        "twimg.com",
        "redd.it",
        "redditmedia.com",
        "reddit.com", // v.redd.it redirects / dash hosts
        "dmcdn.net",
        "dailymotion.com",
        "sndcdn.com",
        "soundcloud.com",
        "jtvnw.net",
        "ttvnw.net",
        "tiktokcdn.com",
        "tiktokcdn-us.com",
        "tiktokv.com",
        "byteoversea.com",
        "ibyteimg.com",
        "musical.ly",
        "pinimg.com",
        "archive.org",
        "wikimedia.org",
        "googleusercontent.com",
        "ggpht.com",
        "ytimg.com",
        "akamaized.net",
        "akamaihd.net",
        "cloudfront.net",
        "fastly.net",
        "bsky.app",
        "bsky.network",
        "peertube.tv", // uncommon; instances vary
        "mixcloud.com",
        "audius.co",
        "bandcamp.com",
        "bcbits.com",
        "ted.com",
        "tedcdn.com",
        "nasa.gov",
        "s3.amazonaws.com",
    ];
    SUFFIXES.iter().any(|s| on_domain(host, s))
}

/// Request headers a host insists on, whoever makes the request. Callers' own headers win, see
/// [`with_policy`]. Cookies and credentials never come from here.
pub fn policy_headers(url: &Url) -> reqwest::header::HeaderMap {
    use reqwest::header::{HeaderValue, REFERER, USER_AGENT};
    let mut h = reqwest::header::HeaderMap::new();
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    if on_domain(host, "wikimedia.org") || on_domain(host, "wikipedia.org") {
        h.insert(USER_AGENT, HeaderValue::from_static(WIKIMEDIA_UA));
    } else if bilibili_cdn(url) {
        h.insert(USER_AGENT, HeaderValue::from_static(BROWSER_UA));
        h.insert(
            REFERER,
            HeaderValue::from_static("https://www.bilibili.com/"),
        );
    }
    h
}

/// `headers` plus the host policy for `url` (the caller's values take precedence).
/// Local-mode auth cookies from [`crate::auth::with_auth`] are added when the
/// caller did not already set `Cookie`.
pub fn with_policy(url: &Url, headers: reqwest::header::HeaderMap) -> reqwest::header::HeaderMap {
    let mut all = policy_headers(url);
    if !headers.contains_key(reqwest::header::COOKIE) {
        crate::auth::apply(url, &mut all);
    }
    all.extend(headers);
    all
}

pub async fn get(url: &Url, local_test: bool) -> Result<Response> {
    let client = client(url, 7200, local_test).await?;
    get_with(&client, url, local_test).await
}
pub async fn get_with(client: &Client, url: &Url, local_test: bool) -> Result<Response> {
    get_with_headers(client, url, local_test, reqwest::header::HeaderMap::new()).await
}
pub async fn get_with_headers(
    client: &Client,
    url: &Url,
    local_test: bool,
    headers: reqwest::header::HeaderMap,
) -> Result<Response> {
    for attempt in 0..=2 {
        let response = client
            .get(url.clone())
            .headers(with_policy(url, headers.clone()))
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(request_error)?;
        #[cfg(test)]
        if response.status().as_u16() == 429 {
            eprintln!("Retry-After: {:?}", response.headers().get("retry-after"));
        }
        if attempt >= 2 || local_test || !matches!(response.status().as_u16(), 429 | 503) {
            return Ok(response);
        }
        let Some(wait) = retry_delay(
            response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()),
            attempt,
        ) else {
            return Ok(response);
        };
        #[cfg(test)]
        if url.domain() == Some("upload.wikimedia.org") {
            eprintln!(
                "Wikimedia Media GET {:?} HTTP {} type {:?} • remaining {:?}",
                response.version(),
                response.status(),
                response.headers().get("content-type"),
                response.headers().get("x-ratelimit-remaining")
            );
        }
        drop(response);
        #[cfg(test)]
        eprintln!("Media GET throttled. Waiting {:?} before retry.", wait);
        tokio::time::sleep(wait + Duration::from_millis(250)).await;
    }
    Err("NET")
}
pub fn request_error(e: reqwest::Error) -> &'static str {
    if e.is_timeout() {
        "TIMEOUT"
    } else if e.is_connect() {
        "CONNECT"
    } else {
        "NET"
    }
}
pub fn status(code: u16) -> Result<()> {
    Err(match code {
        200..=203 => return Ok(()),
        204 => "NO_MEDIA",
        300..=399 => "REDIRECT",
        400 => "400",
        401 => "401",
        402 => "402",
        403 => "403",
        404 => "404",
        408 | 504 => "TIMEOUT",
        410 => "410",
        413 => "LIMIT",
        422 => "422",
        429 => "429",
        500..=599 => "SERVER",
        _ => "HTTP",
    })
}
pub async fn body(response: Response, limit: usize) -> Result<Vec<u8>> {
    status(response.status().as_u16())?;
    bounded_body(response, limit).await
}
pub async fn bounded_body(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err("LIMIT");
    }
    let mut data = Vec::new();
    while let Some(part) = response.chunk().await.map_err(request_error)? {
        if part.len() > limit - data.len() {
            return Err("LIMIT");
        }
        data.extend_from_slice(&part);
    }
    Ok(data)
}
/// Anonymous, DNS-pinned requests for pasted web pages. Never forward a
/// Cookie, Authorization or Referer from one redirect hop to the next.
pub async fn public_get(start: &Url) -> Result<(Response, Url)> {
    validate_input(start)?;
    let url = start.clone();
    public_follow(url, None).await
}

pub(crate) async fn public_follow(
    mut url: Url,
    mut first: Option<Response>,
) -> Result<(Response, Url)> {
    for _ in 0..=6 {
        let response = if let Some(response) = first.take() {
            response
        } else {
            build_client(&url, 7200, false, true)
                .await?
                .get(url.clone())
                .headers(policy_headers(&url))
                .header(reqwest::header::ACCEPT_ENCODING, "identity")
                .send()
                .await
                .map_err(request_error)?
        };
        if !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            status(response.status().as_u16())?;
            return Ok((response, url));
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|h| h.to_str().ok())
            .ok_or("REDIRECT")?;
        let next = url.join(location).map_err(|_| "REDIRECT")?;
        if url.scheme() == "https" && next.scheme() != "https" {
            return Err("REDIRECT");
        }
        validate_input(&next)?;
        url = next;
    }
    Err("REDIRECT")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_urls_are_validated_and_never_shown_with_credentials() {
        let p = Proxy::parse("socks5h://user:secret@proxy.example.org:1080", false).unwrap();
        assert_eq!(p.label(), "socks5h://proxy.example.org:1080");
        assert_eq!(
            Proxy::parse("proxy.example.org:8080", false)
                .unwrap()
                .label(),
            "http://proxy.example.org:8080"
        );
        assert_eq!(
            Proxy::parse("https://p.example.org:443", false)
                .unwrap()
                .label(),
            "https://p.example.org:443"
        );
        for bad in [
            "",
            "ftp://a:1",
            "http://",
            "http://a:1/path",
            "http://a:1?x=1",
            "socks5://a",
        ] {
            assert_eq!(Proxy::parse(bad, false).err(), Some("PROXY"), "{bad}");
        }
    }
    #[tokio::test]
    async fn public_servers_refuse_private_proxies() {
        let private = Proxy::parse("http://127.0.0.1:8080", false).unwrap();
        assert_eq!(private.resolved().await.err(), Some("PROXY_PRIVATE"));
        let local = Proxy::parse("http://127.0.0.1:8080", true).unwrap();
        assert!(local.resolved().await.is_ok());
    }
    #[tokio::test]
    async fn requests_inside_with_proxy_connect_through_it() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 512];
            let n = socket.read(&mut buf).await.unwrap();
            let _ = socket
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n")
                .await;
            String::from_utf8_lossy(&buf[..n])
                .lines()
                .next()
                .unwrap_or_default()
                .to_string()
        });
        let proxy = Proxy::parse(&format!("http://127.0.0.1:{port}"), true).unwrap();
        let url = Url::parse("https://media.example.org/a.mp4").unwrap();
        let result = with_proxy(Some(proxy), get(&url, false)).await;
        assert!(result.is_err());
        assert_eq!(
            seen.await.unwrap(),
            "CONNECT media.example.org:443 HTTP/1.1"
        );
    }
    #[tokio::test]
    async fn https_proxies_start_a_tls_session() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let first = tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut byte = [0u8; 1];
            socket.read_exact(&mut byte).await.unwrap();
            byte[0]
        });
        let proxy = Proxy::parse(&format!("https://127.0.0.1:{port}"), true).unwrap();
        let url = Url::parse("https://media.example.org/a.mp4").unwrap();
        assert!(with_proxy(Some(proxy), get(&url, false)).await.is_err());
        assert_eq!(first.await.unwrap(), 0x16, "TLS handshake record");
    }
    #[test]
    fn range_cdn_covers_known_media_hosts() {
        let yes = |s: &str| assert!(range_cdn(&Url::parse(s).unwrap()), "{s}");
        let no = |s: &str| assert!(!range_cdn(&Url::parse(s).unwrap()), "{s}");
        yes("https://rr5---sn-abc.googlevideo.com/videoplayback");
        yes("https://upos-sz-mirrorcosov.bilivideo.com/x.m4s");
        yes("https://upos-hz-mirrorakam.akamaized.net/x.m4s");
        yes("https://vod-progressive.akamaized.net/a.mp4");
        yes("https://video.twimg.com/ext_tw_video/1/pu/vid/720x720/a.mp4");
        yes("https://v.redd.it/abc/DASH_720.mp4");
        yes("https://ia800100.us.archive.org/1/items/x/x.mp4");
        yes("https://upload.wikimedia.org/wikipedia/commons/a.webm");
        yes("https://video-sea-2.xx.fbcdn.net/v/t42.1/a.mp4");
        no("https://evil-bilivideo.com/x");
        no("https://example.org/video.mp4");
        no("https://notwikimedia.org/x");
    }
    #[test]
    fn hosts_get_the_headers_they_insist_on() {
        let h = |s: &str| policy_headers(&Url::parse(s).unwrap());
        let wiki = h("https://upload.wikimedia.org/a.webm");
        assert!(
            wiki[reqwest::header::USER_AGENT]
                .to_str()
                .unwrap()
                .contains("zm.io.vn")
        );
        let bili = h("https://upos-sz-mirrorcosov.bilivideo.com/x.m4s");
        assert_eq!(bili[reqwest::header::USER_AGENT], BROWSER_UA);
        assert_eq!(bili[reqwest::header::REFERER], "https://www.bilibili.com/");
        assert!(h("https://upos-hz-mirrorakam.akamaized.net/x.m4s").contains_key("referer"));
        // look-alikes and unrelated hosts get nothing
        for url in [
            "https://evil-bilivideo.com/x",
            "https://bilivideo.com.example.org/x",
            "https://other.akamaized.net/x",
            "https://notwikimedia.org/x",
            "https://example.org/x",
        ] {
            assert!(h(url).is_empty(), "{url}");
        }
        // an explicit caller header beats the policy
        let mut own = reqwest::header::HeaderMap::new();
        own.insert(
            reqwest::header::REFERER,
            "https://custom.example/".parse().unwrap(),
        );
        let merged = with_policy(&Url::parse("https://x.bilivideo.com/a").unwrap(), own);
        assert_eq!(merged[reqwest::header::REFERER], "https://custom.example/");
        assert_eq!(merged[reqwest::header::USER_AGENT], BROWSER_UA);
    }

    #[test]
    fn retry_limits() {
        assert_eq!(retry_delay(Some("12"), 0), Some(Duration::from_secs(12)));
        assert!(retry_delay(Some("3600"), 0).is_none());
        assert!(retry_delay(Some("invalid"), 0).is_none());
        assert!(retry_delay(Some("Tue, 15 Nov 1994 08:12:31 GMT"), 1).is_some());
    }
    #[test]
    fn public_destinations_only() {
        for address in [
            "https://localhost./",
            "https://a.localhost",
            "https://192.168.0.1",
            "https://[::ffff:127.0.0.1]",
            "https://[::1]",
            "https://169.254.169.254",
            "https://127.1",
            "https://0x7f000001",
            "https://100.64.1.1",
            "https://user:pass@cdn.example.org/",
            "http://cdn.example.org/",
        ] {
            assert!(
                validate(&Url::parse(address).unwrap()).is_err(),
                "{address}"
            );
        }
        for address in [
            "https://api.zm.io.vn",
            "https://[2606:4700:4700::1111]",
            "https://1.1.1.1",
        ] {
            assert_eq!(validate(&Url::parse(address).unwrap()), Ok(()));
        }
    }
}
