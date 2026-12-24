//! Lightweight "what is this link called?" lookup. A pasted URL only holds an id, so the UI would
//! show `BV1uZU3YCEQC` until the whole transfer ends. This asks the platform's oEmbed / public
//! metadata endpoint (or the page's `og:title` / `<title>`) for the real title instead. It never
//! downloads media, never logs in and goes through the same HTTPS / DNS policy as everything else.
use crate::{net, transfer};
use reqwest::Url;
use std::time::Duration;
use telluride::html;
use zm_core::source::platform;

/// What the lookup found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub title: String,
    pub thumbnail: Option<String>,
}

/// Longest page prefix that is read when falling back to the HTML `<head>`.
const PAGE_LIMIT: usize = 400 * 1024;
/// A title is a title, not a caption essay.
const TITLE_CHARS: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Api {
    OEmbed,
    Bilibili,
    Nasa,
}

/// The cheap metadata endpoints worth trying first for `url`, best first.
fn endpoints(url: &Url) -> Vec<(Api, Url)> {
    let mut out = Vec::new();
    let enc = |u: &Url| -> String {
        percent_encoding::utf8_percent_encode(u.as_str(), percent_encoding::NON_ALPHANUMERIC)
            .to_string()
    };
    let mut push = |api: Api, raw: String| {
        if let Ok(u) = Url::parse(&raw) {
            out.push((api, u));
        }
    };
    if let Some(id) = crate::discovery::nasa::details_id(url) {
        let mut api = Url::parse("https://images-api.nasa.gov/search").ok();
        if let Some(u) = api.as_mut() {
            u.query_pairs_mut()
                .append_pair("nasa_id", &id)
                .append_pair("media_type", "video");
        }
        if let Some(u) = api {
            out.push((Api::Nasa, u));
        }
        return out;
    }
    match platform(url) {
        Some("YouTube") => push(
            Api::OEmbed,
            format!(
                "https://www.youtube.com/oembed?format=json&url={}",
                enc(url)
            ),
        ),
        Some("Vimeo") => push(
            Api::OEmbed,
            format!("https://vimeo.com/api/oembed.json?url={}", enc(url)),
        ),
        Some("SoundCloud") => push(
            Api::OEmbed,
            format!("https://soundcloud.com/oembed?format=json&url={}", enc(url)),
        ),
        Some("Dailymotion") => push(
            Api::OEmbed,
            format!(
                "https://www.dailymotion.com/services/oembed?format=json&url={}",
                enc(url)
            ),
        ),
        Some("TikTok") => push(
            Api::OEmbed,
            format!("https://www.tiktok.com/oembed?url={}", enc(url)),
        ),
        Some("Mixcloud") => push(
            Api::OEmbed,
            format!(
                "https://app.mixcloud.com/oembed/?format=json&url={}",
                enc(url)
            ),
        ),
        Some("Reddit") => push(
            Api::OEmbed,
            format!("https://www.reddit.com/oembed?url={}", enc(url)),
        ),
        Some("Bilibili") => {
            if let Some(id) = bilibili_id(url) {
                push(
                    Api::Bilibili,
                    format!("https://api.bilibili.com/x/web-interface/view?{id}"),
                );
            }
        }
        _ => {}
    }
    out
}

/// NASA search: `{"collection":{"items":[{"data":[{"title":…}]}]}}`.
fn parse_nasa(body: &str) -> Option<Meta> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let item = &v["collection"]["items"][0];
    Some(Meta {
        title: sane(item["data"][0]["title"].as_str()?, None)?,
        thumbnail: https(item["links"][0]["href"].as_str()),
    })
}

/// `https://commons.wikimedia.org/wiki/File:Some_name.webm` -> `Some name`.
fn wikimedia_title(url: &Url) -> Option<Meta> {
    if !matches!(url.host_str(), Some("commons.wikimedia.org")) {
        return None;
    }
    let name = url.path().strip_prefix("/wiki/File:")?;
    let name = percent_encoding::percent_decode_str(name)
        .decode_utf8()
        .ok()?;
    let stem = name.rsplit_once('.').map_or(&*name, |(s, _)| s);
    Some(Meta {
        title: sane(&stem.replace('_', " "), None)?,
        thumbnail: None,
    })
}

/// `bvid=BV…` / `aid=…` query of a Bilibili video link.
fn bilibili_id(url: &Url) -> Option<String> {
    let id = url.path().strip_prefix("/video/")?.split('/').next()?;
    if id.len() == 12 && id.starts_with("BV") && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(format!("bvid={id}"))
    } else {
        let n = id.strip_prefix("av")?;
        (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then(|| format!("aid={n}"))
    }
}

