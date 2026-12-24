use super::*;
use std::{collections::VecDeque, sync::Mutex};
use telluride::http::{Response, Stream};

/// Answers each expected request in order; the expected URL may be a prefix
/// when the real one carries a timestamp or a random client id.
struct Replies(Mutex<VecDeque<(&'static str, String, u16)>>);
impl Replies {
    fn new(items: &[(&'static str, &str)]) -> Self {
        Self(Mutex::new(
            items
                .iter()
                .map(|(u, b)| (*u, b.to_string(), 200))
                .collect(),
        ))
    }
    fn done(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }
}
impl Fetcher for Replies {
    fn fetch(&self, req: &Request) -> telluride::Result<Response> {
        let (expected, body, status) = self
            .0
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| panic!("unexpected network call {}", req.url));
        assert!(
            req.url == expected
                || (expected.ends_with('*')
                    && req.url.starts_with(&expected[..expected.len() - 1])),
            "{} != {expected}",
            req.url
        );
        Ok(Response {
            status,
            final_url: req.url.clone(),
            headers: Default::default(),
            body: body.into_bytes(),
        })
    }
    fn open(&self, _: &Request) -> telluride::Result<Stream> {
        panic!("no media download in a parser test")
    }
}
fn info(site: &str, url: &str) -> Info {
    new_info(site, site, "", site, url)
}
fn url(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

#[test]
fn douyin_share_page_prefers_the_watermark_free_address() {
    let html = include_str!("../fixtures/douyin_share.html");
    let share = "https://www.iesdouyin.com/share/video/6961737553342991651/";
    for raw in [
        "https://www.douyin.com/video/6961737553342991651",
        "https://www.douyin.com/user/self?modal_id=6961737553342991651",
        share,
    ] {
        let replies = Replies::new(&[(share, html)]);
        let v = douyin(&replies, &url(raw), info("Douyin", raw)).unwrap();
        assert!(replies.done());
        assert_eq!(v.id, "6961737553342991651");
        assert_eq!(v.title, "#杨超越 小小水手带你去远航❤️");
        assert_eq!(v.uploader.as_deref(), Some("杨超越"));
        assert_eq!(v.duration, Some(20));
        assert!(v.thumbnail.as_deref().unwrap().ends_with(".jpeg"));
        assert_eq!(v.formats.len(), 4);
        assert!(v.formats[0].url.contains("/playwm/"));
        assert!(v.formats[1].url.contains("/aweme/v1/play/?"));
        assert!(v.formats[1].url.contains("ratio=720p"));
        assert!(v.formats[3].url.contains("/aweme/v1/play/?"));
        assert!(v.formats[3].url.contains("ratio=1080p"));
        assert_eq!(v.formats[3].height, Some(1080));
        let set = crate::native::public_media(v.clone(), &url(raw)).unwrap();
        let best = set.choices("Auto").unwrap()[0];
        assert!(
            best.url.as_str().contains("/aweme/v1/play/?"),
            "{}",
            best.url
        );
        assert!(best.url.as_str().contains("ratio=1080p"));
    }
    // Another post's data on the page is never used.
    let replies = Replies::new(&[(share, &html.replace("6961737553342991651", "1"))]);
    assert_eq!(
        douyin(&replies, &url(share), info("Douyin", share)).err(),
        Some("NO_MEDIA")
    );
    let gone = r#"<script>window._ROUTER_DATA = {"loaderData":{"p":{"videoInfoRes":{"item_list":[],"filter_list":[{"aweme_id":"7","filter_reason":"SYSTEM_ITEM_NOT_EXIST"}]}}}}</script>"#;
    let replies = Replies::new(&[("https://www.iesdouyin.com/share/video/7/", gone)]);
    let raw = "https://www.douyin.com/video/7";
    assert_eq!(
        douyin(&replies, &url(raw), info("Douyin", raw)).err(),
        Some("UNAVAILABLE")
    );
    let replies = Replies::new(&[(
        "https://www.iesdouyin.com/share/video/7/",
        "<script>byted_acrawler</script>",
    )]);
    assert_eq!(
        douyin(&replies, &url(raw), info("Douyin", raw)).err(),
        Some("VERIFICATION")
    );
}

#[test]
fn douyin_short_links_follow_the_redirect_for_the_id() {
    let short = "https://v.douyin.com/iRNBho6u/";
    assert_eq!(douyin_id(&url(short)), None);
    assert_eq!(
        douyin_id(&url("https://www.iesdouyin.com/share/note/123/?region=CN")),
        Some("123".into())
    );
    assert_eq!(douyin_id(&url("https://www.douyin.com/video/12a")), None);
}

#[test]
fn weibo_links_name_a_post_or_a_tv_object() {
    for (raw, want) in [
        (
            "https://weibo.com/3905382233/LEZDodaiW",
            Some(WeiboRef::Post("LEZDodaiW".into())),
        ),
        (
            "https://m.weibo.cn/detail/4797700463137878",
            Some(WeiboRef::Post("4797700463137878".into())),
        ),
        (
            "https://m.weibo.cn/status/LEZDodaiW",
            Some(WeiboRef::Post("LEZDodaiW".into())),
        ),
        (
            "https://weibo.com/tv/show/1034:4797699866951785",
            Some(WeiboRef::Tv("1034:4797699866951785".into())),
        ),
        (
            "https://video.weibo.com/show?fid=1034:4797699866951785",
            Some(WeiboRef::Tv("1034:4797699866951785".into())),
        ),
        ("https://weibo.com/u/3905382233", None),
        ("https://weibo.com/3905382233/../x", None),
        ("https://video.weibo.com/show?fid=1034:abc", None),
    ] {
        assert_eq!(weibo_ref(&url(raw)), want, "{raw}");
    }
}

#[test]
fn weibo_runs_the_visitor_flow_then_reads_the_post() {
    let status = include_str!("../fixtures/weibo_status.json");
    let show = "https://weibo.com/ajax/statuses/show?id=LEZDodaiW";
    let replies = Replies(Mutex::new(VecDeque::from([
        (
            show,
            r#"{"ok":-100,"url":"https://weibo.com/login.php"}"#.into(),
            200,
        ),
        (
            "https://passport.weibo.com/visitor/genvisitor",
            r#"window.gen_callback && gen_callback({"retcode":20000000,"msg":"succ","data":{"tid":"01AR-x_y","new_tid":false,"confidence":90}});"#.into(),
            200,
        ),
        (
            "https://passport.weibo.com/visitor/visitor?a=incarnate&t=01AR-x_y&w=2&c=090&gc=&cb=cross_domain&from=weibo&_rand=0.5",
            r#"window.cross_domain && cross_domain({"retcode":20000000,"msg":"succ","data":{"sub":"_2A","subp":"0033"}});"#.into(),
            200,
        ),
        (show, status.into(), 200),
    ])));
    let raw = "https://weibo.com/3905382233/LEZDodaiW";
    let v = weibo(&replies, &url(raw), info("Weibo", raw)).unwrap();
    assert!(replies.done());
    assert_eq!(v.id, "4797700463137878");
    assert_eq!(v.title, "呃，稍微了解了一下靡烟miya，感觉这东西也太二了");
    assert_eq!(v.uploader.as_deref(), Some("君子爱财陈平安"));
    assert_eq!(v.duration, Some(76));
    assert!(
        v.thumbnail
            .as_deref()
            .unwrap()
            .starts_with("https://wx4.sinaimg.cn/")
    );
    assert_eq!(v.formats[0].height, Some(1080));
    assert!(
        v.formats
            .iter()
            .all(|f| f.url.starts_with("https://f.video.weibocdn.com/"))
    );
    assert!(v.formats.iter().all(|f| !f.url.contains("sinaimg")));

    let gone = r#"{"ok":0,"message":"该微博不存在","error_code":20101}"#;
    let replies = Replies::new(&[(show, gone)]);
    assert_eq!(
        weibo(&replies, &url(raw), info("Weibo", raw)).err(),
        Some("UNAVAILABLE")
    );
}

#[test]
fn weibo_tv_links_resolve_the_post_through_the_player_component() {
    let status = include_str!("../fixtures/weibo_status.json");
    let replies = Replies::new(&[
        (
            "https://weibo.com/tv/api/component?page=%2Ftv%2Fshow%2F1034%3A4797699866951785",
            r#"{"code":"100000","data":{"Component_Play_Playinfo":{"mid":4797700463137878}}}"#,
        ),
        (
            "https://weibo.com/ajax/statuses/show?id=4797700463137878",
            status,
        ),
    ]);
    let raw = "https://weibo.com/tv/show/1034:4797699866951785";
    let v = weibo(&replies, &url(raw), info("Weibo", raw)).unwrap();
    assert!(replies.done());
    assert!(!v.formats.is_empty());
}

#[test]
fn tencent_ckey_matches_the_reference_vector() {
    // Python + OpenSSL port of yt-dlp `_get_ckey` with the same inputs.
    let ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
    let key = tencent_ckey(
        "q326831cny0",
        1_700_000_000,
        "https://v.qq.com/x/page/q326831cny0.html",
        ua,
        "0123456789abcdef",
    );
    assert_eq!(
        key,
        "B9B72DC79A5A2A13D85288312D19867D5C8A9B2D5A2061630F1F36A51CFF1F222BB5020E2F63BA3682A00C3BF7F55355764CEE31B9268EDEE52E0CF8EFB6B950647B69BE8EA23FD87E513183EA49D7979E69324EAABC189B4F1490373FDABB86AD6431EF5E21298DAA9A46C84CD3B6356F6B1C61F08B0543DCB89EC95E8418764EBD8B2AD6B54B486F8097713063DBE703BE7633FA927D3F60EF8F4F230619FF2AC042D3FDEAF24D4C812B79709DFA0688A32DC8968CD50B84A7E36CE7B171B89CE5AD0426A131AD1F38608C0F456CF6"
    );
    let n = nonce(32);
    assert_eq!(n.len(), 32);
    assert!(
        n.bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    );
}

#[test]
fn tencent_free_clip_builds_mp4_links_and_reports_restrictions() {
    let raw = include_str!("../fixtures/tencent_getvinfo.txt");
    let page = "https://v.qq.com/x/page/q326831cny0.html";
    let replies = Replies::new(&[(
        "https://h5vv6.video.qq.com/getvinfo?vid=q326831cny0&cid=&cKey=*",
        raw,
    )]);
    let (v, restriction) = tencent(&replies, &url(page), info("Tencent Video", page), 720).unwrap();
    assert!(replies.done());
    assert_eq!(restriction, None);
    assert_eq!(v.title, "我是选手：雷霆裂阵，终极时刻");
    assert_eq!(v.duration, Some(216));
    assert_eq!(v.formats.len(), 2);
    assert_eq!(v.formats[0].height, Some(720));
    assert!(v.formats[0].url.ends_with(".f632.mp4?vkey=FVKEY"));
    assert!(v.thumbnail.unwrap().contains("/vpic_cover/q326831cny0/"));

    let json = raw
        .trim()
        .trim_start_matches("QZOutputJson=")
        .trim_end_matches(';');
    let base: Value = serde_json::from_str(json).unwrap();
    let check = |edit: &dyn Fn(&mut Value)| {
        let mut v = base.clone();
        edit(&mut v);
        tencent_vinfo(&v, "q326831cny0", info("Tencent Video", page)).map(|(_, r)| r)
    };
    assert_eq!(
        check(&|v| v["vl"]["vi"][0]["drm"] = json!(1)),
        Ok(Some("PROTECTED"))
    );
    assert_eq!(check(&|v| v["preview"] = json!(360)), Ok(None));
    assert_eq!(
        check(&|v| v["preview"] = json!(60)),
        Ok(Some("PREVIEW_ONLY"))
    );
    assert_eq!(
        check(
            &|v| *v = json!({"code":"80.1","em":80,"msg":"您所在区域暂无此内容版权（如设置VPN请关闭后重试）"})
        ),
        Err("BLOCKED")
    );
    assert_eq!(
        check(&|v| *v = json!({"code":"83.1","em":83,"msg":"付费内容"})),
        Err("ACCESS")
    );
    assert_eq!(
        check(&|v| v["vl"]["vi"][0]["vid"] = json!("other")),
        Err("NO_MEDIA")
    );
}

#[test]
fn tencent_links_name_the_episode_or_series() {
    let ids = |raw: &str| tencent_ids(&url(raw));
    assert_eq!(
        ids("https://v.qq.com/x/page/q326831cny0.html"),
        Some((None, Some("q326831cny0".into())))
    );
    assert_eq!(
        ids("https://v.qq.com/x/cover/mzc00200mp8vo9b/n0041aa087e.html"),
        Some((Some("mzc00200mp8vo9b".into()), Some("n0041aa087e".into())))
    );
    assert_eq!(
        ids("https://v.qq.com/x/cover/mzc00200mp8vo9b.html"),
        Some((Some("mzc00200mp8vo9b".into()), None))
    );
    assert_eq!(ids("https://v.qq.com/x/page/../x.html"), None);
    assert_eq!(ids("https://v.qq.com/"), None);
}

#[test]
fn mgtv_tk2_is_reversed_urlsafe_base64() {
    assert_eq!(
        mgtv_tk2("00000000-0000-4000-8000-000000000000", 1_700_000_000),
        "wADMwADMwAzNx0Ddpx2Y8FDMzAjLz4CM9IXZ2xHMzATM98mbwxHMwADMwADMwADMwATLwADM40CMwADNtADMwATLwADMwADMwATPklGZ"
    );
    assert_eq!(
        mgtv_id(&url("https://www.mgtv.com/b/427837/15591647.html")),
        Some("15591647".into())
    );
    assert_eq!(
        mgtv_id(&url("https://www.mgtv.com/b/427837/")),
        Some("427837".into())
    );
    assert_eq!(mgtv_id(&url("https://www.mgtv.com/b/x/abc.html")), None);
}

#[test]
fn mgtv_free_video_resolves_each_stream_to_its_playlist() {
    let video = include_str!("../fixtures/mgtv_video.json");
    let source = include_str!("../fixtures/mgtv_source.json");
    let page = "https://www.mgtv.com/b/427837/15591647.html";
    let m3u8 = |n: &str| {
        format!(
            r#"{{"info":"https://pcvideoaliyun.titan.mgtv.com/c1/{n}.m3u8?pm=x","status":"ok"}}"#
        )
    };
    let (hd, sd) = (m3u8("720"), m3u8("540"));
    let replies = Replies::new(&[
        ("https://pcweb.api.mgtv.com/player/video?tk2=*", video),
        ("https://pcweb.api.mgtv.com/player/getSource?tk2=*", source),
        ("https://web-disp.titan.mgtv.com/atcl?pm2=S1", &sd),
        ("https://web-disp.titan.mgtv.com/atcl?pm2=S2", &hd),
    ]);
    let (v, restriction) = mgtv(&replies, &url(page), info("Mango TV", page), 720).unwrap();
    assert!(replies.done());
    assert_eq!(restriction, None);
    assert_eq!(v.title, "郭柯宇深情献唱 再爱宇宙梦幻联动！");
    assert!(v.thumbnail.unwrap().starts_with("https://1img.hitv.com/"));
    assert_eq!(v.duration, Some(52));
    let heights: Vec<_> = v.formats.iter().map(|f| f.height).collect();
    assert_eq!(heights, [Some(540), Some(720)]);
    assert!(v.formats.iter().all(|f| f.url.ends_with(".m3u8?pm=x")));

    // Members-only: every stream address is empty.
    let vip = source
        .replace("/atcl?pm2=S0", "")
        .replace("/atcl?pm2=S1", "")
        .replace("/atcl?pm2=S2", "");
    let replies = Replies::new(&[
        ("https://pcweb.api.mgtv.com/player/video?tk2=*", video),
        ("https://pcweb.api.mgtv.com/player/getSource?tk2=*", &vip),
    ]);
    let (_, restriction) = mgtv(&replies, &url(page), info("Mango TV", page), 0).unwrap();
    assert_eq!(restriction, Some("ACCESS"));
    let replies = Replies::new(&[(
        "https://pcweb.api.mgtv.com/player/video?tk2=*",
        r#"{"code":40005,"msg":"geo"}"#,
    )]);
    assert_eq!(
        mgtv(&replies, &url(page), info("Mango TV", page), 0).err(),
        Some("BLOCKED")
    );
}

#[test]
fn pinterest_search_pins_rebuild_media_from_the_playlist_path() {
    let raw = "https://www.pinterest.com/pin/e1_AfqPShwtVh6Du9EEN3lHyWUf/?video=61%2Fb7%2F69%2F61b769d4b88ae6d4d39e3b3d1ca84553.m3u8";
    let v = pinterest_search_pin(&url(raw), info("Pinterest", raw))
        .unwrap()
        .unwrap();
    assert_eq!(
        v.formats[0].url,
        "https://v1.pinimg.com/videos/iht/hls/61/b7/69/61b769d4b88ae6d4d39e3b3d1ca84553.m3u8"
    );
    assert_eq!(
        v.thumbnail.as_deref(),
        Some(
            "https://i.pinimg.com/videos/thumbnails/originals/61/b7/69/61b769d4b88ae6d4d39e3b3d1ca84553.0000000.jpg"
        )
    );
    for bad in [
        "61/b7/69/../../x.m3u8",
        "61/b7/69/00000000000000000000000000000000.m3u8",
        "https://evil.example/x.m3u8",
    ] {
        let mut u = url("https://www.pinterest.com/pin/e1_Abc/");
        u.query_pairs_mut().append_pair("video", bad);
        assert_eq!(
            pinterest_search_pin(&u, info("Pinterest", u.as_str()))
                .unwrap()
                .err(),
            Some("URL"),
            "{bad}"
        );
    }
    assert!(
        pinterest_search_pin(
            &url("https://www.pinterest.com/pin/123/"),
            info("Pinterest", "x")
        )
        .is_none()
    );
}
