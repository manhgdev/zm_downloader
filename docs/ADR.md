# ZM Universal Downloader 0.2.0

## Phạm vi

`apps/web` là giao diện duy nhất (HTML/CSS/JS, responsive) cho web, desktop và mobile; Preview và Real dựng cùng các trang, chỉ khác dữ liệu. `apps/server` (axum, vừa là binary vừa là thư viện) phục vụ `apps/web` và chạy `zm-engine` sau API JSON `/api`. `apps/shell` (Tauri 2) khởi chạy chính thư viện `zm-server` trên cổng loopback ngẫu nhiên rồi mở `apps/web` trong WebView hệ điều hành. `crates/engine` chứa mạng, HLS, trích xuất, khám phá và pipeline tải; `crates/core` chứa nhận diện nguồn theo tên miền, `Job`/`State` và kiểm tra URL. Phụ thuộc: `shell → server → engine, core`; `engine → core`. Tác vụ đang chạy nằm trong bộ nhớ; tác vụ đã xong được ghi vào `library.json` cạnh các tệp, nên còn nguyên sau khi khởi động lại và chỉ mất khi người dùng xóa (TTL là tùy chọn của nhà vận hành). Máy chủ tách quyền theo cookie phiên dài hạn, giới hạn theo IP và không lưu khóa API; trong app chỉ có một chủ sở hữu cố định. Landing SEO tĩnh nằm ở `apps/web/landing`.

## Đường đi của một URL

1. `apps/server/src/jobs.rs` lưu phương thức và chất lượng riêng cho từng tác vụ. Bộ điều phối giới hạn số tác vụ đang chạy. Preview chạy hoàn toàn trong trình duyệt, không tạo kết nối thật.
2. `crates/engine/src/transfer.rs` thử Native trong Auto. `native.rs` và `native/sites` đọc dữ liệu công khai bằng Rust và Telluride. URL HTTPS trực tiếp có đường xử lý riêng. Không chạy mã JavaScript lấy từ trang. Ở chế độ app/`ZM_LOCAL`, người dùng có thể nhập cookie phiên (Netscape hoặc header) qua `/api/cookies`; engine gắn chúng vào yêu cầu tải/trích xuất (`auth.rs`). Máy chủ công khai từ chối API này (`LOCAL_ONLY`).
3. `tracks.rs` và `hls.rs` (cùng trong `crates/engine`) xác minh luồng, đọc dải byte và ghép hình tiếng. Với HLS chỉ xử lý danh sách hữu hạn có cấu trúc được hỗ trợ. Dừng khi gặp luồng bảo vệ. File tạm ở cùng thư mục đích, xuất bản không ghi đè sau khi hoàn tất.
4. Khi đã cấu hình khóa và gặp lỗi thuộc `can_fallback`, Auto có thể gọi Autolink một lần cho nguồn đã nhận diện. Không tự thử lại POST. Các lỗi xác minh, quyền, DRM và ghi tệp được giữ nguyên. Native và HTTPS không gọi nhà cung cấp. Người dùng cũng có thể chọn Autolink trực tiếp.
5. Khám phá phân biệt từ khóa với liên kết. Một URL chỉ được gửi tới nguồn tương ứng và nhà cung cấp nếu có dự phòng phù hợp. Kết quả có thể là bài tải được, danh sách cần mở, hoặc thông tin công khai kèm lý do bị hạn chế. Kết quả API đã kiểm tra được giữ tối đa 180 giây để không tốn thêm một lần gọi ngay khi bấm tải.

### Khám phá: từ khóa so với chỉ link

| Loại | Nền tảng (ví dụ) | Cách dùng |
| --- | --- | --- |
| Tìm từ khóa công khai | YouTube/TikTok (có thể cần khóa Autolink), Bilibili, Dailymotion, SoundCloud, Vimeo, Twitch, Bandcamp, Bluesky, PeerTube, Mixcloud, Audius, Internet Archive, Wikimedia, NASA, Huangguo/Hongguo, Tencent Video, iQIYI, Youku, TED | Gõ từ khóa hoặc chọn **Tất cả nền tảng** — engine gọi JSON/HTML công khai giống trang web đích (`discovery/public.rs`, `discovery/more.rs`). |
| Chỉ link bài đăng (`DIRECT_LINK`) | Facebook, Instagram, Threads, X, Pinterest, Reddit, Telegram, Douyin, Kuaishou, Xiaohongshu, Weibo, Mango TV… | Không có API tìm kiếm công khai ổn định (đăng nhập, ký request hoặc chặn bot). Dán URL bài đăng/video; nguồn được nhận từ miền trong link. |
| Tạm lỗi tìm kiếm | — | `PUBLIC_SEARCH`: điểm cuối đổi hoặc chặn; `NO_MEDIA`: tìm được nhưng không có luồng phù hợp (ví dụ từ khóa ngoài catalog phim ngắn). |

