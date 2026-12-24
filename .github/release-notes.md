Tải bộ cài trong mục **Assets** bên dưới.

- **macOS** · DMG Universal cho Intel và Apple Silicon. App ký ad hoc, chưa được Apple notarize.
- **Windows** · EXE cài đặt x64, chưa ký Authenticode.
- **Android** · APK ARM64 ký bằng khóa thử riêng cho từng lượt build. Nếu cần gỡ bản cũ để cài, hãy sao lưu dữ liệu trước.
- **iOS** · IPA ARM64 chưa ký. Cần ký với chứng chỉ và provisioning profile phù hợp cho `app.zmdownloader.shell` trước khi cài lên iPhone.

Dùng `SHA256SUMS.txt` để kiểm tra tệp sau khi tải.
