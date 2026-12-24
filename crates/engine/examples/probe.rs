//! Prints what the native extractor resolves for a URL, then tries every candidate URL with the
//! headers the downloader would send. Debug aid: `cargo run -p zm-engine --example probe -- <url>`.
use zm_engine::{native, net};

#[tokio::main]
async fn main() {
    let raw = std::env::args().nth(1).expect("url");
    let url = zm_core::parse(&raw).expect("valid url");
    match zm_engine::title::lookup(&url).await {
        Some(m) => println!("title lookup: {:?}", m),
        None => println!("title lookup: none"),
    }
    let resolved = if zm_engine::archive::item_id(&url).is_some() {
        zm_engine::archive::resolve(&url).await
    } else {
        native::resolve(&url, "Auto").await
    };
    let media = match resolved {
        Ok(m) => m,
        Err(e) => {
            println!("resolve failed: {e}");
            return;
        }
    };
    println!("title: {}", media.title);
    for f in media.formats.iter().take(12) {
        let headers = media
            .context
            .as_ref()
            .map(|c| c.headers(&f.url))
            .unwrap_or_default();
        let status = async {
            let client = net::client(&f.url, 30, false).await?;
            let res = net::get_with_headers(&client, &f.url, false, headers.clone()).await?;
            Ok::<_, &'static str>((res.status().as_u16(), res.content_length()))
        }
        .await;
        println!(
            "{:?} {} {}p {:?} {} hdrs={} -> {:?}",
            f.kind,
            f.extension,
            f.height,
            f.with_audio,
            if std::env::var_os("PROBE_URLS").is_some() {
                f.url.as_str()
            } else {
                f.url.host_str().unwrap_or_default()
            },
            headers.len(),
            status
        );
    }
}
