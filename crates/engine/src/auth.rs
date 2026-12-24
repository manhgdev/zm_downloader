//! User session cookies for local/app mode only.
//!
//! Values are never logged and never appear in API responses. The store is
//! empty on public servers (`with_auth(None, …)`), so outbound requests stay
//! anonymous there.
use reqwest::{Url, cookie::Jar, header::HeaderValue};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

const FILE: &str = "cookies.json";
const MAX_BYTES: usize = 512 * 1024;
const MAX_COOKIES: usize = 500;
const MAX_NAME: usize = 128;
const MAX_VALUE: usize = 8 * 1024;
const MAX_DOMAIN: usize = 253;

/// One cookie kept for outbound media / page requests.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cookie {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub value: String,
    pub domain: String,
    #[serde(default = "default_path")]
    pub path: String,
    /// Unix seconds; `None` means session (kept until cleared).
    #[serde(default)]
    pub expires: Option<i64>,
    #[serde(default)]
    pub secure: bool,
}

fn default_path() -> String {
    "/".into()
}

/// Redacted status of cookies for one registrable host (shown in Settings).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainStatus {
    pub domain: String,
    pub count: usize,
    pub expired: bool,
    pub platforms: Vec<&'static str>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct FileBody {
    cookies: Vec<Cookie>,
}

/// Persistent cookie jar for the local app data directory.
#[derive(Clone, Default)]
pub struct Store {
    cookies: Vec<Cookie>,
    path: Option<PathBuf>,
}

impl Store {
    /// Loads `cookies.json` under `data_dir`, or an empty store if missing.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let cookies = std::fs::read(&path)
            .ok()
            .and_then(|bytes| {
                if bytes.len() > MAX_BYTES {
                    return None;
                }
                serde_json::from_slice::<FileBody>(&bytes).ok()
            })
            .map(|b| sanitize(b.cookies))
            .unwrap_or_default();
        Self {
            cookies,
            path: Some(path),
        }
    }

    fn persist(&self) -> Result<(), &'static str> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| "IO")?;
        }
        let body = serde_json::to_vec(&FileBody {
            cookies: self.cookies.clone(),
        })
        .map_err(|_| "IO")?;
        let tmp = path.with_extension("json.tmp");
        write_private(&tmp, &body)?;
        std::fs::rename(&tmp, path).map_err(|_| "IO")?;
        Ok(())
    }

    /// Domains that currently have at least one cookie (values omitted).
    pub fn statuses(&self) -> Vec<DomainStatus> {
        let now = now_secs();
        let mut domains: Vec<String> = self
            .cookies
            .iter()
            .map(|c| normalize_domain(&c.domain))
            .filter(|d| !d.is_empty())
            .collect();
        domains.sort();
        domains.dedup();
        domains
            .into_iter()
            .map(|domain| {
                let mine: Vec<_> = self
                    .cookies
                    .iter()
                    .filter(|c| normalize_domain(&c.domain) == domain)
                    .collect();
                let count = mine.len();
                let expired = count > 0 && mine.iter().all(|c| c.expires.is_some_and(|e| e <= now));
                DomainStatus {
                    platforms: platforms_for(&domain),
                    domain,
                    count,
                    expired,
                }
            })
            .collect()
    }

    /// Replaces every cookie for `domain` (and its leading-dot form) with `cookies`.
    pub fn set_domain(&mut self, domain: &str, cookies: Vec<Cookie>) -> Result<(), &'static str> {
        let domain = normalize_domain(domain);
        if domain.is_empty() || domain.len() > MAX_DOMAIN || !valid_domain(&domain) {
            return Err("COOKIE_DOMAIN");
        }
        let cookies = sanitize(
            cookies
                .into_iter()
                .map(|mut c| {
                    c.domain = domain.clone();
                    c
                })
                .collect(),
        );
        self.cookies
            .retain(|c| normalize_domain(&c.domain) != domain);
        if self.cookies.len() + cookies.len() > MAX_COOKIES {
            return Err("COOKIE_LIMIT");
        }
        self.cookies.extend(cookies);
        self.persist()
    }

    pub fn clear_domain(&mut self, domain: &str) -> Result<(), &'static str> {
        let domain = normalize_domain(domain);
        let before = self.cookies.len();
        self.cookies
            .retain(|c| normalize_domain(&c.domain) != domain);
        if self.cookies.len() == before {
            return Err("NOT_FOUND");
        }
        self.persist()
    }

    pub fn clear_all(&mut self) -> Result<(), &'static str> {
        self.cookies.clear();
        self.persist()
    }

    /// `Cookie` header for `url`, or `None` when nothing matches / all expired.
    pub fn header_for(&self, url: &Url) -> Option<HeaderValue> {
        let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
        let path = url.path();
        let now = now_secs();
        let secure = url.scheme() == "https";
        let mut pairs = Vec::new();
        for c in &self.cookies {
            if c.expires.is_some_and(|e| e <= now) {
                continue;
            }
            if c.secure && !secure {
                continue;
            }
            if !domain_matches(&c.domain, &host) {
                continue;
            }
            if !path_matches(&c.path, path) {
                continue;
            }
            if c.name.is_empty() || c.value.is_empty() {
                continue;
            }
            pairs.push(format!("{}={}", c.name, c.value));
        }
        if pairs.is_empty() {
            return None;
        }
        let mut value = HeaderValue::from_str(&pairs.join("; ")).ok()?;
        value.set_sensitive(true);
        Some(value)
    }

    /// Seeds a reqwest [`Jar`] so extractors that read `Set-Cookie` keep user cookies too.
    pub fn seed_jar(&self, jar: &Jar, referer: &Url) {
        let host = match referer.host_str() {
            Some(h) => h.trim_end_matches('.').to_ascii_lowercase(),
            None => return,
        };
        let now = now_secs();
        for c in &self.cookies {
            if c.expires.is_some_and(|e| e <= now) || c.name.is_empty() || c.value.is_empty() {
                continue;
            }
            if !domain_matches(&c.domain, &host) {
                continue;
            }
            let domain = normalize_domain(&c.domain);
            let url = match Url::parse(&format!("https://{domain}/")) {
                Ok(u) => u,
                Err(_) => continue,
            };
            let line = format!(
                "{}={}; Domain={}; Path={}",
                c.name,
                c.value,
                domain,
                if c.path.is_empty() { "/" } else { &c.path }
            );
            jar.add_cookie_str(&line, &url);
        }
    }
}

