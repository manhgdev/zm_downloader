//! NASA Image and Video Library: retain the collection link until a user
//! requests a download, then choose a full-length MP4 from that collection.
use super::{Hit, Page, Source};
use crate::{
    integration::{clean, number},
    net::{self, Result},
};
use reqwest::Url;
use serde_json::Value;

pub fn collection(url: &Url) -> bool {
    url.host_str() == Some("images-assets.nasa.gov")
        && url.path().starts_with("/video/")
        && url.path().ends_with("/collection.json")
}
/// `https://images.nasa.gov/details/<id>` (or the older `details-<id>`): the page a visitor pastes.
pub fn details_id(url: &Url) -> Option<String> {
    if url.host_str() != Some("images.nasa.gov") {
        return None;
    }
    let path = url.path();
    let id = path
        .strip_prefix("/details/")
        .or_else(|| path.strip_prefix("/details-"))?
        .trim_end_matches('/')
        .trim_end_matches(".html");
    let id = percent_encoding::percent_decode_str(id)
        .decode_utf8()
        .ok()?;
    (!id.is_empty()
        && id.len() <= 200
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~' | b' ')))
    .then(|| id.into_owned())
}
/// A link this module can turn into a media file.
pub fn handles(url: &Url) -> bool {
    collection(url) || details_id(url).is_some()
}
fn asset(s: &str) -> Option<Url> {
    let mut u = Url::parse(s).ok()?;
    if u.domain() != Some("images-assets.nasa.gov")
        || !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
    {
        return None;
    }
    // Older NASA collection files list HTTP addresses on the same asset host.
    u.set_scheme("https").ok()?;
    net::validate(&u).ok()?;
    Some(u)
}
async fn json(url: Url) -> Result<Value> {
    let res = net::client(&url, 25, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(res, net::JSON_LIMIT).await?;
    serde_json::from_slice(&bytes).map_err(|_| "API_JSON")
}
pub async fn search(query: &str, offset: usize) -> Result<Page> {
    let mut url = Url::parse("https://images-api.nasa.gov/search").map_err(|_| "URL")?;
    url.query_pairs_mut().extend_pairs([
        ("q", query),
        ("media_type", "video"),
        ("page_size", "8"),
        ("page", &(offset + 1).to_string()),
    ]);
    let data = json(url).await?;
    let items = data["collection"]["items"]
        .as_array()
        .ok_or("API_MAP")?
        .iter()
        .filter_map(|v| {
            let meta = v.get("data")?.get(0)?;
            let collection_url = asset(v["href"].as_str()?).filter(collection)?;
            let id = meta["nasa_id"].as_str()?;
            let mut hit = Hit::new(
                Source::Nasa,
                clean(meta["title"].as_str()?, 160),
                collection_url,
            );
            hit.author = clean(meta["center"].as_str().unwrap_or("NASA"), 64);
            hit.date = super::normalize_date(meta["date_created"].as_str().unwrap_or_default());
            let mut page = Url::parse("https://images.nasa.gov/details/").ok()?;
            page.path_segments_mut().ok()?.pop_if_empty().push(id);
            hit.page = Some(page);
            hit.thumbnail = v["links"]
                .as_array()
                .and_then(|links| {
                    links
                        .iter()
                        .filter(|v| v["render"] == "image")
                        .min_by_key(|v| number(&v["width"]).unwrap_or(0).abs_diff(300))
                })
                .and_then(|v| asset(v["href"].as_str()?));
            Some(hit)
        })
        .collect::<Vec<_>>();
    let more = number(&data["collection"]["metadata"]["total_hits"])
        .is_some_and(|n| n > (offset as u64 + 1) * 8);
    Ok(Page {
        items,
        next: more.then_some(offset + 1),
    })
}
pub async fn resolve(url: Url, quality: &str) -> Result<Url> {
    if quality == "Audio" {
        return Err("NO_AUDIO");
    }
    if let Some(id) = details_id(&url) {
        // The details page only names the item: its file list comes from the asset API.
        let mut api = Url::parse("https://images-api.nasa.gov/asset/").map_err(|_| "URL")?;
        api.path_segments_mut()
            .map_err(|_| "URL")?
            .pop_if_empty()
            .push(&id);
        let data = json(api).await?;
        return select(&files_of(&data), quality);
    }
    if !collection(&url) {
        return Err("URL");
    }
    let data = json(url).await?;
    select(&data, quality)
}
/// `{"collection":{"items":[{"href":…}]}}` of the asset API as the plain list of files.
fn files_of(data: &Value) -> Value {
    Value::Array(
        data["collection"]["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i["href"].as_str())
            .map(|h| Value::String(h.to_owned()))
            .collect(),
    )
}
fn select(data: &Value, quality: &str) -> Result<Url> {
    let order = match quality {
        "360p" | "480p" => ["small", "mobile", "medium", "large", "orig"],
        "720p" => ["medium", "large", "small", "mobile", "orig"],
        "4K" | "1440p" => ["orig", "large", "medium", "small", "mobile"],
        _ => ["large", "medium", "small", "mobile", "orig"],
    };
    let entries = data.as_array().ok_or("API_MAP")?;
    for variant in order {
        let suffix = format!("~{variant}.mp4");
        if let Some(u) = entries
            .iter()
            .filter_map(|v| asset(v.as_str()?))
            .find(|u| u.path().to_lowercase().ends_with(&suffix))
        {
            return Ok(u);
        }
    }
    Err("NO_MEDIA")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn details_pages_name_an_item() {
        let id = |s: &str| details_id(&Url::parse(s).unwrap());
        assert_eq!(
            id("https://images.nasa.gov/details/GSFC_20140421_EarthOrbit_m11525").as_deref(),
            Some("GSFC_20140421_EarthOrbit_m11525")
        );
        assert_eq!(
            id("https://images.nasa.gov/details-KSC-20201116-VPAA-01.html").as_deref(),
            Some("KSC-20201116-VPAA-01")
        );
        assert_eq!(id("https://images.nasa.gov/details/"), None);
        assert_eq!(id("https://evil.example/details/abc"), None);
        assert_eq!(id("https://images.nasa.gov/details/a/../../b"), None);
        assert!(handles(
            &Url::parse("https://images.nasa.gov/details/abc").unwrap()
        ));
    }

    #[test]
    fn the_asset_api_list_is_flattened() {
        let data = serde_json::json!({"collection":{"items":[
            {"href":"http://images-assets.nasa.gov/video/a/a~orig.mp4"},
            {"href":"http://images-assets.nasa.gov/video/a/a~medium.mp4"},
            {"nohref":1}
        ]}});
        let files = files_of(&data);
        assert_eq!(files.as_array().unwrap().len(), 2);
        assert!(
            select(&files, "720p")
                .unwrap()
                .path()
                .ends_with("~medium.mp4")
        );
    }

    #[test]
    fn never_save_a_preview() {
        let mut files = serde_json::json!([
            "https://images-assets.nasa.gov/video/demo~preview.mp4",
            "http://evil.example/demo~small.mp4"
        ]);
        assert_eq!(select(&files, "Auto").err(), Some("NO_MEDIA"));
        files.as_array_mut().unwrap().push(serde_json::json!(
            "http://images-assets.nasa.gov/video/demo~small.mp4"
        ));
        assert_eq!(
            select(&files, "360p").unwrap().as_str(),
            "https://images-assets.nasa.gov/video/demo~small.mp4"
        );
    }
}
