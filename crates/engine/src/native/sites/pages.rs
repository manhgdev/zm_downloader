//! Only use sources published for the current post. Server-rendered pages
//! can also contain unrelated recommendations or a ten-second search preview.
use super::*;
pub(super) fn extract(fetcher: &dyn Fetcher, url: &Url, info: Info) -> Result<Info> {
    let (info, restriction) = inspect(fetcher, url, info)?;
    if let Some(code) = restriction {
        return Err(code);
    }
    Ok(info)
}

// Some pages expose a public title and poster even though the full video
// needs permission. Keep those fields for Discover, never for a transfer.
pub(super) fn inspect(
    fetcher: &dyn Fetcher,
    url: &Url,
    info: Info,
) -> Result<(Info, Option<&'static str>)> {
    let (origin, body) = page(fetcher, url.as_str())?;
    if platform(&origin) != platform(url) {
        return Err("REDIRECT");
    }
    let site = platform(&origin).ok_or("NO_SOURCE")?;
    if origin.path() == "/404" || body.contains("视频不存在") {
        return Err("UNAVAILABLE");
    }
    let result = parse_page(&origin, &body, site, info.clone());
    let code = match result {
        Ok(info) => return Ok((info, None)),
        Err(code @ ("ACCESS" | "PREVIEW_ONLY" | "PROTECTED"))
            if matches!(
                site,
                "Youku" | "Hongguo" | "iQIYI" | "Huangguo" | "Tencent Video" | "Mango TV"
            ) =>
        {
            code
        }
        Err("PLAYER") if matches!(site, "iQIYI" | "Tencent Video" | "Mango TV") => "PLAYER",
        Err(code) => return Err(code),
    };
    let mut objects = html::json_ld(&body)
        .into_iter()
        .filter(|o| o["@type"] == "VideoObject");
    let obj = objects.next().ok_or(code)?;
    if objects.next().is_some() || url.path() != origin.path() {
        return Err(code);
    }
    let field = if site == "iQIYI" { "url" } else { "contentUrl" };
    let media_page = obj[field]
        .as_str()
        .and_then(|s| Url::parse(s).ok())
        .ok_or(code)?;
    let matched = match site {
        "Youku" => platform(&media_page) == Some("Youku") && media_page.path() == origin.path(),
        "Tencent Video" | "Mango TV" => {
            platform(&media_page) == Some(site) && media_page.path() == origin.path()
        }
        // iQIYI publishes /short/ pages with a canonical /play/ URL.
        // Require the exact slug, since the page also includes recommendations.
        "iQIYI" => {
            let slug = origin
                .path()
                .strip_prefix("/short/")
                .or_else(|| origin.path().strip_prefix("/play/"))
                .filter(|s| !s.is_empty() && !s.contains('/'))
                .ok_or(code)?;
            media_page.origin() == origin.origin()
                && media_page.path().strip_prefix("/play/") == Some(slug)
        }
        "Hongguo" => {
            let state = assignment(&body, "_ROUTER_DATA").ok_or(code)?;
            let row = &state["loaderData"]["player_(series_id)/page"];
            let seo = &row["publicVideoSeo"];
            let id = row["vid"].as_str().filter(|s| id_part(s)).ok_or(code)?;
            let series = origin
                .path()
                .trim_end_matches('/')
                .strip_prefix("/player/")
                .ok_or(code)?;
            seo["available"] == true
                && seo["seriesId"] == series
                && seo["itemId"] == id
                && media_page.origin() == origin.origin()
                && media_page
                    .path()
                    .starts_with(&format!("/video/public/{id}/"))
        }
        _ => false,
    };
    if !matched {
        return Err(code);
    }
    let mut info = info;
    info.title = obj["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(code)?
        .to_owned();
    info.thumbnail = obj["thumbnailUrl"]
        .as_str()
        .or_else(|| obj["thumbnailUrl"][0].as_str())
        .map(str::to_owned);
    info.duration = obj["duration"]
        .as_str()
        .and_then(telluride::util::parse_duration);
    Ok((info, Some(code)))
}

fn parse_page(origin: &Url, body: &str, site: &str, mut info: Info) -> Result<Info> {
    info.title = html::meta_content(body, &["og:title"])
        .or_else(|| html::title(body))
        .unwrap_or_else(|| site.to_owned());
    info.thumbnail = html::meta_content(body, &["og:image"]);
    match site {
        "Huangguo" => return huangguo(origin, body, info),
        "Hongguo" => return hongguo(origin, body, info),
        "Xiaohongshu" => return note(origin, body, info),
        _ => {}
    }
    // A contentUrl pointing back to the watch page is not a media file.
    let candidates: Vec<_> = html::json_ld(body)
        .into_iter()
        .filter(|v| v["@type"] == "VideoObject")
        .collect();
    // Ambiguity must not turn a declared restriction into a fallback request.
    if candidates
        .iter()
        .any(|obj| obj["isAccessibleForFree"] == false)
    {
        return Err("ACCESS");
    }
    if candidates.iter().any(|obj| obj["isPreview"] == true) {
        return Err("PREVIEW_ONLY");
    }
    if let [obj] = candidates.as_slice()
        && let Some(raw) = obj["contentUrl"].as_str()
        && let Ok(target) = Url::parse(raw)
        && target != *origin
        && target
            .path()
            .rsplit_once('.')
            .is_some_and(|(_, ext)| matches!(ext, "mp4" | "webm" | "m3u8" | "mov"))
    {
        push(&mut info, raw, obj["height"].as_u64());
    }
    if info.formats.is_empty() {
        return Err("PLAYER");
    }
    checked(info)
}

pub(super) fn assignment(body: &str, variable: &str) -> Option<Value> {
    body.split(variable)
        .skip(1)
        .find_map(|s| json_prefix(s.trim_start().strip_prefix('=')?))
}
fn huangguo(origin: &Url, body: &str, info: Info) -> Result<Info> {
    if origin
        .domain()
        .is_some_and(|d| d == "huangguodrama.ai" || d.ends_with(".huangguodrama.ai"))
    {
        return huangguo_ai(origin, body, info);
    }
    huangguo_legacy(origin, body, info)
}

fn decode_next_frames(body: &str) -> String {
    let mut frames = String::new();
    for chunk in body.split("self.__next_f.push(").skip(1) {
        if let Some(frame) = json_prefix(chunk)
            && frame[0] == 1
            && let Some(raw) = frame[1].as_str()
        {
            frames.push_str(raw);
        }
    }
    frames
}

fn valid_huangguo_ai_media(raw: &str) -> bool {
    let Ok(u) = Url::parse(raw) else {
        return false;
    };
    u.scheme() == "https"
        && u.domain().is_some_and(|d| {
            d == "media.huangguodrama.ai"
                || d == "huangguo.chat"
                || d.ends_with(".huangguodrama.ai")
        })
        && !u.path().contains("/card-preview/")
        && u.path()
            .rsplit_once('.')
            .is_some_and(|(_, ext)| matches!(ext, "mp4" | "m3u8"))
}

fn huangguo_ai(origin: &Url, body: &str, mut info: Info) -> Result<Info> {
    let mut segs: Vec<&str> = origin
        .path()
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segs.first().is_some_and(|loc| {
        matches!(
            *loc,
            "en" | "vi" | "zh" | "zh-hant" | "ja" | "es" | "fr" | "id" | "pt" | "ru" | "th" | "ar"
        )
    }) {
        segs.remove(0);
    }
    let (section, id, path_ep) = match segs.as_slice() {
        [sec @ ("video" | "detail" | "drama-library"), id] if numeric(id) => (*sec, *id, None),
        ["video", id, ep_seg] if numeric(id) => {
            let n = ep_seg
                .strip_prefix("ep-")
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0)
                .ok_or("URL")?;
            ("video", *id, Some(n))
        }
        _ => return Err("NO_SOURCE"),
    };

    let mut query_ep = None;
    for (key, val) in origin.query_pairs() {
        if matches!(key.as_ref(), "episode" | "ep") {
            let n = val.parse::<u64>().ok().filter(|n| *n > 0).ok_or("URL")?;
            query_ep = Some(n);
        }
    }
    let requested_ep = query_ep.or(path_ep);

    if section == "drama-library" && body.contains("正片待上线") {
        return Err("PREVIEW_ONLY");
    }

    let id_token = format!("/{id}/");
    let id_cover = format!("/{id}");
    let ld_objs = html::json_ld(body);

    for obj in &ld_objs {
        if obj["@type"] == "TVSeries"
            && obj["url"]
                .as_str()
                .is_some_and(|u| u.contains(&id_token) || u.ends_with(&id_cover))
        {
            if obj["isAccessibleForFree"] == false {
                return Err("ACCESS");
            }
            if let Some(name) = obj["name"].as_str().filter(|s| !s.is_empty()) {
                info.title = name.to_owned();
            }
            if let Some(img) = obj["image"]
                .as_str()
                .or_else(|| obj["image"][0].as_str())
                .filter(|s| s.starts_with("https://"))
            {
                info.thumbnail = Some(img.to_owned());
            }
        }
    }

    let mut vo_media: Option<String> = None;
    for obj in &ld_objs {
        if obj["@type"] != "VideoObject" {
            continue;
        }
        let matches_id = [
            obj["@id"].as_str(),
            obj["url"].as_str(),
            obj["isPartOf"]["url"].as_str(),
            obj["thumbnailUrl"].as_str(),
            obj["thumbnailUrl"][0].as_str(),
        ]
        .into_iter()
        .flatten()
        .any(|u| {
            u.contains(&id_token)
                || u.contains(&format!("/{id}."))
                || u.contains(&format!("/{id}-"))
        });
        if !matches_id {
            continue;
        }
        if obj["isAccessibleForFree"] == false {
            return Err("ACCESS");
        }
        if obj["isPreview"] == true {
            return Err("PREVIEW_ONLY");
        }
        if let Some(name) = obj["name"].as_str().filter(|s| !s.is_empty()) {
            info.title = name.to_owned();
        }
        if info.thumbnail.is_none()
            && let Some(img) = obj["thumbnailUrl"]
                .as_str()
                .or_else(|| obj["thumbnailUrl"][0].as_str())
                .filter(|s| s.starts_with("https://"))
        {
            info.thumbnail = Some(img.to_owned());
        }
        if let Some(dur) = obj["duration"]
            .as_str()
            .and_then(telluride::util::parse_duration)
        {
            info.duration = Some(dur);
        }
        if let Some(raw) = obj["contentUrl"]
            .as_str()
            .filter(|s| valid_huangguo_ai_media(s))
        {
            vo_media = Some(raw.to_owned());
        }
        break;
    }

    // Inspect matching <video data-drama-id="{id}"> player block if present
    let mut player_ep: Option<u64> = None;
    let mut player_sources: Vec<String> = Vec::new();
    for seg in body.split("<video ").skip(1) {
        let Some((tag, rest)) = seg.split_once('>') else {
            continue;
        };
        if html::attr(tag, "data-drama-id").as_deref() != Some(id) {
            continue;
        }
        if html::attr(tag, "data-media-kind").as_deref() == Some("preview") {
            continue;
        }
        player_ep = html::attr(tag, "data-episode").and_then(|s| s.parse::<u64>().ok());
        if let Some(inner) = rest.split("</video>").next() {
            for src_seg in inner.split("<source ").skip(1) {
                if let Some((src_tag, _)) = src_seg.split_once('>')
                    && let Some(src) = html::attr(src_tag, "src")
                    && valid_huangguo_ai_media(&src)
                {
                    player_sources.push(src);
                }
            }
        }
        if let Some(src) = html::attr(tag, "src")
            && valid_huangguo_ai_media(&src)
        {
            player_sources.push(src);
        }
        if let Some(backup) = html::attr(tag, "data-media-backup-src")
            && valid_huangguo_ai_media(&backup)
        {
            player_sources.push(backup);
        }
        break;
    }

    let need_frame_lookup = match requested_ep {
        Some(ep) => path_ep != Some(ep) && player_ep != Some(ep) && ep > 1,
        None => vo_media.is_none() && player_sources.is_empty(),
    };

    if need_frame_lookup {
        let target_ep = requested_ep.unwrap_or(1);
        let frames = decode_next_frames(body);
        let needle = format!("{{\"n\":{target_ep},");
        let mut found_ep = false;
        for chunk in frames.split(&needle).skip(1) {
            let candidate = format!("{needle}{chunk}");
            let Some(ep_obj) = json_prefix(&candidate) else {
                continue;
            };
            if ep_obj["n"].as_u64() != Some(target_ep) {
                continue;
            }
            if let Some(cover) = ep_obj["cover"].as_str()
                && !cover.contains(&id_cover)
            {
                continue;
            }
            if ep_obj["isPreview"] == true || ep_obj["isVip"] == true || ep_obj["drm"] == true {
                return Err("PROTECTED");
            }
            if let Some(raw) = ep_obj["video"]
                .as_str()
                .filter(|s| valid_huangguo_ai_media(s))
            {
                push(&mut info, raw, None);
                if let Some(ep_title) = ep_obj["title"].as_str().filter(|s| !s.is_empty()) {
                    info.title = format!("{} - {target_ep} ({ep_title})", info.title);
                } else {
                    info.title = format!("{} - {target_ep}", info.title);
                }
                found_ep = true;
                break;
            }
        }
        if !found_ep && requested_ep.is_some() {
            return Err("NO_MEDIA");
        }
    } else {
        if let Some(raw) = &vo_media {
            push(&mut info, raw, None);
        }
        for raw in &player_sources {
            push(&mut info, raw, None);
        }
    }

    info.id = match requested_ep {
        Some(ep) => format!("{id}-{ep}"),
        None => id.to_owned(),
    };
    if info.formats.is_empty() {
        return Err("PLAYER");
    }
    checked(info)
}

