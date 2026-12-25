"""Native bridge routing and drag selection checks, including an iPhone WebKit viewport."""
import json
import threading
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parents[1] / "apps/web"
class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass
server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=str(root)))
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{server.server_port}"
jobs = [{"id": i, "title": f"Clip {i}", "source": "YouTube", "url": f"https://example.org/{i}",
         "quality": "Auto", "route": "Native", "state": "done" if i < 3 else "running",
         "bytes": 10, "total": 10, "speed": 0, "createdAt": 1700000000,
         "file": {"name": f"clip{i}.mp4", "ext": "mp4", "size": 10} if i < 3 else None}
        for i in [1, 2, 3]]

def mock(route, os):
    path = route.request.url.split("/api/")[-1]
    if path == "health":
        data = {"ok": True, "app": True, "os": os, "reveal": os == "macos", "dir": "/Downloads/ZM", "version": "0.2.1", "limits": {}}
    elif path == "jobs":
        data = {"jobs": jobs}
    elif path == "discover":
        data = {"items": [{"title": "Public clip", "source": "TikTok", "url": "https://www.tiktok.com/@example/video/123"}], "next": None}
    else:
        data = {}
    route.fulfill(json=data)

try:
    with sync_playwright() as p:
        for name, browser_type, os, mobile in [
            ("desktop", p.chromium, "macos", False),
            ("iPhone WebKit", p.webkit, "ios", True),
        ]:
            browser = browser_type.launch(**({"channel": "chrome"} if not mobile else {}))
            context = browser.new_context(viewport={"width": 390 if mobile else 1280, "height": 844}, is_mobile=mobile, has_touch=mobile)
            context.add_init_script("""localStorage.setItem('zm.mode','real'); localStorage.setItem('zm.lang','en');
            window.nativeCalls=[];window.__TAURI__={core:{invoke:async(command,args)=>{window.nativeCalls.push({command,args});}}};""")
            page = context.new_page()
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.route("**/api/**", lambda route: mock(route, os))
            page.goto(base + "/#downloads")
            page.wait_for_selector('[data-drag-job="1"]')
            assert page.locator('[data-drag-job="3"]').count() == 0
            if not mobile:
                page.locator('[data-drag-job="1"]').evaluate("""el=>el.dispatchEvent(new DragEvent('dragstart',{bubbles:true,cancelable:true,dataTransfer:new DataTransfer()}))""")
                page.wait_for_function("nativeCalls.some(x=>x.command==='native_drag')")
                assert page.evaluate("nativeCalls.at(-1).args.ids") == [1]
                page.locator('[data-drag-job="1"] [data-act="selrow"]').click()
                page.locator('[data-drag-job="2"] [data-act="selrow"]').click()
                page.locator('[data-drag-job="2"]').evaluate("""el=>el.dispatchEvent(new DragEvent('dragstart',{bubbles:true,cancelable:true,dataTransfer:new DataTransfer()}))""")
                assert sorted(page.evaluate("nativeCalls.at(-1).args.ids")) == [1, 2]
            page.goto(base + "/#discover")
            page.fill("#dq", "public clip")
            page.press("#dq", "Enter")
            page.wait_for_selector('a.watch')
            page.locator('a.watch').first.click()
            page.wait_for_function("nativeCalls.some(x=>x.command==='open_external')")
            assert page.evaluate("nativeCalls.at(-1).args.url") == "https://www.tiktok.com/@example/video/123"
            # Other platforms use the same handler, preserving the original URL.
            for url in ["https://www.youtube.com/watch?v=example", "https://vimeo.com/1"]:
                page.evaluate("""url=>{const a=document.createElement('a');a.href=url;a.target='_blank';a.textContent='External';document.body.appendChild(a);a.click();a.remove();}""", url)
                assert page.evaluate("nativeCalls.at(-1).args.url") == url
            assert not errors, errors
            print(name, "PASS")
            browser.close()
finally:
    server.shutdown()
