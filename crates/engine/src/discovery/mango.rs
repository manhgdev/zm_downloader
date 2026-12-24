//! Read the official Mango TV search page in a clean Chromium profile. The
//! browser runs the public page normally; no enrollment, cookies or signatures
//! are supplied by ZM. Only links from the results area are exposed.
use super::{Hit, Page, Source};
use crate::{integration::clean, net::Result};
use reqwest::Url;
use std::{collections::HashSet, path::PathBuf, process::Stdio, time::Duration};
use telluride::html;
use tokio::{io::AsyncReadExt, process::Command, sync::Semaphore, time::timeout};

const SOURCE: Source = Source::Post("Mango TV");
const MAX_HTML: usize = 2 * 1024 * 1024;
const MAX_RESULTS: usize = 60;
static SEARCH_SLOT: Semaphore = Semaphore::const_new(1);

pub fn browser(local: bool) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ZM_SEARCH_CHROME") {
        let path = PathBuf::from(path);
        return (path.is_absolute() && path.is_file()).then_some(path);
    }
    if local {
        for path in [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/opt/google/chrome/chrome",
            "/usr/bin/chromium",
        ] {
            let path = PathBuf::from(path);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

pub(super) fn episode_url(url: &Url) -> bool {
    if !matches!(url.host_str(), Some("www.mgtv.com" | "mgtv.com" | "w.mgtv.com" | "m.mgtv.com")) {
        return false;
    }
    let Some(path) = url.path().strip_prefix("/b/") else { return false };
    let Some((series, episode)) = path.split_once('/') else { return false };
    let Some(episode) = episode.strip_suffix(".html") else { return false };
    [series, episode].iter().all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn text(chunk: &str) -> String {
    let text = super::public::strip_html_tags(chunk);
    clean(&telluride::util::html_unescape(&text), 180)
}

fn parse(html_body: &str) -> Result<Page> {
    if !html_body.contains("g-page-search") {
        return Err("PUBLIC_SEARCH");
    }
    let base = Url::parse("https://so.mgtv.com/").map_err(|_| "URL")?;
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for chunk in html_body.split("<a ").skip(1) {
        let Some((attrs, rest)) = chunk.split_once('>') else { continue };
        let Some((card, _)) = rest.split_once("</a>") else { continue };
        let Some((_, title)) = card.split_once("class=\"txt-t1\"") else { continue };
        let Some((_, title)) = title.split_once('>') else { continue };
        let Some((title, _)) = title.split_once("</div>") else { continue };
        let Some(link) = html::attr(attrs, "href") else { continue };
        let Ok(mut url) = base.join(&link) else { continue };
        if crate::net::validate(&url).is_err() || !episode_url(&url) {
            continue;
        }
        url.set_query(None);
        url.set_fragment(None);
        let _ = url.set_host(Some("www.mgtv.com"));
        let title = text(title);
        if title.is_empty() || !seen.insert(url.clone()) {
            continue;
        }
        let badge = card.split_once("class=\"corner\"").and_then(|(_, s)| s.split_once('>'))
            .and_then(|(_, s)| s.split_once("</span>")).map(|(s, _)| text(s)).unwrap_or_default();
        let mut hit = Hit::new(SOURCE, title, url);
        hit.restricted = (badge.contains("VIP") || badge.contains("付费") || badge.contains("会员"))
            .then_some("SEARCH_PAID");
        items.push(hit);
        if items.len() == MAX_RESULTS { break; }
    }
    if items.is_empty() && !html_body.contains("未找到") && !html_body.contains("没有找到") {
        return Err("PUBLIC_SEARCH");
    }
    Ok(Page { items, next: None })
}

pub async fn search(query: &str, offset: usize, local: bool) -> Result<Page> {
    if offset != 0 { return Ok(Page::default()); }
    let executable = browser(local).ok_or("SEARCH_BROWSER")?;
    let _permit = SEARCH_SLOT.try_acquire().map_err(|_| "SEARCH_BUSY")?;
    let profile = tempfile::Builder::new().prefix("zm-mango-search-").tempdir().map_err(|_| "IO")?;
    let mut url = Url::parse("https://so.mgtv.com/so").map_err(|_| "URL")?;
    url.query_pairs_mut().append_pair("k", query);
    let arg = format!("--user-data-dir={}", profile.path().display());
    let mut child = Command::new(executable)
        .args(["--headless", &arg, "--no-first-run", "--no-default-browser-check",
            "--disable-background-networking", "--disable-component-update",
            "--disable-extensions", "--disable-sync", "--no-proxy-server", "--incognito",
            "--timeout=6500", "--virtual-time-budget=8000", "--dump-dom", url.as_str()])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .kill_on_drop(true).spawn().map_err(|_| "SEARCH_BROWSER")?;
    let output = child.stdout.take().ok_or("PUBLIC_SEARCH")?;
    let mut bytes = Vec::new();
    let done = timeout(Duration::from_secs(22), async {
        output.take((MAX_HTML + 1) as u64).read_to_end(&mut bytes).await.map_err(|_| "PUBLIC_SEARCH")?;
        if bytes.len() > MAX_HTML { return Err("LIMIT"); }
        let status = child.wait().await.map_err(|_| "PUBLIC_SEARCH")?;
        if !status.success() { return Err("PUBLIC_SEARCH"); }
        Ok(())
    }).await;
    if !matches!(done, Ok(Ok(()))) {
        let _ = child.kill().await;
    }
    done.map_err(|_| "TIMEOUT")??;
    parse(std::str::from_utf8(&bytes).map_err(|_| "PUBLIC_SEARCH")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_episode_links_only_and_paid_episode_labeled() {
        let test = r#"<div class="g-page-search">
        <a href="//www.mgtv.com/b/21/24.html?tracking=1"><div class="txt-t1">示例</div><span class="corner">SVIP</span></a>
        <a href="//m.mgtv.com/b/21/24.html"><div class="txt-t1">duplicate</div></a>
        <a href="//www.mgtv.com/b/21/26.html"><div class="txt-t1">免费</div><span class="corner"></span></a>
        <a href="https://other.test/b/21/24.html"><div class="txt-t1">other site</div></a>
        <a href="//www.mgtv.com/h/21.html"><div class="txt-t1">series</div></a>
        </div>"#;
        let results = parse(test).unwrap();
        assert_eq!(results.items.len(), 2);
        assert_eq!(results.items[0].url.as_str(), "https://www.mgtv.com/b/21/24.html");
        assert_eq!(results.items[0].restricted, Some("SEARCH_PAID"));
        assert_eq!(results.items[1].restricted, None);
        assert!(matches!(parse("<html>403</html>"), Err("PUBLIC_SEARCH")));
        assert!(parse(r#"<div class="g-page-search">未找到相关内容</div>"#).unwrap().items.is_empty());
    }
}