/// Titles that come from a login wall or an interstitial, not from the item itself.
fn generic(title: &str, site: Option<&str>) -> bool {
    let t = title.trim().to_lowercase();
    if t.is_empty() {
        return true;
    }
    if site.is_some_and(|s| t == s.to_lowercase()) {
        return true;
    }
    const STARTS: [&str; 6] = ["log in", "login", "sign in", "sign up", "登录", "đăng nhập"];
    const CONTAINS: [&str; 11] = [
        "visitor system",
        "or sign up",
        "log in to",
        "just a moment",
        "access denied",
        "attention required",
        "are you a robot",
        "verify you are",
        "captcha",
        "403 forbidden",
        "安全验证",
    ];
    const ENDS: [&str; 6] = [
        " log in",
        " login",
        " sign in",
        " sign up",
        " make your day",
        " đăng nhập",
    ];
    STARTS.iter().any(|w| t.starts_with(w))
        || ENDS.iter().any(|w| t.ends_with(w))
        || CONTAINS.iter().any(|w| t.contains(w))
        || matches!(
            t.as_str(),
            "404 not found" | "page not found" | "验证码" | "请登录"
        )
        || matches!(
            t.as_str(),
            "facebook"
                | "instagram"
                | "threads"
                | "x"
                | "twitter"
                | "tiktok"
                | "youtube"
                | "bilibili"
                | "哔哩哔哩"
                | "抖音"
                | "微博"
                | "小红书"
                | "快手"
                | "reddit"
                | "pinterest"
                | "腾讯视频"
                | "芒果tv"
        )
}

/// Drops a trailing site name (`Title - YouTube`, `Title | TikTok`, `标题_哔哩哔哩_bilibili`).
fn strip_site(title: &str) -> String {
    let mut t = title.trim().to_string();
    for sep in [" - ", " | ", " – ", " — ", " : ", "_"] {
        while let Some((head, tail)) = t.rsplit_once(sep) {
            let tail = tail.trim().to_lowercase();
            let site = matches!(
                tail.as_str(),
                "youtube"
                    | "tiktok"
                    | "bilibili"
                    | "哔哩哔哩"
                    | "哔哩哔哩_bilibili"
                    | "vimeo"
                    | "dailymotion"
                    | "soundcloud"
                    | "facebook"
                    | "instagram"
                    | "twitch"
                    | "internet archive"
                    | "bandcamp"
                    | "mixcloud"
                    | "ted"
                    | "reddit"
                    | "x"
                    | "twitter"
                    | "weibo"
                    | "腾讯视频"
                    | "爱奇艺"
                    | "优酷"
                    | "iqiyi"
                    | "youku"
            ) || tail.ends_with("bilibili.com")
                || tail.ends_with(" on twitch")
                || tail.starts_with("芒果tv")
                || tail.starts_with("free download, borrow, and streaming")
                || tail.ends_with(" on x")
                || tail.ends_with(" on twitter");
            if site && !head.trim().is_empty() {
                t = head.trim().to_string();
            } else {
                break;
            }
        }
    }
    t
}

/// `Name on Instagram: "the caption"` -> the caption; `1,3K views · 20 reactions | Title` -> `Title`.
fn strip_social(title: &str) -> String {
    let quote = |c: char| matches!(c, '"' | '\u{201c}' | '\u{201d}');
    for site in [" on Instagram: ", " on Threads: ", " on Facebook: "] {
        if let Some((_, caption)) = title.split_once(site) {
            let caption = caption.trim().trim_matches(quote).trim();
            if !caption.is_empty() {
                return caption.to_string();
            }
        }
    }
    if let Some((counts, rest)) = title.split_once(" | ") {
        let c = counts.to_lowercase();
        let counter = c.contains('·')
            && c.chars().any(|ch| ch.is_ascii_digit())
            && ["view", "reaction", "like", "lượt xem", "cảm xúc", "comment"]
                .iter()
                .any(|w| c.contains(w));
        if counter && !rest.trim().is_empty() {
            return rest.trim().to_string();
        }
    }
    title.to_string()
}

fn sane(raw: &str, site: Option<&str>) -> Option<String> {
    let text = crate::integration::clean(raw, 400);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = strip_social(&text);
    let text = strip_site(&text);
    let text: String = text.chars().take(TITLE_CHARS).collect();
    let text = text.trim().to_string();
    (!generic(&text, site)).then_some(text)
}

