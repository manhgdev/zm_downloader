use super::*;
use serde_json::json;
use std::{collections::VecDeque, sync::Mutex};
use telluride::http::{Response, Stream};

struct Pages(Mutex<VecDeque<(String, String)>>);
impl Fetcher for Pages {
    fn fetch(&self, req: &Request) -> telluride::Result<Response> {
        let (expected, body) = self
            .0
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected network call");
        assert_eq!(expected, req.url);
        Ok(Response {
            status: 200,
            final_url: req.url.clone(),
            headers: Default::default(),
            body: body.into_bytes(),
        })
    }
    fn open(&self, _: &Request) -> telluride::Result<Stream> {
        panic!("no media download in a page parser")
    }
}
fn resolve(raw: &str, responses: &[(&str, &str)]) -> Result<Info> {
    let pages = Pages(Mutex::new(
        responses
            .iter()
            .map(|(u, b)| (u.to_string(), b.to_string()))
            .collect(),
    ));
    let output = extract(&pages, &Url::parse(raw).unwrap(), 360).unwrap_or(Err("NO_SOURCE"));
    assert!(pages.0.lock().unwrap().is_empty());
    output
}
fn post(url: &str, body: &str) -> Result<Info> {
    resolve(url, &[(url, body)])
}

#[test]
fn huangguo_matches_slug_and_only_the_selected_free_episode() {
    let root = "https://huangguo.com/videos/my-series";
    let item = json!({"id":"series-ID","seoSlug":"my-series","title":"Series","freeEpisodeCount":2,
        "episodes":[{"episode":1,"url":"first.m3u8","playTime":40},{"episode":2,"url":"hd/second.m3u8"},
        {"episode":3,"url":"last.m3u8"}]});
    let data = format!(r#""initialVideo":{{"id":"another"}},"initialVideo":{item}"#);
    let frame = |text: &str| format!("self.__next_f.push({});", json!([1, text]));
    let body = frame(&data[..32]) + &frame(&data[32..]);
    let v = post(root, &body).unwrap();
    assert_eq!(v.duration, Some(40));
    assert_eq!(v.formats.len(), 1);
    assert!(v.formats[0].url.ends_with("/series-ID/m3u8/first.m3u8"));
    let v = post(&format!("{root}?episode=2"), &body).unwrap();
    assert!(v.formats[0].url.ends_with("/series-ID/m3u8/hd/second.m3u8"));
    for (q, err) in [
        ("ep=3", "ACCESS"),
        ("episode=0", "URL"),
        ("episode=NaN", "URL"),
    ] {
        assert_eq!(post(&format!("{root}?{q}"), &body).err(), Some(err));
    }
    assert_eq!(
        post(root, &body.replace("first.m3u8", "../other.m3u8")).err(),
        Some("URL")
    );
    assert_eq!(
        post("https://huangguo.com/videos/unknown", &body).err(),
        Some("PLAYER")
    );
}

#[test]
fn huangguodrama_ai_extracts_episodes_and_rejects_previews() {
    let url = "https://huangguodrama.ai/video/163035/";
    let ld_series = json!({
        "@context": "https://schema.org",
        "@type": "TVSeries",
        "name": "荒野求生",
        "url": "https://huangguodrama.ai/detail/163035/",
        "isAccessibleForFree": true,
        "image": "https://huangguodrama.ai/covers/d/163035.jpg"
    });
    let ld_video = json!({
        "@context": "https://schema.org",
        "@type": "VideoObject",
        "@id": "https://huangguodrama.ai/detail/163035/#video",
        "name": "荒野求生 · 第01集",
        "thumbnailUrl": ["https://huangguodrama.ai/covers/d/163035.jpg"],
        "contentUrl": "https://media.huangguodrama.ai/motion/drama-episodes/ep1.mp4",
        "isAccessibleForFree": true,
        "duration": "PT160.3S",
        "url": "https://huangguodrama.ai/video/163035/"
    });
    let ep2_payload = r#"[{"n":1,"cover":"/covers/d/163035.jpg","title":"开局","video":"https://media.huangguodrama.ai/motion/drama-episodes/ep1.mp4"},{"n":2,"cover":"/covers/d/163035.jpg","title":"故事续篇","video":"https://media.huangguodrama.ai/motion/drama-episodes/ep2.mp4"}]"#;
    let body = format!(
        r#"<script type="application/ld+json">{ld_series}</script>
        <script type="application/ld+json">{ld_video}</script>
        <video data-drama-id="999999" src="https://media.huangguodrama.ai/motion/drama-episodes/wrong.mp4"></video>
        <video data-drama-id="163035" data-episode="1" data-media-backup-src="https://huangguo.chat/motion/drama-episodes/ep1_bak.mp4">
            <source src="https://media.huangguodrama.ai/motion/drama-episodes/ep1.mp4" type="video/mp4"/>
        </video>
        <script>self.__next_f.push({});</script>"#,
        json!([1, ep2_payload])
    );

    let ep1 = post(url, &body).unwrap();
    assert_eq!(ep1.id, "163035");
    assert_eq!(ep1.duration, Some(160));
    assert_eq!(
        ep1.formats[0].url,
        "https://media.huangguodrama.ai/motion/drama-episodes/ep1.mp4"
    );
    assert!(ep1.formats.iter().all(|f| !f.url.contains("wrong.mp4")));

    let ep2 = post("https://huangguodrama.ai/detail/163035/?ep=2", &body).unwrap();
    assert_eq!(ep2.id, "163035-2");
    assert_eq!(
        ep2.formats[0].url,
        "https://media.huangguodrama.ai/motion/drama-episodes/ep2.mp4"
    );

    assert_eq!(
        post(
            "https://huangguodrama.ai/drama-library/3273/",
            "<title>秘密教学</title><p>本页提供 20 秒概念预告在线预览，正片待上线</p>"
        )
        .err(),
        Some("PREVIEW_ONLY")
    );
}

#[test]
fn hongguo_does_not_substitute_a_search_preview_for_a_protected_episode() {
    let url = "https://hongguoduanju.com/player/123";
    let state = json!({"loaderData":{"player_(series_id)/page":{
        "protectedPlayback":true,"vid":"456",
        "publicVideoSeo":{"available":true,"seriesId":"123","itemId":"456"}
    }}});
    let body = format!(
        r#"<video src="/video/public/456/preview.mp4"></video><script>window._ROUTER_DATA = {state};</script>"#
    );
    assert_eq!(post(url, &body).err(), Some("PREVIEW_ONLY"));
    assert_eq!(
        post(url, "byted_acrawler _ac_nonce").err(),
        Some("VERIFICATION")
    );
}

#[test]
fn kuaishou_and_douyin_never_use_a_recommendation() {
    let raw = "https://www.kuaishou.com/short-video/right";
    let body = r#"window.INIT_STATE = {
        "related":{"photo":{"photoId":"wrong","mainMvUrls":[{"url":"https://cdn.example/ad.mp4"}]}},
        "item":{"photo":{"photoId":"right","duration":8460,"mainMvUrls":[{"url":"https://cdn.example/post.mp4"}]}}};"#;
    let info = post(raw, body).unwrap();
    assert_eq!(info.duration, Some(9));
    assert_eq!(info.formats[0].url, "https://cdn.example/post.mp4");
    assert_eq!(
        post(raw, &body.replace("right", "unrelated")).err(),
        Some("NO_MEDIA")
    );
    let dy = "https://www.douyin.com/video/123";
    let share = "https://www.iesdouyin.com/share/video/123/";
    let data = json!({"loaderData":{"page":{"videoInfoRes":{"item_list":[
        {"aweme_id":"456","video":{"play_addr":{"url_list":["https://cdn.example/ad.mp4"]}}},
        {"aweme_id":"123","video":{"play_addr":{"url_list":["https://cdn.example/123.mp4"]}}}
    ]}}}});
    assert_eq!(
        resolve(dy, &[(share, &format!("window._ROUTER_DATA={data};"))])
            .unwrap()
            .formats[0]
            .url,
        "https://cdn.example/123.mp4"
    );
}

