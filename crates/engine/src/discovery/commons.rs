use super::{Hit, Page, Source};
use crate::{
    integration::{clean, number},
    net::{self, Result},
};
use reqwest::Url;
use serde_json::Value;
use std::time::Duration;
use tokio::time::sleep;

pub async fn search(query: &str, offset: usize) -> Result<Page> {
    let mut url = Url::parse("https://commons.wikimedia.org/w/api.php").map_err(|_| "URL")?;
    let term = format!("{query} filetype:video");
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("generator", "search"),
        ("gsrsearch", term.as_str()),
        ("gsrnamespace", "6"),
        ("gsrlimit", "10"),
        ("gsroffset", &offset.to_string()),
        ("prop", "imageinfo"),
        ("iiprop", "url|size|mime|timestamp|extmetadata"),
        (
            "iiextmetadatafilter",
            "LicenseShortName|Artist|AttributionRequired",
        ),
        ("iiurlwidth", "240"),
    ]);
    let client = net::client(&url, 25, false).await?;
    for attempt in 0..=2 {
        let res = client
            .get(url.clone())
            .send()
            .await
            .map_err(net::request_error)?;
        let bytes = net::body(res, net::JSON_LIMIT).await?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| "API_JSON")?;
        if matches!(
            data["error"]["code"].as_str(),
            Some("cirrussearch-too-busy-error" | "maxlag")
        ) && attempt < 2
        {
            sleep(Duration::from_millis(900 * (attempt + 1))).await;
            continue;
        }
        return parse(&data);
    }
    Err("SERVER")
}
fn plain_text(html: &str) -> String {
    let mut text = String::new();
    let mut tag = false;
    for c in html.chars().take(4096) {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => text.push(c),
            _ => (),
        }
    }
    clean(
        &text
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        80,
    )
}
fn parse(data: &Value) -> Result<Page> {
    if data.get("error").is_some() {
        return Err("SERVER");
    }
    let Some(pages) = data["query"]["pages"].as_array() else {
        return if data.get("batchcomplete").is_some() {
            Ok(Page::default())
        } else {
            Err("API_MAP")
        };
    };
    let mut hits: Vec<_> = pages
        .iter()
        .filter_map(|page| {
            let info = page.get("imageinfo")?.get(0)?;
            let file = Url::parse(info["url"].as_str()?).ok()?;
            if file.host_str() != Some("upload.wikimedia.org") || file.scheme() != "https" {
                return None;
            }
            let name = page["title"].as_str()?.trim_start_matches("File:");
            let mut hit = Hit::new(Source::Commons, clean(name, 160), file);
            hit.thumbnail = info["thumburl"]
                .as_str()
                .and_then(|s| Url::parse(s).ok())
                .filter(|u| {
                    u.scheme() == "https"
                        && u.domain().is_some_and(|d| d.ends_with(".wikimedia.org"))
                });
            hit.page = info["descriptionurl"]
                .as_str()
                .and_then(|s| Url::parse(s).ok())
                .filter(|u| u.scheme() == "https" && u.domain() == Some("commons.wikimedia.org"));
            hit.author = plain_text(
                info["extmetadata"]["Artist"]["value"]
                    .as_str()
                    .unwrap_or_default(),
            );
            hit.license = plain_text(
                info["extmetadata"]["LicenseShortName"]["value"]
                    .as_str()
                    .unwrap_or_default(),
            );
            hit.duration = info["duration"].as_f64().map(|n| n.round() as u64);
            hit.size = number(&info["size"]);
            hit.date = super::normalize_date(info["timestamp"].as_str().unwrap_or_default());
            Some((number(&page["index"]).unwrap_or(0), hit))
        })
        .collect();
    hits.sort_by_key(|(index, _)| *index);
    Ok(Page {
        items: hits.into_iter().map(|(_, hit)| hit).collect(),
        next: number(&data["continue"]["gsroffset"]).and_then(|n| usize::try_from(n).ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artwork_and_license() {
        let json = serde_json::json!({"query":{"pages":[{"title":"File:Clip.webm","imageinfo":[{"url":"https://upload.wikimedia.org/test.webm","duration":61.2,"extmetadata":{"Artist":{"value":"<a href='x'>Studio</a>"},"LicenseShortName":{"value":"CC BY 3.0"}}}]}]},"continue":{"gsroffset":10}});
        let page = parse(&json).unwrap();
        assert_eq!(page.next, Some(10));
        let hit = &page.items[0];
        assert_eq!(hit.author, "Studio");
        assert_eq!(hit.license, "CC BY 3.0");
        assert_eq!(hit.duration, Some(61));
        assert_eq!(hit.views, None);
    }
}
