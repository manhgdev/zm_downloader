# ZM Universal Downloader 0.3.0

Một giao diện duy nhất (`apps/web`, responsive từ ~320 px đến 4K) cho **web**, **desktop** và **mobile**. Dán liên kết vào **Tải xuống**, giữ **Auto** / **Tải tiêu chuẩn**: engine Rust thử tải trực tiếp trước; API key chỉ là tùy chọn.

![Tải xuống — Web](docs/previews/web-downloads.png)

*Cùng một UI cho web, app desktop (Tauri WebView) và mobile. Ảnh: chế độ Xem thử với hàng đợi mẫu (đang tải / tạm dừng / xong / lỗi / hàng đợi).*

## Tính năng chính

- **[Tải hàng loạt và tải kênh](docs/collections.md)** — nhập TXT/CSV, quét kênh và playlist, lọc, chọn tải, theo dõi, xuất Collections và tiện ích Browser Capture tùy chọn cho Chrome/Edge.

- **Một codebase UI** — sửa `apps/web` một lần là web + desktop + mobile cùng đổi
- **Tải xuống** — Auto / Native / HTTPS / Autolink; chất lượng hoặc chỉ Audio; dán văn bản, Markdown, HTML hoặc tên miền. Tách bằng khoảng trắng, xuống dòng, dấu phẩy hoặc `;`. App loại trùng và gửi từng lô tối đa 20 link.
- **Phân tích** — chọn từng mục hoặc tải tất cả. `POST /api/analyze` nhận `{"url":"https://example.org/video"}`, trả danh sách `items`. Auto ưu tiên bộ trích xuất riêng, sau đó thử file và trang web công khai. HTTP cổng 80 chỉ áp dụng khi nhập HTTP và HTTPS không kết nối được. Có hỗ trợ HLS và DASH tĩnh dùng tệp MP4 nguyên vẹn. Trang cần chạy JavaScript, đăng nhập hoặc DRM có thể không trả media.
- **Khám phá** — từ khóa trên nguồn công khai hoặc dán link bài đăng; meta (thời lượng, views, dung lượng ước tính, tags)
- **Thư viện** — danh sách + chi tiết; giữ sau khi mở lại qua `library.json`
- **Cài đặt / lưu trữ** — thư mục, chất lượng, số luồng, ngôn ngữ; cookie phiên chỉ trên app / `ZM_LOCAL=1`
- **Không cần** yt-dlp, Python hay FFmpeg cho pipeline chính

Chi tiết: [docs/ADR.md](docs/ADR.md) · Mục lục docs: [docs/README.md](docs/README.md) · Báo cáo nền tảng: [docs/reports/short-platforms.md](docs/reports/short-platforms.md)

## Previews

Ảnh từ UI hiện tại (Preview, tiếng Việt). Desktop = viewport rộng của cùng WebView mà app Tauri dùng. Toàn bộ file: [`docs/previews/`](docs/previews/).

### Web

![Khám phá — Web](docs/previews/web-discover.png)

*Khám phá — kết quả kèm meta và nút Xem / Theo dõi / Tải xuống*

![Thư viện — Web](docs/previews/web-library.png)

*Thư viện — danh sách + panel chi tiết*

![Cài đặt — Web](docs/previews/web-settings.png)

*Cài đặt / lưu trữ*

![Chọn nhiều — Web](docs/previews/web-downloads-select.png)

*Thanh thao tác khi chọn nhiều mục*

![Player — Web](docs/previews/web-player.png)

*Modal phát (layout; Preview không có file media thật)*

### Desktop

![Tải xuống — Desktop](docs/previews/desktop-downloads.png)

*Desktop (~1280×800) — cùng UI WebView*

![Khám phá — Desktop](docs/previews/desktop-discover.png)

![Thư viện — Desktop](docs/previews/desktop-library.png)

Còn: `desktop-settings.png`, `desktop-player.png`, `desktop-downloads-select.png`.

### Mobile (390×844)

![Tải xuống — Mobile](docs/previews/mobile-downloads.png)

*Mobile — nav dưới, layout xếp dọc*

![Khám phá — Mobile](docs/previews/mobile-discover.png)

![Thư viện — Mobile](docs/previews/mobile-library.png)

Còn: `mobile-settings.png`, `mobile-player.png`, `mobile-downloads-select.png`.

Chụp lại: `ZM_URL=http://127.0.0.1:8788 python3 scripts/capture_previews.py` (cần `zm-server` + Playwright + Chrome).

## Chạy

Cần Rust theo `rust-toolchain.toml` và `Cargo.lock`.

```sh
cargo run --locked --release -p zm-shell    # app desktop (WebView), Real
cargo run --locked --release -p zm-server   # web: http://127.0.0.1:8080 — bấm "Xem thử • Dùng bản thật"
```

Đóng gói: `./scripts/dist.sh` → `dist/macos/ZM Universal Downloader.app`, `dist/bin/zm-shell` (mặc định không DMG; thêm `--dmg` hoặc `WITH_DMG=1` nếu cần).

### Tải bộ cài