Chế độ **Tất cả** chỉ fan-out tới nguồn có tìm từ khóa; không gọi mạng xã hội chỉ-link để tránh spam lỗi `DIRECT_LINK`. Giao diện ẩn `DIRECT_LINK` trong thanh “một số nguồn không có kết quả” và hiện gợi ý khi chọn nền tảng chỉ-link.

## Hàng đợi và ưu tiên

Tác vụ mới không bị từ chối vì máy chủ đang bận (đã bỏ `RATE_ACTIVE`); chỉ còn `DUP`, `RATE` (theo giờ), `DISK` và `QUEUE_FULL` (quá `ZM_PER_IP_QUEUE` tác vụ đang chờ của một IP, mặc định 50; app cục bộ gần như không giới hạn). `apps/server/src/jobs.rs` thay semaphore FIFO bằng bộ lập lịch: mỗi tác vụ chờ ở `Queued` cùng một kênh đánh thức; khi có chỗ (`ZM_MAX_RUNNING`), `dispatch` chọn tác vụ ưu tiên trước, rồi theo thứ tự thêm vào, và khi hòa thì ưu tiên khách đang chạy ít tác vụ hơn để không bị đói. Chỗ được trả lại bằng `Drop` của `Slot` nên hủy hoặc xóa tác vụ đang chờ không làm rò chỗ. `POST /api/jobs/{id}/prioritize` (và `/deprioritize`) chỉ hợp lệ với tác vụ còn chờ, nếu không trả `STATE`; JSON tác vụ có `priority` và `queuePos`. Cờ ưu tiên không được lưu vì tác vụ dở dang luôn quay lại là `INTERRUPTED`.

## Dữ liệu

`crates/engine/src/net.rs` kiểm tra HTTPS, địa chỉ công cộng và địa chỉ DNS dùng cho kết nối. Header xác thực thuộc riêng về máy chủ cấu hình. Cookie ẩn danh phục vụ các trang cần phiên chỉ tồn tại trong một lần trích xuất và được giới hạn theo máy chủ. Cookie người dùng (app) lưu trong `cookies.json` dưới `ZM_DATA_DIR`, không ghi log giá trị và không trả về qua API. Khi thoát, chỉ giữ tệp tải, cookie đã nhập, cấu hình đã lưu và nhật ký cục bộ. Nhật ký sự kiện dùng mã lỗi và mã tác vụ, xoay theo ngày, giữ tối đa bảy tệp.

## Kiểm chứng

Kiểm thử Rust chạy ngoại tuyến với dữ liệu cố định và HTTP loopback; module `crates/engine/src/sample.rs` chỉ được biên dịch cho kiểm thử. `tests/web_server.py` chạy end-to-end trên Chrome: so khung giao diện Preview với Real, tải thật, thư viện, khám phá 32 nguồn, API, proxy và bố cục 320–2560 px. `tests/web.py` kiểm tra bố cục landing.

## Một giao diện cho mọi nền tảng

Giao diện là mã duy nhất cần bảo trì; bản Iced (`crates/ui`, `apps/desktop`) và Slint (`apps/mobile`) cùng các crate chỉ phục vụ chúng đã bị gỡ để hết lệch. `apps/shell` chạy `zm-server` với `Config::local` (một người dùng, không giới hạn IP, tệp lưu trong Downloads không hết hạn) và `/api/health` trả `app: true`, dung lượng đĩa, hệ điều hành để giao diện tự vào chế độ Real. Chọn HTTP loopback thay cho IPC để web và app dùng chung đúng một lớp gọi `api()`. Đổi lại cổng loopback mở cho tiến trình khác trên máy, được che bằng cookie phiên và header `X-ZM`. Chưa có trong bản mới: cập nhật tự động, kéo thả tệp ra ngoài, bắt clipboard.