#[test]
fn xiaohongshu_keeps_the_share_token_and_prefers_the_original_upload() {
    let id = "674051740000000007027a15";
    let raw = format!(
        "https://www.xiaohongshu.com/discovery/item/{id}?xsec_token=AB1x&xsec_source=pc_share"
    );
    let note = json!({"note":{"noteDetailMap":{id:{"note":{"noteId":id,"title":"Note",
        "imageList":[{"urlDefault":"http://sns-webpic.xhscdn.com/cover.jpg"}],
        "video":{"consumer":{"originVideoKey":"pre_post/abc"},"media":{"stream":{"h264":[
            {"height":720,"duration":5100,"masterUrl":"https://sns-video-bd.xhscdn.com/stream/720.mp4"}]}}}}}}}});
    let body = format!("<script>window.__INITIAL_STATE__={note}</script>");
    let info = resolve(&raw, &[(&raw, &body)]).unwrap();
    assert_eq!(info.title, "Note");
    assert_eq!(info.duration, Some(6));
    assert_eq!(
        info.thumbnail.as_deref(),
        Some("https://sns-webpic.xhscdn.com/cover.jpg")
    );
    assert_eq!(
        info.formats[0].url,
        "https://sns-video-bd.xhscdn.com/pre_post/abc"
    );
}

