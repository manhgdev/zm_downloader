use super::{Hit, Page, Source};
use crate::{
    integration::{clean, number, path, string},
    net::{self, Result},
};
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;

fn address(value: &Value) -> Option<Url> {
    let url = Url::parse(value.as_str()?).ok()?;
    net::validate(&url).ok()?;
    Some(url)
}
fn first<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .find_map(|k| path(v, k).filter(|x| !x.is_null()))
}
fn text(v: &Value, keys: &[&str], limit: usize) -> String {
    first(v, keys)
        .and_then(string)
        .map(|s| clean(&s, limit))
        .unwrap_or_default()
}
fn youtube(v: &Value) -> Option<Hit> {
    let mut url = address(&v["url"]).filter(|u| zm_core::source::platform(u) == Some("YouTube"));
    if url.is_none() {
        let id = text(v, &["videoId", "video_id", "id"], 64);
        if id.len() != 11
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        {
            return None;
        }
        url = Url::parse(&format!("https://www.youtube.com/watch?v={id}")).ok()
    }
    let title = text(v, &["title", "name"], 180);
    if title.is_empty() {
        return None;
    }
    let mut hit = Hit::new(Source::YouTube, title, url?);
    hit.author = text(
        v,
        &["author.name", "channel.name", "channelTitle", "author"],
        80,
    );
    hit.views = number(&v["views"]).or_else(|| number(&v["viewCount"]));
    hit.duration = first(v, &["seconds", "duration.seconds", "duration"])
        .and_then(super::parse_duration_value);
    hit.likes = number(&v["likes"]);
    hit.comments = number(&v["comments"]);
    hit.date = first(v, &["publishedAt", "published", "uploadDate", "ago"])
        .and_then(|d| {
            d.as_i64()
                .map(super::date_from_unix)
                .or_else(|| d.as_str().map(super::normalize_date))
        })
        .unwrap_or_default();
    hit.thumbnail = first(v, &["thumbnail.url", "thumbnail", "image"]).and_then(address);
    Some(hit)
}
fn tiktok(row: &Value) -> Option<Hit> {
    let v = first(row, &["aweme_info", "aweme", "item", "itemInfo.itemStruct"]).unwrap_or(row);
    let user = text(v, &["author.unique_id", "author.uniqueId", "unique_id"], 64);
    let id = text(v, &["aweme_id", "id", "item_id"], 40);
    let url = if !user.is_empty()
        && user
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.".contains(&c))
        && !id.is_empty()
        && id.bytes().all(|c| c.is_ascii_digit())
    {
        Url::parse(&format!("https://www.tiktok.com/@{user}/video/{id}")).ok()?
    } else {
        first(v, &["share_url", "share_info.share_url", "url"])
            .and_then(address)
            .filter(|u| zm_core::source::platform(u) == Some("TikTok"))?
    };
    let mut title = text(v, &["desc", "title", "description"], 180);
    if title.is_empty() {
        title = format!("TikTok · {id}")
    }
    let mut hit = Hit::new(Source::TikTok, title, url);
    hit.author = text(
        v,
        &["author.nickname", "author.unique_id", "author.uniqueId"],
        80,
    );
    hit.views = first(
        v,
        &["statistics.play_count", "stats.playCount", "play_count"],
    )
    .and_then(number);
    hit.likes = first(
        v,
        &["statistics.digg_count", "stats.diggCount", "digg_count"],
    )
    .and_then(number);
    hit.comments = first(
        v,
        &[
            "statistics.comment_count",
            "stats.commentCount",
            "comment_count",
        ],
    )
    .and_then(number);
    hit.duration = first(v, &["video.duration", "duration"]).and_then(|d| {
        let n = number(d)?;
        Some(if v.get("aweme_id").is_some() || n >= 10_000 {
            n / 1000
        } else {
            n
        })
        .filter(|s| *s > 0)
    });
    hit.date = first(v, &["create_time", "createTime", "createTimeISO"])
        .and_then(|d| {
            d.as_i64()
                .map(super::date_from_unix)
                .or_else(|| d.as_str().map(super::normalize_date))
        })
        .unwrap_or_default();
    hit.thumbnail = first(
        v,
        &[
            "video.cover.url_list",
            "video.origin_cover.url_list",
            "video.cover",
            "cover",
        ],
    )
    .and_then(|v| {
        v.as_array()
            .and_then(|a| a.iter().find_map(address))
            .or_else(|| address(v))
    });
    Some(hit)
}
pub fn parse(source: Source, data: &Value, offset: usize) -> Result<Page> {
    let keys: &[&str] = match source {
        Source::YouTube => &[
            "videos",
            "data.videos",
            "items",
            "data.items",
            "data",
            "all",
        ],
        Source::TikTok => &[
            "aweme_list",
            "data.aweme_list",
            "item_list",
            "data.item_list",
            "itemList",
            "data.itemList",
            "items",
            "data.items",
            "data.data",
            "data",
        ],
        _ => return Err("NO_SOURCE"),
    };
    let list = keys
        .iter()
        .find_map(|k| path(data, k).and_then(Value::as_array))
        .or_else(|| data.as_array())
        .ok_or("API_MAP")?;
    let mut seen = HashSet::new();
    let items: Vec<_> = list
        .iter()
        .filter_map(|v| match source {
            Source::YouTube => youtube(v),
            _ => tiktok(v),
        })
        .filter(|hit| seen.insert(hit.url.clone()))
        .take(36)
        .collect();
    if !list.is_empty() && items.is_empty() {
        return Err("API_MAP");
    }
    let next = if source == Source::TikTok
        && !items.is_empty()
        && first(data, &["has_more", "hasMore", "data.has_more"])
            .is_some_and(|v| v == true || number(v) == Some(1))
    {
        first(data, &["cursor", "data.cursor", "offset"])
            .and_then(number)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n > offset)
            .or_else(|| offset.checked_add(list.len()))
    } else {
        None
    };
    Ok(Page { items, next })
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn youtube_search() {
        let page=parse(Source::YouTube,&json!({"videos":[
            {"videoId":"ys_iaP5KNdg","title":"A","author":{"name":"Channel"},"duration":{"seconds":71},"views":1234,"publishedAt":"20240115"},
            {"url":"https://www.youtube.com/watch?v=ys_iaP5KNdg","title":"duplicate"},
            {"url":"https://other.example/video","title":"untrusted"}
        ]}),0).unwrap();
        assert_eq!(page.items.len(), 1);
        let hit = &page.items[0];
        assert_eq!(
            hit.url.as_str(),
            crate::integration::config::YOUTUBE_EXAMPLE
        );
        assert_eq!(hit.author, "Channel");
        assert_eq!(hit.views, Some(1234));
        assert_eq!(hit.duration, Some(71));
        assert_eq!(hit.date, "2024-01-15");
    }
    #[test]
    fn tiktok_search() {
        let page=parse(Source::TikTok,&json!({"has_more":1,"cursor":12,"data":[{"aweme_info":{
            "aweme_id":"7237370304337628442","author":{"unique_id":"yeuphimzz","nickname":"Movie"},"desc":"Test",
            "create_time":1700000000,
            "video":{"duration":92000,"cover":{"url_list":["https://cdn.example/image.jpg"]}},"statistics":{"play_count":456,"digg_count":55,"comment_count":2}
        }}]}),0).unwrap();
        assert_eq!(page.next, Some(12));
        let hit = &page.items[0];
        assert_eq!(hit.url.as_str(), crate::integration::config::TIKTOK_EXAMPLE);
        assert_eq!(hit.duration, Some(92));
        assert_eq!(hit.likes, Some(55));
        assert_eq!(hit.comments, Some(2));
        assert_eq!(hit.date, "2023-11-14");
    }
}
