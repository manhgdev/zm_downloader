//! Anonymous public web media discovery. No scripts are executed.
use crate::{
    integration::clean,
    media,
    net::{self, Result},
};
use dom_query::Document;
use reqwest::Url;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Clone, Debug)]
pub struct Item {
    pub url: String,
    pub source: String,
    pub title: String,
    pub thumb: Option<String>,
    pub format: String,
    pub quality: String,
}

fn link(base: &Url, raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with('#') {
        return None;
    }
    let mut url = base.join(raw).ok()?;
    if base.scheme() == "https" && url.scheme() != "https" {
        return None;
    }
    net::validate_input(&url).ok()?;
    url.set_fragment(None);
    Some(url)
}

fn ext(url: &Url) -> String {
    let suffix = url
        .path()
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match suffix.as_str() {
        "mp4" | "webm" | "mp3" | "m4a" | "m3u8" | "mpd" | "mov" | "flac" | "ogg" | "wav"
        | "jpg" | "jpeg" | "png" | "gif" | "webp" => suffix,
        _ => String::new(),
    }
}

pub fn item(url: &Url, title: &str, thumb: Option<&str>, format: &str, quality: &str) -> Item {
    let source = url.host_str().unwrap_or_default().to_string();
    let title = if title.trim().is_empty() {
        url.path_segments()
            .and_then(|mut p| p.rfind(|x| !x.is_empty()))
            .unwrap_or(&source)
    } else {
        title
    };
    Item {
        url: url.to_string(),
        title: clean(title, 180),
        source,
        thumb: thumb.map(String::from),
        format: clean(format, 32),
        quality: clean(quality, 32),
    }
}

#[derive(Default)]
struct Page {
    items: Vec<Item>,
    frames: Vec<Url>,
}

impl Page {
    fn add(&mut self, base: &Url, raw: &str, title: &str, thumb: Option<&str>, quality: &str) {
        if self.items.len() >= 128 {
            return;
        }
        let Some(url) = link(base, raw) else { return };
        if url == *base || self.items.iter().any(|i| i.url == url.as_str()) {
            return;
        }
        self.items
            .push(item(&url, title, thumb, &ext(&url), quality));
    }
    fn json(&mut self, base: &Url, v: &Value, title: &str, thumb: Option<&str>) {
        match v {
            Value::Array(list) => {
                for entry in list {
                    self.json(base, entry, title, thumb);
                }
            }
            Value::Object(obj) => {
                let title = v["name"].as_str().unwrap_or(title);
                let image = v["thumbnailUrl"]
                    .as_str()
                    .or_else(|| v["thumbnailUrl"][0].as_str())
                    .and_then(|u| link(base, u));
                let thumb = image.as_ref().map(Url::as_str).or(thumb);
                if let Some(raw) = v["contentUrl"].as_str() {
                    self.add(base, raw, title, thumb, "");
                }
                if let Some(raw) = v["embedUrl"].as_str() {
                    self.frame(base, raw);
                }
                for nested in obj.values() {
                    self.json(base, nested, title, thumb);
                }
            }
            _ => {}
        }
    }
    fn frame(&mut self, base: &Url, raw: &str) {
        if self.frames.len() < 4
            && let Some(url) = link(base, raw)
            && url != *base
            && !self.frames.contains(&url)
        {
            self.frames.push(url);
        }
    }
}

fn parse(base: &Url, html: &str) -> Result<Page> {
    let doc = Document::from(html);
    let document_base = doc
        .select_single("base[href]")
        .attr("href")
        .and_then(|href| link(base, &href));
    let base = document_base.as_ref().unwrap_or(base);
    let meta = |s: &str| doc.select_single(s).attr("content").map(|x| x.to_string());
    if doc.select_single("input[type=password]").exists()
        && !doc.select_single("video,audio").exists()
    {
        return Err("ACCESS");
    }
    let title = meta("meta[property='og:title']")
        .unwrap_or_else(|| doc.select_single("title").text().to_string());
    let poster = meta("meta[property='og:image'],meta[name='twitter:image']")
        .or_else(|| {
            doc.select_single("video[poster]")
                .attr("poster")
                .map(|v| v.to_string())
        })
        .and_then(|v| link(base, &v));
    let thumb = poster.as_ref().map(Url::as_str);
    let mut page = Page::default();
    const MEDIA: &str = "video[src],audio[src],video source[src],audio source[src],
        meta[property='og:video'],meta[property='og:video:url'],meta[property='og:video:secure_url'],
        meta[property='og:audio'],meta[property='og:audio:url'],meta[property='og:audio:secure_url'],
        meta[name='twitter:player:stream']";
    for n in doc.select(MEDIA).iter() {
        if let Some(raw) = n.attr("src").or_else(|| n.attr("content")) {
            let quality = n
                .attr("label")
                .or_else(|| n.attr("res"))
                .or_else(|| n.attr("height"))
                .or_else(|| n.parent().attr("height"))
                .unwrap_or_default();
            page.add(base, &raw, &title, thumb, &quality);
        }
    }
    for n in doc.select("script[type='application/ld+json']").iter() {
        if let Ok(v) = serde_json::from_str::<Value>(&n.text()) {
            page.json(base, &v, &title, thumb);
        }
    }
    for n in doc.select("iframe[src]").iter() {
        if let Some(raw) = n.attr("src") {
            page.frame(base, &raw);
        }
    }
    for n in doc.select("a[href]").iter() {
        if let Some(raw) = n.attr("href")
            && let Some(url) = link(base, &raw)
            && !ext(&url).is_empty()
        {
            page.add(base, &raw, &n.text(), thumb, "");
        }
    }
    if page.items.is_empty() && page.frames.is_empty() && zm_core::source::platform(base).is_none()
    {
        if let Some(raw) = thumb {
            page.add(base, raw, &title, thumb, "");
        }
        for n in doc.select("img[src]").iter().take(128) {
            if let Some(raw) = n.attr("src")
                && !n.is("[width='1'],[height='1']")
            {
                page.add(
                    base,
                    &raw,
                    &n.attr("alt")
                        .map(|x| x.to_string())
                        .unwrap_or_else(|| title.clone()),
                    thumb,
                    "",
                );
            }
        }
    }
    Ok(page)
}

