//! Public Bilibili collections and subtitle sidecars. Never resolve restricted streams here.
use super::{Hit, Source, normalize_date};
use crate::{
    integration::clean,
    net::{self, Result},
};
use reqwest::Url;
use serde_json::Value;
use std::collections::HashSet;

async fn json(url: &Url) -> Result<Value> {
    let (response, _) = net::public_get(url).await?;
    let bytes = net::body(response, 4 * 1024 * 1024).await?;
    serde_json::from_slice(&bytes).map_err(|_| "EXTRACT")
}

async fn data(path: &str) -> Result<Value> {
    let mut v =
        json(&Url::parse(&format!("https://api.bilibili.com/{path}")).map_err(|_| "URL")?).await?;
    match v["code"].as_i64() {
        Some(0) => Ok(v["data"].take()),
        Some(-352 | -412) => Err("VERIFICATION"),
        Some(-101 | -403) => Err("ACCESS"),
        _ => Err("NO_MEDIA"),
    }
}

fn video_id(url: &Url) -> Result<String> {
    let id = url
        .path()
        .strip_prefix("/video/")
        .and_then(|v| v.split('/').next())
        .ok_or("NO_SOURCE")?;
    if id.starts_with("BV") && id.len() == 12 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(format!("bvid={id}"))
    } else if let Some(n) = id.strip_prefix("av").and_then(|s| s.parse::<u64>().ok()) {
        Ok(format!("aid={n}"))
    } else {
        Err("URL")
    }
}

fn image(v: &Value) -> Option<Url> {
    let mut u = Url::parse(v.as_str()?).ok()?;
    u.set_scheme("https").ok()?;
    net::validate(&u).ok()?;
    Some(u)
}

pub(super) async fn scan(url: &Url, limit: usize) -> Result<(String, Vec<Hit>)> {
    let mut hits = Vec::new();
    if url.host_str() == Some("space.bilibili.com") {
        let mid = url
            .path()
            .trim_matches('/')
            .split('/')
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or("URL")?;
        let mut seen = HashSet::new();
        for n in 1..=limit.div_ceil(30) {
            let page = match data(&format!(
                "x/space/arc/search?mid={mid}&pn={n}&ps=30&order=pubdate"
            ))
            .await
            {
                Ok(v) => v,
                Err(_) if !hits.is_empty() => break,
                Err(code) => return Err(code),
            };
            let Some(list) = page["list"]["vlist"].as_array() else {
                break;
            };
            let before = hits.len();
            for v in list {
                let Some(id) = v["bvid"].as_str().filter(|s| {
                    s.starts_with("BV")
                        && s.len() == 12
                        && s.bytes().all(|b| b.is_ascii_alphanumeric())
                }) else {
                    continue;
                };
                if !seen.insert(id.to_owned()) {
                    continue;
                }
                let link = Url::parse(&format!("https://www.bilibili.com/video/{id}"))
                    .map_err(|_| "URL")?;
                let mut h = Hit::new(
                    Source::Bilibili,
                    clean(v["title"].as_str().unwrap_or(id), 180),
                    link,
                );
                h.author = clean(v["author"].as_str().unwrap_or_default(), 100);
                h.date = normalize_date(&v["created"].to_string());
                h.views = v["play"].as_u64();
                h.thumbnail = image(&v["pic"]);
                h.duration = v["length"].as_str().and_then(super::parse_duration_str);
                hits.push(h);
                if hits.len() >= limit {
                    break;
                }
            }
            if list.len() < 30 || hits.len() == before || hits.len() >= limit {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        }
        return Ok((
            hits.first().map(|h| h.author.clone()).unwrap_or_default(),
            hits,
        ));
    }
    let view = data(&format!("x/web-interface/view?{}", video_id(url)?)).await?;
    let name = clean(view["title"].as_str().unwrap_or_default(), 180);
    for (i, part) in view["pages"]
        .as_array()
        .ok_or("NO_MEDIA")?
        .iter()
        .take(limit)
        .enumerate()
    {
        let mut u = url.clone();
        u.set_query(Some(&format!("p={}", i + 1)));
        let mut h = Hit::new(
            Source::Bilibili,
            clean(part["part"].as_str().unwrap_or(&name), 180),
            u,
        );
        h.duration = part["duration"].as_u64();
        h.thumbnail = image(&view["pic"]);
        hits.push(h);
    }
    Ok((name, hits))
}

fn srt(v: &Value) -> Result<String> {
    let stamp = |s: f64| {
        let ms = (s * 1000.).round() as u64;
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    };
    let mut out = String::new();
    let mut n = 0;
    for line in v["body"].as_array().ok_or("NO_MEDIA")? {
        if let (Some(a), Some(b), Some(text)) = (
            line["from"].as_f64(),
            line["to"].as_f64(),
            line["content"].as_str(),
        ) && a >= 0.
            && b > a
            && !text.trim().is_empty()
        {
            n += 1;
            out.push_str(&format!(
                "{n}\n{} --> {}\n{}\n\n",
                stamp(a),
                stamp(b),
                text.trim()
            ));
        }
    }
    if n == 0 {
        return Err("NO_MEDIA");
    }
    Ok(out)
}

pub async fn bilibili_subtitle(url: &Url) -> Result<String> {
    if zm_core::source::platform(url) != Some("Bilibili") {
        return Err("NO_SOURCE");
    }
    let id = video_id(url)?;
    let index = url
        .query_pairs()
        .find(|(k, _)| k == "p")
        .map_or(Some(0), |(_, v)| v.parse::<usize>().ok()?.checked_sub(1))
        .ok_or("URL")?;
    let view = data(&format!("x/web-interface/view?{id}")).await?;
    let cid = view["pages"][index]["cid"].as_u64().ok_or("NO_MEDIA")?;
    let player = data(&format!("x/player/v2?{id}&cid={cid}")).await?;
    let raw = player["subtitle"]["subtitles"]
        .as_array()
        .and_then(|xs| {
            xs.iter()
                .find_map(|x| x["subtitle_url"].as_str().filter(|s| !s.is_empty()))
        })
        .ok_or("NO_MEDIA")?;
    let link = Url::parse("https://www.bilibili.com/")
        .unwrap()
        .join(raw)
        .map_err(|_| "URL")?;
    net::validate(&link)?;
    if !link
        .host_str()
        .is_some_and(|h| h.ends_with(".hdslb.com") || h.ends_with(".bilibili.com"))
    {
        return Err("URL");
    }
    srt(&json(&link).await?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn converts_public_captions() {
        let v = serde_json::json!({"body":[{"from":0.25,"to":61.04,"content":"Xin chào"},{"from":3,"to":1,"content":"bad"}]});
        assert_eq!(
            super::srt(&v).unwrap(),
            "1\n00:00:00,250 --> 00:01:01,040\nXin chào\n\n"
        );
    }
}
