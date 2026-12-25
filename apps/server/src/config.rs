//! Runtime configuration, read once from environment variables.
use std::{net::SocketAddr, path::PathBuf, time::Duration};
use zm_engine::{
    integration::config::{Config as ApiConfig, Secret},
    net::Proxy,
};

pub struct Config {
    /// True inside the desktop/mobile shell (one local user, files kept).
    pub local: bool,
    pub bind: SocketAddr,
    pub web_dir: PathBuf,
    pub data_dir: PathBuf,
    /// Transfers running at the same time across every visitor.
    pub max_running: usize,
    /// Jobs one IP may keep waiting in the queue (more are refused with `QUEUE_FULL`).
    pub per_ip_queue: usize,
    /// Jobs one IP may create in a rolling hour.
    pub per_ip_hourly: usize,
    /// Hard cap per file; larger transfers are cancelled with `LIMIT`.
    pub max_bytes: u64,
    /// Total bytes the server may hold for all visitors; new jobs are refused (`DISK`) beyond it.
    pub max_total: Option<u64>,
    /// Feed the update check reads: the project's latest GitHub Release by
    /// default, or a custom JSON feed (`{"version","url","notes"}`).
    pub update_url: Option<String>,
    /// How long finished jobs and their files stay on disk. `None` keeps them
    /// until the user removes them.
    pub ttl: Option<Duration>,
    /// Trust `X-Forwarded-For` / `X-Forwarded-Proto` from a reverse proxy.
    pub trust_proxy: bool,
    /// Optional server-wide provider key (ZM Autolink). Visitors may still
    /// supply their own key per request.
    pub api_key: Option<Secret>,
    pub api: ApiConfig,
    /// Operator's outbound proxy for every transfer (visitors may override it).
    pub proxy: Option<Proxy>,
}

fn var<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// Latest published (non-draft, non-prerelease) GitHub Release of this app.
pub const RELEASES_URL: &str =
    "https://api.github.com/repos/manhgdev/zm_downloader/releases/latest";

/// `ZM_UPDATE_URL` unset → GitHub Releases; `off`/`none`/`0` → disabled;
/// any other value must be an `https://` feed.
fn update_url() -> Option<String> {
    match std::env::var("ZM_UPDATE_URL") {
        Err(_) => Some(RELEASES_URL.to_owned()),
        Ok(u) => {
            let u = u.trim();
            match u.to_ascii_lowercase().as_str() {
                "" => Some(RELEASES_URL.to_owned()),
                "off" | "none" | "0" | "false" => None,
                _ => Some(u.to_owned()).filter(|u| u.starts_with("https://")),
            }
        }
    }
}

impl Config {
    /// Settings for the desktop/mobile shell: one user on loopback, files kept
    /// in `data_dir` (no expiry), no per-IP limits and no size cap.
    ///
    /// Concurrent jobs default to 8 (Hitomi-style multi-download) so local Wi‑Fi
    /// can saturate; override with `ZM_MAX_RUNNING`. Public servers keep 4.
    pub fn local(web_dir: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            local: true,
            bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            web_dir,
            data_dir,
            max_running: var("ZM_MAX_RUNNING", 8),
            per_ip_queue: 1_000_000,
            per_ip_hourly: 1_000_000,
            max_bytes: u64::MAX,
            max_total: None,
            update_url: update_url(),
            ttl: None,
            trust_proxy: false,
            api_key: None,
            api: ApiConfig::default(),
            proxy: None,
        }
    }

    pub fn from_env() -> Self {
        let web_dir = std::env::var("ZM_WEB_DIR")
            .map(PathBuf::from)
            .ok()
            .or_else(|| {
                ["apps/web", "web", "../web", "../../apps/web"]
                    .into_iter()
                    .map(PathBuf::from)
                    .find(|p| p.join("index.html").is_file())
            })
            .unwrap_or_else(|| PathBuf::from("apps/web"));
        let mut api = ApiConfig::default();
        if let Ok(base) = std::env::var("ZM_API_BASE") {
            api.base = base;
        }
        Self {
            // `ZM_LOCAL=1` runs the standalone binary as the single-user app (tests, kiosks): one shared library
            // and the "show in folder" actions. Never set it on a public server.
            local: std::env::var("ZM_LOCAL")
                .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes")),
            bind: var("ZM_BIND", "127.0.0.1:8080".parse().unwrap()),
            web_dir,
            data_dir: std::env::var("ZM_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| {
                    // Durable on purpose: finished downloads stay until their owner deletes them.
                    dirs::data_local_dir()
                        .unwrap_or_else(std::env::temp_dir)
                        .join("ZM Universal Downloader")
                        .join("web")
                }),
            max_running: var("ZM_MAX_RUNNING", 4),
            per_ip_queue: var("ZM_PER_IP_QUEUE", 50),
            per_ip_hourly: var("ZM_PER_IP_HOURLY", 40),
            max_bytes: var("ZM_MAX_BYTES", 2u64 * 1024 * 1024 * 1024),
            max_total: Some(var("ZM_MAX_TOTAL_BYTES", 0u64)).filter(|b| *b > 0),
            update_url: update_url(),
            ttl: Some(var("ZM_TTL_SECS", 0u64))
                .filter(|s| *s > 0)
                .map(Duration::from_secs),
            trust_proxy: std::env::var("ZM_TRUST_PROXY")
                .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes")),
            api_key: std::env::var("ZM_API_KEY")
                .ok()
                .filter(|k| !k.trim().is_empty())
                .map(Secret::new),
            api,
            proxy: std::env::var("ZM_PROXY")
                .ok()
                .filter(|p| !p.trim().is_empty())
                .map(|p| {
                    Proxy::parse(&p, true).unwrap_or_else(|_| {
                        eprintln!("ZM_PROXY is not a valid http://, socks5:// or socks5h:// URL");
                        std::process::exit(2)
                    })
                }),
        }
    }
}