fn https(raw: Option<&str>) -> Option<String> {
    let raw = raw?.replacen("http://", "https://", 1);
    let raw = if raw.starts_with("//") {
        format!("https:{raw}")
    } else {
        raw
    };
    let u = Url::parse(&raw).ok()?;
    net::validate(&u).ok()?;
    Some(u.to_string())
}

/// oEmbed JSON: `{"title":…, "thumbnail_url":…}`.
fn parse_oembed(body: &str, site: Option<&str>) -> Option<Meta> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    Some(Meta {
        title: sane(v["title"].as_str()?, site)?,
        thumbnail: https(v["thumbnail_url"].as_str()),
    })
}

/// Bilibili `x/web-interface/view`: `{"code":0,"data":{"title":…,"pic":…}}`.
fn parse_bilibili(body: &str) -> Option<Meta> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    if v["code"].as_i64() != Some(0) {
        return None;
    }
    let d = &v["data"];
    Some(Meta {
        title: sane(d["title"].as_str()?, Some("Bilibili"))?,
        thumbnail: https(d["pic"].as_str()),
    })
}

/// `og:title` / `twitter:title` / `<title>` of a page head.
fn parse_page(page: &str, site: Option<&str>) -> Option<Meta> {
    let title = html::meta_content(page, &["og:title", "twitter:title"])
        .and_then(|t| sane(&t, site))
        .or_else(|| html::title(page).and_then(|t| sane(&t, site)))?;
    Some(Meta {
        title,
        thumbnail: https(html::meta_content(page, &["og:image", "twitter:image"]).as_deref()),
    })
}

async fn fetch_text(url: &Url, limit: usize) -> net::Result<String> {
    let res = net::get(url, false).await?;
    let (mut res, _) = transfer::follow(res, url.clone(), true, false).await?;
    net::status(res.status().as_u16())?;
    let mut data = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(net::request_error)? {
        let room = limit - data.len();
        data.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if data.len() >= limit {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&data).into_owned())
}

async fn attempt(url: &Url) -> Option<Meta> {
    let site = platform(url);
    for (api, endpoint) in endpoints(url) {
        let Ok(body) = fetch_text(&endpoint, 1024 * 1024).await else {
            continue;
        };
        let found = match api {
            Api::OEmbed => parse_oembed(&body, site),
            Api::Bilibili => parse_bilibili(&body),
            Api::Nasa => parse_nasa(&body),
        };
        if found.is_some() {
            return found;
        }
    }
    let page = fetch_text(url, PAGE_LIMIT).await.ok()?;
    parse_page(&page, site)
}