#[test]
fn public_telegram_embeds_match_channel_and_message() {
    assert_eq!(resolve("https://t.me/c/123/456", &[]).err(), Some("ACCESS"));
    let url = "https://t.me/s/example/14";
    let target = "https://t.me/example/14?embed=1&mode=tme";
    let body = r#"<div data-post="example/14"><i class="link_preview_video_thumb" style="background-image:url('https://cdn.example/photo.jpg')"></i><video class="js-message_video" src="https://cdn.example/14.mp4"></video></div>
        <div data-post="example/15"><video class="js-message_video" src="https://cdn.example/15.mp4"></video></div>"#;
    let info = resolve(url, &[(target, body)]).unwrap();
    assert_eq!(
        info.thumbnail.as_deref(),
        Some("https://cdn.example/photo.jpg")
    );
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].url, "https://cdn.example/14.mp4");
    assert_eq!(
        resolve(url, &[(target, &body.replace("example/14", "other/14"))]).err(),
        Some("UNAVAILABLE")
    );
}

#[test]
fn bilibili_selects_part_and_rejects_previews_and_incomplete_segments() {
    let url = "https://www.bilibili.com/video/av77?p=2";
    let view = "https://api.bilibili.com/x/web-interface/view?aid=77";
    let data = r#"{"code":0,"data":{"aid":77,"title":"Sample","pages":[{"cid":11},{"cid":22,"duration":12}]}}"#;
    let play = "https://api.bilibili.com/x/player/playurl?avid=77&cid=22&qn=16&fnval=16";
    let file = r#"{"code":0,"data":{"durl":[{"url":"https://cdn.example/second.mp4"}]}}"#;
    let info = resolve(url, &[(view, data), (play, file)]).unwrap();
    assert_eq!(info.duration, Some(12));
    assert_eq!(info.title, "Sample - P2");
    assert_eq!(info.formats[0].url, "https://cdn.example/second.mp4");
    for (media, code) in [
        (r#"{"code":0,"data":{"is_preview":1}}"#, "PROTECTED"),
        (r#"{"code":0,"data":{"durl":[{},{}]}}"#, "DASH_LAYOUT"),
        (r#"{"code":-352}"#, "VERIFICATION"),
    ] {
        assert_eq!(
            resolve(url, &[(view, data), (play, media)]).err(),
            Some(code)
        );
    }
}

#[test]
fn protected_dailymotion_and_login_pages_stay_unavailable() {
    let metadata = "https://www.dailymotion.com/player/metadata/video/abc?app=com.dailymotion.neon";
    assert_eq!(
        resolve(
            "https://dai.ly/abc",
            &[(metadata, r#"{"protected_delivery":true}"#)]
        )
        .err(),
        Some("PROTECTED")
    );
    assert_eq!(
        post(
            "https://www.rednote.com/website-login/error",
            "<title>Login</title>"
        )
        .err(),
        Some("ACCESS")
    );
    assert_eq!(
        resolve("https://visitor.passport.weibo.cn/visitor/visitor", &[]).err(),
        Some("ACCESS")
    );
    let html = r#"<script type="application/ld+json">{"@type":"VideoObject","isAccessibleForFree":false,"contentUrl":"https://cdn.example/file.mp4"}</script>"#;
    assert_eq!(
        post("https://v.youku.com/v_show/id_abc.html", html).err(),
        Some("ACCESS")
    );
}

#[test]
fn discover_keeps_only_the_requested_youku_metadata_and_refuses_downloads() {
    let url = Url::parse("https://v.youku.com/v_show/id_abc.html").unwrap();
    let page = |path: &str| {
        format!(
            r#"<script type="application/ld+json">{{"@type":"VideoObject","name":"Video A","thumbnailUrl":["https://img.example/A.jpg"],"isAccessibleForFree":false,"contentUrl":"https://v.youku.com/v_show/{path}.html"}}</script>"#
        )
    };
    let lookup = |html: String| {
        let pages = Pages(Mutex::new(VecDeque::from([(url.to_string(), html)])));
        listing(&pages, &url).unwrap()
    };
    let (info, reason) = lookup(page("id_abc")).unwrap();
    assert_eq!(info.title, "Video A");
    assert_eq!(info.thumbnail.as_deref(), Some("https://img.example/A.jpg"));
    assert!(info.formats.is_empty());
    assert_eq!(reason, Some("ACCESS"));
    assert_eq!(post(url.as_str(), &page("id_abc")).err(), Some("ACCESS"));
    assert_eq!(lookup(page("id_xyz")).err(), Some("ACCESS"));
    assert_eq!(
        lookup(page("id_abc") + &page("id_xyz")).err(),
        Some("ACCESS")
    );
}

#[test]
fn iqiyi_public_title_must_match_the_canonical_short() {
    let url = Url::parse("https://www.iq.com/short/example-123?lang=en_us").unwrap();
    let page = |id: &str| {
        format!(
            r#"<script type="application/ld+json">{{"@graph":[{{"@type":"VideoObject","name":"Short","url":"https://www.iq.com/play/example-{id}","contentUrl":"","thumbnailUrl":["https://img.example/123.jpg"],"duration":"PT2M3S"}}]}}</script>"#
        )
    };
    let lookup = |html: String| {
        let pages = Pages(Mutex::new(VecDeque::from([(url.to_string(), html)])));
        listing(&pages, &url).unwrap()
    };
    let (info, reason) = lookup(page("123")).unwrap();
    assert_eq!(info.title, "Short");
    assert_eq!(info.duration, Some(123));
    assert!(info.formats.is_empty());
    assert_eq!(reason, Some("PLAYER"));
    assert_eq!(post(url.as_str(), &page("123")).err(), Some("PLAYER"));
    assert_eq!(lookup(page("456")).err(), Some("PLAYER"));
}

#[test]
fn dailymotion_auto_hls_uses_stream_formats_height() {
    let metadata =
        "https://www.dailymotion.com/player/metadata/video/x9ccqau?app=com.dailymotion.neon";
    let body = r#"{
        "title":"Battlefield Fall of the World",
        "duration":6336,
        "stream_formats":{"380":"mpegts","480":"mpegts","720":"mpegts"},
        "qualities":{"auto":[{"type":"application/x-mpegURL","url":"https://cdndirector.dailymotion.com/cdn/manifest/video/x9ccqau.m3u8"}]}
    }"#;
    let info = resolve(
        "https://www.dailymotion.com/video/x9ccqau",
        &[(metadata, body)],
    )
    .unwrap();
    assert_eq!(info.title, "Battlefield Fall of the World");
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].height, Some(720));
    assert!(info.formats[0].url.contains(".m3u8"));
}

#[test]
fn vimeo_player_html_and_drm_only_config() {
    let player = "https://player.vimeo.com/video/33031367";
    let html = r#"<html><script>window.playerConfig = {"video":{"id":33031367,"title":"Nature","duration":70,"thumbnail_url":"https://i.vimeocdn.com/a.jpg"},"request":{"files":{"progressive":[{"url":"https://vod.example/p.mp4","height":720,"drm":false}],"hls":{"default_cdn":"ak","cdns":{"ak":{"url":"https://vod.example/master.m3u8"}}}}}};</script></html>"#;
    let master = "https://vod.example/master.m3u8";
    let info = resolve(
        "https://vimeo.com/33031367",
        &[(player, html), (master, "")],
    )
    .unwrap();
    assert_eq!(info.title, "Nature");
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.formats[0].height, Some(720));
    assert!(info.formats[0].url.ends_with(".mp4"));
    assert!(info.formats[1].url.ends_with(".m3u8"));

    let drm = r#"{"request":{"drm":{"cdms":{"widevine":{}}},"files":{"progressive":[]}},"video":{"id":1,"title":"Locked"}}"#;
    assert_eq!(
        resolve(
            "https://vimeo.com/1",
            &[(
                "https://player.vimeo.com/video/1",
                &format!("<script>window.playerConfig = {drm};</script>")
            )]
        )
        .err(),
        Some("PROTECTED")
    );
}

/// Captured `window.playerConfig` objects (signed CDN tokens stripped).
fn vimeo_fixture(name: &str) -> &'static str {
    match name {
        "progressive" => include_str!("fixtures/vimeo_progressive_and_hls.json"),
        "hls" => include_str!("fixtures/vimeo_hls_only.json"),
        "drm" => include_str!("fixtures/vimeo_drm_only.json"),
        _ => unreachable!(),
    }
}
const VIMEO_LADDER: &str = "#EXTM3U\n\
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio-high\",NAME=\"Original\",DEFAULT=YES,URI=\"a/media.m3u8\"\n\
#EXT-X-STREAM-INF:BANDWIDTH=9271910,RESOLUTION=1920x1080,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"audio-high\"\n\
v1080/media.m3u8\n\
#EXT-X-STREAM-INF:BANDWIDTH=763148,RESOLUTION=480x270,AUDIO=\"audio-high\"\n\
v270/media.m3u8\n\
#EXT-X-STREAM-INF:BANDWIDTH=1565698,RESOLUTION=640x360,AUDIO=\"audio-high\"\n\
v360/media.m3u8\n\
#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=1,RESOLUTION=3840x2160,URI=\"i.m3u8\"\n";
fn vimeo_page(page: &str, config: &str, cap: u64, ladder: Option<&str>) -> Result<Info> {
    let player = format!(
        "https://player.vimeo.com/video/{}",
        page.rsplit('/').next().unwrap()
    );
    let html = format!("<html><script>window.playerConfig = {config};</script></html>");
    let mut responses = VecDeque::from([(player, html)]);
    if let Some(ladder) = ladder {
        let files = &serde_json::from_str::<Value>(config).unwrap()["request"]["files"];
        let master = &files["hls"]["cdns"][files["hls"]["default_cdn"].as_str().unwrap()]["url"];
        responses.push_back((master.as_str().unwrap().into(), ladder.into()));
    }
    let pages = Pages(Mutex::new(responses));
    let output = extract(&pages, &Url::parse(page).unwrap(), cap).unwrap();
    assert!(pages.0.lock().unwrap().is_empty());
    output
}

