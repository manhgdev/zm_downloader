# Bàn giao: Khám phá và Tải xuống ZM Universal Downloader · 18/12/2026

**34 nền tảng kiểm tra trực tiếp**, gồm đủ CORE_25 và 9 nguồn tìm kiếm bổ sung. **20** có kết quả từ khóa; **24** có ít nhất một tệp kiểm được luồng bằng ffprobe (**32/62** lượt tải có tệp hợp lệ). Đây là kết quả theo mẫu, không phải tỷ lệ thành công của mọi URL. 7 miền bổ sung chỉ đối chiếu code và hồ sơ cũ, ghi riêng bên dưới.

## Điều kiện và cách đọc
Mac Apple Silicon, build debug từ checkout main hiện tại; server riêng trên 127.0.0.1, dữ liệu tạm, không dùng cookie đăng nhập, khóa nhà cung cấp hay dữ liệu thư viện thật. Phương thức Auto; lượt đầu chọn 360p, hai lượt đối chứng dùng chất lượng Auto, giới hạn 20 MiB/tác vụ và khoảng 21 giây chờ kết quả. Kết quả OK_FILE nghĩa là hàng đợi đã xong, tệp được lấy qua API và ffprobe nhìn thấy luồng âm thanh hoặc hình ảnh. Chưa giải mã toàn bộ bằng ffmpeg, chưa kiểm tra mọi định dạng, chất lượng, tài khoản hoặc Windows. Một luồng ảnh bìa không phải bằng chứng có video chuyển động.

- RATE (HTTP 429) ở lượt đầu do chính server thử giới hạn 30 lượt Khám phá/phút/IP, không phải lỗi nền tảng. Ưu tiên kết quả kiểm tra lại; nếu chưa có thì ghi chưa rõ.
- DIRECT_LINK: app chủ ý không tìm từ khóa. Dán link để lấy thông tin bài/tải là một năng lực khác. LIMIT và BUDGET_TIMEOUT là trần lượt thử, không kết luận nguồn lỗi. FORMAT với 360p không đồng nghĩa tải Auto cũng hỏng.
- Các link mẫu công khai chỉ làm bằng chứng chạy thử. Khi dùng app, chỉ tải nội dung người dùng sở hữu hoặc được cho phép tải; không suy từ công khai thành có quyền lưu.

## Ma trận nền tảng
| Nền tảng | Khám phá từ khóa | Dán link vào Khám phá (*) | Tải (số lượt đạt / số lượt thử, mã chưa đạt) |
|---|---|---|---|
| Dailymotion | 20 mục | 1 mục | 1/2: FORMAT |
| Bilibili | 20 mục | Chưa đo riêng | 1/1 |
| YouTube | 24 mục | Chưa đo riêng | 1/1 |
| SoundCloud | 20 mục | Chưa đo riêng | 1/1 |
| Twitch | 42 mục | 1 mục | 2/3: FORMAT |
| Pinterest | 23 mục | 403; 1 mục | 1/3: FORMAT |
| Bandcamp | 50 mục | Chưa đo riêng | 1/1 |
| Bluesky | 28 mục | Chưa đo riêng | 0/2: FORMAT, LIMIT |
| Mixcloud | 20 mục | Chưa đo riêng | 0/1: LIMIT |
| Audius | 20 mục | Chưa đo riêng | 1/1 |
| Vimeo | 20 mục | 1 mục | 3/3 |
| PeerTube | 20 mục | Chưa đo riêng | 0/2: FORMAT, LIMIT |
| Internet Archive | 1 mục | Chưa đo riêng | 1/2: FORMAT |
| NASA | 8 mục | Chưa đo riêng | 0/1: LIMIT |
| Tencent Video | 35 mục | 1 mục | 1/4: FORMAT, LIMIT |
| Wikimedia | 10 mục | Chưa đo riêng | 1/1 |
| TED | 13 mục | Chưa đo riêng | 0/1: LIMIT |
| Huangguo | 6 mục | Chưa đo riêng | 1/1 |
| Hongguo | NO_MEDIA | METADATA_ONLY | 0/1: PREVIEW_ONLY |
| TikTok | PUBLIC_SEARCH | 1 mục | 1/2: FORMAT |
| Instagram | DIRECT_LINK | 1 mục | 2/2 |
| Facebook | DIRECT_LINK | 1 mục | 2/2 |
| Threads | DIRECT_LINK | 1 mục | 2/3: FORMAT |
| X | DIRECT_LINK | 1 mục | 3/3 |
| iQIYI | 29 mục | Chưa đo riêng | 0/1: PLAYER |
| Douyin | DIRECT_LINK | Chưa đo riêng | 1/2: FORMAT |
| Kuaishou | DIRECT_LINK | Chưa đo riêng | 1/2: FORMAT |
| Xiaohongshu | DIRECT_LINK | Chưa đo riêng | 0/2: ACCESS |
| Reddit | DIRECT_LINK | Chưa đo riêng | 1/2: EXTRACT |
| Youku | 22 mục | Chưa đo riêng | 0/1: ACCESS |
| Weibo | DIRECT_LINK | Chưa đo riêng | 1/2: FORMAT |
| Xigua Video | DIRECT_LINK | Chưa đo riêng | 0/2: VERIFICATION |
| Telegram | DIRECT_LINK | Chưa đo riêng | 1/2: BUDGET_TIMEOUT |
| Mango TV | DIRECT_LINK | Chưa đo riêng | 1/2: FORMAT |