fn huangguo_legacy(origin: &Url, body: &str, mut info: Info) -> Result<Info> {
    let slug = origin
        .path()
        .trim_end_matches('/')
        .strip_prefix("/videos/")
        .filter(|s| id_part(s))
        .ok_or("NO_SOURCE")?;
    let number = origin
        .query_pairs()
        .find(|(key, _)| matches!(key.as_ref(), "episode" | "ep"))
        .map_or(Some(1), |(_, v)| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or("URL")?;
    // Decode the public Next.js data frames as JSON, never evaluate page code.
    let frames = decode_next_frames(body);
    let item = frames
        .split("\"initialVideo\":")
        .skip(1)
        .filter_map(json_prefix)
        .find(|v| v["seoSlug"] == slug || v["id"] == slug)
        .ok_or("PLAYER")?;
    let id = item["id"]
        .as_str()
        .filter(|s| id_part(s))
        .ok_or("EXTRACT")?;
    if item["freeEpisodeCount"].as_u64().unwrap_or_default() < number {
        return Err("ACCESS");
    }
    let episode = item["episodes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e["episode"] == number)
        .ok_or("NO_MEDIA")?;
    if episode["isPreview"] == true || episode["isVip"] == true || episode["drm"] == true {
        return Err("PROTECTED");
    }
    let source = episode["url"].as_str().ok_or("NO_MEDIA")?;
    let media = if source.starts_with("https://") {
        Url::parse(source).map_err(|_| "URL")?
    } else {
        // Relative URLs use the public website player, not the signed-in app.
        let path = source.strip_prefix('/').unwrap_or(source);
        if !path.ends_with(".m3u8")
            || !path.split('/').all(|p| {
                !p.is_empty()
                    && p != ".."
                    && p != "."
                    && p.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            })
        {
            return Err("URL");
        }
        Url::parse(&format!(
            "https://dqsibjrdsxx5r.cloudfront.net/officialWebsite/video/{id}/m3u8/{path}"
        ))
        .map_err(|_| "URL")?
    };
    info.id = format!("{id}-{number}");
    info.title = format!("{} - {number}", item["title"].as_str().unwrap_or(slug));
    info.duration = episode["playTime"].as_u64();
    push(&mut info, media.as_str(), None);
    checked(info)
}

fn hongguo(origin: &Url, body: &str, mut info: Info) -> Result<Info> {
    let state = assignment(body, "_ROUTER_DATA").ok_or("PLAYER")?;
    let video = &state["loaderData"]["player_(series_id)/page"];
    let seo = &video["publicVideoSeo"];
    if video["req"]["pcLoginRequired"] == true
        || video["seriesDetail"]["pay_type"]
            .as_i64()
            .is_some_and(|n| n > 0)
    {
        return Err("ACCESS");
    }
    // The public search video may be ten seconds regardless of the full
    // episode duration. It is not a playable copy of the protected episode.
    if video["protectedPlayback"] == true {
        return Err(if seo["available"] == true {
            "PREVIEW_ONLY"
        } else {
            "PROTECTED"
        });
    }
    if video["protectedPlayback"] != false || seo["available"] != true {
        return Err("PLAYER");
    }
    let series = origin
        .path()
        .trim_end_matches('/')
        .strip_prefix("/player/")
        .ok_or("NO_SOURCE")?;
    let id = video["vid"]
        .as_str()
        .filter(|s| id_part(s))
        .ok_or("NO_MEDIA")?;
    if seo["itemId"] != id || seo["seriesId"] != series {
        return Err("NO_MEDIA");
    }
    let path = format!("/video/public/{id}/");
    for src in html::media_sources(body) {
        if let Ok(url) = origin.join(&src.url)
            && origin.origin() == url.origin()
            && url.path().starts_with(&path)
            && url.path().ends_with(".mp4")
        {
            push(&mut info, url.as_str(), seo["height"].as_u64());
        }
    }
    checked(info)
}

fn note(origin: &Url, body: &str, mut info: Info) -> Result<Info> {
    let id = origin
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| id_part(s))
        .ok_or("URL")?;
    let state = assignment(body, "window.__INITIAL_STATE__").ok_or("PLAYER")?;
    let item = &state["note"]["noteDetailMap"][id]["note"];
    if item["noteId"].as_str().is_some_and(|n| n != id) {
        return Err("NO_MEDIA");
    }
    info.id = id.into();
    if let Some(title) = item["title"].as_str().filter(|s| !s.is_empty()) {
        info.title = title.into()
    }
    info.uploader = item["user"]["nickname"].as_str().map(str::to_owned);
    if let Some(cover) = item["imageList"][0]["urlDefault"]
        .as_str()
        .or_else(|| item["imageList"][0]["urlPre"].as_str())
    {
        info.thumbnail = Some(cover.replacen("http://", "https://", 1));
    }
    // The uploaded original (yt-dlp `originVideoKey`), with its own audio.
    if let Some(key) = item["video"]["consumer"]["originVideoKey"]
        .as_str()
        .filter(|k| !k.is_empty() && !k.contains("..") && !k.starts_with('/'))
    {
        push(
            &mut info,
            &format!("https://sns-video-bd.xhscdn.com/{key}"),
            None,
        );
    }
    for stream in item["video"]["media"]["stream"]
        .as_object()
        .into_iter()
        .flat_map(|v| v.values())
        .flat_map(|v| v.as_array().into_iter().flatten())
        .take(32)
    {
        if stream["drm"] == true {
            continue;
        }
        info.duration = stream["duration"].as_u64().map(|ms| ms.div_ceil(1000));
        for raw in stream["backupUrls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .chain(stream["masterUrl"].as_str())
        {
            push(&mut info, raw, stream["height"].as_u64());
        }
    }
    checked(info)
}