#[test]
fn vimeo_captured_configs_pick_muxed_files_and_the_adaptive_ladder() {
    // An unreadable master keeps the source height, capped at the request.
    let page = "https://vimeo.com/124319825";
    let info = vimeo_page(page, vimeo_fixture("progressive"), 0, Some("")).unwrap();
    assert_eq!(info.id, "124319825");
    assert_eq!(info.title, "CAT");
    assert_eq!(info.duration, Some(4));
    assert!(
        info.thumbnail
            .as_deref()
            .unwrap()
            .starts_with("https://i.vimeocdn.com/video/")
    );
    let heights: Vec<_> = info.formats.iter().map(|f| f.height).collect();
    assert_eq!(heights, [Some(720), Some(360), Some(720)]);
    assert!(info.formats[..2].iter().all(|f| f.url.contains(".mp4")));
    let hls = &info.formats[2].url;
    assert!(hls.starts_with("https://vod-adaptive-ak.vimeocdn.com/") && hls.contains(".m3u8"));
    let info = vimeo_page(page, vimeo_fixture("progressive"), 360, Some("")).unwrap();
    assert_eq!(info.formats[2].height, Some(360));

    // With the ladder read, the entry carries the rung the HLS downloader takes:
    // 1080/360/270 has no 720p rung, so 720p means 360p.
    let page = "https://vimeo.com/22439234";
    let rung = |cap| {
        vimeo_page(page, vimeo_fixture("hls"), cap, Some(VIMEO_LADDER))
            .unwrap()
            .formats[0]
            .height
    };
    assert_eq!(
        [rung(0), rung(1080), rung(720), rung(360), rung(240)],
        [Some(1080), Some(1080), Some(360), Some(360), Some(240)]
    );
    let info = vimeo_page(page, vimeo_fixture("hls"), 0, Some("")).unwrap();
    assert_eq!(info.title, "The Mountain");
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].height, Some(1080));
    assert!(
        info.formats[0]
            .url
            .starts_with("https://vod-adaptive-ak.vimeocdn.com/")
    );
    let info = vimeo_page(page, vimeo_fixture("hls"), 720, Some("")).unwrap();
    assert_eq!(info.formats[0].height, Some(720));

    let drm = vimeo_page("https://vimeo.com/76979871", vimeo_fixture("drm"), 0, None);
    assert_eq!(drm.err(), Some("PROTECTED"));
}

