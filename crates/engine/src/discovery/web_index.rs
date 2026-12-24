//! Optional operator-configured SearXNG connection. Only send a keyword when
//! the client explicitly opts into this route. Never use an arbitrary input URL
//! as an index endpoint, and never probe or fetch candidate URLs.
use super::{Hit, Page, Source, mango};
use crate::{integration::clean, net::{self, Result}};
use reqwest::{Url, redirect::Policy};
use serde::Deserialize;
use std::{collections::HashSet, time::Duration};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_PAGE: usize = 3;
const LIMIT: usize = 25;

pub fn domain(source: Source) -> Option<&'static str> {
    Some(match source.name() {
        "Facebook" => "facebook.com",
        "Instagram" => "instagram.com",
        "X" => "x.com",
        "TikTok" => "tiktok.com",
        "Douyin" => "douyin.com",
        "Kuaishou" => "kuaishou.com",
        "Xiaohongshu" => "xiaohongshu.com",
        "Weibo" => "weibo.com",
        "Xigua Video" => "ixigua.com",
        "Mango TV" => "mgtv.com",
        "Reddit" => "reddit.com",
        _ => return None,
    })
}

fn loopback(url: &Url) -> bool {
    matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(url.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback())
}

fn endpoint(raw: &str) -> Result<Url> {
    let mut url = Url::parse(raw.trim()).map_err(|_| "SEARCH_INDEX_CONFIG")?;
    if !url.username().is_empty() || url.password().is_some()
        || url.query().is_some() || url.fragment().is_some()
        || !(net::validate(&url).is_ok() || (url.scheme() == "http" && loopback(&url))) {
        return Err("SEARCH_INDEX_CONFIG");
    }
    if !url.path().ends_with("/search") {
        let path = format!("{}/search", url.path().trim_end_matches('/'));
        url.set_path(&path);
    }
    Ok(url)
}

pub fn enabled() -> bool {
    std::env::var("ZM_SEARCH_INDEX").ok().and_then(|raw| endpoint(&raw).ok()).is_some()
}

#[derive(Deserialize)]
struct Reply {
    results: Vec<Row>,
    #[serde(default)]
    unresponsive_engines: Vec<serde_json::Value>,
}
#[derive(Deserialize)]
struct Row {
    url: Option<String>,
    title: Option<String>,
}

fn token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 96 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
fn num(s: &str) -> bool {
    !s.is_empty() && s.len() <= 30 && s.bytes().all(|c| c.is_ascii_digit())
}
fn on(host: &str, base: &str) -> bool {
    host == base || host.strip_suffix(base).is_some_and(|prefix| prefix.ends_with('.'))
}

fn link(source: Source, raw: &str) -> Option<Url> {
    let mut url = Url::parse(raw).ok()?;
    net::validate(&url).ok()?;
    if url.port().is_some() || zm_core::source::platform(&url) != Some(source.name()) {
        return None;
    }
    let host = url.host_str()?;
    let p: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let mut keep = None;
    let valid = match (source.name(), p.as_slice()) {
        ("Facebook", ["watch"]) if on(host, "facebook.com") => {
            keep = url.query_pairs().find(|(k, v)| k == "v" && num(v)).map(|(k,v)| (k.into_owned(),v.into_owned()));
            keep.is_some()
        }
        ("Facebook", ["reel", id] | [_, "videos", id]) => on(host, "facebook.com") && num(id),
        ("Instagram", ["reel" | "p" | "tv", id]) => on(host, "instagram.com") && token(id),
        ("X", [_, "status", id] | ["i", "web", "status", id]) =>
            (on(host, "x.com") || on(host, "twitter.com")) && num(id),
        ("TikTok", [user, "video", id]) => on(host, "tiktok.com") && user.starts_with('@') && num(id),
        ("Douyin", ["video", id] | ["note", id]) => on(host, "douyin.com") && num(id),
        ("Kuaishou", ["short-video", id] | ["photo", id]) => on(host, "kuaishou.com") && token(id),
        ("Xiaohongshu", ["explore", id] | ["discovery", "item", id]) if on(host, "xiaohongshu.com") && token(id) => {
            keep = url.query_pairs().find(|(k, v)| k == "xsec_token" && v.len() <= 512).map(|(k,v)| (k.into_owned(),v.into_owned()));
            true
        }
        ("Weibo", ["2", "detail", id] | [_, id]) => on(host, "weibo.com") && token(id) && !matches!(p[0], "u" | "n" | "p" | "search" | "tv" | "profile"),
        ("Xigua Video", [id] | ["video", id]) => on(host, "ixigua.com") && num(id) && id.len() >= 12,
        ("Mango TV", _) => mango::episode_url(&url),
        ("Reddit", ["r", _, "comments", id, ..] | ["comments", id, ..]) => on(host, "reddit.com") && token(id),
        _ => false,
    };
    if !valid { return None; }
    if source.name() == "Reddit" {
        let index = if p[0] == "r" { 3 } else { 1 };
        let path = format!("/comments/{}/", p[index]);
        url.set_path(&path);
    } else {
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
    }
    url.set_query(None);
    url.set_fragment(None);
    if let Some((key, value)) = keep { url.query_pairs_mut().append_pair(&key, &value); }
    Some(url)
}

