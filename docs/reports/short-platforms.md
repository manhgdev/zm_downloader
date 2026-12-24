# Kiểm thử 10 giây đầu trên 23 nền tảng ngày 16/12/2026

**15/23 mẫu tải và giải mã thành công.** Bấm tên nền tảng để mở trang đã thử. Kết quả chỉ áp dụng cho mẫu và thời điểm này. Một mẫu 10 giây chưa chứng minh tải được toàn bộ video dài.

Hàng đợi desktop Real, phương thức Auto, chất lượng Auto, hai tác vụ đồng thời. Không dùng khóa ZM hay cookie trình duyệt. Mỗi tác vụ có giới hạn 70 giây và 24 MiB dữ liệu media. Bộ kiểm thử lấy bảng thời gian và các dải byte MP4 cần thiết hoặc lấy các đoạn HLS chứa 10 giây đầu. Clip ngắn hơn giữ đến cuối. Tệp đã ghép được kiểm tra bằng ffprobe và giải mã toàn bộ bằng ffmpeg. Giới hạn thời lượng và hai công cụ kiểm tra chỉ dùng khi test.

Cột Đã đọc tính byte phần thân các phản hồi media, gồm chỉ mục và đoạn HLS cần thiết, không gồm trang HTML, API metadata, ảnh, danh sách phát hay chi phí giao thức. Thời gian tải tính từ lúc gửi link đến khi hàng đợi kết thúc.

**YouTube** đọc 3,001,427 trong tổng số 1,190,722,090 byte (0.25%) qua 9 yêu cầu cho 2 luồng.

**TikTok** đọc 2,801,312 trong tổng số 14,909,144 byte (18.79%) qua 7 yêu cầu cho 1 luồng.