#[test]
fn vimeo_urls_name_the_clip_and_unlisted_hash() {
    let ids = |raw: &str| vimeo_ids(&Url::parse(raw).unwrap());
    let clip = |id: &str| Ok((id.to_owned(), None));
    let unlisted = |id: &str, h: &str| Ok((id.to_owned(), Some(h.to_owned())));
    assert_eq!(ids("https://vimeo.com/76979871"), clip("76979871"));
    assert_eq!(
        ids("https://www.vimeo.com/76979871?share=copy"),
        clip("76979871")
    );
    assert_eq!(
        ids("https://vimeo.com/160743502/abd0e13fb4"),
        unlisted("160743502", "abd0e13fb4")
    );
    // All-numeric hash: the id is still the first number.
    assert_eq!(
        ids("https://vimeo.com/581039021/9603038895"),
        unlisted("581039021", "9603038895")
    );
    assert_eq!(
        ids("https://player.vimeo.com/video/160743502?h=abd0e13fb4&badge=0"),
        unlisted("160743502", "abd0e13fb4")
    );
    assert_eq!(
        ids("https://vimeo.com/channels/staffpicks/51259672"),
        clip("51259672")
    );
    assert_eq!(
        ids("https://vimeo.com/groups/travelhd/videos/22439234"),
        clip("22439234")
    );
    assert_eq!(
        ids("https://vimeo.com/album/2632481/video/79010983"),
        clip("79010983")
    );
    assert_eq!(
        ids("https://vimeo.com/showcase/3253534/video/119195465"),
        clip("119195465")
    );
    assert_eq!(
        ids("https://vimeo.com/manage/videos/22439234"),
        clip("22439234")
    );
    for raw in [
        "https://vimeo.com/showcase/3253534",
        "https://vimeo.com/channels/staffpicks",
        "https://vimeo.com/event/1",
        "https://vimeo.com/user1/review/2/abcdef1234",
        "https://example.org/video/1",
    ] {
        assert_eq!(ids(raw), Err("NO_SOURCE"), "{raw}");
    }
}