/// Parses a Netscape `cookies.txt` export (or `#HttpOnly_` lines).
pub fn parse_netscape(text: &str) -> Result<Vec<Cookie>, &'static str> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || (line.starts_with('#') && !line.starts_with("#HttpOnly_")) {
            continue;
        }
        let (http_only, line) = if let Some(rest) = line.strip_prefix("#HttpOnly_") {
            (true, rest)
        } else {
            (false, line)
        };
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 7 {
            return Err("COOKIE_FORMAT");
        }
        let domain = normalize_domain(parts[0]);
        if domain.is_empty() || !valid_domain(&domain) {
            return Err("COOKIE_DOMAIN");
        }
        let path = if parts[2].is_empty() {
            "/".into()
        } else {
            parts[2].to_owned()
        };
        let secure = parts[3].eq_ignore_ascii_case("TRUE");
        let expires = parts[4].parse::<i64>().ok().filter(|&e| e > 0);
        let name = parts[5].to_owned();
        let value = parts[6..].join("\t");
        if name.is_empty() || name.len() > MAX_NAME || value.len() > MAX_VALUE {
            return Err("COOKIE_FORMAT");
        }
        let _ = http_only; // stored for completeness; Cookie header does not need the flag
        out.push(Cookie {
            name,
            value,
            domain,
            path,
            expires,
            secure,
        });
        if out.len() > MAX_COOKIES {
            return Err("COOKIE_LIMIT");
        }
    }
    if out.is_empty() {
        return Err("COOKIE_EMPTY");
    }
    Ok(sanitize(out))
}