**Hongguo** có [bản xem thử công khai riêng](https://hongguoduanju.com/video/public/v1__8v6gG0G4_L79FliDD9yJFZnWVc/360p.mp4) dài 9.98 s, h264 360×640 + aac. Đã đọc 894,164 byte và giải mã hết tệp 888,152 byte. Bản xem thử tải bằng HTTPS trực tiếp, không tính vào số bài gốc thành công.

Khám phá trả về **15/23 bài có nút tải**, trong đó 15 bài có ảnh. Thêm 3 bài chỉ hiện thông tin, trong đó 3 bài có ảnh. Đây là lượt kiểm tra riêng, nên phản hồi của một trang có thể khác lượt tải. Tải từ kết quả Dailymotion tạo tệp 528,645 byte.

| Nền tảng và URL | Tải | Độ dài | Tệp (byte) | Đã đọc (byte) | Tải (s) | Luồng hoặc nguyên nhân | Khám phá |
|---|---|---:|---:|---:|---:|---|---|
| [Bilibili](https://www.bilibili.com/video/BV1VRaN6XEbx/) | Đạt | 10.00 s | 731,889 | 732,411 | 1.15 | h264 480×852 + aac | Bài và ảnh |
| [Douyin](https://www.douyin.com/video/6963263655114722595) | Chưa đạt | — | 0 | 0 | 0.48 | Trang nguồn yêu cầu xác minh | Trang nguồn yêu cầu xác minh |
| [Kuaishou](https://v.kuaishou.com/Jv220ZUV) | Đạt | 8.48 s | 903,661 | 905,998 | 1.63 | h264 716×1600 + aac | Bài và ảnh |
| [Xiaohongshu](https://www.xiaohongshu.com/discovery/item/674051740000000007027a15) | Chưa đạt | — | 0 | 0 | 0.73 | Trang yêu cầu đăng nhập hoặc cấp quyền | Trang yêu cầu đăng nhập hoặc cấp quyền |
| [Weibo](https://m.weibo.cn/status/4189191225395228) | Chưa đạt | — | 0 | 0 | 1.30 | Trang yêu cầu đăng nhập hoặc cấp quyền | Trang yêu cầu đăng nhập hoặc cấp quyền |
| [Xigua Video](https://www.ixigua.com/7328312088789844506) | Chưa đạt | — | 0 | 0 | 0.64 | Trang phát không cung cấp luồng công khai đọc được | Trang nguồn yêu cầu xác minh |
| [Huangguo](https://huangguo.com/videos/sanliunanyoushengcun) | Đạt | 10.00 s | 1,669,192 | 3,354,512 | 6.36 | h264 720×1280 + aac | Bài và ảnh |
| [Hongguo](https://hongguoduanju.com/player/7715133848593386521) | Chưa đạt | — | 0 | 0 | 0.47 | Trang nguồn yêu cầu xác minh | Trang nguồn yêu cầu xác minh |
| [Youku](https://v.youku.com/v_show/id_XMjc5MTk2MDc2MA==.html) | Chưa đạt | — | 0 | 0 | 3.15 | Trang yêu cầu đăng nhập hoặc cấp quyền | Chỉ thông tin và ảnh |
| [iQIYI](https://www.iq.com/short/the-hidden-character-14wp1mtp1b0?lang=en_us) | Chưa đạt | — | 0 | 0 | 1.13 | Trang phát không cung cấp luồng công khai đọc được | Chỉ thông tin và ảnh |
| [YouTube](https://www.youtube.com/watch?v=ys_iaP5KNdg) | Đạt | 10.00 s | 2,965,720 | 3,001,427 | 1.79 | h264 1920×1080 + aac | Bài và ảnh |
| [TikTok](https://www.tiktok.com/@yeuphimzz/video/7237370304337628442) | Đạt | 10.00 s | 2,708,271 | 2,801,312 | 2.33 | h264 942×720 + aac | Bài và ảnh |
| [Facebook](https://www.facebook.com/100033620354545/videos/106560053808006/) | Đạt | 3.26 s | 521,314 | 522,317 | 0.91 | h264 720×1280 + aac | Bài và ảnh |
| [Instagram](https://www.instagram.com/reel/Dg776qosmbU/) | Đạt | 10.00 s | 4,620,314 | 4,621,772 | 1.63 | vp9 1080×1920 + aac | Bài và ảnh |
| [Threads](https://www.threads.com/@instagram/post/Dg784O2kuVE) | Đạt | 10.00 s | 2,762,733 | 2,774,272 | 1.70 | h264 720×1280 + aac | Bài và ảnh |
| [X / Twitter](https://x.com/historyinmemes/status/1790637656616943991) | Đạt | 10.00 s | 827,760 | 842,012 | 2.64 | h264 728×720 + aac | Bài và ảnh |
| [Vimeo](https://vimeo.com/460517297) | Chưa đạt | — | 0 | 0 | 0.47 | Máy chủ từ chối truy cập | Chỉ thông tin và ảnh |
| [Dailymotion](https://www.dailymotion.com/video/x82yrc4) | Đạt | 10.00 s | 2,598,600 | 2,712,840 | 7.70 | h264 408×720 + aac | Bài và ảnh |
| [Twitch](https://clips.twitch.tv/FaintLightGullWholeWheat) | Đạt | 10.00 s | 5,107,245 | 5,135,679 | 3.00 | h264 1920×1080 + aac | Bài và ảnh |
| [SoundCloud](https://soundcloud.com/csgoost/ct-10-seconds-until-round-ends) | Đạt | 10.00 s | 123,249 | 123,774 | 2.21 | aac | Bài và ảnh |
| [Pinterest](https://www.pinterest.com/pin/14073817580645581/) | Đạt | 10.00 s | 2,148,284 | 2,169,219 | 1.66 | h264 720×1280 + aac | Bài và ảnh |
| [Reddit](https://www.reddit.com/r/aww/comments/90bu6w/heat_index_was_110_degrees_so_we_offered_him_a/) | Đạt | 9.96 s | 2,360,232 | 3,002,736 | 2.30 | h264 432×768 + nguồn không tiếng | Bài và ảnh |
| [Telegram](https://t.me/AmitBhawaniOfficial/4892) | Đạt | 10.00 s | 316,651 | 328,776 | 4.15 | h264 360×640 + aac | Bài và ảnh |

## Kiểm tra chéo

- [Lượt chạy lại](short-platforms-repeat.md) đạt cùng 15/23 nguồn. Xigua lần đầu không cung cấp đường dẫn phát, lần sau yêu cầu xác minh. Dailymotion trả về hai mức chất lượng khác nhau. Cả hai tệp đều giải mã được.
- [Kiểm tra trình phát cục bộ](player.txt) dùng Chrome ngoại tuyến. Đã mở, bắt đầu phát và tạm dừng cả 15 mẫu cùng bản xem thử Hongguo. Bước giải mã toàn bộ chạy riêng bằng ffmpeg.
- [Kiểm tra API dự phòng](fallback.txt) dùng khóa thử và máy chủ giả lập trên máy. Với hai URL YouTube và TikTok trong bảng, Khám phá và hàng đợi gọi API **0 lần**. Mã SHA-256 của từng tệp 10 giây trùng với lượt không cấu hình khóa. Khi mô phỏng nguồn chưa hỗ trợ, bộ thử đếm đúng một POST cho mỗi quy trình. Một [lượt thử Autolink riêng](fallback.txt) với khóa hợp lệ đã tải và giải mã 10 giây đầu của bài TikTok trong bảng bằng một lần gọi API.
- [Khám phá theo từ khóa](search.txt) trả về 24 mục YouTube cho `Blender Open Movie`. Mở một playlist cho 17 video và không tự thêm tác vụ nào. TikTok trả về đúng bài khi dán URL, truy vấn `nature` không có dữ liệu ở lần kiểm tra công khai.
