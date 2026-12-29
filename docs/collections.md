# Tải hàng loạt và tải kênh

Trong chế độ Thực có kết nối engine, mở **Tải xuống**.

- **Tải hàng loạt** nhận danh sách dán, TXT hoặc CSV UTF-8 tối đa 8 MB. Đặt URL chứa dấu phẩy hoặc chấm phẩy trong ô CSV có dấu ngoặc kép. Chọn **Xem danh sách** để lọc, bỏ chọn hoặc xuất JSON.
- **Kênh / Playlist** nhận một URL công khai. Với YouTube, dùng trang kênh, tab Videos, Shorts, Streams hoặc playlist. Dán link kênh YouTube vào ô tải nhanh cũng mở trình quét. Để lấy playlist từ URL đang xem, hãy dùng mục Kênh / Playlist.
- Giới hạn mỗi lần quét từ 1 đến 1.000 mục. Trình trích xuất YouTube có giới hạn số trang, thời gian và số yêu cầu. Nếu yêu cầu trên 30 mục, giao diện hiện 30 mục đầu rồi quét tiếp. Có thể dừng hoặc tải ngay danh sách đã hiện. Kết quả không đảm bảo đủ lịch sử kênh.
- Chọn tất cả áp dụng cho toàn bộ kết quả sau lọc, gồm các trang chưa mở. Lọc ngày, thời lượng, lượt xem hoặc lượt thích chỉ xuất hiện nếu nguồn trả dữ liệu. Mục thiếu trường đang lọc sẽ bị ẩn. Chế độ Audio phụ thuộc nguồn.
- Hàng đợi nhận từng lô 20 URL. Khi hết hạn mức, những mục chưa thêm vẫn được chọn. Có thể thử lại sau. App lưu lần xem trước gần nhất trên thiết bị nếu URL không chứa tham số truy cập lạ. Trình duyệt có thể giới hạn dung lượng lưu hoặc tải nhiều tệp.
- **Tải lại các mục bị gián đoạn** khởi động lại từ đầu các tác vụ bị ngắt khi ứng dụng đóng. Khóa API và cấu hình proxy riêng của yêu cầu không được lưu trong thư viện.
- **Theo dõi** cho phép bật tự tải riêng từng kênh. Khi bật, lần quét thành công đầu tiên chỉ ghi nhận mốc. Khi danh sách thay đổi hoàn toàn và không còn mục làm mốc, ứng dụng thiết lập mốc mới. Tự đồng bộ hoạt động khi tab hoặc ứng dụng hiển thị. Dùng **Lịch sử** để chủ động quét nội dung cũ.

## Xuất trên thiết bị

Trong app, chọn **Giữ bản xuất riêng trong Collections** để tạo liên kết cứng trong thư mục tải, theo nền tảng và tên kênh. Có thể đặt tên bằng `{title}`, `{source}`, `{channel}`. Ứng dụng thêm ID để tránh trùng. Xóa bản ghi thư viện vẫn giữ bản xuất. Chỉnh nội dung qua một liên kết cũng thay đổi dữ liệu ở liên kết còn lại. Cần hệ thống tệp hỗ trợ hard link. Thư viện gốc vẫn dùng được nếu xuất thất bại.

Có thể yêu cầu JSON, ảnh bìa và bản SRT công khai đầu tiên trên Bilibili. Tệp phụ phụ thuộc dữ liệu từng nguồn. Bilibili hỗ trợ đọc các phần của link video BV/av và thử danh sách video công khai của space. Một số API có thể từ chối hoặc yêu cầu xác minh.

## Browser Capture cho Chrome / Edge trên máy tính

Các trang TikTok, Douyin, Instagram và Facebook có thể dựng danh sách bằng JavaScript. Khi quét trực tiếp, engine chỉ thấy liên kết bài đăng có trong HTML công khai, có thể không thấy bài nào.

1. Dùng một hồ sơ trình duyệt riêng. Mở trang quản lý tiện ích, bật chế độ nhà phát triển và chọn **Load unpacked** với thư mục [apps/capture](../apps/capture).
2. Mở trang công khai được phép tải, cuộn đến nội dung cần lấy rồi bấm biểu tượng tiện ích. Chọn bài đăng hiện có trên trang hoặc tài nguyên media đã tải. Với trang ảo hóa, nên thu từng đoạn.
3. Xem lại danh sách rồi sao chép hoặc lưu TXT và nhập vào **Tải hàng loạt**. Ưu tiên URL bài đăng. Link media có thể hết hạn hoặc chứa mã truy cập tạm thời. Không chia sẻ tệp danh sách này.
4. Tiện ích chỉ đọc tab đang mở khi được bấm, không thu cookie hay tiêu đề xác thực và không tự chuyển dữ liệu cho máy chủ. Khi chọn tải trên web, URL được gửi tới máy chủ ZM đã kết nối. Không hỗ trợ DRM hoặc URL blob.

## API

`POST /api/collections` nhận `{"url":"https://www.youtube.com/@GoogleDevelopers/videos","limit":100}`, dùng phiên và header X-ZM như Discover. Phản hồi có title, items và partial. Dừng bằng cách hủy yêu cầu. Không tự tạo job khi quét. Dùng `POST /api/jobs` cho các mục đã chọn. Trường export tùy chọn chỉ áp dụng ở local, gồm channel, template, metadata, thumbnail, subtitle.
