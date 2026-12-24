//! Routing is based on DNS labels, never on a substring of a path or query.
use url::Url;

pub const PRIORITY_12: &[&str] = &[
    "YouTube",
    "TikTok",
    "Facebook",
    "Bilibili",
    "Douyin",
    "Huangguo",
    "Hongguo",
    "Kuaishou",
    "Xiaohongshu",
    "Instagram",
    "Threads",
    "X",
];

pub const CORE_25: &[&str] = &[
    // International (13)
    "YouTube",
    "TikTok",
    "Facebook",
    "Instagram",
    "Threads",
    "X",
    "Vimeo",
    "Dailymotion",
    "Twitch",
    "SoundCloud",
    "Pinterest",
    "Reddit",
    "Telegram",
    // Chinese (12)
    "Bilibili",
    "Douyin",
    "Kuaishou",
    "Xiaohongshu",
    "Weibo",
    "Xigua Video",
    "Huangguo",
    "Hongguo",
    "Youku",
    "iQIYI",
    "Tencent Video",
    "Mango TV",
];

pub const SOCIAL: &[(&str, &[&str])] = &[
    // International (13)
    (
        "YouTube",
        &["youtube.com", "youtu.be", "youtube-nocookie.com"],
    ),
    ("TikTok", &["tiktok.com"]),
    ("Facebook", &["facebook.com", "fb.watch", "fb.com"]),
    ("Instagram", &["instagram.com", "instagr.am"]),
    ("Threads", &["threads.net", "threads.com"]),
    ("X", &["x.com", "twitter.com", "t.co"]),
    ("Vimeo", &["vimeo.com"]),
    ("Dailymotion", &["dailymotion.com", "dai.ly"]),
    ("Twitch", &["twitch.tv"]),
    ("SoundCloud", &["soundcloud.com", "on.soundcloud.com"]),
    ("Pinterest", &["pinterest.com", "pin.it"]),
    ("Reddit", &["reddit.com", "redd.it"]),
    ("Telegram", &["t.me", "telegram.me"]),
    // Chinese (12)
    ("Bilibili", &["bilibili.com", "bilibili.tv", "b23.tv"]),
    ("Douyin", &["douyin.com", "iesdouyin.com"]),
    ("Kuaishou", &["kuaishou.com", "chenzhongtech.com"]),
    (
        "Xiaohongshu",
        &["xiaohongshu.com", "xhslink.com", "rednote.com"],
    ),
    ("Weibo", &["weibo.com", "weibo.cn"]),
    ("Xigua Video", &["ixigua.com"]),
    ("Huangguo", &["huangguodrama.ai", "huangguo.com"]),
    ("Hongguo", &["hongguoduanju.com", "novelquickapp.com"]),
    ("Youku", &["youku.com"]),
    ("iQIYI", &["iqiyi.com", "iq.com"]),
    ("Tencent Video", &["v.qq.com"]),
    ("Mango TV", &["mgtv.com", "hunantv.com"]),
    // Additional supported sources
    ("CapCut", &["capcut.com"]),
    ("Bluesky", &["bsky.app"]),
    ("LinkedIn", &["linkedin.com"]),
    ("Snapchat", &["snapchat.com"]),
    ("Flickr", &["flickr.com"]),
    ("Streamable", &["streamable.com"]),
    ("TED", &["ted.com"]),
    ("Bandcamp", &["bandcamp.com"]),
    ("Zing MP3", &["zingmp3.vn"]),
    ("Mixcloud", &["mixcloud.com"]),
    ("Rumble", &["rumble.com"]),
    ("Audius", &["audius.co"]),
    ("Internet Archive", &["archive.org"]),
];

pub fn platform(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?.trim_end_matches('.');
    // Public image/video CDN links already point at a file.
    if matches!(
        host,
        "i.redd.it"
            | "preview.redd.it"
            | "v.redd.it"
            | "static-cdn.jtvnw.net"
            | "media.huangguodrama.ai"
    ) {
        return None;
    }
    SOCIAL.iter().find_map(|(name, domains)| {
        domains
            .iter()
            .any(|domain| {
                host == *domain || host.strip_suffix(domain).is_some_and(|s| s.ends_with('.'))
            })
            .then_some(*name)
    })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Route {
    #[default]
    Auto,
    Native,
    Direct,
    Autolink,
}
impl Route {
    pub fn can_use_api(self, url: &Url) -> bool {
        match self {
            Self::Auto => platform(url).is_some(),
            Self::Native | Self::Direct => false,
            Self::Autolink => true,
        }
    }
}
impl std::fmt::Display for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Auto => "Auto",
            Self::Native => "Native",
            Self::Direct => "HTTPS",
            Self::Autolink => "Autolink",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn route_only_known_hosts() {
        for (url, name) in [
            (
                "https://www.youtube.com/watch?v=ys_iaP5KNdg",
                Some("YouTube"),
            ),
            ("https://youtu.be/ys_iaP5KNdg", Some("YouTube")),
            ("https://m.youtube.com/shorts/ys_iaP5KNdg", Some("YouTube")),
            (
                "https://www.tiktok.com/@yeuphimzz/video/7237370304337628442",
                Some("TikTok"),
            ),
            ("https://vt.tiktok.com/abcd/", Some("TikTok")),
            ("https://www.instagram.com/p/test/", Some("Instagram")),
            ("https://b23.tv/short", Some("Bilibili")),
            ("https://huangguodrama.ai/video/163035/", Some("Huangguo")),
            (
                "https://www.mgtv.com/b/600123/20891234.html",
                Some("Mango TV"),
            ),
            (
                "https://media.huangguodrama.ai/motion/drama-episodes/a.mp4",
                None,
            ),
            ("https://evil-youtube.com/watch", None),
            ("https://youtube.com.invalid/a", None),
            ("https://example.org/video.mp4?next=tiktok.com", None),
            ("https://i.redd.it/image.png", None),
        ] {
            let url = Url::parse(url).unwrap();
            assert_eq!(platform(&url), name);
            assert_eq!(Route::Auto.can_use_api(&url), name.is_some());
            assert!(Route::Autolink.can_use_api(&url));
            assert!(!Route::Direct.can_use_api(&url));
            assert!(!Route::Native.can_use_api(&url));
        }
        for (name, domains) in SOCIAL {
            for host in *domains {
                assert_eq!(
                    platform(&Url::parse(&format!("https://{host}/")).unwrap()),
                    Some(*name)
                );
            }
        }
        assert_eq!(PRIORITY_12.len(), 12);
        assert_eq!(CORE_25.len(), 25);
        for &p in PRIORITY_12.iter().chain(CORE_25.iter()) {
            assert!(SOCIAL.iter().any(|(name, _)| *name == p), "missing {p}");
        }
    }
}