async fn inspect(url: &Url) -> Result<Page> {
    let (mut response, base) = net::public_get(url).await?;
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if base != *url && crate::native::recognized(&base) && ext(&base).is_empty() {
        return Ok(Page {
            items: vec![item(&base, "", None, "page", "")],
            ..Page::default()
        });
    }
    if mime.contains("html") {
        let bytes = net::body(response, 4 * 1024 * 1024).await?;
        return parse(&base, &String::from_utf8_lossy(&bytes));
    }
    let mut bytes = vec![];
    while bytes.len() < 512
        && let Some(chunk) = response.chunk().await.map_err(net::request_error)?
    {
        bytes.extend_from_slice(&chunk);
    }
    let text = String::from_utf8_lossy(&bytes);
    let format = if text.trim_start().starts_with("#EXTM3U") {
        "m3u8"
    } else if text.contains("<MPD") {
        "mpd"
    } else if text.trim_start().starts_with('<') {
        while let Some(chunk) = response.chunk().await.map_err(net::request_error)? {
            if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
                return Err("LIMIT");
            }
            bytes.extend_from_slice(&chunk);
        }
        return parse(&base, &String::from_utf8_lossy(&bytes));
    } else {
        media::extension(&bytes, &mime, &ext(&base))?
    };
    Ok(Page {
        items: vec![item(&base, "", None, format, "")],
        ..Page::default()
    })
}

pub async fn analyze(url: &Url) -> Result<Vec<Item>> {
    tokio::time::timeout(std::time::Duration::from_secs(35), async {
        let mut page = inspect(url).await?;
        for frame in page.frames {
            if page.items.len() >= 128 {
                break;
            }
            let items = if crate::native::recognized(&frame) {
                vec![item(&frame, "", None, "page", "")]
            } else if let Ok(Ok(child)) =
                tokio::time::timeout(std::time::Duration::from_secs(5), inspect(&frame)).await
            {
                child.items
            } else {
                continue;
            };
            for candidate in items {
                if page.items.len() < 128 && !page.items.iter().any(|i| i.url == candidate.url) {
                    page.items.push(candidate);
                }
            }
        }
        if page.items.is_empty() {
            Err("NO_MEDIA")
        } else {
            Ok(page.items)
        }
    })
    .await
    .map_err(|_| "TIMEOUT")?
}

/// A static, single-period DASH presentation with complete MP4 files.
/// A segmented presentation must never be saved as one partial segment.
#[derive(Debug, PartialEq, Eq)]
pub enum Dash {
    Pair(Url, Url),
    Single(Url, crate::integration::formats::Kind),
}

