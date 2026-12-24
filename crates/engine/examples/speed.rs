//! Measure the real download path (same code as the app).
//!
//! cargo run --release -p zm-engine --example speed -- <https-url> [more urls…]
//! ZM_CONNECTIONS=1 cargo run --release -p zm-engine --example speed -- <url>   # single connection
use std::time::{Duration, Instant};
use tokio::sync::watch;
use zm_core::{Job, State, source::Route};
use zm_engine::transfer::{self, Control};

#[tokio::main]
async fn main() {
    let urls: Vec<String> = std::env::args().skip(1).collect();
    // ZM_BENCH_SECS=15: stop after 15 s and report the average (for huge files).
    let limit = std::env::var("ZM_BENCH_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_secs);
    if urls.is_empty() {
        eprintln!("usage: speed <https-url>…");
        std::process::exit(2);
    }
    let dir = std::env::temp_dir().join("zm-speed");
    let _ = std::fs::remove_dir_all(&dir);
    if std::env::var_os("ZM_RAW").is_some() {
        // Network only: no media validation, any ranged file (e.g. a .bin test file).
        for raw in &urls {
            raw_transfer(raw, limit).await;
        }
        return;
    }
    for (id, raw) in urls.iter().enumerate() {
        let job = Job {
            id,
            title: String::new(),
            quality: "Auto",
            route: Route::Auto,
            source: String::new(),
            url: zm_core::parse(raw).expect("url"),
            state: State::Queued,
            bytes: 0,
            total: None,
            speed: 0,
        };
        let (tx, rx) = watch::channel((0u64, None));
        let (ctl, ctl_rx) = watch::channel(Control::Play);
        let started = Instant::now();
        let work = tokio::spawn(transfer::run_with_thumb(
            job,
            None,
            None,
            Some(dir.clone()),
            tx,
            ctl_rx,
        ));
        let mut last = (0u64, Instant::now());
        let mut peak = 0u64;
        while !work.is_finished() {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if last.1.elapsed() < Duration::from_secs(1) {
                continue;
            }
            let (bytes, total) = *rx.borrow();
            let dt = last.1.elapsed().as_secs_f64();
            eprintln!(
                "  {:>7.1} MiB / {:>7.1} MiB   {:>6.2} MiB/s",
                bytes as f64 / 1048576.0,
                total.unwrap_or(0) as f64 / 1048576.0,
                (bytes.saturating_sub(last.0)) as f64 / 1048576.0 / dt
            );
            last = (bytes, Instant::now());
            peak = peak.max(bytes);
            if limit.is_some_and(|l| started.elapsed() >= l) {
                let _ = ctl.send(Control::Cancel);
            }
        }
        let (outcome, _) = work.await.unwrap();
        let secs = started.elapsed().as_secs_f64();
        if limit.is_some() {
            println!(
                "{raw}\n  {:.1} MiB in {secs:.1}s = {:.2} MiB/s average ({:?})",
                peak as f64 / 1048576.0,
                peak as f64 / 1048576.0 / secs,
                outcome.as_ref().err()
            );
            continue;
        }
        match outcome {
            Ok(path) => {
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                println!(
                    "{raw}\n  OK {:.1} MiB in {secs:.2}s = {:.2} MiB/s",
                    size as f64 / 1048576.0,
                    size as f64 / 1048576.0 / secs
                );
            }
            Err(code) => println!("{raw}\n  FAIL {code} after {secs:.2}s"),
        }
    }
    if std::env::var_os("ZM_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

async fn raw_transfer(raw: &str, limit: Option<Duration>) {
    use std::sync::{Arc, atomic::AtomicU64};
    use zm_engine::{fast, net};
    let url = zm_core::parse(raw).expect("url");
    let client = net::client(&url, 600, false).await.expect("client");
    let probe = client
        .get(url.clone())
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await
        .expect("probe");
    let total: u64 = probe
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit('/').next())
        .and_then(|v| v.parse().ok())
        .expect("server did not answer 206 with Content-Range");
    let file = Arc::new(tempfile::tempfile().expect("tmp"));
    file.set_len(total).unwrap();
    let (tx, rx) = watch::channel((0u64, None));
    let done = AtomicU64::new(0);
    let headers = reqwest::header::HeaderMap::new();
    let src = fast::Source {
        url: &url,
        headers: &headers,
        local_test: false,
    };
    let expected = AtomicU64::new(total);
    let progress = fast::Progress {
        done: &done,
        tx: &tx,
        total: Some(&expected),
        mine: None,
    };
    let started = Instant::now();
    let work = fast::fill(&src, file, 0, total, &progress);
    tokio::pin!(work);
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut last = 0u64;
    let result = loop {
        tokio::select! {
            r = &mut work => break r,
            _ = tick.tick() => {
                let b = rx.borrow().0;
                if started.elapsed() >= limit.unwrap_or(Duration::from_secs(3600)) {
                    println!("{raw}\n  stopped at {:.1}s: {:.1} MiB with {} connection(s) = {:.2} MiB/s average",
                        started.elapsed().as_secs_f64(), b as f64 / 1048576.0, fast::connections(),
                        b as f64 / 1048576.0 / started.elapsed().as_secs_f64());
                    return;
                }
                eprintln!("  {:>7.1} MiB   {:>6.2} MiB/s", b as f64 / 1048576.0, (b - last) as f64 / 1048576.0);
                last = b;
            }
        }
    };
    let secs = started.elapsed().as_secs_f64();
    println!(
        "{raw}\n  {:?} {:.1} MiB with {} connection(s) in {secs:.2}s = {:.2} MiB/s",
        result,
        total as f64 / 1048576.0,
        fast::connections(),
        total as f64 / 1048576.0 / secs
    );
}