/// Answers with a fixed status, like Cloudflare or a privacy wall; 404 otherwise.
struct Refusal(Vec<(String, u16, String)>);
impl Fetcher for Refusal {
    fn fetch(&self, req: &Request) -> telluride::Result<Response> {
        let (status, body) = self
            .0
            .iter()
            .find(|(u, ..)| *u == req.url)
            .map_or((404, String::new()), |(_, s, b)| (*s, b.clone()));
        Ok(Response {
            status,
            final_url: req.url.clone(),
            headers: Default::default(),
            body: body.into_bytes(),
        })
    }
    fn open(&self, _: &Request) -> telluride::Result<Stream> {
        panic!("no media download in a page parser")
    }
}

#[test]
fn vimeo_walls_and_challenges_keep_their_meaning() {
    let player = "https://player.vimeo.com/video/7";
    let config = "https://player.vimeo.com/video/7/config";
    let run = |html: (u16, &str), cfg: (u16, &str)| {
        let fetcher = Refusal(vec![
            (player.into(), html.0, html.1.into()),
            (config.into(), cfg.0, cfg.1.into()),
        ]);
        extract(&fetcher, &Url::parse("https://vimeo.com/7").unwrap(), 0).unwrap()
    };
    let privacy = "<p>Because of its privacy settings, this video cannot be played here.</p>";
    assert_eq!(run((403, privacy), (403, "")).err(), Some("ACCESS"));
    let challenge =
        "<script>var u='/cdn-cgi/challenge-platform/scripts/precursor/main.js'</script>";
    assert_eq!(run((401, challenge), (403, "")).err(), Some("VERIFICATION"));
    let password = r#"{"view":4,"video":{"id":7,"title":"Locked"},"request":{"files":{}}}"#;
    let page = format!("<script>window.playerConfig = {password};</script>");
    assert_eq!(run((200, &page), (403, "")).err(), Some("ACCESS"));
    // Without any page body the config endpoint still decides.
    let hls = vimeo_fixture("hls");
    assert_eq!(run((401, ""), (200, hls)).unwrap().title, "The Mountain");
    assert_eq!(run((401, ""), (403, "")).err(), Some("403"));
}
