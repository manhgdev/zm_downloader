//! One UI for every platform: `apps/web` is the only interface. This shell
//! starts the same `zm-server` on a loopback port the app alone knows and
//! opens it in the system WebView, so the web, desktop and mobile apps cannot
//! drift apart. The engine runs on the device, so nothing is uploaded.
use std::path::PathBuf;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
mod native;
use zm_server::{config::Config, router_with_files, serve_on};

/// Finds the bundled `web` folder; falls back to the repository copy in dev.
#[cfg(desktop)]
fn web_dir(app: &tauri::App) -> std::io::Result<PathBuf> {
    let bundled = app.path().resource_dir().ok().map(|d| d.join("web"));
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../web");
    std::env::var("ZM_WEB_DIR")
        .map(PathBuf::from)
        .into_iter()
        .chain(bundled)
        .chain([repo.clone()])
        .find(|p| p.join("index.html").is_file())
        .ok_or_else(|| std::io::Error::other("missing web/index.html"))
}

/// APK assets are not filesystem paths. Materialize the embedded frontend
/// in private storage so ServeDir can serve it over the same origin as /api.
#[cfg(mobile)]
fn web_dir(app: &tauri::App) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let web = app.path().app_cache_dir()?.join("web");
    let assets = app.asset_resolver();
    for (key, _) in assets.iter() {
        let path = web.join(key.trim_start_matches('/'));
        let asset = assets
            .get(key.into_owned())
            .ok_or_else(|| std::io::Error::other("missing embedded asset"))?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, asset.bytes())?;
    }
    if !web.join("index.html").is_file() {
        return Err("missing embedded frontend".into());
    }
    Ok(web)
}

/// Finished files land here, in the user's Downloads folder when there is one.
fn data_dir(app: &tauri::App) -> PathBuf {
    let base = app
        .path()
        .download_dir()
        .or_else(|_| app.path().app_data_dir())
        .unwrap_or_else(|_| std::env::temp_dir());
    base.join("ZM Universal Downloader")
}

/// Links that ask for a new window (watch a video, get an update) open in the user's own browser.
#[cfg(desktop)]
fn open_externally(url: &tauri::Url) {
    if !matches!(url.scheme(), "http" | "https") {
        return;
    }
    let url = url.as_str();
    #[cfg(target_os = "macos")]
    let child = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let child = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let child = std::process::Command::new("xdg-open").arg(url).spawn();
    let _ = child;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            native::open_external,
            native::native_drag
        ])
        .setup(|app| {
            let cfg = Config::local(web_dir(app)?, data_dir(app));
            // A stable port keeps the page's own storage (language) between launches; fall back to any free one.
            let listener = tauri::async_runtime::block_on(async {
                match tokio::net::TcpListener::bind(("127.0.0.1", 47831)).await {
                    Ok(l) => Ok(l),
                    Err(_) => tokio::net::TcpListener::bind(cfg.bind).await,
                }
            })?;
            let port = listener.local_addr()?.port();
            let (router, files) = tauri::async_runtime::block_on(async { router_with_files(cfg) });
            app.manage(native::Bridge {
                origin: format!("http://127.0.0.1:{port}"),
                files,
            });
            tauri::async_runtime::spawn(async move {
                let _ = serve_on(listener, router, std::future::pending()).await;
            });
            let url = format!("http://127.0.0.1:{port}/").parse()?;
            let origin = format!("http://127.0.0.1:{port}");
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("ZM Universal Downloader")
                // Dropping a local file back into the WebView must not replace the UI.
                // Public source links open through the native opener instead.
                .on_navigation(move |url| url.origin().ascii_serialization() == origin);
            #[cfg(desktop)]
            let window = window
                .inner_size(1280.0, 820.0)
                .min_inner_size(360.0, 560.0)
                .disable_drag_drop_handler()
                .on_new_window(|url, _| {
                    open_externally(&url);
                    tauri::webview::NewWindowResponse::Deny
                });
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run the ZM shell");
}
