//! Search the public Threads HTML, using only structured entries in the search response.
use super::{Hit, Page, Source};
use crate::{
    integration::clean,
    net::{self, Result},
};
use reqwest::{Url, header::ACCEPT};
use serde_json::Value;
use std::collections::HashSet;

const SOURCE: Source = Source::Post("Threads");
const HTML_LIMIT: usize = 5 * 1024 * 1024;
const SEARCH_MARKERS: [&str; 2] = [
    "BarcelonaSearchResultsQuery",
    "BarcelonaSearchResultsWWWQuery",
];

fn valid_part(s: &str, limit: usize, extra: &[u8]) -> bool {
    !s.is_empty()
        && s.len() <= limit
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

fn has_video(post: &Value) -> bool {
    let variants = |m: &Value| {
        m["video_versions"].as_array().is_some_and(|items| {
            items.iter().any(|v| {
                v["url"]
                    .as_str()
                    .and_then(|raw| Url::parse(raw).ok())
                    .is_some_and(|url| net::validate(&url).is_ok())
            })
        })
    };
    variants(post)
        || post["carousel_media"]
            .as_array()
            .is_some_and(|items| items.iter().any(variants))
}

fn parse_hit(post: &Value) -> Option<Hit> {
    if !has_video(post) {
        return None;
    }
    let user = post["user"]["username"].as_str()?;
    let code = post["code"].as_str()?;
    if !valid_part(user, 30, b"._") || !valid_part(code, 48, b"_-") {
        return None;
    }
    let url = Url::parse(&format!("https://www.threads.com/@{user}/post/{code}")).ok()?;
    let caption = post["caption"]["text"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .and_then(|s| s.lines().find(|line| !line.trim().is_empty()))
        .map(|s| clean(s, 180))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("@{user} · {code}"));
    let mut hit = Hit::new(SOURCE, caption, url);
    hit.author = format!("@{user}");
    hit.likes = post["like_count"].as_u64();
    if let Some(timestamp) = post["taken_at"].as_i64().filter(|n| *n > 0) {
        hit.date = super::date_from_unix(timestamp);
    }
    hit.duration = super::parse_duration_value(&post["video_duration"]);
    hit.thumbnail = post["image_versions2"]["candidates"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|image| image["url"].as_str())
        .and_then(|raw| Url::parse(raw).ok())
        .filter(|url| {
            net::validate(url).is_ok()
                && url.host_str().is_some_and(|host| {
                    host.ends_with(".fbcdn.net") || host.ends_with(".cdninstagram.com")
                })
        });
    Some(hit)
}

fn collect(value: &Value, seen: &mut HashSet<Url>, page: &mut Page) -> bool {
    match value {
        Value::Object(obj) => {
            if let Some(edges) = obj.get("searchResults").and_then(|v| v["edges"].as_array()) {
                for edge in edges {
                    for item in edge["node"]["thread"]["thread_items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        if page.items.len() >= 30 {
                            break;
                        }
                        if let Some(hit) = parse_hit(&item["post"])
                            && seen.insert(hit.url.clone())
                        {
                            page.items.push(hit);
                        }
                    }
                }
                true
            } else {
                let mut found = false;
                for child in obj.values() {
                    found |= collect(child, seen, page);
                }
                found
            }
        }
        Value::Array(arr) => {
            let mut found = false;
            for child in arr {
                found |= collect(child, seen, page);
            }
            found
        }
        _ => false,
    }
}

fn parse(html: &str) -> Result<Page> {
    let mut page = Page::default();
    let mut seen = HashSet::new();
    let mut found = false;
    for chunk in html.split("<script").skip(1) {
        let Some((tag, body)) = chunk.split_once('>') else {
            continue;
        };
        let Some((block, _)) = body.split_once("</script>") else {
            continue;
        };
        if !SEARCH_MARKERS.iter().any(|marker| block.contains(marker))
            || !block.contains("\"searchResults\"")
            || telluride::html::attr(tag, "type").as_deref() != Some("application/json")
        {
            continue;
        }
        if let Ok(value) = serde_json::from_str::<Value>(block) {
            found |= collect(&value, &mut seen, &mut page);
        }
    }
    // A real empty result has edges: []; an HTML shell is a source failure.
    if found {
        Ok(page)
    } else {
        Err("PUBLIC_SEARCH")
    }
}

pub(super) async fn search(query: &str, offset: usize) -> Result<Page> {
    if offset != 0 {
        return Ok(Page::default());
    }
    let mut url = Url::parse("https://www.threads.com/search").map_err(|_| "URL")?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("serp_type", "default");
    let response = net::client(&url, 12, false)
        .await?
        .get(url)
        .header(ACCEPT, "text/html,application/atom+xml,application/json")
        .send()
        .await
        .map_err(net::request_error)?;
    let body = net::body(response, HTML_LIMIT).await?;
    parse(std::str::from_utf8(&body).map_err(|_| "PUBLIC_SEARCH")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn html(payload: Value) -> String {
        format!(r#"<script type="application/json" data-sjs>{payload}</script>"#)
    }

    #[test]
    fn extracts_only_video_posts_from_search_edges() {
        let clip = json!({"code":"Clip01","user":{"username":"source.name"},
            "video_versions":[{"url":"https://media.example.org/clip.mp4"}],
            "caption":{"text":"Một video cà phê\nCâu sau"},"like_count":15});
        let carousel = json!({"code":"Carousel02","user":{"username":"source_name2"},
            "carousel_media":[{"video_versions":[{"url":"https://media.example.org/item.mp4"}]}]});
        let photo = json!({"code":"Photo01","user":{"username":"someone"},"media_type":1});
        let invalid = json!({"code":"Bad01","user":{"username":"user/other"},
            "video_versions":[{"url":"https://media.example.org/clip.mp4"}]});
        let bad_video = json!({"code":"Bad02","user":{"username":"someone"},
            "media_type":2,"video_versions":[{"url":"http://127.0.0.1/raw"}]});
        let entries = json!([
            clip.clone(),
            photo,
            carousel,
            clip.clone(),
            invalid,
            bad_video
        ]);
        let items: Vec<_> = entries
            .as_array()
            .unwrap()
            .iter()
            .map(|p| json!({"post": p}))
            .collect();
        let ignored = html(
            json!({"searchResults":{"edges":[{"node":{"thread":{"thread_items":[{"post":clip}]}}}]}}),
        );
        assert!(matches!(parse(&ignored), Err("PUBLIC_SEARCH")));
        let data = json!({"query":"BarcelonaSearchResultsWWWQuery","data":{"searchResults":{"edges":[{"node":{"thread":{"thread_items":items}}}]},"recommendations":{"thread_items":[{"post":{"code":"NotASearchResult"}}]}}});
        let page = parse(&html(data)).unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(
            page.items[0].url.as_str(),
            "https://www.threads.com/@source.name/post/Clip01"
        );
        assert_eq!(page.items[0].title, "Một video cà phê");
        assert_eq!(page.items[0].likes, Some(15));
        assert!(page.items[1].url.path().ends_with("/Carousel02"));
        assert!(page.next.is_none());
    }

    #[test]
    fn distinguishes_valid_empty_results_from_a_login_shell() {
        let empty = html(
            json!({"query":"BarcelonaSearchResultsQuery","data":{"searchResults":{"edges":[]}}}),
        );
        assert!(parse(&empty).unwrap().items.is_empty());
        assert!(matches!(
            parse("<html>Log in to Threads</html>"),
            Err("PUBLIC_SEARCH")
        ));
    }
}