pub fn dash(base: &Url, xml: &str, quality: &str) -> Result<Dash> {
    let doc = roxmltree::Document::parse(xml).map_err(|_| "DASH_LAYOUT")?;
    let root = doc.root_element();
    if doc
        .descendants()
        .any(|n| n.has_tag_name("ContentProtection"))
    {
        return Err("PROTECTED");
    }
    if !root.has_tag_name("MPD")
        || root.attribute("type") == Some("dynamic")
        || doc
            .descendants()
            .filter(|n| n.has_tag_name("Period"))
            .count()
            != 1
        || doc
            .descendants()
            .any(|n| n.has_tag_name("SegmentTemplate") || n.has_tag_name("SegmentList"))
    {
        return Err("DASH_LAYOUT");
    }
    let mut video = Vec::new();
    let mut audio = Vec::new();
    for rep in doc
        .descendants()
        .filter(|n| n.has_tag_name("Representation"))
    {
        let attr = |key: &str| {
            rep.ancestors()
                .find_map(|n| n.attribute(key))
                .unwrap_or_default()
        };
        let mut url = base.clone();
        let mut chain = rep
            .ancestors()
            .filter(|n| n.is_element())
            .collect::<Vec<_>>();
        chain.reverse();
        for n in chain {
            if let Some(raw) = n
                .children()
                .find(|n| n.has_tag_name("BaseURL"))
                .and_then(|n| n.text())
            {
                url = link(&url, raw).ok_or("DASH_LAYOUT")?;
            }
        }
        if &url == base || url.path().ends_with('/') {
            continue;
        }
        net::validate(&url)?;
        let rate = attr("bandwidth").parse::<u64>().unwrap_or(0);
        let kind = attr("mimeType");
        if kind == "audio/mp4" || (kind.is_empty() && attr("contentType") == "audio") {
            audio.push((rate, url));
        } else if kind == "video/mp4" || (kind.is_empty() && attr("contentType") == "video") {
            video.push((attr("height").parse::<u64>().unwrap_or(0), rate, url));
        }
    }
    let audio = audio.into_iter().max_by_key(|a| a.0).map(|a| a.1);
    if quality == "Audio" || video.is_empty() {
        return audio
            .map(|a| Dash::Single(a, crate::integration::formats::Kind::Audio))
            .ok_or("DASH_LAYOUT");
    }
    let bound = crate::integration::formats::quality_bound(quality, video.iter().map(|v| v.0));
    let (_, _, url) = video
        .into_iter()
        .max_by_key(|v| (bound.rank(v.0), v.1))
        .ok_or("DASH_LAYOUT")?;
    Ok(match audio {
        Some(a) => Dash::Pair(url, a),
        None => Dash::Single(url, crate::integration::formats::Kind::Video),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn html_media() {
        let base = Url::parse("https://example.org/page/").unwrap();
        let page=parse(&base,r#"<title>Example</title><meta property="og:image" content="/cover.jpg">
        <video><source src="../a.mp4?s=1&amp;b=%2F" label="720p"></video>
        <audio src="//files.example.org/a.mp3"></audio><video src="https://127.0.0.1/a"></video>
        <script type="application/ld+json">{"@graph":[{"name":"Movie","contentUrl":"/b.webm"}]}</script>
        <iframe src="/embed"></iframe><a href="/b.webm">same</a>"#).unwrap();
        assert_eq!(page.items.len(), 3);
        assert_eq!(page.items[0].url, "https://example.org/a.mp4?s=1&b=%2F");
        assert_eq!(page.items[0].quality, "720p");
        assert_eq!(page.items[2].title, "Movie");
        assert_eq!(page.frames[0].path(), "/embed");
        assert!(
            parse(&base, "<html>no media</html>")
                .unwrap()
                .items
                .is_empty()
        );
        assert!(link(&base, "http://example.org/unsafe").is_none());
    }
    #[test]
    fn public_links_and_images() {
        let base = Url::parse("https://public.example/page").unwrap();
        let p=parse(&base, r#"<base href="/clips/"><meta property="og:video" content="demo.mp4"><iframe src="http://localhost/"></iframe>"#).unwrap();
        assert_eq!(p.items[0].url, "https://public.example/clips/demo.mp4");
        assert!(p.frames.is_empty());
        assert_eq!(
            parse(&base, "<img src='/photo.png'>").unwrap().items[0].format,
            "png"
        );
        assert!(matches!(
            parse(&base, "<input type=password><img src='/logo.png'>"),
            Err("ACCESS")
        ));
        for raw in [
            "http://127.0.0.1/",
            "http://www.",
            "http://foo.local/",
            "http://example.org:81/",
            "https://[::1]/",
            "https://me:pass@example.org/",
        ] {
            assert!(
                net::validate_input(&Url::parse(raw).unwrap()).is_err(),
                "{raw}"
            );
        }
        assert!(net::validate_input(&Url::parse("http://example.org/video").unwrap()).is_ok());
    }

    #[test]
    fn dash_files() {
        let base = Url::parse("https://example.org/manifest.mpd").unwrap();
        let xml = r#"<MPD><Period><AdaptationSet mimeType="video/mp4"><Representation height="720"><BaseURL>v.mp4</BaseURL></Representation></AdaptationSet><AdaptationSet mimeType="audio/mp4"><Representation><BaseURL>a.mp4</BaseURL></Representation></AdaptationSet></Period></MPD>"#;
        let Dash::Pair(v, a) = dash(&base, xml, "Auto").unwrap() else {
            panic!("missing pair")
        };
        assert_eq!(v.path(), "/v.mp4");
        assert_eq!(a.path(), "/a.mp4");
        assert_eq!(
            dash(
                &base,
                &xml.replace("<Period>", "<Period><ContentProtection/>"),
                "Auto"
            ),
            Err("PROTECTED")
        );
        assert_eq!(
            dash(
                &base,
                &xml.replace("<Period>", "<Period><SegmentTemplate/>"),
                "Auto"
            ),
            Err("DASH_LAYOUT")
        );
    }
}
