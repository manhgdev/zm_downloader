//! Internet Archive items. A `details/<id>` page holds no stream; the public metadata API lists the
//! item's files, each of which is a plain `https://archive.org/download/<id>/<name>` link.
use crate::{
    integration::{
        clean,
        formats::{Format, Kind, MediaSet},
    },
    net::{self, Result},
};
use reqwest::Url;
use serde_json::Value;

/// `https://archive.org/details/<id>` or `/download/<id>/…` -> `<id>`.
pub fn item_id(url: &Url) -> Option<String> {
    if !matches!(url.host_str(), Some("archive.org" | "www.archive.org")) {
        return None;
    }
    let mut parts = url.path_segments()?;
    if !matches!(parts.next()?, "details" | "download") {
        return None;
    }
    let id = percent_encoding::percent_decode_str(parts.next()?)
        .decode_utf8()
        .ok()?;
    (!id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    .then(|| id.into_owned())
}

/// A file of the item that is worth offering, from the metadata API's `files` entries.
fn candidate(item: &str, f: &Value) -> Option<Format> {
    let name = f["name"].as_str()?;
    if name.contains('\\') || name.split('/').any(|p| p.is_empty() || p == "..") {
        return None;
    }
    // The archive's own derivatives are named `*_thumb.*`, `*.gif`, `__ia_thumb.jpg`...
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.')?.1.to_owned();
    let kind = match ext.as_str() {
        "mp4" | "m4v" | "webm" | "mov" => Kind::Video,
        "mp3" | "m4a" | "ogg" | "opus" | "flac" | "wav" => Kind::Audio,
        _ => return None,
    };
    if lower.contains("_thumb") || lower.contains("__ia_") || f["private"] == "true" {
        return None;
    }
    let num = |k: &str| {
        f[k].as_u64()
            .or_else(|| f[k].as_str().and_then(|s| s.parse().ok()))
    };
    let size = num("size").unwrap_or(0);
    if size == 0 {
        return None;
    }
    let mut url = Url::parse("https://archive.org/download/").ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .push(item)
        .extend(name.split('/'));
    let height = num("height").unwrap_or(0);
    Some(Format {
        url,
        kind,
        quality: if height > 0 {
            format!("{height}p")
        } else {
            clean(f["format"].as_str().unwrap_or(&ext), 40)
        },
        height: if kind == Kind::Video { height } else { 0 },
        // The archive muxes picture and sound; `size` stands in for bitrate so the biggest
        // (best) file of equal height wins.
        bitrate: size / 1024,
        with_audio: Some(true),
        extension: ext,
        vcodec: String::new(),
        acodec: String::new(),
    })
}

/// Files of an item as formats (public so tests can feed a fixture).
pub fn media_from(item: &str, data: &Value) -> Result<MediaSet> {
    if data["is_dark"] == true || data["metadata"]["access-restricted-item"] == "true" {
        return Err("ACCESS");
    }
    let title = data["metadata"]["title"]
        .as_str()
        .or_else(|| data["metadata"]["title"][0].as_str())
        .unwrap_or(item);
    let mut formats: Vec<Format> = data["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| candidate(item, f))
        .collect();
    if formats.is_empty() {
        return Err("NO_MEDIA");
    }
    // Several renditions share a height of 0: prefer small, widely playable ones over huge masters.
    formats.sort_by_key(|f| (f.kind != Kind::Video, f.url.path().to_owned()));
    Ok(MediaSet {
        context: None,
        title: clean(title, 160),
        thumbnail: Url::parse(&format!("https://archive.org/services/img/{item}")).ok(),
        formats,
    })
}

pub async fn resolve(url: &Url) -> Result<MediaSet> {
    let id = item_id(url).ok_or("NO_SOURCE")?;
    let api = Url::parse(&format!("https://archive.org/metadata/{id}")).map_err(|_| "URL")?;
    let res = net::get(&api, false).await?;
    let bytes = net::body(res, net::JSON_LIMIT * 2).await?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| "API_JSON")?;
    if data.as_object().is_some_and(|o| o.is_empty()) {
        return Err("UNAVAILABLE");
    }
    media_from(&id, &data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn items_are_recognised_by_their_page_or_download_link() {
        let id = |s: &str| item_id(&Url::parse(s).unwrap());
        assert_eq!(
            id("https://archive.org/details/funny_or_die_1").as_deref(),
            Some("funny_or_die_1")
        );
        assert_eq!(
            id("https://archive.org/download/abc/file%20x.mp4").as_deref(),
            Some("abc")
        );
        assert_eq!(id("https://archive.org/search?query=x"), None);
        assert_eq!(id("https://evil.example/details/abc"), None);
        assert_eq!(id("https://archive.org/details/a%2Fb"), None);
    }

    #[test]
    fn the_file_list_becomes_downloadable_formats() {
        let data = json!({
            "metadata": {"title": "Jesus vs Jesus"},
            "files": [
                {"name":"a.mp4","format":"h.264","source":"derivative","size":"2048","height":"480"},
                {"name":"a_thumb.mp4","format":"h.264","size":"10"},
                {"name":"__ia_thumb.jpg","size":"10"},
                {"name":"a.xml","size":"10"},
                {"name":"sub dir/b file.mp3","size":"4096"},
                {"name":"empty.mp4","size":"0"}
            ]
        });
        let set = media_from("item1", &data).unwrap();
        assert_eq!(set.title, "Jesus vs Jesus");
        assert_eq!(set.formats.len(), 2);
        let best = set.choices("Auto").unwrap()[0];
        assert_eq!(
            best.url.as_str(),
            "https://archive.org/download/item1/a.mp4"
        );
        assert_eq!(best.height, 480);
        let audio = set.choices("Audio").unwrap()[0];
        assert_eq!(
            audio.url.as_str(),
            "https://archive.org/download/item1/sub%20dir/b%20file.mp3"
        );
        assert_eq!(
            media_from("x", &json!({"files": [{"name":"a.xml","size":"1"}]})).err(),
            Some("NO_MEDIA")
        );
        assert_eq!(
            media_from("x", &json!({"is_dark": true, "files": []})).err(),
            Some("ACCESS")
        );
    }
}