/// Parses a browser `Cookie` request header for one host (`a=1; b=2`).
pub fn parse_header(domain: &str, header: &str) -> Result<Vec<Cookie>, &'static str> {
    let domain = normalize_domain(domain);
    if domain.is_empty() || !valid_domain(&domain) {
        return Err("COOKIE_DOMAIN");
    }
    let header = header.trim();
    if header.is_empty() || header.len() > MAX_BYTES {
        return Err("COOKIE_EMPTY");
    }
    let mut out = Vec::new();
    for part in header.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (name, value) = part.split_once('=').ok_or("COOKIE_FORMAT")?;
        let name = name.trim();
        let value = value.trim();
        if name.is_empty() || name.len() > MAX_NAME || value.len() > MAX_VALUE {
            return Err("COOKIE_FORMAT");
        }
        if name.eq_ignore_ascii_case("expires")
            || name.eq_ignore_ascii_case("path")
            || name.eq_ignore_ascii_case("domain")
            || name.eq_ignore_ascii_case("max-age")
            || name.eq_ignore_ascii_case("samesite")
            || name.eq_ignore_ascii_case("secure")
            || name.eq_ignore_ascii_case("httponly")
        {
            continue;
        }
        out.push(Cookie {
            name: name.to_owned(),
            value: value.to_owned(),
            domain: domain.clone(),
            path: "/".into(),
            expires: None,
            secure: true,
        });
        if out.len() > MAX_COOKIES {
            return Err("COOKIE_LIMIT");
        }
    }
    if out.is_empty() {
        return Err("COOKIE_EMPTY");
    }
    Ok(out)
}

/// Well-known HTTPS URL used to smoke-test that cookies are accepted.
pub fn probe_url(domain: &str) -> Option<Url> {
    let domain = normalize_domain(domain);
    if domain.is_empty() || !valid_domain(&domain) {
        return None;
    }
    let path = match platforms_for(&domain).first().copied() {
        Some("YouTube") => "/account",
        Some("Bilibili") => "/",
        Some("Facebook") | Some("Instagram") | Some("Threads") => "/",
        Some("X") => "/home",
        Some("SoundCloud") => "/you/library",
        Some("Reddit") => "/",
        _ => "/",
    };
    Url::parse(&format!("https://{domain}{path}")).ok()
}

fn platforms_for(domain: &str) -> Vec<&'static str> {
    zm_core::source::SOCIAL
        .iter()
        .filter_map(|(name, domains)| {
            domains
                .iter()
                .any(|d| domain == *d || domain.ends_with(&format!(".{d}")))
                .then_some(*name)
        })
        .collect()
}

fn sanitize(mut cookies: Vec<Cookie>) -> Vec<Cookie> {
    cookies.retain(|c| {
        !c.name.is_empty()
            && c.name.len() <= MAX_NAME
            && c.value.len() <= MAX_VALUE
            && !normalize_domain(&c.domain).is_empty()
            && valid_domain(&normalize_domain(&c.domain))
    });
    for c in &mut cookies {
        c.domain = normalize_domain(&c.domain);
        if c.path.is_empty() {
            c.path = "/".into();
        }
    }
    cookies.truncate(MAX_COOKIES);
    cookies
}

fn normalize_domain(raw: &str) -> String {
    let d = raw
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    d.strip_prefix("www.").map(str::to_owned).unwrap_or(d)
}

fn valid_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= MAX_DOMAIN
        && !domain.contains('/')
        && !domain.contains(' ')
        && domain.contains('.')
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

fn domain_matches(cookie_domain: &str, host: &str) -> bool {
    let d = normalize_domain(cookie_domain);
    host == d || host.ends_with(&format!(".{d}"))
}

fn path_matches(cookie_path: &str, request_path: &str) -> bool {
    let p = if cookie_path.is_empty() {
        "/"
    } else {
        cookie_path
    };
    request_path.starts_with(p)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| "IO")?;
        use std::io::Write;
        file.write_all(bytes).map_err(|_| "IO")?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, bytes).map_err(|_| "IO")?;
    }
    Ok(())
}

tokio::task_local! {
    static AUTH: Option<Arc<Store>>;
}

/// Run `work` with every outbound request able to attach cookies from `store`.
pub async fn with_auth<F: std::future::Future>(store: Option<Arc<Store>>, work: F) -> F::Output {
    AUTH.scope(store, work).await
}