(*) Cột này đo nạp thông tin bằng ô Khám phá, không phải dán link trực tiếp vào hàng đợi Tải xuống. Cột tải bên phải có cả hai đường vào.

## Bằng chứng từng lượt tải
| Nguồn | Tuyến | Chất lượng | Kết quả | Dung lượng / thời lượng / luồng |
|---|---|---|---|---|
| [Dailymotion](https://www.dailymotion.com/video/x9ffjnk) | Tìm kiếm | 360p | FORMAT | — |
| [Dailymotion](https://www.dailymotion.com/video/x82yrc4) | Dán link | Auto #1 | OK_FILE | 2,626,276 B / 10.105000 s / video:h264, audio:aac |
| [Bilibili](https://www.bilibili.com/video/BV1Wum2zzE5N) | Tìm kiếm | 360p | OK_FILE | 1,147,538 B / 23.475374 s / video:h264, audio:aac |
| [YouTube](https://www.youtube.com/watch?v=jNQXAC9IVRw) | Tìm kiếm | 360p | OK_FILE | 741,110 B / 19.063583 s / video:h264, audio:aac |
| [SoundCloud](https://soundcloud.com/a-r-ab-obh/ambient) | Tìm kiếm | 360p | OK_FILE | 476,055 B / 29.753438 s / audio:mp3 |
| [Twitch](https://clips.twitch.tv/MotionlessTrustworthyStorkKreygasm-Syhe8IqDtenj_mmx) | Tìm kiếm | 360p | OK_FILE | 1,149,023 B / 8.810000 s / video:hevc, audio:aac |
| [Twitch](https://clips.twitch.tv/FaintLightGullWholeWheat) | Dán link | 360p | FORMAT | — |
| [Twitch](https://clips.twitch.tv/FaintLightGullWholeWheat) | Dán link | Auto #1 | OK_FILE | 16,299,328 B / 32.099000 s / video:h264, audio:aac |
| [Pinterest](https://www.pinterest.com/pin/e1_AfqPShzGfLVt55FzXPuS54p-fUBFoa5uQFOB2qA-oarZnc2xFRNFUQ/?video=4d%2Fd3%2F01%2F4dd30120425292a46b8697acfafebc83.m3u8) | Tìm kiếm | 360p | FORMAT | — |
| [Pinterest](https://www.pinterest.com/pin/664281013778109217/) | Dán link | 360p | FORMAT | — |
| [Pinterest](https://www.pinterest.com/pin/14073817580645581/) | Dán link | Auto #1 | OK_FILE | 7,271,760 B / 32.903991 s / video:h264, audio:aac |
| [Bandcamp](https://cheesynirvosa.bandcamp.com/track/star-trek-tng-ambient-engine-noise) | Tìm kiếm | 360p | OK_FILE | 19,200,050 B / 1196.873197 s / audio:mp3, video:mjpeg |
| [Bluesky](https://bsky.app/profile/bluewavesurfer.bsky.social/post/3n4sn7t5hf22o) | Tìm kiếm | 360p | FORMAT | — |
| [Bluesky](https://bsky.app/profile/bluewavesurfer.bsky.social/post/3n4sn7t5hf22o) | Tìm kiếm | Auto #2 | LIMIT | — |
| [Mixcloud](https://www.mixcloud.com/lowlight/positively-ambient/) | Tìm kiếm | 360p | LIMIT | — |
| [Audius](https://audius.co/Sanaolive4/312297624-flight-cacophony-ambient-2-sec) | Tìm kiếm | 360p | OK_FILE | 83,776 B / — s / video:bintext |
| [Vimeo](https://vimeo.com/88991219) | Tìm kiếm | 360p | OK_FILE | 1,296,467 B / 22.526667 s / video:h264, audio:aac |
| [Vimeo](https://vimeo.com/460517297) | Dán link | 360p | OK_FILE | 688,271 B / 10.048000 s / video:h264, audio:aac |
| [Vimeo](https://vimeo.com/460517297) | Dán link | Auto #1 | OK_FILE | 688,271 B / 10.048000 s / video:h264, audio:aac |
| [PeerTube](https://video.blender.org/videos/watch/b29290cc-dc51-4a12-bcb2-2aa5fece7605) | Tìm kiếm | 360p | FORMAT | — |
| [PeerTube](https://video.blender.org/videos/watch/b29290cc-dc51-4a12-bcb2-2aa5fece7605) | Tìm kiếm | Auto #2 | LIMIT | — |
| [Internet Archive](https://archive.org/details/PrelingerBroadcastIntro) | Tìm kiếm | 360p | FORMAT | — |
| [Internet Archive](https://archive.org/details/PrelingerBroadcastIntro) | Tìm kiếm | Auto #2 | OK_FILE | 4,009,017 B / 40.565261 s / video:h264, audio:aac |
| [NASA](https://images.nasa.gov/details/GSFC_20140421_EarthOrbit_m11525) | Tìm kiếm | 360p | LIMIT | — |
| [Tencent Video](https://v.qq.com/x/page/t3174q44uw0.html) | Tìm kiếm | 360p | FORMAT | — |
| [Tencent Video](https://v.qq.com/x/page/q326831cny0.html) | Dán link | 360p | FORMAT | — |
| [Tencent Video](https://v.qq.com/x/page/t3174q44uw0.html) | Tìm kiếm | Auto #2 | OK_FILE | 540,748 B / 7.873333 s / video:h264, audio:aac |
| [Tencent Video](https://v.qq.com/x/page/q326831cny0.html) | Dán link | Auto #2 | LIMIT | — |
| [Wikimedia](https://commons.wikimedia.org/wiki/File:Common_house_cat_coughing_hairball.ogv) | Tìm kiếm | 360p | OK_FILE | 690,200 B / 4.437767 s / video:mpeg4, audio:mp3 |
| [TED](https://www.ted.com/talks/lisa_bu_how_books_can_open_your_mind) | Tìm kiếm | 360p | LIMIT | — |
| [Huangguo](https://huangguodrama.ai/video/9810/) | Tìm kiếm | 360p | OK_FILE | 2,299,414 B / 33.041995 s / video:h264, audio:aac |
| [Hongguo](https://hongguoduanju.com/player/7715133848593386521) | Dán link | 360p | PREVIEW_ONLY | — |
| [TikTok](https://www.tiktok.com/@scout2015/video/6718335390845095173) | Dán link | 360p | FORMAT | — |
| [TikTok](https://www.tiktok.com/@scout2015/video/6718335390845095173) | Dán link | Auto #2 | OK_FILE | 1,542,130 B / 10.495420 s / audio:aac, video:hevc |
| [Instagram](https://www.instagram.com/reel/Dg776qosmbU/) | Dán link | 360p | OK_FILE | 4,054,455 B / 13.557596 s / video:h264, audio:aac |
| [Instagram](https://www.instagram.com/reel/Dg776qosmbU/) | Dán link | Auto #1 | OK_FILE | 6,502,979 B / 13.442993 s / video:vp9, audio:aac |
| [Facebook](https://www.facebook.com/100033620354545/videos/106560053808006/) | Dán link | 360p | OK_FILE | 522,344 B / 3.369375 s / video:h264, audio:aac |
| [Facebook](https://www.facebook.com/100033620354545/videos/106560053808006/) | Dán link | Auto #1 | OK_FILE | 521,314 B / 3.264000 s / video:h264, audio:aac |
| [Threads](https://www.threads.com/@instagram/post/Dg784O2kuVE) | Dán link | 360p | FORMAT | — |
| [Threads](https://www.threads.com/@instagram/post/Dg784O2kuVE) | Dán link | Auto #1 | OK_FILE | 4,191,047 B / 17.466667 s / video:h264, audio:aac |
| [Threads](https://www.threads.com/@instagram/post/Dg784O2kuVE) | Dán link | Auto #2 | OK_FILE | 4,191,047 B / 17.466667 s / video:h264, audio:aac |
| [X](https://x.com/historyinmemes/status/1790637656616943991) | Dán link | 360p | OK_FILE | 553,404 B / 15.557370 s / video:h264, audio:aac |
| [X](https://x.com/historyinmemes/status/1790637656616943991) | Dán link | Auto #1 | OK_FILE | 1,404,023 B / 15.557370 s / video:h264, audio:aac |
| [X](https://x.com/historyinmemes/status/1790637656616943991) | Dán link | Auto #2 | OK_FILE | 1,404,023 B / 15.557370 s / video:h264, audio:aac |
| [iQIYI](https://www.iqiyi.com/v_19rr34r6ig.html) | Tìm kiếm | 360p | PLAYER | — |
| [Douyin](https://www.douyin.com/video/6961737553342991651) | Dán link | 360p | FORMAT | — |
| [Douyin](https://www.douyin.com/video/6961737553342991651) | Dán link | Auto #2 | OK_FILE | 6,281,768 B / 19.735011 s / video:h264, audio:aac |
| [Kuaishou](https://v.kuaishou.com/Jv220ZUV) | Dán link | 360p | FORMAT | — |
| [Kuaishou](https://v.kuaishou.com/Jv220ZUV) | Dán link | Auto #2 | OK_FILE | 905,998 B / 8.475011 s / video:h264, audio:aac |
| [Xiaohongshu](https://www.xiaohongshu.com/discovery/item/674051740000000007027a15) | Dán link | 360p | ACCESS | — |
| [Xiaohongshu](https://www.xiaohongshu.com/discovery/item/674051740000000007027a15) | Dán link | Auto #2 | ACCESS | — |
| [Reddit](https://www.reddit.com/r/videos/comments/6rrwyj/that_small_heart_attack/) | Dán link | 360p | EXTRACT | — |
| [Reddit](https://www.reddit.com/r/aww/comments/90bu6w/heat_index_110_degrees_so_we_offered_a/) | Dán link | Auto #2 | OK_FILE | 3,240,841 B / 13.719967 s / video:h264 |
| [Youku](https://v.youku.com/v_show/id_XMjY1MzM3MjM0OA==.html) | Tìm kiếm | 360p | ACCESS | — |
| [Weibo](https://weibo.com/3905382233/LEZDodaiW) | Dán link | 360p | FORMAT | — |
| [Weibo](https://weibo.com/3905382233/LEZDodaiW) | Dán link | Auto #2 | OK_FILE | 12,128,047 B / 75.952993 s / video:h264, audio:aac |
| [Xigua Video](https://www.ixigua.com/7328312088789844506) | Dán link | 360p | VERIFICATION | — |
| [Xigua Video](https://www.ixigua.com/7328312088789844506) | Dán link | Auto #2 | VERIFICATION | — |
| [Telegram](https://t.me/telegram/441) | Dán link | 360p | OK_FILE | 2,633,811 B / 6.000000 s / video:h264, audio:aac |
| [Telegram](https://t.me/telegram/441) | Dán link | Auto #2 | BUDGET_TIMEOUT | — |
| [Mango TV](https://www.mgtv.com/b/427837/15591647.html) | Dán link | 360p | FORMAT | — |
| [Mango TV](https://www.mgtv.com/b/427837/15591647.html) | Dán link | Auto #2 | OK_FILE | 5,591,755 B / 51.850159 s / video:h264, audio:aac |

## Cách sửa theo nhóm, theo thứ tự nên làm

1. **360p → FORMAT (ưu tiên cao, sửa được trong app).** Cùng link Twitch, Threads, TikTok, Douyin, Kuaishou, Weibo và Mango TV có đối chứng Auto tải được trong lượt này. Ghi danh sách độ phân giải thật tại bước resolve; thêm mã “không có mức đã chọn” và nút chọn Auto hoặc mức có sẵn; đừng tự nhảy lên chất lượng/dung lượng lớn hơn. Viết fixture chỉ có video cao hơn 360p và fixture có 360p thật; test UI và hàng đợi. So sánh lựa chọn format/tiêu chí sắp xếp trong [yt-dlp trên GitHub](https://github.com/yt-dlp/yt-dlp/blob/master/README.md#format-selection). Với Dailymotion và Pinterest, mẫu Auto đạt dùng link khác; ưu tiên kiểm tra cùng URL trước khi sửa extractor. Internet Archive cũng dùng kết quả tìm kiếm ở hai lượt, xem bảng URL để tách đổi mẫu khỏi đổi chất lượng.
2. **LIMIT/TIMEOUT (đo lại trước khi sửa).** Mixcloud, NASA, TED, Bluesky, PeerTube và một link Tencent chạm trần hoặc có FORMAT ở 360p; Telegram có một tệp đạt và một lượt timeout. Chọn một clip ngắn rõ quyền tải, đặt ngân sách phù hợp và chạy lại cả URL gốc lẫn kết quả tìm. UI nên báo riêng giới hạn dung lượng và hết thời gian; cho tải tiếp chỉ nếu bộ tải xác nhận được Range/validator/version. PeerTube có [OpenAPI chính chủ trên GitHub](https://github.com/Chocobozzz/PeerTube/blob/develop/support/doc/api/openapi.yaml) để đối chiếu trên đúng instance; không suy một instance đại diện cho tất cả.
3. **Khám phá các nguồn hiện chỉ nhận link.** Facebook, Instagram, Threads, X, Douyin, Kuaishou, Xiaohongshu, Weibo, Reddit, Telegram, Xigua và Mango TV: giữ dán link làm mặc định; thiết kế adapter tìm bằng API được phép, theo tài khoản/kênh/phạm vi mà nhà cung cấp thực sự cho, hiển thị rõ “không có tìm từ khóa” nếu chưa có adapter. Ưu tiên Telegram tìm trong một kênh ([messages.search](https://core.telegram.org/method/messages.search)) và Reddit theo quyền ứng dụng ([Search API](https://www.reddit.com/dev/api/#GET_search)); chưa xác nhận quyền, phí hoặc độ phủ của app trên hai API này. Không gọi đó là tìm toàn cục.
4. **TikTok.** Mẫu link tải Auto được, từ khóa vẫn PUBLIC_SEARCH. Nếu cần khám phá, làm luồng nhập link hoặc danh sách video tài khoản đã cấp quyền. [Display API](https://developers.tiktok.com/doc/display-api-get-started) hỗ trợ danh sách video của tài khoản đã ủy quyền, không phải tìm kiếm toàn TikTok. Tách năng lực nhà cung cấp được cấu hình khỏi năng lực miễn phí/ẩn danh; mặc định không tự gọi nhà cung cấp tốn phí.
5. **Xiaohongshu / Xigua / iQIYI / Youku / Hongguo.** Xiaohongshu: mẫu thiếu ngữ cảnh chia sẻ trả ACCESS; test link chia sẻ hợp lệ mới của nội dung được phép, không log thông tin nhạy cảm; dùng [mô tả dự án XHS-Downloader](https://github.com/JoeanAmier/XHS-Downloader) làm tham khảo, không xem là API chính thức. Xigua: VERIFICATION, giữ trạng thái cần xác minh và nút mở nguồn. iQIYI có metadata nhưng PLAYER; Youku có metadata nhưng ACCESS: trước khi sửa, cần mẫu miễn phí có đường tải chính thức; tách “tìm thấy” khỏi “có tệp”. Hongguo NO_MEDIA/PREVIEW_ONLY: ghi rõ chỉ bản xem thử và không gắn là tải toàn tập. Không vượt DRM, đăng nhập, xác minh, quyền hoặc vùng.
6. **Vimeo và YouTube.** Vimeo đã có mẫu thành công hôm nay, không giữ nhãn BLOCKED toàn nền tảng từ bản báo cáo cũ. Ưu tiên [Vimeo cho phép tải khi chủ sở hữu bật](https://help.vimeo.com/hc/en-us/articles/12426502581265-How-to-download-a-video-on-Vimeo) và [API link file](https://help.vimeo.com/hc/en-us/articles/12427806914577-About-video-file-download-links-from-the-API) khi đủ quyền. YouTube tách khám phá từ việc chuyển giao tệp: [chính sách YouTube API](https://developers.google.com/youtube/terms/developer-policies) có giới hạn tải/lưu bản sao từ API. Một mẫu kỹ thuật chạy được không cấp quyền tải hoặc lưu.
7. **Độ ổn định và nghiệm thu.** Lưu fixture cố định cho metadata và định dạng; dùng 2 link công khai chính chủ còn hoạt động cho mỗi nguồn; chạy riêng ba bước từ khóa, dán link, tải. Kiểm tra thực tế dung lượng, thời lượng, codec, và giải mã; không dựa vào trạng thái DONE. Với test Khám phá, lên lịch dưới 30 yêu cầu/phút cho một server; không tăng giới hạn production chỉ để báo cáo test xanh. Phân loại theo nguồn và mã lỗi, không gom ACCESS/FORMAT/LIMIT vào một cột “hỏng”.

## Bảy miền nhận diện bổ sung, chưa có mẫu kiểm lại
CapCut, LinkedIn, Snapchat, Flickr, Streamable, Zing MP3, Rumble được nhận diện trong SOCIAL ở mã nguồn, nhưng không thuộc ma trận live trên. Báo cáo kho mã trước đó ghi Streamable và Rumble OK theo mẫu; Snapchat/Zing MP3/CapCut NO_SOURCE, LinkedIn CONNECT, Flickr SERVER. Đây là kết quả cũ, không phải xác nhận hôm nay. Với từng nguồn, bước mở lại là lấy một URL chính chủ có quyền tải, đối chiếu API/export chính thức, rồi chỉ viết adapter khi có hợp đồng đầu ra kiểm được. Nếu chỉ có metadata hoặc link mở nguồn, báo đúng khả năng đó.

Không sửa mã nguồn trong đợt rà này; chỉ tạo tài liệu bàn giao. Server thử đã dừng; app và dữ liệu tải thật không bị đụng tới.