/// The real title (and cover) of a pasted platform link, or `None` when it cannot be told
/// quickly: not a known platform, a login wall, or no answer within a few seconds.
pub async fn lookup(url: &Url) -> Option<Meta> {
    if let Some(meta) = wikimedia_title(url) {
        return Some(meta);
    }
    if platform(url).is_none() && crate::discovery::nasa::details_id(url).is_none() {
        return None;
    }
    net::validate(url).ok()?;
    tokio::time::timeout(Duration::from_secs(10), attempt(url))
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn known_platforms_get_a_metadata_endpoint() {
        let e = endpoints(&u("https://www.youtube.com/watch?v=jNQXAC9IVRw"));
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].0, Api::OEmbed);
        assert_eq!(e[0].1.host_str(), Some("www.youtube.com"));
        assert!(e[0].1.as_str().contains("jNQXAC9IVRw"));
        let b = endpoints(&u("https://www.bilibili.com/video/BV1uZU3YCEQC/?p=1"));
        assert_eq!(b[0].0, Api::Bilibili);
        assert_eq!(b[0].1.query(), Some("bvid=BV1uZU3YCEQC"));
        let av = endpoints(&u("https://www.bilibili.com/video/av170001"));
        assert_eq!(av[0].1.query(), Some("aid=170001"));
        assert!(endpoints(&u("https://www.instagram.com/reel/x/")).is_empty());
        assert!(endpoints(&u("https://www.bilibili.com/video/not-an-id")).is_empty());
    }

    #[test]
    fn oembed_and_bilibili_bodies_give_titles() {
        let m = parse_oembed(
            r#"{"title":"Me at the zoo","thumbnail_url":"http://i.ytimg.com/vi/x/hq.jpg"}"#,
            Some("YouTube"),
        )
        .unwrap();
        assert_eq!(m.title, "Me at the zoo");
        assert_eq!(
            m.thumbnail.as_deref(),
            Some("https://i.ytimg.com/vi/x/hq.jpg")
        );
        let b = parse_bilibili(
            r#"{"code":0,"data":{"title":"一只猫 \n 的日常","pic":"//i0.hdslb.com/a.jpg"}}"#,
        )
        .unwrap();
        assert_eq!(b.title, "一只猫 的日常");
        assert_eq!(b.thumbnail.as_deref(), Some("https://i0.hdslb.com/a.jpg"));
        assert!(parse_bilibili(r#"{"code":-404,"message":"gone"}"#).is_none());
        assert!(parse_oembed("not json", None).is_none());
    }

    #[test]
    fn pages_give_og_title_then_title_without_the_site_name() {
        let page = r#"<head><title>Plain - YouTube</title>
            <meta property="og:title" content="Cats &amp; dogs | TikTok">
            <meta property="og:image" content="https://cdn.example.org/c.jpg"></head>"#;
        let m = parse_page(page, Some("TikTok")).unwrap();
        assert_eq!(m.title, "Cats & dogs");
        assert_eq!(
            m.thumbnail.as_deref(),
            Some("https://cdn.example.org/c.jpg")
        );
        let only_title = parse_page("<title>Song name - SoundCloud</title>", None).unwrap();
        assert_eq!(only_title.title, "Song name");
        assert_eq!(
            parse_page("<title>标题_哔哩哔哩_bilibili</title>", Some("Bilibili"))
                .unwrap()
                .title,
            "标题"
        );
        let mango = "<title>郭柯宇深情献唱 - 芒果TV-天生青春</title>";
        assert_eq!(
            parse_page(mango, Some("Mango TV")).unwrap().title,
            "郭柯宇深情献唱"
        );
        assert!(parse_page("<title>腾讯视频</title>", Some("Tencent Video")).is_none());
    }

    #[test]
    fn login_walls_and_bare_site_names_are_not_titles() {
        for page in [
            "<title>Facebook</title>",
            "<title>Log in or sign up to view</title>",
            "<title>Instagram</title>",
            "<title>Just a moment...</title>",
            "<title>登录 - 微博</title>",
            "<title>Threads • Log in</title>",
            "<title>TikTok - Make Your Day</title>",
            "<title></title>",
            "no title at all",
        ] {
            assert!(parse_page(page, None).is_none(), "{page}");
        }
        assert!(sane("  ", None).is_none());
        assert_eq!(
            sane(
                "B E A U T Y on Instagram: \"If Ab is a real caption\"",
                None
            )
            .as_deref(),
            Some("If Ab is a real caption")
        );
        assert_eq!(
            sane("2,8 triệu lượt xem · 1,3K cảm xúc | How to share", None).as_deref(),
            Some("How to share")
        );
        // a real title that merely contains a site name keeps it
        assert_eq!(
            sane("Why I left YouTube for good", None).as_deref(),
            Some("Why I left YouTube for good")
        );
    }

    #[test]
    fn nasa_and_wikimedia_titles() {
        let n = parse_nasa(
            r#"{"collection":{"items":[{"data":[{"title":"Earth Orbit"}],"links":[{"href":"http://images-assets.nasa.gov/video/a/a~thumb.jpg"}]}]}}"#,
        )
        .unwrap();
        assert_eq!(n.title, "Earth Orbit");
        assert!(
            n.thumbnail
                .unwrap()
                .starts_with("https://images-assets.nasa.gov/")
        );
        assert!(parse_nasa(r#"{"collection":{"items":[]}}"#).is_none());
        let e = endpoints(&u("https://images.nasa.gov/details/GSFC_2014_x"));
        assert_eq!(e[0].0, Api::Nasa);
        assert!(e[0].1.as_str().contains("nasa_id=GSFC_2014_x"));
        let w = wikimedia_title(&u(
            "https://commons.wikimedia.org/wiki/File:Short_video_of_native_cock%20and_hens.webm",
        ))
        .unwrap();
        assert_eq!(w.title, "Short video of native cock and hens");
        assert!(wikimedia_title(&u("https://example.org/wiki/File:x.webm")).is_none());
    }

    #[test]
    fn long_titles_are_cut() {
        let long = "a".repeat(500);
        assert_eq!(sane(&long, None).unwrap().chars().count(), TITLE_CHARS);
    }
}
