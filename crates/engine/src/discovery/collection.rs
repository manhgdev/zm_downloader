//! Explicit collection scans use a larger budget than interactive search.
//! A provider can stop early, so callers must never infer completeness from length.
use super::{Hit, Source, normalize_date, post_source};
use crate::{
    integration::clean,
    native,
    net::{self, Result},
};
use reqwest::Url;
use std::collections::HashSet;

enum CollectionProvider {
    Native,
    PublicLinks,
    Bilibili,
}

pub async fn collection(url: Url, limit: usize) -> Result<(String, Vec<Hit>)> {
    net::validate(&url)?;
    let source = post_source(url.as_str())?.ok_or("NO_SOURCE")?;
    let provider = match source.name() {
        "Bilibili"
            if url.host_str() == Some("space.bilibili.com")
                || url.path().starts_with("/video/") =>
        {
            CollectionProvider::Bilibili
        }
        "TikTok" if url.path().starts_with("/@") || url.path().starts_with("/tag/") => {
            CollectionProvider::PublicLinks
        }
        "YouTube" | "TikTok" => CollectionProvider::Native,
        "Douyin" | "Instagram" | "Facebook" | "Bilibili" => CollectionProvider::PublicLinks,
        _ => return Err("NO_SOURCE"),
    };
    let limit = limit.clamp(1, 1000);
    let mut seen = HashSet::new();
    let (name, hits) = match provider {
        CollectionProvider::Bilibili => super::bili_collection::scan(&url, limit).await?,
        CollectionProvider::Native => {
            let (list, restricted) = native::collection_listing(url.clone(), limit).await?;
            if let Some(code) = restricted {
                return Err(code);
            }
            let hits = list
                .entries
                .into_iter()
                .filter_map(|e| {
                    let link = zm_core::parse(&e.url).ok()?;
                    if link == url
                        || net::validate(&link).is_err()
                        || zm_core::source::platform(&link) != Some(source.name())
                        || !seen.insert(link.clone())
                    {
                        return None;
                    }
                    let mut h = Hit::new(source, clean(&e.title, 180), link);
                    h.duration = e.duration;
                    h.views = e.view_count;
                    h.date = e
                        .upload_date
                        .as_deref()
                        .map(normalize_date)
                        .unwrap_or_default();
                    h.thumbnail = e
                        .thumbnail
                        .and_then(|s| Url::parse(&s).ok())
                        .filter(|u| net::validate(u).is_ok());
                    Some(h)
                })
                .take(limit)
                .collect::<Vec<_>>();
            (clean(&list.title, 180), hits)
        }
        CollectionProvider::PublicLinks => {
            let (response, base) = net::public_get(&url).await?;
            if zm_core::source::platform(&base) != Some(source.name()) {
                return Err("NO_MEDIA");
            }
            let body = net::body(response, 4 * 1024 * 1024).await?;
            links(source, &base, &String::from_utf8_lossy(&body), limit)
        }
    };
    if hits.is_empty() {
        return Err("NO_MEDIA");
    }
    Ok((name, hits))
}

fn links(source: Source, base: &Url, html: &str, limit: usize) -> (String, Vec<Hit>) {
    let doc = dom_query::Document::from(html);
    let title = clean(&doc.select("title").text(), 180);
    let mut seen = HashSet::new();
    let hits = doc
        .select("a[href]")
        .iter()
        .filter_map(|n| {
            let mut u = base.join(&n.attr("href")?).ok()?;
            u.set_fragment(None);
            if net::validate(&u).is_err() || zm_core::source::platform(&u) != Some(source.name()) {
                return None;
            }
            let parts: Vec<_> = u.path().trim_matches('/').split('/').collect();
            let valid = match source.name() {
                "TikTok" => matches!(parts.as_slice(), [_, "video" | "photo", _]),
                "Douyin" => matches!(parts.as_slice(), ["video" | "note", _]),
                "Instagram" => matches!(
                    parts.as_slice(),
                    ["reel" | "p" | "tv", _] | [_, "reel" | "p", _]
                ),
                "Bilibili" => matches!(parts.as_slice(), ["video", _] | ["bangumi", "play", _]),
                "Facebook" => {
                    matches!(parts.as_slice(), ["reel", _] | [_, "videos" | "posts", _])
                        || (u.path().trim_end_matches('/') == "/watch"
                            && u.query_pairs().any(|(k, _)| k == "v"))
                }
                _ => false,
            };
            if !valid || u == *base || !seen.insert(u.clone()) {
                return None;
            }
            let mut name = clean(&n.text(), 180);
            if name.is_empty() {
                name = u.path().to_owned();
            }
            let mut hit = Hit::new(source, name, u);
            hit.thumbnail = n
                .select("img")
                .attr("src")
                .and_then(|s| base.join(&s).ok())
                .filter(|u| net::validate(u).is_ok());
            Some(hit)
        })
        .take(limit)
        .collect();
    (title, hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_collection_links_are_scoped_and_unique() {
        for (base, path) in [
            ("https://www.douyin.com/user/a", "/video/123"),
            ("https://www.instagram.com/a/", "/reel/abc/"),
            ("https://www.facebook.com/a", "/a/videos/456"),
            ("https://www.bilibili.com/", "/video/BV123"),
        ] {
            let url = Url::parse(base).unwrap();
            let source = post_source(base).unwrap().unwrap();
            let html = format!(
                r#"<title>Feed</title><a href="{path}">One</a><a href="{path}#x">Two</a><a href="https://example.org{path}">Other</a><a href="/login">Login</a>"#
            );
            let (title, items) = links(source, &url, &html, 10);
            assert_eq!(title, "Feed");
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].title, "One");
        }
    }
}
