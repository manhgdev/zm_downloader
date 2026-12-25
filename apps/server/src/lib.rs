//! ZM server: static web app + landing, and the download API that runs the
//! same `zm-engine` on every platform. Used by the `zm-server` binary and
//! embedded by the desktop/mobile shell.
mod api;
mod clipboard;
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
        .route("/jobs/{id}/reveal", post(api::reveal))
        .route("/jobs/{id}/open", post(api::open))
        .route("/reveal-dir", post(api::reveal_dir))
        .route("/clipboard", get(api::clipboard))
        .route("/jobs/{id}/{action}", post(api::act))
        .route("/analyze", post(api::analyze))
        .route("/discover", post(api::discover))
        .route("/provider/test", post(api::provider_test))
        .route("/proxy/test", post(api::proxy_test))
        .route("/cookies", get(api::cookies_list).post(api::cookies_put))
        .route("/cookies/clear", post(api::cookies_delete))
        .route("/cookies/test", post(api::cookies_test))
        .layer(middleware::from_fn_with_state(store.clone(), api::session))
        // Cookie imports may be a full Netscape dump; still capped in the handler.
        .layer(axum::extract::DefaultBodyLimit::max(600 * 1024))
        .with_state(store);
    let header = |n: &'static str, v: &'static str| {
        SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static(n),
            HeaderValue::from_static(v),
        )
    };
    Router::new()
        .nest("/api", api)
        .fallback_service(ServeDir::new(web).append_index_html_on_directories(true))
        // WebView otherwise keeps a stale app.js across rebuilds on the fixed loopback port.
        .layer(header("cache-control", "no-store"))
        .layer(header("x-content-type-options", "nosniff"))
        .layer(header("referrer-policy", "strict-origin-when-cross-origin"))
        .layer(header("x-frame-options", "DENY"))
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