Mở [GitHub Releases](https://github.com/manhgdev/zm_downloader/releases/latest) và chọn bộ cài trong **Assets**. Mỗi bản có kèm `SHA256SUMS.txt`.

Để xuất bản phiên bản mới, cập nhật phiên bản ứng dụng, commit và push tag dạng `vX.Y.Z` khớp với `version` trong `apps/shell/tauri.conf.json`. CI chỉ tạo Release khi cả bốn gói đã build thành công. Push nhánh thông thường chỉ tạo Artifacts.

### Lấy bộ cài từ CI

Mở [Build apps](https://github.com/manhgdev/zm_downloader/actions/workflows/ci.yml), chọn lượt chạy của commit cần dùng và tải gói trong **Artifacts**. Mỗi lần push, pull request hoặc chạy thủ công đều tạo bốn job độc lập. Giải nén ZIP của GitHub trước khi dùng.

| Nền tảng | Gói | Lưu ý |
| --- | --- | --- |
| macOS | DMG Universal | Apple Silicon và Intel, ký ad hoc, chưa notarize |
| Windows | EXE cài đặt NSIS | x64, chưa ký Authenticode |
| Android | APK ARM64 | Bản release ký bằng khóa thử mới mỗi lượt. Không cài đè được bản dùng khóa khác. Gỡ app có thể xóa dữ liệu, hãy sao lưu trước. |
| iOS | IPA ARM64 | Dành cho iPhone, chưa ký. Cần ký với chứng chỉ và provisioning profile phù hợp cho `app.zmdownloader.shell` trước khi cài. |

Các lệnh đóng gói và kiểm tra nằm trong [ci.yml](.github/workflows/ci.yml). Android cần cấu hình [network_security_config.xml](apps/shell/network_security_config.xml) cho WebView truy cập máy chủ nội bộ ở `127.0.0.1`. CI áp dụng cấu hình sau khi tạo dự án Android. Thư mục `apps/shell/gen` do Tauri tạo, không đưa vào Git.

| Phần | Vai trò |
| --- | --- |
| `apps/web` | UI duy nhất + landing SEO `/landing/` |
| `apps/server` | axum: phục vụ web + `zm-engine` qua `/api` |
| `apps/shell` | Tauri 2: server loopback + WebView, vào Real |
| `crates/engine` | Mạng, HLS, extract, discover, tải |
| `crates/core` | Nhận diện nguồn, `Job`/`State` |

## Tải xuống (tóm tắt)

| Phương thức | Xử lý |
| --- | --- |
| Auto | Thử trực tiếp; một số lỗi có thể chuyển API khi đã có khóa |
| Native | Chỉ bộ tải tích hợp |
| HTTPS | File / HLS trực tiếp |
| Autolink | Nhà cung cấp đã cấu hình (cần khóa) |

Tối đa bốn tác vụ đồng thời (mặc định). Tệp app: `Downloads/ZM Universal Downloader`; web: máy chủ tạm rồi trình duyệt lưu. Chi tiết tốc độ song song, cookie, mã lỗi: [docs/ADR.md](docs/ADR.md).

## Khám phá & API

- **Khám phá:** từ khóa trên nguồn có search công khai; Facebook / Instagram / X / Douyin… **chỉ nhận link**.

| Nền tảng | Khám phá (từ khóa) | Tải từ link |
| --- | --- | --- |
| YouTube, Bilibili, Dailymotion, SoundCloud, Vimeo, Bandcamp, Bluesky, PeerTube, Mixcloud, Audius, Internet Archive, Wikimedia, NASA, TED, Huangguo | Có | Có |
| Twitch | Có (clip theo danh mục / kênh) | Có |
| Pinterest | Có (pin video) | Có |
| Tencent Video | Có | Clip miễn phí (VIP/DRM/vùng: báo lỗi rõ) |
| iQIYI, Youku | Có | Chưa (cần chữ ký JS) |
| TikTok | Cần khóa Autolink | Có |
| Douyin, Weibo, Kuaishou, Facebook, Instagram, Threads, X, Reddit, Telegram | Chỉ link | Có |
| Mango TV | Chỉ link | Nội dung miễn phí (VIP: báo `ACCESS`) |
| Xiaohongshu | Chỉ link | Cần link chia sẻ còn hạn (`xsec_token`) |
| Xigua Video | Chỉ link | Chưa (chống bot) |
| Hongguo | Có | Chỉ bản xem thử |

Chi tiết và lý do từng nền tảng: [docs/PLATFORMS.md](docs/PLATFORMS.md).
- **API & Proxy:** tab cấu hình nhà cung cấp, proxy, nhật ký yêu cầu. Khóa và proxy chỉ trong bộ nhớ phiên.

## Kiểm tra

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
ZM_URL=http://127.0.0.1:8080 python3 tests/web_server.py   # e2e, cần zm-server + Playwright + Chrome
python3 tests/web.py                                        # layout landing
```

Docker: `docker build -t zm . && docker run -p 8080:8080 -v zm-data:/data zm`. Giấy phép kèm theo: [docs/licenses/](docs/licenses/).
