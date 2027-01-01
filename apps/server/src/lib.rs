//! ZM server: static web app + landing, and the download API that runs the
//! same `zm-engine` on every platform. Used by the `zm-server` binary and
//! embedded by the desktop/mobile shell.
mod api;
mod clipboard;
mod collection_export;
pub mod config;
mod jobs;
mod reveal;

use axum::{
    Router,
    http::{HeaderName, HeaderValue},
    middleware,
    routing::{get, post},
};
use std::{net::SocketAddr, time::Duration};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

/// Builds the router (API under `/api`, static files for everything else) and
/// starts the cleanup task. Must be called inside a Tokio runtime.
pub fn router(cfg: config::Config) -> Router {
    router_with_files(cfg).0
}

/// Read-only access to completed local jobs for native file operations.
#[derive(Clone)]
pub struct NativeFiles(std::sync::Arc<jobs::Store>);

impl NativeFiles {
    pub fn paths(&self, ids: &[usize]) -> Result<Vec<std::path::PathBuf>, &'static str> {
        if !self.0.cfg.local {
            return Err("LOCAL_ONLY");
        }
        if ids.is_empty() || ids.len() > 200 {
            return Err("LIMIT");
        }
        ids.iter()
            .map(|id| {
                let v = self.0.get("local", *id).ok_or("NOT_FOUND")?;
                let path = v
                    .file
                    .filter(|_| v.job.state == zm_core::State::Done)
                    .ok_or("STATE")?;
                let real = reveal::inside(&self.0.cfg.data_dir, &path)
                    .filter(|p| p.is_file())
                    .ok_or("GONE")?;
                Ok(reveal::shown(&path, real))
            })
            .collect()
    }

    pub fn thumb_path(&self, id: usize) -> Option<std::path::PathBuf> {
        if !self.0.cfg.local {
            return None;
        }
        let v = self.0.get("local", id)?;
        if v.job.state != zm_core::State::Done {
            return None;
        }
        let path = jobs::thumb_file(&self.0.cfg.data_dir, id)?;
        reveal::inside(&self.0.cfg.data_dir, &path).filter(|p| p.is_file())
    }
}

/// Builds the app router and a handle that resolves job IDs to finished local files.
pub fn router_with_files(cfg: config::Config) -> (Router, NativeFiles) {
    let web = cfg.web_dir.clone();
    let store = jobs::Store::new(cfg);
    {
        let s = store.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                s.sweep();
            }
        });
    }
    let api = Router::new()
        .route("/health", get(api::health))
        .route("/update", get(api::update))
        .route("/jobs", get(api::list).post(api::create))
        .route("/jobs/{id}", axum::routing::delete(api::remove))
        .route("/jobs/{id}/file", get(api::file))
        .route("/jobs/{id}/probe", get(api::probe))
        .route("/jobs/{id}/reveal", post(api::reveal))
        .route("/jobs/{id}/open", post(api::open))
        .route("/reveal-dir", post(api::reveal_dir))
        .route("/clipboard", get(api::clipboard))
        .route("/jobs/{id}/{action}", post(api::act))
        .route("/analyze", post(api::analyze))
        .route("/collections", post(api::collection))
        .route("/discover", post(api::discover))
        .route("/provider/test", post(api::provider_test))
        .route("/proxy/test", post(api::proxy_test))
        .route("/cookies", get(api::cookies_list).post(api::cookies_put))
        .route("/cookies/clear", post(api::cookies_delete))
        .route("/cookies/test", post(api::cookies_test))
        .layer(middleware::from_fn_with_state(store.clone(), api::session))
        // Cookie imports may be a full Netscape dump; still capped in the handler.
        .layer(axum::extract::DefaultBodyLimit::max(600 * 1024))
        .with_state(store.clone());
    let header = |n: &'static str, v: &'static str| {
        SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static(n),
            HeaderValue::from_static(v),
        )
    };
    let router = Router::new()
        .nest("/api", api)
        .fallback_service(ServeDir::new(web).append_index_html_on_directories(true))
        // WebView otherwise keeps a stale app.js across rebuilds on the fixed loopback port.
        .layer(header("cache-control", "no-store"))
        .layer(header("x-content-type-options", "nosniff"))
        .layer(header("referrer-policy", "strict-origin-when-cross-origin"))
        .layer(header("x-frame-options", "DENY"));
    (router, NativeFiles(store))
}

/// Binds `bind` and serves `router` until `shutdown` resolves.
pub async fn serve(
    bind: SocketAddr,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(bind).await?;
    serve_on(listener, router, shutdown).await
}

pub async fn serve_on(
    listener: tokio::net::TcpListener,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
}

#[cfg(test)]
mod native_tests {
    use super::*;
    #[tokio::test]
    async fn native_files_resolve_only_completed_local_jobs() {
        let dir = std::env::temp_dir().join(format!("zm-native-files-{}", uuid::Uuid::new_v4()));
        let folder = dir.join("7/1");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("ZM-clip-Auto-0123456789.mp4");
        std::fs::write(&path, b"local fixture").unwrap();
        let (_, files) = router_with_files(config::Config::local(".".into(), dir.clone()));
        assert_eq!(
            files.paths(&[7]).unwrap()[0].canonicalize().unwrap(),
            path.canonicalize().unwrap()
        );
        assert_eq!(files.paths(&[]), Err("LIMIT"));
        assert_eq!(files.paths(&[999]), Err("NOT_FOUND"));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(files.paths(&[7]), Err("GONE"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