/// Cookie store of the surrounding [`with_auth`] scope (empty outside local mode).
pub fn current() -> Option<Arc<Store>> {
    AUTH.try_with(Clone::clone).ok().flatten()
}

/// Merge the current auth `Cookie` header into `headers` when the caller did not set one.
pub fn apply(url: &Url, headers: &mut reqwest::header::HeaderMap) {
    if headers.contains_key(reqwest::header::COOKIE) {
        return;
    }
    if let Some(store) = current()
        && let Some(cookie) = store.header_for(url)
    {
        headers.insert(reqwest::header::COOKIE, cookie);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::COOKIE;

    #[test]
    fn parses_netscape_and_header() {
        let text = "\
# Netscape HTTP Cookie File
.youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tabc123
.youtube.com\tTRUE\t/\tTRUE\t1893456000\tHSID\tdef456
";
        let cookies = parse_netscape(text).unwrap();
        assert_eq!(cookies.len(), 2);
        assert_eq!(cookies[0].domain, "youtube.com");
        assert_eq!(cookies[0].name, "SID");
        assert_eq!(cookies[0].value, "abc123");

        let header = parse_header("www.bilibili.com", "SESSDATA=xx; bili_jct=yy").unwrap();
        assert_eq!(header.len(), 2);
        assert_eq!(header[0].domain, "bilibili.com");
        assert!(parse_header("bilibili.com", "").is_err());
        assert!(parse_netscape("# only a comment\n").is_err());
    }

    #[test]
    fn header_for_matches_subdomains_and_skips_expired() {
        let mut store = Store::default();
        store
            .set_domain(
                "example.com",
                vec![
                    Cookie {
                        name: "ok".into(),
                        value: "1".into(),
                        domain: "example.com".into(),
                        path: "/".into(),
                        expires: Some(4_102_444_800), // 2100
                        secure: true,
                    },
                    Cookie {
                        name: "old".into(),
                        value: "2".into(),
                        domain: "example.com".into(),
                        path: "/".into(),
                        expires: Some(1),
                        secure: true,
                    },
                ],
            )
            .unwrap();
        let url = Url::parse("https://www.example.com/watch").unwrap();
        let h = store.header_for(&url).unwrap();
        assert!(h.is_sensitive());
        assert_eq!(h.to_str().unwrap(), "ok=1");
        assert!(
            store
                .header_for(&Url::parse("https://other.com/").unwrap())
                .is_none()
        );
    }

    #[test]
    fn statuses_never_expose_values() {
        let mut store = Store::default();
        store
            .set_domain(
                "youtube.com",
                parse_header("youtube.com", "SID=secret-value").unwrap(),
            )
            .unwrap();
        let json = serde_json::to_string(&store.statuses()).unwrap();
        assert!(json.contains("youtube.com"));
        assert!(json.contains("YouTube"));
        assert!(!json.contains("secret-value"));
        assert!(!json.contains("SID"));
    }

    #[test]
    fn apply_sets_sensitive_cookie_once() {
        let mut store = Store::default();
        store
            .set_domain("example.com", parse_header("example.com", "a=1").unwrap())
            .unwrap();
        let url = Url::parse("https://example.com/").unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(with_auth(Some(Arc::new(store)), async {
            let mut headers = reqwest::header::HeaderMap::new();
            apply(&url, &mut headers);
            let c = headers.get(COOKIE).unwrap();
            assert!(c.is_sensitive());
            assert_eq!(c.to_str().unwrap(), "a=1");
            headers.insert(COOKIE, HeaderValue::from_static("keep=me"));
            apply(&url, &mut headers);
            assert_eq!(headers.get(COOKIE).unwrap(), "keep=me");
        }));
    }

    #[test]
    fn persist_roundtrip_under_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::load(dir.path());
        store
            .set_domain(
                "soundcloud.com",
                parse_header("soundcloud.com", "oauth_token=t").unwrap(),
            )
            .unwrap();
        let again = Store::load(dir.path());
        assert_eq!(again.statuses().len(), 1);
        assert_eq!(again.statuses()[0].domain, "soundcloud.com");
        assert!(!again.statuses()[0].expired);
        let url = Url::parse("https://soundcloud.com/you").unwrap();
        assert!(again.header_for(&url).is_some());
    }
}