fn parse(source: Source, body: &[u8], offset: usize) -> Result<Page> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| "SEARCH_INDEX")?;
    if reply.results.is_empty() && !reply.unresponsive_engines.is_empty() {
        return Err("SEARCH_INDEX");
    }
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for row in reply.results {
        let Some(url) = row.url.as_deref().and_then(|s| link(source, s)) else { continue };
        let Some(title) = row.title.as_deref().map(|s| clean(s, 180)).filter(|s| !s.is_empty()) else { continue };
        let mut key = url.clone();
        key.set_query(if source.name() == "Facebook" && url.path() == "/watch" { url.query() } else { None });
        if let Some(domain) = domain(source) { let _ = key.set_host(Some(domain)); }
        if !seen.insert(key) { continue; }
        let mut hit = Hit::new(source, title, url);
        hit.web_index = true;
        items.push(hit);
        if items.len() == LIMIT { break; }
    }
    let next = (!items.is_empty() && offset + 1 < MAX_PAGE).then_some(offset + 1);
    Ok(Page { items, next })
}

pub async fn search(source: Source, keyword: &str, offset: usize) -> Result<Page> {
    let host = domain(source).ok_or("SEARCH_INDEX_SCOPE")?;
    if offset >= MAX_PAGE { return Ok(Page::default()); }
    let raw = std::env::var("ZM_SEARCH_INDEX").map_err(|_| "SEARCH_INDEX_CONFIG")?;
    let mut url = endpoint(&raw)?;
    // Quote input so it is not an additional site:/engine directive. Validate
    // every returned video/post path independently of the provider's filtering.
    let keyword = keyword.replace(['"', '\\'], " ");
    let query = format!("site:{host} \"{keyword}\"");
    url.query_pairs_mut().append_pair("q", &query)
        .append_pair("format", "json").append_pair("pageno", &(offset + 1).to_string());
    let client = if url.scheme() == "http" && loopback(&url) {
        reqwest::Client::builder().timeout(Duration::from_secs(12)).no_proxy()
            .redirect(Policy::none()).build().map_err(|_| "NET")?
    } else {
        net::with_proxy(None, net::client(&url, 12, false)).await?
    };
    let response = client.get(url).send().await.map_err(net::request_error)?;
    let bytes = net::body(response, MAX_BYTES).await.map_err(|e| if matches!(e, "403" | "REDIRECT" | "404") { "SEARCH_INDEX" } else { e })?;
    parse(source, &bytes, offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn accepts_only_operator_routes() {
        assert_eq!(endpoint("http://127.0.0.1:8080").unwrap().path(), "/search");
        assert_eq!(endpoint("https://index.example.org/searx/").unwrap().path(), "/searx/search");
        for bad in ["http://index.example.org", "http://192.168.1.2:80", "https://a@b.com", "https://b.com/?q=test"] {
            assert!(endpoint(bad).is_err());
        }
    }
    #[test]
    fn validates_each_of_the_eleven_sources() {
        for (name, good, bad) in [
            ("Facebook", "https://www.facebook.com/watch/?v=123&f=2", "https://www.facebook.com/watch/?q=keyword"),
            ("Instagram", "https://www.instagram.com/reel/abcdE/", "https://www.instagram.com/user/"),
            ("X", "https://x.com/user/status/123?s=21", "https://x.com/search?q=video"),
            ("TikTok", "https://www.tiktok.com/@test/video/123", "https://www.tiktok.com/@test"),
            ("Douyin", "https://www.douyin.com/video/123", "https://www.douyin.com/search/123"),
            ("Kuaishou", "https://www.kuaishou.com/short-video/abc", "https://www.kuaishou.com/profile/abc"),
            ("Xiaohongshu", "https://www.xiaohongshu.com/explore/abc", "https://www.xiaohongshu.com/search_result"),
            ("Weibo", "https://weibo.com/2/detail/123", "https://weibo.com/u/123"),
            ("Xigua Video", "https://m.ixigua.com/video/1234567890123456", "https://www.ixigua.com/user/1234567890123456"),
            ("Mango TV", "https://w.mgtv.com/b/123/456.html", "https://www.mgtv.com/h/456.html"),
            ("Reddit", "https://www.reddit.com/r/news/comments/abc/some_post/", "https://www.reddit.com/r/news/"),
        ] {
            let source = Source::Post(name);
            assert!(link(source, good).is_some(), "{name}");
            assert!(link(source, bad).is_none(), "{name}");
            let fixture = json!({"results":[{"title":"wrong kind","url":bad},
                {"title":"right","url":good}, {"title":"duplicate","url":good},
                {"title":"external","url":"https://example.com/video/123"}]});
            let page = parse(source, &serde_json::to_vec(&fixture).unwrap(), 0).unwrap();
            assert_eq!(page.items.len(), 1, "{name}");
            assert!(page.items[0].web_index);
            assert_eq!(page.next, Some(1));
        }
    }
}
