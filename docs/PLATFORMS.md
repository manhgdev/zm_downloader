# Nền tảng chưa khám phá / chưa tải được — đối chiếu yt-dlp và mã nguồn mở khác

Kiểm tra ngày **18/12/2026** trên `zm-server` bản debug, mạng gia đình (không phải IP Trung Quốc), **không cookie, không khóa Autolink**, phương thức Auto, chất lượng Auto. Công cụ: `tests/platform_sweep.py` (đã thay các link giả của Kuaishou/Xiaohongshu bằng link thật trong [reports/short-platforms.md](reports/short-platforms.md)), cộng với lệnh `curl` gọi thẳng API của từng trang để xác minh cách làm của yt-dlp còn chạy hay không. Kết quả phụ thuộc IP, thời điểm và từng video, nên coi đây là manh mối, không phải phán quyết cuối cùng.

Mã nguồn tham khảo (bản clone ngày 18/12/2026):
[yt-dlp](https://github.com/yt-dlp/yt-dlp/tree/master/yt_dlp/extractor) ·
[lux (Go)](https://github.com/iawia002/lux/tree/master/extractors) ·
[cobalt](https://github.com/imputnet/cobalt/tree/main/api/src/processing/services) ·
[f2 (Douyin/TikTok)](https://github.com/Johnserf-Seed/f2) ·
[XHS-Downloader](https://github.com/JoeanAmier/XHS-Downloader)

**Nhóm**
1. Sửa được ngay, không cần đăng nhập: chỉ cần làm theo cách của yt-dlp/lux. Công sức: S (≤ 1 ngày), M (2–4 ngày), L (≥ 1 tuần).
2. Cần cookie của người dùng. yt-dlp cũng phải dùng `--cookies`. App đã có chức năng nhập cookie, chỉ cần gắn cookie vào đúng request.
3. Cần thuật toán ký (signature) hoặc chạy JS của trang. Làm được nhưng trang hay đổi nên tốn công bảo trì.
4. DRM, VIP trả phí hoặc chỉ phát trong app: không tải hợp pháp được. yt-dlp cũng từ chối.

## Tổng quan kết quả chạy thật

| Nền tảng | Khám phá (từ khóa) | Tải (link công khai) |
|---|---|---|
| YouTube, Bilibili, Dailymotion, SoundCloud, Bandcamp, Bluesky, PeerTube, Mixcloud, Audius, Internet Archive, Wikimedia, NASA, TED, Huangguo | OK | OK |
| TikTok | **PUBLIC_SEARCH** | OK |
| Twitch | ~~NO_MEDIA~~ → **OK** (clip theo danh mục/kênh) | OK (clip) |
| Vimeo | OK | **BLOCKED** — *đang sửa (agent khác)* |
| Pinterest | ~~DIRECT_LINK~~ → **OK** (pin video) | OK |
| Reddit, Telegram | **DIRECT_LINK** (chỉ dán link) | OK |
| Facebook, Instagram, Threads, X | **DIRECT_LINK** (chỉ dán link) | Link mẫu (cũ, từ test yt-dlp) trong sweep lỗi: `EXTRACT` / `SEPARATE_AV` / `ACCESS` / `EXTRACT`, cả trước lẫn sau đợt sửa — chưa điều tra, cần link mới |
| Kuaishou | **DIRECT_LINK** | OK |
| Douyin | **DIRECT_LINK** | ~~VERIFICATION~~ → **OK** (không hình mờ) |
| Xiaohongshu | **DIRECT_LINK** | **ACCESS** (cần link chia sẻ còn hạn có `xsec_token`) |
| Weibo | **DIRECT_LINK** | ~~ACCESS~~ → **OK** |
| Xigua Video | **DIRECT_LINK** | **PLAYER** |
| Mango TV | **DIRECT_LINK** | ~~PLAYER~~ → **OK** (nội dung miễn phí; VIP → `ACCESS`) |
| Tencent Video | OK | ~~PLAYER~~ → **OK** (clip miễn phí; VIP/vùng → `ACCESS`/`BLOCKED`, DRM → `PROTECTED`) |
| iQIYI | OK | **PLAYER** |
| Youku | OK | **ACCESS** |
| Hongguo | **NO_MEDIA** | **PREVIEW_ONLY** (chỉ có bản xem thử 10 giây) |

Lượt sweep: 23/38 mục tải thành công (gồm cả các link chạy thêm). Wikimedia từng trả `SERVER` với từ khóa `video`, vì chính API Commons báo `cirrussearch-too-busy`. Lỗi này nằm phía Wikimedia; từ khóa `cat` chạy tốt.

## Cập nhật sau khi sửa (18/12/2026, chiều)

Đã làm xong việc 1–6 của lộ trình bên dưới (các bảng 1–2 giữ nguyên làm hồ sơ "trước khi sửa"). Mã mới nằm ở `crates/engine/src/native/sites/apis.rs` (kèm test offline với fixture thật trong `sites/fixtures/`) và `crates/engine/src/discovery/more.rs`.

| Nền tảng | Trước | Sau | Cách làm |
|---|---|---|---|
| Douyin | `VERIFICATION` | **OK** | Trang share `iesdouyin.com/share/video/<id>/` + UA iPhone → `_ROUTER_DATA`. Ưu tiên `play` (không hình mờ) trước `playwm`, có `ratio=1080p`. Nhận `douyin.com/video/<id>`, `?modal_id=`, link rút gọn `v.douyin.com`. Bài đã xóa → `UNAVAILABLE`. |
| Weibo | `ACCESS` | **OK** | Cookie khách `genvisitor` → `incarnate` (SUB/SUBP, chỉ trong jar của tác vụ) → `weibo.com/ajax/statuses/show` (bắt buộc `Referer: https://weibo.com/`). Link `/tv/show/1034:<oid>` và `video.weibo.com/show?fid=` đi qua `tv/api/component` để lấy mid. Nhận `weibo.com/<uid>/<bid>`, `m.weibo.cn/detail|status/<id>`. |
| Tencent Video | `PLAYER` | **OK** (clip miễn phí) | `cKey` AES-128-CBC 8.1 như yt-dlp (test vector cố định) → `getvinfo` → mp4 (`ui.url + fn + ?vkey=`). Link `/x/cover/<cid>.html` lấy tập đầu qua `float_vinfo2`. `drm` → `PROTECTED`; chỉ có bản xem thử → `PREVIEW_ONLY`; mã 80/“区域” → `BLOCKED`; trả phí/VIP → `ACCESS`. |
| Mango TV | `PLAYER` | **OK** (miễn phí) | `tk2` (base64url đảo ngược) → `player/video` (`pm2`) → `player/getSource` → JSON dispatch → m3u8. m3u8 và từng segment cần `Referer: https://www.mgtv.com/` (đã truyền vào bộ tải HLS, không kèm cookie). Mọi stream rỗng (VIP) → `ACCESS`; `40005` → `BLOCKED`. |
| Twitch (Khám phá) | `NO_MEDIA` | **OK** | `searchFor` và phân trang `after` giờ cần integrity token. Thay bằng `searchCategories` → `game(id){clips}` (tuần), cộng `user(login){clips}` nếu từ khóa trùng tên kênh. Một trang kết quả (không phân trang được ẩn danh). |
| Pinterest (Khám phá) | `DIRECT_LINK` | **OK** | `BaseSearchResource` (`scope=videos`). Kết quả chỉ có id mã hóa `e1_…` (trang pin ẩn danh không mở được), nên link kết quả mang theo đường dẫn HLS công khai `?video=aa/bb/cc/<hash>.m3u8` và extractor dựng lại media + ảnh bìa từ đó (đã kiểm tra chặt đường dẫn). |
| Pinterest (link pin số) | `MUX` với một số pin | **OK** | MP4 của vài pin có `ctts` phiên bản 0 với offset âm; trình đọc MP4 của `telluride` từ chối. Giờ lỗi `MUX` ở một định dạng sẽ thử định dạng kế tiếp (HLS). |
| Xiaohongshu | `ACCESS` | `ACCESS` (không đổi) | Query `xsec_token`/`xsec_source` được giữ nguyên tới request (có test), thêm nguồn `originVideoKey` và ảnh bìa. Chưa có link chia sẻ còn hạn để thử thật; link không token vẫn `ACCESS` (gợi ý dán link chia sẻ đầy đủ / nhập cookie). |

Sweep (`tests/platform_sweep.py`, cùng máy/mạng): **23/38 → 28/38** mục tải được. Mục mới chuyển sang OK: Douyin, Weibo (cả link bài và link `/tv/show`), Tencent Video (Khám phá + link), Mango TV, Twitch Khám phá, Pinterest Khám phá; Kuaishou OK nhờ thay link giả bằng link thật. Link pin Pinterest số đôi khi bị Pinterest trả 403 (`ACCESS`), chạy lại thì OK. Mọi tệp tải về đã kiểm tra bằng `ffprobe`: có track `aac`.

Giao diện: Pinterest bỏ khỏi danh sách "chỉ nhận link"; các nguồn chỉ nhận link hiện nhãn "· chỉ liên kết" trong ô chọn nền tảng; "Tất cả nền tảng" tìm thêm Pinterest. Tiêu đề trang chung "腾讯视频"/"芒果TV" không còn bị dùng làm tên tác vụ.

## Bảng 1 — Chưa khám phá được (tìm bằng từ khóa)

| Nền tảng | Trạng thái hiện tại (mã lỗi) | yt-dlp / nguồn khác làm thế nào | Nhóm | Công sức | Đề xuất |
|---|---|---|---|---|---|
| **Twitch** | `NO_MEDIA`. GQL `searchFor` hiện trả `IntegrityCheckFailed`, tức là cần token Client-Integrity. | yt-dlp không có tìm kiếm Twitch ([twitch.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/twitch.py)). Đã thử bằng curl: cùng Client-ID nhưng các truy vấn `searchCategories(query)`, `game(name){clips}` và `user(login){clips,videos}` **không bị chặn integrity** và trả về clip ngắn. | 1 | S | Thay `searchFor` bằng: tìm danh mục → lấy clip tuần của danh mục, cộng clip/VOD nếu từ khóa trùng tên kênh. Clip ngắn tải ổn (đã OK). |
| **Pinterest** | `DIRECT_LINK` | gallery-dl/yt-dlp dùng API web. Đã thử bằng curl: `GET /resource/BaseSearchResource/get/` với `scope=videos`, không cookie, trả 25 pin và có sẵn `videos.video_list` (HLS/MP4). | 1 | S | Thêm `Source::Post("Pinterest")` vào keyword search. Có thể tạo luôn hit `prepared` từ `video_list`. |
| **Telegram** | `DIRECT_LINK` | Không có tìm kiếm toàn cục ẩn danh. `https://t.me/s/<kênh>?q=<từ>` trả HTML công khai (đã thử: 20 tin). Extractor hiện có ([telegram.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/telegram.py)) dùng cùng widget này. | 1 (một phần) | S | Hỗ trợ cú pháp `@kênh từ-khóa` để tìm trong một kênh. Không làm tìm kiếm toàn cục. |
| **TikTok** | `PUBLIC_SEARCH` (API `/api/search/item/full/` trả body rỗng) | yt-dlp **không có** TikTok search ([tiktok.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/tiktok.py): chỉ có user/tag/collection, và tag/sound/effect đang `_WORKING = False`). f2 gọi đúng endpoint này nhưng kèm `msToken`, `ttwid`, `odin_tt` và chữ ký `X-Bogus` ([f2/apps/tiktok/api.py](https://github.com/Johnserf-Seed/f2/blob/HEAD/f2/apps/tiktok/api.py), [xbogus.py](https://github.com/Johnserf-Seed/f2/blob/HEAD/f2/utils/crypto/bytedance/xbogus.py)). | 3 (+2) | M | Port X-Bogus (Python thuần, khoảng 200 dòng) và sinh cookie khách. Nếu vẫn rỗng thì cho dùng cookie người dùng. Ngoài ra nên hỗ trợ `@user`, dùng `api/creator/item_list` như yt-dlp. |
| **Douyin** | `DIRECT_LINK` | yt-dlp không có tìm kiếm. f2 dùng `/aweme/v1/web/general/search/single/` + `a_bogus` + cookie đăng nhập ([f2/apps/douyin/api.py](https://github.com/Johnserf-Seed/f2/blob/HEAD/f2/apps/douyin/api.py), [abogus.py](https://github.com/Johnserf-Seed/f2/blob/HEAD/f2/utils/crypto/bytedance/abogus.py)). | 2 + 3 | L | Để sau. Cần cả cookie lẫn a_bogus (đổi vài tháng một lần). |
| **Kuaishou** | `DIRECT_LINK` | yt-dlp không có extractor Kuaishou. lux chỉ tải được từ link ([kuaishou.go](https://github.com/iawia002/lux/blob/master/extractors/kuaishou/kuaishou.go)). Đã thử GraphQL `visionSearchPhoto`: trả `result: 400002` kèm URL captcha. | 2 | M | Chỉ làm khi người dùng có cookie Kuaishou (dùng `did`/`userId` đã đăng nhập). |
| **Xiaohongshu** | `DIRECT_LINK` | Từ IP ngoài Trung Quốc, `/explore` chuyển sang `rednote.com/login`. XHS-Downloader cũng không có tìm kiếm ẩn danh. | 2 | M | Chỉ làm với cookie (API `search/notes` cần thêm chữ ký `x-s`, tức là nhóm 3 nếu muốn ổn định). |
| **Weibo** | `DIRECT_LINK` | Đã thử: `s.weibo.com/video` và `m.weibo.cn/api/container/getIndex` đều trả 302 về trang đăng nhập, kể cả khi có cookie khách. | 2 | M | Chỉ làm với cookie. |
| **X / Twitter** | `DIRECT_LINK` | yt-dlp bỏ tìm kiếm khách từ 2023. Search GraphQL cần `auth_token` ([twitter.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/twitter.py)). | 2 | M | Chỉ khi có cookie. |
| **Instagram / Threads / Facebook** | `DIRECT_LINK` | yt-dlp không có tìm kiếm cho cả ba. Tìm kiếm trên web đều cần đăng nhập. | 2 | M–L | Để sau. Có thể làm "tìm theo @username" bằng cookie. |
| **Reddit** | `DIRECT_LINK` | Đã thử: `reddit.com/search.json` và `api.reddit.com/search` đều trả **403** khi ẩn danh. Muốn dùng phải có OAuth app (client_credentials). | 2 | S (khi có khóa) | Cho người dùng nhập client-id/secret Reddit ở mục API & Proxy, rồi gọi `oauth.reddit.com/search`. |
| **Mango TV** | `DIRECT_LINK` | yt-dlp/lux chỉ có extractor tải, không có tìm kiếm. API `mobileso.bz.mgtv.com/pc/search/v2` trả 403. `so.mgtv.com` là SPA. | 3 | M | Phải dịch ngược tham số tìm kiếm của SPA. Ưu tiên thấp. |
| **Xigua Video** | `DIRECT_LINK` | Trang luôn bị `byted_acrawler` chặn (xem bảng 2). | 3 | L | Không làm. Xigua đang được gộp vào Douyin. |
| **Hongguo** | `NO_MEDIA` (khớp tiêu đề trong vài trang danh mục) | Không có extractor mã nguồn mở nào. Trên web chỉ có `publicVideoSeo` (bản xem thử). | 3/4 | — | Giữ như hiện tại. Kết quả có tìm thấy cũng chỉ có bản xem thử. |
| **Vimeo** | Khám phá OK | — | — | — | *Đang sửa phần tải (agent khác).* |

## Bảng 2 — Chưa tải được

| Nền tảng | Trạng thái hiện tại (mã lỗi) | yt-dlp / nguồn khác làm thế nào | Nhóm | Công sức | Đề xuất |
|---|---|---|---|---|---|
| **Douyin** | `VERIFICATION`. `douyin.com/video/<id>` trả trang `byted_acrawler`. | yt-dlp gọi `/aweme/v1/web/aweme/detail/` và **cũng báo cần cookie `s_v_web_id`** ([tiktok.py `DouyinIE`](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/tiktok.py)). lux tự sinh cookie `ttwid` + `X-Bogus` bằng goja ([douyin.go](https://github.com/iawia002/lux/blob/master/extractors/douyin/douyin.go)). **Đã thử bằng curl:** `https://www.iesdouyin.com/share/video/<id>/` với **UA iPhone** trả `_ROUTER_DATA` → `videoInfoRes.item_list[].video.play_addr.url_list` (`aweme.snssdk.com/aweme/v1/playwm/...`). Nếu dùng UA desktop thì không có dữ liệu. | **1** | **S** | Parser `_ROUTER_DATA` trong `native/sites/pages.rs` **đã đọc đúng cấu trúc này**. Chỉ cần đổi URL fetch sang iesdouyin share page và dùng UA mobile (nếu bỏ hình mờ: `playwm` → `play`). Phương án dự phòng: `ttwid` + X-Bogus như lux. |
| **Weibo** | `ACCESS` (bị chuyển tới `passport.weibo.com/visitor`) | yt-dlp chạy luồng **cookie khách**: POST `passport.weibo.com/visitor/genvisitor` → GET `visitor/visitor?a=incarnate&t=<tid>` → nhận `SUB`/`SUBP` → gọi `weibo.com/ajax/statuses/show?id=` ([weibo.py `_update_visitor_cookies`](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/weibo.py)). **Đã thử bằng curl:** chạy được, trả `page_info.media_info.playback_list` / `mp4_hd_url` (`f.us.sinaimg.cn`). | **1** | **S** | Port luồng visitor (2 request, không cần ký). Phải đổi `http://` → `https://` cho sinaimg vì app chỉ nhận HTTPS. Hiện `page()` trả ACCESS ngay khi thấy host `passport.`, nên phải chạy luồng visitor trước khi kết luận. |
| **Mango TV** | `PLAYER` | yt-dlp: `tk2 = base64url("did=<uuid>\|pno=1030\|ver=0.3.0301\|clit=<ts>")` **đảo ngược chuỗi** → `pcweb.api.mgtv.com/player/video` (lấy `pm2`) → `tinker.glb.mgtv.com/player/getSource` → mỗi stream gọi thêm một JSON trả `info` (m3u8) ([mgtv.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/mgtv.py), [lux mgtv.go](https://github.com/iawia002/lux/blob/master/extractors/mgtv/mgtv.go)). **Đã thử bằng curl:** video miễn phí `15591647` trả 480P/576P/720P và m3u8 trên `pcvideoaliyun.titan.mgtv.com`. | **1** | **S** | Port nguyên luồng, không cần cookie. Lỗi `40005` thì báo geo, nội dung VIP thì báo `ACCESS`/`PROTECTED`. (Link mẫu cũ `12044936` đã bị gỡ.) |
| **Tencent Video** | `PLAYER` | yt-dlp: `cKey` = AES-128-CBC (khóa/IV cố định, padding khoảng trắng) của chuỗi `vid\|ts\|mg3c3b04ba\|appVer\|guid\|platform\|url[:48]\|ua[:48]\|...` → `h5vv6.video.qq.com/getvinfo?encryptVer=8.1` ([tencent.py `_get_ckey`](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/tencent.py)). **Đã thử bằng Python + openssl:** `q326831cny0` trả `code 0.0`, `drm 0` và URL mp4 `*.v.smtcdns.com`. Video thuộc gói bản quyền trả `62.6`. | **1** | **S–M** | Port AES-CBC (crate `aes` + `cbc`). Bỏ qua stream có `drm != 0` (nhóm 4). Phim/series VIP vẫn sẽ là `PROTECTED`/`ACCESS`. |
| **Xiaohongshu** | `ACCESS` (`error_code=300031` "笔记暂时无法浏览") | yt-dlp đọc `__INITIAL_STATE__` → `note.video.media.stream.*.masterUrl`, cộng với file gốc `sns-video-bd.xhscdn.com/<originVideoKey>` ([xiaohongshu.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/xiaohongshu.py)). XHS-Downloader ghi rõ **link phải có `?xsec_token=`**. Cookie không bắt buộc, nhưng thiếu cookie thì chỉ được độ phân giải thấp ([README](https://github.com/JoeanAmier/XHS-Downloader/blob/master/README.md)). Link trong bài test **không có `xsec_token`**, nên lỗi là do link chứ chưa chắc do code. | 1 (link đủ token) / 2 | S | (a) Giữ nguyên query `xsec_token`/`xsec_source` khi chuẩn hóa link và khi theo `xhslink.com`. (b) Báo rõ cho người dùng: "dán link chia sẻ đầy đủ". (c) Thêm nguồn `originVideoKey` như yt-dlp. Cần thử lại với một link chia sẻ mới. |
| **Youku** | `ACCESS` (cả khi tìm thấy lẫn khi dán link) | yt-dlp: cookie `cna` (lấy từ ETag của `log.mmstat.com/eg.js`) + `ups.youku.com/ups/get.json?ccode=0564` ([youku.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/youku.py)). **Đã thử bằng curl:** `0564`/`0590` → `-6004` (tài khoản bị hạn chế), `0502` → `-6005`, `0532` → `-6001`. lux phải truyền thêm `ckey` do người dùng cung cấp ([youku.go](https://github.com/iawia002/lux/blob/master/extractors/youku/youku.go)). `ckey` sinh từ JS vân tay của Alibaba. | 3 | L | Nghĩa là cách của yt-dlp hiện **cũng hỏng**. Muốn làm phải chạy JS sinh `ckey`, việc này tốn bảo trì cao. Ưu tiên thấp. |
| **iQIYI** (iq.com / iqiyi.com) | `PLAYER` | iq.com: yt-dlp lấy hàm `cmd5x` trong JS của trang rồi **chạy bằng PhantomJS** để ký `vf` cho `/dash?...` ([iqiyi.py `IqIE._DASH_JS`](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/iqiyi.py)). iqiyi.com: API `cache.m.iqiyi.com/jp/tmts` cũ, test của yt-dlp bị đánh dấu `skip: Geo-restricted to China`. Phần lớn nội dung là VIP/DRM. | 3 (+4) | L | Phải nhúng JS engine (`boa`/`rquickjs`) để chạy `cmd5x`. Ưu tiên thấp, vì nội dung VIP vẫn không tải được. |
| **Xigua Video** | `PLAYER` / `VERIFICATION` | yt-dlp: đọc `_SSR_HYDRATED_DATA` và **báo cần cookie (không cần đăng nhập)** ([ixigua.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/ixigua.py)). lux dùng `option.Cookie` ([ixigua.go](https://github.com/iawia002/lux/blob/master/extractors/ixigua/ixigua.go)). **Đã thử:** tự sinh `ttwid` (ttwid.bytedance.com) vẫn bị `byted_acrawler`, vì cần thêm `__ac_signature` sinh bằng JS. | 2 (hoặc 3) | S với cookie | Gắn cookie người dùng (đã có chức năng nhập) vào request ixigua, rồi giải `main_url` (base64) như yt-dlp. Không cookie thì báo `VERIFICATION` kèm gợi ý nhập cookie. |
| **Hongguo** | `PREVIEW_ONLY`. Web chỉ có bản xem thử khoảng 10 giây (`/video/public/.../360p.mp4`). | Không có extractor nào (yt-dlp, lux, cobalt, gallery-dl đều không). Tập phim đầy đủ chỉ phát trong app (API ByteDance có ký). | 4 (thực tế) | — | Giữ nguyên `PREVIEW_ONLY`. Không đầu tư. |
| **Vimeo** | `BLOCKED` | *Đang sửa (agent khác).* Tham khảo: cobalt lấy bearer qua `api.vimeo.com/oauth/authorize/client` bằng Basic auth của app ([cobalt vimeo.js](https://github.com/imputnet/cobalt/blob/main/api/src/processing/services/vimeo.js)). yt-dlp có `vimeo.py` dùng cùng hướng OAuth/JWT. | — | — | Không đụng tới. |

### Nguồn bổ sung (không có trong danh sách Khám phá, chỉ dán link)

Thử bằng link mẫu trong test của yt-dlp. Một số link mẫu đã cũ nên kết quả chỉ mang tính tham khảo.

| Nguồn | Kết quả | Tham khảo | Ghi chú |
|---|---|---|---|
| Streamable, Rumble | OK | — | — |
| Snapchat (Spotlight) | `NO_SOURCE` | [snapchat.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/snapchat.py), [cobalt snapchat.js](https://github.com/imputnet/cobalt/blob/main/api/src/processing/services/snapchat.js) đọc `__NEXT_DATA__` | Nhóm 1, S |
| Zing MP3 | `NO_SOURCE` | [zingmp3.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/zingmp3.py): API ký `sig` = HMAC-SHA512(sha256(params)) với khóa tĩnh; [lux zingmp3](https://github.com/iawia002/lux/tree/master/extractors/zingmp3) | Nhóm 1, S–M. Người dùng VN dùng nhiều, nên ưu tiên. |
| LinkedIn | `CONNECT` | [linkedin.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/linkedin.py) | Có thể do mạng/link cũ, cần thử lại |
| Flickr | `SERVER` | [flickr.py](https://github.com/yt-dlp/yt-dlp/blob/master/yt_dlp/extractor/flickr.py) dùng API key công khai | Nhóm 1, S |
| CapCut (template) | `NO_SOURCE` | Không có trong yt-dlp | Thấp |

## Lộ trình ưu tiên

Sắp theo giá trị cho người dùng chia cho công sức. Cột "Tác động" là các ô sẽ chuyển sang OK.

| # | Việc | Nhóm | Công sức | Tác động |
|---|---|---|---|---|
| 1 | **Douyin**: đổi sang trang share `iesdouyin.com` + UA mobile (parser đã có) | 1 | S | Tải Douyin, nền tảng ưu tiên #5 trong `PRIORITY_12` |
| 2 | **Weibo**: luồng cookie khách genvisitor → `ajax/statuses/show` | 1 | S | Tải Weibo |
| 3 | **Tencent Video**: `cKey` AES 8.1 + `getvinfo` | 1 | S–M | Kết quả Khám phá Tencent tải được (clip miễn phí) |
| 4 | **Mango TV**: `tk2` → `getSource` → m3u8 | 1 | S | Tải Mango TV (nội dung miễn phí) |
| 5 | **Twitch Discover** (danh mục → clip) + **Pinterest Discover** (BaseSearchResource) | 1 | S + S | 2 nền tảng có thêm tìm kiếm từ khóa |
| 6 | **Xiaohongshu**: giữ `xsec_token`, thêm `originVideoKey`, báo lỗi rõ | 1/2 | S | Tải XHS từ link chia sẻ |
| 7 | **Xigua** và các trang chỉ cần cookie (Kuaishou/Weibo/X search): tự gắn cookie đã nhập theo domain, báo "cần cookie" thay vì `PLAYER` | 2 | S–M | Mở khóa cho người có cookie |
| 8 | **TikTok search**: X-Bogus + msToken (port từ f2), dự phòng bằng cookie | 3 | M | TikTok Discover |
| 9 | Zing MP3 (`sig` HMAC), Snapchat, Flickr | 1 | S–M | Nguồn bổ sung |
| 10 | Youku `ckey`, iQIYI `cmd5x` (cần JS engine), Douyin search `a_bogus` | 3 | L | Bảo trì cao, để sau cùng |
| — | Hongguo tập đầy đủ, VIP/DRM của iQIYI/Tencent/Youku/Mango | 4 | — | Không làm (yt-dlp cũng không) |

### Ghi chú kỹ thuật

- Cả 4 việc đầu đều sửa trong `crates/engine/src/native/sites/pages.rs` (Douyin, Mango, Tencent) hoặc `sites.rs` (Weibo). Không cần thư viện JS. Chỉ Tencent cần thêm crate `aes`/`cbc`.
- Các luồng "cookie khách" (Weibo visitor, Douyin `ttwid`) nên dùng một cookie jar riêng cho từng tác vụ, không trộn với cookie người dùng.
- Tất cả URL media trả về đều phải qua `net::validate` và chỉ nhận HTTPS. Sinaimg/MGTV/smtcdns đều có HTTPS.
- Nên sửa link mẫu trong `tests/platform_sweep.py`: link Kuaishou/Xiaohongshu đang là ID giả (`3x0000…`, `000…`), link Mango `12044936` đã bị gỡ.
