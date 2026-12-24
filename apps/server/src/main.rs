//! ZM web server binary; see the library for the implementation.
use zm_server::{config::Config, router, serve};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().init();
    let cfg = Config::from_env();
    let bind = cfg.bind;
    if !cfg.web_dir.join("index.html").is_file() {
        eprintln!(
            "web directory not found: {} (set ZM_WEB_DIR)",
            cfg.web_dir.display()
        );
        std::process::exit(2);
    }
    println!("ZM web server on http://{bind}");
    if let Err(e) = serve(bind, router(cfg), async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    {
        eprintln!("cannot serve on {bind}: {e}");
        std::process::exit(2);
    }
}
