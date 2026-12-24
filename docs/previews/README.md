# UI previews

Ảnh chụp giao diện dùng trong [README](../../README.md). Cùng một `apps/web` cho web, desktop (Tauri) và mobile.

| Prefix | Ý nghĩa |
| --- | --- |
| `web-*` | Viewport rộng (~1440×900), Preview |
| `desktop-*` | Viewport desktop (~1280×800), cùng UI WebView |
| `mobile-*` | 390×844 |

Chụp lại (cần `zm-server`, Playwright, Chrome):

```sh
ZM_BIND=127.0.0.1:8788 ./target/debug/zm-server &
ZM_URL=http://127.0.0.1:8788 python3 scripts/capture_previews.py
```
