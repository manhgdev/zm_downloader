"""End-to-end check of the web app in Real mode against a running zm-server.

    cargo run -p zm-server &            # serves apps/web and /api on 127.0.0.1:8080
    ZM_URL=http://127.0.0.1:8080 python3 tests/web_server.py

Needs Playwright, Chrome and internet access (downloads a small public file). The playback check also starts
its own zm-server (ZM_BIN, default target/debug/zm-server) on a free port with a temporary ZM_DATA_DIR that is
seeded with finished downloads; it needs ffmpeg for the video file (skipped without). ZM_SHOTS=<dir> keeps
screenshots of the player.
"""
import json
import os
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request
import uuid
import wave
from pathlib import Path
from playwright.sync_api import sync_playwright

BASE = os.environ.get("ZM_URL", "http://127.0.0.1:8080")
FILE = "https://interactive-examples.mdn.mozilla.net/media/cc0-videos/flower.mp4"
ROOT = Path(__file__).resolve().parent.parent
SHOTS = os.environ.get("ZM_SHOTS")
COVER = "data:image/svg+xml;utf8," + "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'><rect width='10' height='10' fill='%23f7b7cb'/><circle cx='5' cy='5' r='3' fill='%23231d21'/></svg>"


def seeded_server(tmp, sid, local=False):
    """Starts a zm-server whose data dir already holds finished downloads of `sid`: a wav, an mp4 and a broken mp4.
    `local` runs it as the app (ZM_LOCAL=1: one shared library owned by "local"); no file manager is ever launched."""
    sid = "local" if local else sid
    data = Path(tmp) / "data"
    jobs = []

    def add(n, name, quality, source, title, make):
        folder = data / str(n) / "1"
        folder.mkdir(parents=True)
        path = folder / name
        make(path)
        jobs.append({
            "state": "done", "id": n, "owner": sid, "ip": "127.0.0.1", "url": f"https://example.com/{n}", "title": title,
            "quality": quality, "route": "Direct", "source": source, "file": str(path), "size": path.stat().st_size,
            "thumb": COVER if n == 1 else None, "created": int(time.time()), "finished": int(time.time()),
        })

    def wav(path):
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(8000)
            w.writeframes(b"\x00\x10" * 8000 * 8)  # 8 s

    def mp4(path):
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc=duration=3:size=320x180:rate=15", "-f", "lavfi",
                        "-i", "sine=duration=3", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-movflags", "+faststart", str(path)], check=True)

    add(1, "ZM-song-Audio-0123456789.wav", "1080p", "SoundCloud", "Đi Nửa Đời Này (Remix)", wav)  # a stale 1080p must not show on audio
    add(3, "ZM-broken-1080p-0123456789.mp4", "1080p", "YouTube", "Broken clip", lambda p: p.write_bytes(b"not a video" * 50))
    if shutil.which("ffmpeg"):
        add(2, "ZM-clip-1080p-0123456789.mp4", "1080p", "YouTube", "Sample clip", mp4)
    (data / "library.json").write_text(json.dumps(jobs))
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    env = dict(os.environ, ZM_BIND=f"127.0.0.1:{port}", ZM_DATA_DIR=str(data), ZM_WEB_DIR=str(ROOT / "apps" / "web"), ZM_REVEAL_DRY_RUN="1")
    env.pop("ZM_LOCAL", None)
    if local:
        env["ZM_LOCAL"] = "1"
    proc = subprocess.Popen([os.environ.get("ZM_BIN", str(ROOT / "target" / "debug" / "zm-server"))], env=env, cwd=ROOT,
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(100):
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{port}/api/health", timeout=1)
            break
        except OSError:
            time.sleep(0.1)
    else:
        proc.kill()
        raise SystemExit("seeded zm-server did not start")
    return proc, f"http://127.0.0.1:{port}", bool(shutil.which("ffmpeg"))


def check_app(browser):
    """App build (server in local mode): "Show in folder" replaces "Save file" everywhere; nothing is really launched."""
    tmp = tempfile.mkdtemp(prefix="zm-e2e-app-")
    proc, url, has_video = seeded_server(tmp, "", local=True)
    try:
        for label, size in [("desktop", {"width": 1280, "height": 800}), ("mobile", {"width": 390, "height": 760})]:
            ctx = browser.new_context(locale="en-US", viewport=size, is_mobile=label == "mobile")
            ctx.add_init_script("localStorage.setItem('zm.mode', 'real')")
            pg = ctx.new_page()
            errs = []
            pg.on("pageerror", lambda e: errs.append(str(e)))
            toast = lambda: pg.locator(".toast")
            pg.goto(url + "/#downloads")
            pg.locator(".table-row").first.wait_for(timeout=8000)
            h = pg.evaluate("fetch('/api/health').then((r) => r.json())")
            assert h["app"] is True and h["reveal"] is True and h["dir"], h

            row = pg.locator(".table-row", has_text="Đi Nửa Đời Này")
            btn = row.locator('[data-act="toggle"]')
            assert btn.get_attribute("title") == "Show in folder", btn.get_attribute("title")
            assert "Save file" not in pg.locator(".page-stack").inner_text() and pg.locator('[title="Save file"]').count() == 0
            btn.click()
            toast().filter(has_text="Opened the folder").wait_for(timeout=5000)
            assert "ok" in toast().get_attribute("class")

            # a file the viewer cannot decode: the player offers the folder and the default player, not a download
            pg.locator(".table-row", has_text="Broken clip").locator(".row-act-btn.play").click()
            pg.locator(".player-msg").wait_for(state="visible", timeout=5000)
            assert pg.locator('.player a[data-pl="save"]').count() == 0
            assert pg.locator('.player [data-pl="open"]').is_visible()
            pg.locator('.player [data-pl="reveal"]').click()
            toast().filter(has_text="Opened the folder").wait_for(timeout=5000)
            pg.locator('.player [data-pl="open"]').click()
            toast().filter(has_text="Opened the file").wait_for(timeout=5000)
            pg.keyboard.press("Escape")

            # library detail panel
            pg.goto(url + "/#library")
            pg.locator('[data-act="lsel"]').first.wait_for(timeout=5000)
            pg.locator('[data-act="lsel"]', has_text="Broken clip").click()
            lib = pg.locator('[data-act="libsave"]')
            assert lib.inner_text().strip() == "Show in folder", lib.inner_text()
            lib.click()
            toast().filter(has_text="Opened the folder").wait_for(timeout=5000)

            # settings: the whole download folder + local-only cookie import section
            pg.goto(url + "/#settings")
            pg.locator('[data-act="revealdir"]').click()
            toast().filter(has_text="Opened the folder").wait_for(timeout=5000)
            assert pg.locator("#cookieSettings").count() == 1, "Accounts / Cookies missing in app mode"
            assert "Accounts / Cookies" in pg.locator("#cookieSettings").inner_text() or "Tài khoản / Cookies" in pg.locator("#cookieSettings").inner_text()
            pg.fill("#cookieDomain", "youtube.com")
            pg.fill("#cookieText", "SID=e2e-test; HSID=e2e-test")
            # ensure Cookie-header mode (default)
            if pg.locator('[data-act="cookiehdr"]').get_attribute("aria-pressed") != "true":
                pg.locator('[data-act="cookiehdr"]').click()
            pg.locator('[data-act="cookieadd"]').click()
            toast().filter(has_text="Cookies saved").wait_for(timeout=5000)
            assert "youtube.com" in pg.locator("#cookieSettings").inner_text()
            r = pg.evaluate("fetch('/api/cookies').then(async (r) => [r.status, await r.json()])")
            assert r[0] == 200 and r[1]["items"][0]["domain"] == "youtube.com" and "SID" not in str(r[1]), r

            # failures are explained (an unknown job, a missing CSRF header), never silent
            r = pg.evaluate("fetch('/api/jobs/99/reveal', { method: 'POST', headers: { 'X-ZM': '1' } }).then(async (r) => [r.status, (await r.json()).code])")
            assert r == [404, "NOT_FOUND"], r
            r = pg.evaluate("fetch('/api/jobs/1/reveal', { method: 'POST' }).then(async (r) => [r.status, (await r.json()).code])")
            assert r == [403, "CSRF"], r
            assert not errs, errs
            ctx.close()
        print("app (show in folder) PASS")
    finally:
        proc.terminate()
        proc.wait(timeout=10)
        shutil.rmtree(tmp, ignore_errors=True)


def check_player(browser):
    tmp = tempfile.mkdtemp(prefix="zm-e2e-")
    sid = str(uuid.uuid4())
    proc, url, has_video = seeded_server(tmp, sid)
    try:
        for label, size in [("desktop", {"width": 1280, "height": 800}), ("mobile", {"width": 390, "height": 760})]:
            ctx = browser.new_context(locale="en-US", viewport=size, is_mobile=label == "mobile")
            ctx.add_cookies([{"name": "zm_sid", "value": sid, "url": url}])
            ctx.add_init_script("localStorage.setItem('zm.mode', 'real')")
            pg = ctx.new_page()
            errs = []
            pg.on("pageerror", lambda e: errs.append(str(e)))
            pg.goto(url + "/#downloads")
            pg.locator(".table-row").first.wait_for(timeout=8000)
            assert pg.locator(".table-row").count() == (3 if has_video else 2)

            if SHOTS:
                os.makedirs(SHOTS, exist_ok=True)
                pg.screenshot(path=f"{SHOTS}/downloads-{label}.png")

            # audio: label has no resolution, the green Play button and the thumbnail both open the player
            row = pg.locator(".table-row", has_text="Đi Nửa Đời Này")
            row_text = row.inner_text()
            if label == "desktop":
                assert "WAV • Audio" in row_text and "1080p" not in row_text, row_text
            play = row.locator('.row-act-btn.play')
            assert play.is_visible(), "Play button missing on a finished download"
            assert row.locator('button.thumb-play[data-act="play"]').count() == 1
            assert row.locator('button.thumb-play img').count() == 1, "real thumbnail not shown in the row"
            play.click()
            audio = pg.locator(".player audio")
            audio.wait_for(timeout=5000)
            assert "Đi Nửa Đời Này" in pg.locator(".player h2").inner_text()
            assert pg.locator(".player-cover img").count() == 1
            pg.wait_for_function("(() => { const a = document.querySelector('.player audio'); return a && a.readyState >= 2 && a.duration > 2; })()", timeout=8000)
            pg.wait_for_function("document.querySelector('.player audio').currentTime > 0.1", timeout=8000)
            assert not pg.evaluate("document.querySelector('.player audio').paused"), "audio did not start"
            pg.evaluate("document.querySelector('.player audio').currentTime = 2")  # seeking needs Range
            pg.wait_for_function("(() => { const a = document.querySelector('.player audio'); return !a.seeking && a.currentTime >= 2; })()", timeout=8000)
            r = pg.evaluate("fetch('/api/jobs/1/file?inline=1', { headers: { Range: 'bytes=100-199' } }).then(async (r) => [r.status, r.headers.get('content-range'), (await r.arrayBuffer()).byteLength, r.headers.get('content-type'), r.headers.get('content-disposition')])")
            assert r[:4] == [206, "bytes 100-199/128044", 100, "audio/wav"] and r[4].startswith("inline"), r
            pg.wait_for_timeout(1200)  # list refreshes (1 s) must not interrupt playback
            assert not pg.evaluate("document.querySelector('.player audio').paused")
            if SHOTS:
                os.makedirs(SHOTS, exist_ok=True)
                pg.screenshot(path=f"{SHOTS}/player-audio-{label}.png")
            pg.keyboard.press("Escape")
            assert pg.locator(".player-backdrop").count() == 0, "Esc must close the player"
            row.locator('button.thumb-play').click()  # the thumbnail opens it too
            pg.locator(".player audio").wait_for(timeout=5000)
            pg.locator('.player [data-pl="close"]').first.click()
            assert pg.locator(".player-backdrop").count() == 0

            # the save button still downloads (attachment) and is not the player
            assert row.locator('[data-act="toggle"]').count() == 1
            # the web build keeps "Save file"; opening folders on the server is refused
            assert row.locator('[data-act="toggle"]').get_attribute("title") == "Save file"
            assert pg.locator('[data-act="revealdir"]').count() == 0
            assert pg.evaluate("fetch('/api/health').then((r) => r.json()).then((h) => [h.app, h.reveal, h.cookies, h.dir])") == [False, False, False, None]
            r = pg.evaluate("fetch('/api/jobs/1/reveal', { method: 'POST', headers: { 'X-ZM': '1' } }).then(async (r) => [r.status, (await r.json()).code])")
            assert r == [403, "LOCAL_ONLY"], r
            r = pg.evaluate("fetch('/api/cookies').then(async (r) => [r.status, (await r.json()).code])")
            assert r == [403, "LOCAL_ONLY"], r

            if has_video:
                pg.locator(".table-row", has_text="Sample clip").locator('.row-act-btn.play').click()
                pg.locator(".player video").wait_for(timeout=5000)
                pg.wait_for_function("(() => { const v = document.querySelector('.player video'); return v && v.readyState >= 2 && v.videoWidth === 320 && v.duration > 2; })()", timeout=8000)
                if SHOTS:
                    pg.wait_for_timeout(300)
                    pg.screenshot(path=f"{SHOTS}/player-video-{label}.png")
                assert pg.locator(".player-msg").is_hidden()
                pg.keyboard.press("Escape")
                assert pg.locator(".player-backdrop").count() == 0

            # a file the browser cannot decode: clear message and the save button, no crash
            pg.locator(".table-row", has_text="Broken clip").locator('.row-act-btn.play').click()
            pg.locator(".player-msg").wait_for(state="visible", timeout=5000)
            assert "cannot play" in pg.locator(".player-msg").inner_text()
            assert pg.locator('.player a[data-pl="save"]').is_visible()
            if SHOTS and label == "desktop":
                pg.screenshot(path=f"{SHOTS}/player-error-{label}.png")
            pg.keyboard.press("Escape")

            # library: the detail panel has the green Play button and the row thumbnail opens the player
            pg.goto(url + "/#library")
            pg.locator('[data-act="lsel"]').first.wait_for(timeout=5000)
            pg.locator('[data-act="lsel"]', has_text="Sample clip" if has_video else "Broken clip").click()
            assert pg.locator('.btn-primary[data-act="libplay"]').is_visible()
            pg.locator('.btn-primary[data-act="libplay"]').click()
            pg.locator(".player").wait_for(timeout=5000)
            pg.keyboard.press("Escape")
            pg.locator("[data-act=lsel] button.thumb-play").first.click()
            pg.locator(".player").wait_for(timeout=5000)
            pg.keyboard.press("Escape")
            assert pg.locator(".player-backdrop").count() == 0
            if label == "desktop":
                pg.goto(url + "/#settings")
                pg.locator("h1.page-title").wait_for(timeout=5000)
                assert pg.locator("#cookieSettings").count() == 0, "cookie import must stay app-only"
            assert not errs, errs
            ctx.close()
        print("player PASS" + ("" if has_video else " (video skipped: no ffmpeg)"))
    finally:
        proc.terminate()
        proc.wait(timeout=10)
        shutil.rmtree(tmp, ignore_errors=True)

def mock_item(n, prefix="Mock Video"):
    return {"source": "Wikimedia", "title": f"{prefix} {n}", "author": "Tester", "url": f"https://example.com/watch/{prefix.replace(' ', '-')}-{n}",
            "thumb": None, "duration": 60 + n, "views": 1000 + n, "likes": None, "size": None, "date": "2024-01-01T00:00:00Z", "license": "CC0", "restricted": None}


def check_infinite_discover(browser):
    """Discover pages itself: scrolling to the end asks for the next page (mocked /api/discover), appends without duplicates,
    shows a spinner, an inline retry and an end marker, ignores a stale answer, keeps scroll and cache."""
    for label, size in [("desktop", {"width": 1280, "height": 800}), ("mobile", {"width": 390, "height": 760})]:
        ctx = browser.new_context(locale="en-US", viewport=size, is_mobile=label == "mobile")
        ctx.add_init_script("localStorage.setItem('zm.mode', 'real')")
        pg = ctx.new_page()
        errs, calls, state = [], [], {"flaky": 0, "hold": False, "held": []}
        pg.on("pageerror", lambda e: errs.append(str(e)))

        def handler(route):
            body = json.loads(route.request.post_data)
            calls.append(body)
            q, off = body["q"], body["offset"]
            if q == "fresh":
                route.fulfill(json={"items": [mock_item(n, "Fresh") for n in range(3)], "next": None, "errors": []})
            elif q == "mix":  # All: the server answers with one cursor per source that has more
                if body.get("cursors") is None:
                    route.fulfill(json={"items": [mock_item(n, "Mix") for n in range(20)], "next": 1, "cursors": {"Wikimedia": 20, "NASA": 20}, "errors": []})
                else:
                    route.fulfill(json={"items": [mock_item(n, "Mix") for n in range(15, 40)], "next": None, "cursors": {}, "errors": []})  # 15..19 repeat
            elif q == "flaky" and off == 20 and state["flaky"] == 0:
                state["flaky"] = 1
                route.fulfill(status=429, json={"code": "RATE"})
            else:
                nxt = off + 20 if off < 40 else None
                items = [mock_item(n, "Mock") for n in range(off, off + 20)]
                if off:
                    items.insert(0, mock_item(off - 1, "Mock"))  # the last item of the previous page comes back: must not be listed twice
                if state["hold"] and off:  # kept until the test lets it go, so the spinner can be seen
                    state["held"].append((route, {"items": items, "next": nxt, "errors": []}))
                    return
                route.fulfill(json={"items": items, "next": nxt, "errors": []})

        pg.route("**/api/discover", handler)

        def release():
            held, state["held"], state["hold"] = state["held"], [], False
            for r, payload in held:
                r.fulfill(json=payload)
        scroll_end = lambda: pg.evaluate("(() => { const m = document.getElementById('main'); m.scrollTop = m.scrollHeight; return m.scrollTop; })()")
        count = lambda: pg.locator('[data-act="dl"]').count()
        search = lambda q, plat: (pg.select_option("#dPlat", plat), pg.fill("#dq", q), pg.press("#dq", "Enter"))
        pg.goto(BASE + "/#discover")
        pg.wait_for_function("(document.querySelector('.footer-item b') || {}).textContent?.startsWith('ZM engine')", timeout=8000)
        search("pages", "Wikimedia")
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 20", timeout=8000)
        assert pg.locator("#moreSentinel").count() == 1 and pg.locator('[data-act="dmore"]').count() == 0, "no manual button when IntersectionObserver exists"
        assert pg.locator(".inf-end").count() == 0
        # scrolling to the bottom loads the next page by itself (spinner while it runs)
        state["hold"] = True
        top = scroll_end()
        pg.locator(".inf-spin").wait_for(timeout=3000)
        assert count() == 20 and pg.locator("#moreSentinel").count() == 0
        if SHOTS:
            os.makedirs(SHOTS, exist_ok=True)
            pg.screenshot(path=f"{SHOTS}/discover-infinite-{label}.png")
        release()
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 40", timeout=8000)  # 20 + 20, the repeated item dropped
        assert pg.evaluate("document.getElementById('main').scrollTop") >= top - 2, ("the list jumped back to the top", top, pg.evaluate("document.getElementById('main').scrollTop"))
        scroll_end()
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 60", timeout=8000)
        if SHOTS:
            pg.screenshot(path=f"{SHOTS}/discover-infinite-end-{label}.png")
        urls = pg.evaluate("[...document.querySelectorAll('.table-row a.watch')].map((a) => a.href)")
        assert len(urls) == len(set(urls)) == 60, "duplicates in the list"
        pg.locator(".inf-end").wait_for(timeout=3000)
        assert pg.locator("#moreSentinel").count() == 0 and pg.locator(".inf-spin").count() == 0
        assert [c["offset"] for c in calls if c["q"] == "pages"] == [0, 20, 40], calls
        # the cache keeps the appended items and the end; scroll position comes back after a reload
        top = scroll_end()
        pg.wait_for_timeout(700)
        saved = pg.evaluate("JSON.parse(localStorage.getItem('zm.discover.v1'))")
        assert len(saved["res"]["items"]) == 60 and saved["res"]["done"] is True and saved["scroll"] > 500, (len(saved["res"]["items"]), saved["scroll"])
        pg.reload()
        pg.wait_for_function("(document.querySelector('.footer-item b') || {}).textContent?.startsWith('ZM engine')", timeout=8000)
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 60", timeout=5000)
        pg.locator(".inf-end").wait_for(timeout=3000)
        assert abs(pg.evaluate("document.getElementById('main').scrollTop") - top) < 80, ("scroll not restored", top, pg.evaluate("document.getElementById('main').scrollTop"))
        assert [c["q"] for c in calls].count("pages") == 3, "a reload must not search again"

        # a failed page shows an inline retry, keeps the list, and Retry continues from the same place
        search("flaky", "Wikimedia")
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 20", timeout=8000)
        scroll_end()
        pg.locator(".inf-row.err").wait_for(timeout=5000)
        assert count() == 20 and pg.locator(".inf-row.err [data-act=dmore]").count() == 1 and pg.locator("#moreSentinel").count() == 0
        pg.locator(".inf-row.err [data-act=dmore]").click()
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 40", timeout=8000)
        assert [c["offset"] for c in calls if c["q"] == "flaky"] == [0, 20, 20], calls

        # an answer for an old search never lands in a newer one
        search("slow", "Wikimedia")
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 20", timeout=8000)
        state["hold"] = True
        scroll_end()
        pg.locator(".inf-spin").wait_for(timeout=3000)
        search("fresh", "Wikimedia")
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 3", timeout=8000)
        release()  # the old page arrives now, after the new search
        pg.wait_for_timeout(800)
        assert count() == 3 and all("Fresh" in x for x in pg.evaluate("[...document.querySelectorAll('.table-row .d-actions')].map((e) => e.closest('.table-row').textContent)")), "stale page leaked"
        assert pg.locator(".inf-end").count() == 1

        # All platforms: the next page goes to the sources that reported more (cursors), then ends
        search("mix", "all")
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 20", timeout=8000)
        scroll_end()
        pg.wait_for_function("document.querySelectorAll('[data-act=dl]').length === 40", timeout=8000)
        nxt = [c for c in calls if c["q"] == "mix"][1]
        assert nxt["source"] == "All" and nxt["cursors"] == {"Wikimedia": 20, "NASA": 20}, nxt
        pg.locator(".inf-end").wait_for(timeout=3000)
        assert not errs, errs
        ctx.close()
        print(f"infinite discover ({label}) PASS")


def chunk_server(tmp, sid, n):
    """A zm-server whose library holds `n` finished downloads of `sid` (tiny files), to check list windowing."""
    data = Path(tmp) / "data"
    jobs = []
    for i in range(1, n + 1):
        folder = data / str(i) / "1"
        folder.mkdir(parents=True)
        path = folder / f"ZM-clip{i}-1080p-0123456789.mp4"
        path.write_bytes(b"x" * 100)
        jobs.append({"state": "done", "id": i, "owner": sid, "ip": "127.0.0.1", "url": f"https://example.com/{i}", "title": f"Chunk clip {i:03d}",
                     "quality": "1080p", "route": "Direct", "source": "YouTube", "file": str(path), "size": 100, "thumb": None,
                     "created": int(time.time()) + i, "finished": int(time.time()) + i})
    (data / "library.json").write_text(json.dumps(jobs))
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    env = dict(os.environ, ZM_BIND=f"127.0.0.1:{port}", ZM_DATA_DIR=str(data), ZM_WEB_DIR=str(ROOT / "apps" / "web"), ZM_REVEAL_DRY_RUN="1")
    env.pop("ZM_LOCAL", None)
    proc = subprocess.Popen([os.environ.get("ZM_BIN", str(ROOT / "target" / "debug" / "zm-server"))], env=env, cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(100):
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{port}/api/health", timeout=1)
            return proc, f"http://127.0.0.1:{port}"
        except OSError:
            time.sleep(0.1)
    proc.kill()
    raise SystemExit("chunk zm-server did not start")


def check_chunked_lists(browser):
    """Downloads and Library draw 30 rows at a time once there are more than 50; the 1 s refresh keeps the chunk and the scroll."""
    for label, size in [("desktop", {"width": 1280, "height": 800}), ("mobile", {"width": 390, "height": 760})]:
        tmp = tempfile.mkdtemp(prefix="zm-e2e-chunk-")
        sid = str(uuid.uuid4())
        proc, url = chunk_server(tmp, sid, 75)  # a fresh library per viewport: the test removes one record
        try:
            ctx = browser.new_context(locale="en-US", viewport=size, is_mobile=label == "mobile")
            ctx.add_cookies([{"name": "zm_sid", "value": sid, "url": url}])
            ctx.add_init_script("localStorage.setItem('zm.mode', 'real')")
            pg = ctx.new_page()
            errs = []
            pg.on("pageerror", lambda e: errs.append(str(e)))
            rows = lambda: pg.locator(".card.pad-0 .table-row").count()
            scroll_end = lambda: pg.evaluate("(() => { const m = document.getElementById('main'); m.scrollTop = m.scrollHeight; return m.scrollTop; })()")
            pg.goto(url + "/#downloads")
            pg.locator(".table-row").first.wait_for(timeout=8000)
            assert rows() == 30, rows()
            assert "75" in pg.locator(".filter-tab.active").inner_text(), ("the tab count is the real total, not the drawn rows", pg.locator(".filter-tab.active").inner_text())
            top = scroll_end()
            pg.wait_for_function("document.querySelectorAll('.card.pad-0 .table-row').length === 60", timeout=5000)
            pg.wait_for_timeout(2500)  # two refreshes: chunk count and scroll stay
            assert rows() == 60 and pg.evaluate("document.getElementById('main').scrollTop") >= top - 2, (rows(), top)
            scroll_end()
            pg.wait_for_function("document.querySelectorAll('.card.pad-0 .table-row').length === 75", timeout=5000)
            pg.locator(".inf-end").wait_for(timeout=3000)
            assert pg.locator("#moreSentinel").count() == 0
            # row numbers run 1..N across the chunks, and the number column lines up with its header
            nums = pg.eval_on_selector_all(".card.pad-0 .table-row .row-no", "(els) => els.map((e) => e.textContent.trim())")
            assert nums == [str(i) for i in range(1, 76)], nums[:3] + nums[-3:]
            if label == "desktop":
                xs = pg.evaluate("""[...document.querySelectorAll('.card.pad-0 .dl-grid')].slice(0, 40).map((r) => {
                    const a = r.querySelector('.row-no').getBoundingClientRect(), c = r.querySelector('.dl-progress').getBoundingClientRect(); return [Math.round(a.left), Math.round(a.width), Math.round(c.left)]; })""")
                assert len({tuple(x) for x in xs}) == 1, ("header and rows misaligned", set(map(tuple, xs)))
            if SHOTS:
                pg.evaluate("document.getElementById('main').scrollTop = 0")
                pg.screenshot(path=f"{SHOTS}/downloads-rowno-{label}.png")
            # a row action still works inside a later chunk (remove record)
            last = pg.locator(".card.pad-0 .table-row").last
            assert "Chunk clip" in last.inner_text()
            last.locator('[data-act="remove"]').click()
            pg.wait_for_function("document.querySelectorAll('.card.pad-0 .table-row').length === 74", timeout=5000)
            assert "74" in pg.locator(".filter-tab.active").inner_text()
            # filters: another tab starts again from the first chunk and counts stay correct
            pg.locator('[data-act="filter"][data-i="4"]').click()  # Errors
            assert "0" in pg.locator(".filter-tab.active").inner_text() and pg.locator(".card.pad-0 .table-row").count() == 0
            pg.locator('[data-act="filter"][data-i="3"]').click()  # Done
            assert rows() == 30, rows()
            if SHOTS:
                os.makedirs(SHOTS, exist_ok=True)
                pg.screenshot(path=f"{SHOTS}/downloads-chunk-{label}.png")

            # library
            pg.goto(url + "/#library")
            pg.locator('[data-act="lsel"]').first.wait_for(timeout=5000)
            lrows = lambda: pg.locator('[data-act="lsel"]').count()
            assert lrows() == 30, lrows()
            scroll_end()
            pg.wait_for_function("document.querySelectorAll('[data-act=lsel]').length === 60", timeout=5000)
            pg.wait_for_timeout(1500)
            assert lrows() == 60
            scroll_end()
            pg.wait_for_function("document.querySelectorAll('[data-act=lsel]').length === 74", timeout=5000)
            pg.locator(".inf-end").wait_for(timeout=3000)
            nums = pg.eval_on_selector_all('[data-act="lsel"] .row-no', "(els) => els.map((e) => e.textContent.trim())")
            assert nums == [str(i) for i in range(1, 75)], nums[:3] + nums[-3:]
            pg.select_option("#lSort", "name")  # numbers follow the sort order, still from 1
            pg.wait_for_function("document.querySelectorAll('[data-act=lsel]').length === 30", timeout=5000)
            first = pg.locator('[data-act="lsel"]').first
            assert first.locator(".row-no").inner_text().strip() == "1" and "Chunk clip 001" in first.inner_text(), first.inner_text()
            pg.select_option("#lSort", "new")
            pg.wait_for_function("document.querySelectorAll('[data-act=lsel]').length === 30", timeout=5000)
            for _ in range(2):
                scroll_end()
                pg.wait_for_timeout(400)
            pg.wait_for_function("document.querySelectorAll('[data-act=lsel]').length === 74", timeout=5000)
            pg.locator('[data-act="lsel"]').last.click()  # selecting a late row shows its details
            pg.locator(".card", has_text="Content details").wait_for(timeout=3000)
            pg.fill("#lQ", "clip 07")  # search: 070..074 match (075 was removed above); short result, no windowing marker
            pg.wait_for_function("document.querySelectorAll('[data-act=lsel]').length === 5", timeout=5000)
            assert pg.locator(".inf-end").count() == 0 and pg.locator("#moreSentinel").count() == 0
            pg.fill("#lQ", "")
            pg.wait_for_function("document.querySelectorAll('[data-act=lsel]').length === 30", timeout=5000)
            assert not errs, errs
            ctx.close()
            print(f"chunked lists ({label}) PASS")
        finally:
            proc.terminate()
            proc.wait(timeout=10)
            shutil.rmtree(tmp, ignore_errors=True)


def check_multiselect(browser):
    """Downloads / Discover multi-select: floating bar at bottom center, select-all, Esc, bulk delete, bulk download."""
    shots = Path(SHOTS) if SHOTS else Path(tempfile.mkdtemp(prefix="zm-sel-shots-"))
    shots.mkdir(parents=True, exist_ok=True)
    for label, size in [("desktop", {"width": 1280, "height": 800}), ("mobile", {"width": 390, "height": 760})]:
        ctx = browser.new_context(locale="en-US", viewport=size, is_mobile=label == "mobile", has_touch=label == "mobile")
        ctx.add_init_script("localStorage.setItem('zm.mode', 'preview'); localStorage.setItem('zm.lang', 'en')")
        pg = ctx.new_page()
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.goto(BASE + "/#downloads")
        pg.locator(".table-row.sel-row").first.wait_for(timeout=8000)
        rows = pg.locator(".card.pad-0 .table-row.sel-row")
        assert rows.count() >= 2, rows.count()
        rows.nth(0).locator('[data-act="selrow"]').click(force=True)
        pg.locator("#selbar").wait_for(timeout=3000)
        rows.nth(1).locator('[data-act="selrow"]').click(force=True)
        bar = pg.locator("#selbar")
        assert bar.is_visible()
        assert "2 selected" in bar.inner_text() or "Đã chọn 2" in bar.inner_text(), bar.inner_text()
        box = bar.bounding_box()
        assert box, "selbar has no box"
        mid = size["width"] / 2
        assert abs((box["x"] + box["width"] / 2) - mid) < size["width"] * 0.12, (box, mid)
        assert box["y"] + box["height"] > size["height"] * 0.55, box
        pg.screenshot(path=str(shots / f"selbar-downloads-{label}.png"))
        n = rows.count()
        # header "select all" is hidden on narrow screens; the floating bar always has one
        if pg.locator('.table-head [data-act="selall"]').count() and pg.locator('.table-head [data-act="selall"]').is_visible():
            pg.locator('.table-head [data-act="selall"]').click()
        elif pg.locator('#selbar [data-sb="all"]').is_visible():
            pg.locator('#selbar [data-sb="all"]').click()
        else:  # narrow screens hide both buttons
            pg.keyboard.press("Control+A")
        pg.wait_for_function(
            "(() => { const el = document.querySelector('#selbar .sb-count'); return el && (el.textContent.includes('%d selected') || el.textContent.includes('Đã chọn %d')); })()" % (n, n),
            timeout=3000,
        )
        pg.keyboard.press("Escape")
        pg.wait_for_function("!document.querySelector('#selbar:not(.out)')", timeout=3000)
        pg.wait_for_timeout(220)
        assert pg.locator("#selbar:not(.out)").count() == 0
        rows.nth(0).locator('[data-act="selrow"]').click(force=True)
        rows.nth(1).locator('[data-act="selrow"]').click(force=True)
        before = rows.count()
        pg.locator('#selbar [data-sb="ddel"]').click()
        pg.locator('.dlg [data-act="dlgok"]').click()
        pg.wait_for_function(
            "document.querySelectorAll('.card.pad-0 .table-row.sel-row').length === %d" % (before - 2),
            timeout=5000,
        )
        assert pg.locator("#selbar:not(.out)").count() == 0

        pg.goto(BASE + "/#discover")
        pg.locator(".sel-row, .sel-card").first.wait_for(timeout=5000)
        items = pg.locator(".sel-row, .sel-card")
        assert items.count() >= 2
        items.nth(0).locator('[data-act="selrow"]').click(force=True)
        items.nth(1).locator('[data-act="selrow"]').click(force=True)
        pg.locator("#selbar").wait_for(timeout=3000)
        pg.screenshot(path=str(shots / f"selbar-discover-{label}.png"))
        pg.locator('#selbar [data-sb="ddl"]').click()
        pg.locator(".toast").filter(has_text="Queued").wait_for(timeout=5000)
        pg.goto(BASE + "/#downloads")
        # sample Discover titles land as simulated download tasks
        pg.wait_for_function("document.querySelectorAll('.card.pad-0 .table-row.sel-row').length >= 1", timeout=5000)
        assert not errs, errs
        ctx.close()
        print(f"multiselect ({label}) PASS")
    if not SHOTS:
        print(f"multiselect screenshots in {shots}")


def check_row_numbers(browser):
    """The row number (STT) is a grid column of its own row: same line as the checkbox and thumbnail, no extra row height.
    On phones it is a badge on the thumbnail instead."""
    measure = """(sel) => [...document.querySelectorAll(sel)].filter((r) => r.offsetParent).slice(0, 4).map((r) => {
        const box = (e) => { if (!e) return null; const b = e.getBoundingClientRect(); return b.width || b.height ? { l: b.left, r: b.right, t: b.top, b: b.bottom } : null; };
        return { row: box(r), no: box(r.querySelector('.row-no')), badge: box(r.querySelector('.thumb-no')),
                 thumb: box(r.querySelector('.dl-thumb > *:not(.thumb-no), .lib-thumb > *:not(.thumb-no), .dis-thumb > *:not(.thumb-no)')),
                 content: box(r.querySelector('.dl-content, .lib-content, .dis-content, .fol-channel')), text: (r.querySelector('.row-no') || {}).textContent }; })"""
    heights = "(sel) => [...document.querySelectorAll(sel)].filter((r) => r.offsetParent).slice(0, 4).map((r) => Math.round(r.getBoundingClientRect().height))"
    for w in (360, 768, 1280, 1600):
        ctx = browser.new_context(locale="vi-VN", viewport={"width": w, "height": 900}, is_mobile=w <= 600)
        ctx.add_init_script("localStorage.setItem('zm.mode', 'preview'); localStorage.setItem('zm.lang', 'vi')")
        pg = ctx.new_page()
        for page, sel in [("downloads", ".table-row.dl-grid"), ("library", ".table-row.lib-grid"), ("discover", ".table-row.dis-grid"), ("following", ".table-row.fol-grid")]:
            pg.goto(BASE + "/#" + page)
            if page == "discover":
                pg.locator('[data-act="view"][data-k="list"]').click()
            pg.locator(sel).first.wait_for(timeout=5000)
            rows = pg.evaluate(measure, sel)
            assert rows, (w, page)
            for i, r in enumerate(rows):
                assert r["text"].strip() == str(i + 1), (w, page, i, r["text"])
                if w > 600:
                    no, row = r["no"], r["row"]
                    assert no and row["t"] <= no["t"] and no["b"] <= row["b"], ("number outside its row", w, page, r)
                    mid_no, mid_c = (no["t"] + no["b"]) / 2, (r["content"]["t"] + r["content"]["b"]) / 2
                    assert abs(mid_no - mid_c) < 14, ("number not on the row's line", w, page, r)
                    if r["thumb"]:
                        assert no["r"] <= r["thumb"]["l"] + 1, ("number must be left of the thumbnail", w, page, r)
                    else:
                        assert no["r"] <= r["content"]["l"] + 1, (w, page, r)
                else:
                    assert not r["no"], ("phones show the badge, not the column", w, page, r)
                    if r["thumb"]:
                        b, th = r["badge"], r["thumb"]
                        assert b and th["l"] - 1 <= b["l"] and b["t"] >= th["t"] - 1 and b["b"] <= th["b"] + 1, ("badge must sit on the thumbnail", w, page, r)
            before = pg.evaluate(heights, sel)
            hidden = pg.add_style_tag(content=".row-no, .thumb-no { display: none !important; }")
            after = pg.evaluate(heights, sel)
            hidden.evaluate("style => style.remove()")
            assert before == after, ("the row number changes the row height", w, page, before, after)
            if SHOTS:
                pg.reload()
                if page == "discover":
                    pg.locator('[data-act="view"][data-k="list"]').click()
                pg.locator(sel).first.wait_for(timeout=5000)
                pg.screenshot(path=f"{SHOTS}/rowno-{page}-{w}.png")
        ctx.close()
        print(f"row numbers ({w}px) PASS")


def check_selbar_menu(browser):
    """The selection bar's More (…) menu opens above the bar inside the viewport, survives the 1 s refresh, works from the keyboard,
    shows why an action is disabled, and runs the chosen action once."""
    shots = Path(SHOTS) if SHOTS else Path(tempfile.mkdtemp(prefix="zm-menu-shots-"))
    shots.mkdir(parents=True, exist_ok=True)
    for label, size in [("desktop", {"width": 1280, "height": 800}), ("mobile", {"width": 390, "height": 760}), ("tiny", {"width": 360, "height": 640})]:
        mobile = label != "desktop"
        ctx = browser.new_context(locale="en-US", viewport=size, is_mobile=mobile, has_touch=mobile)
        ctx.add_init_script("""localStorage.setItem('zm.mode', 'preview'); localStorage.setItem('zm.lang', 'en');
            window.__copied = []; Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: (s) => { window.__copied.push(s); return Promise.resolve(); } } });""")
        pg = ctx.new_page()
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        menu = pg.locator("#sbMenu")
        more = pg.locator('#selbar [data-sb="more"]')

        def check_box():
            menu.wait_for(state="visible", timeout=3000)
            m, b, btn = menu.bounding_box(), pg.locator("#selbar .selbar-in").bounding_box(), more.bounding_box()
            assert m and b and btn, (m, b, btn)
            assert m["y"] + m["height"] <= b["y"] + 1, ("menu must open above the bar", m, b)
            assert m["x"] >= 0 and m["y"] >= 0 and m["x"] + m["width"] <= size["width"] and m["y"] + m["height"] <= size["height"], ("menu outside the viewport", m, size)
            assert m["x"] <= btn["x"] + btn["width"] + 1, ("menu aligned to the … button", m, btn)
            top = pg.evaluate("(() => { const r = document.getElementById('sbMenu').getBoundingClientRect(); const e = document.elementFromPoint(r.left + r.width / 2, r.top + 12); return !!(e && e.closest('#sbMenu')); })()")
            assert top, "menu is covered by another layer"
            assert more.get_attribute("aria-expanded") == "true"

        pg.goto(BASE + "/#downloads")
        rows = pg.locator(".card.pad-0 .table-row.sel-row")
        rows.nth(1).wait_for(timeout=8000)
        rows.nth(0).locator('[data-act="selrow"]').click(force=True)
        rows.nth(1).locator('[data-act="selrow"]').click(force=True)
        more.click()
        check_box()
        assert pg.evaluate("document.activeElement && document.activeElement.matches('#sbMenu .sb-menu-item')"), "first item gets the focus"
        # several 1 s refreshes keep the same menu node open
        pg.evaluate("document.getElementById('sbMenu').__keep = 1")
        pg.wait_for_timeout(2500)
        assert pg.evaluate("(document.getElementById('sbMenu') || {}).__keep === 1"), "the refresh rebuilt or closed the menu"
        # with two rows selected, "Play" is disabled and says why
        play = menu.locator('[data-sb="dplay"]')
        assert play.get_attribute("aria-disabled") == "true" and "exactly one" in (play.get_attribute("title") or ""), play.get_attribute("title")
        play.click(force=True)
        assert menu.is_visible(), "a disabled item keeps the menu open"
        pg.screenshot(path=str(shots / f"selbar-menu-downloads-{label}.png"))
        # keyboard: arrows move, Esc closes and gives the focus back to …
        pg.keyboard.press("ArrowDown")
        assert pg.evaluate("document.activeElement.closest('#sbMenu') !== null")
        pg.keyboard.press("Escape")
        menu.wait_for(state="detached", timeout=2000)
        assert pg.evaluate("document.activeElement && document.activeElement.dataset.sb === 'more'")
        assert pg.locator("#selbar:not(.out)").count() == 1, "Esc on the menu keeps the selection"
        # outside click closes
        more.click()
        menu.wait_for(state="visible", timeout=2000)
        pg.mouse.click(5, size["height"] // 3)
        menu.wait_for(state="detached", timeout=2000)

        # Discover: Copy links runs once and closes the menu
        pg.goto(BASE + "/#discover")
        items = pg.locator(".sel-row, .sel-card")
        items.nth(1).wait_for(timeout=5000)
        items.nth(0).locator('[data-act="selrow"]').click(force=True)
        items.nth(1).locator('[data-act="selrow"]').click(force=True)
        more.click()
        check_box()
        pg.wait_for_timeout(200)  # past the open animation
        pg.screenshot(path=str(shots / f"selbar-menu-discover-{label}.png"))
        menu.locator('[data-sb="dlinks"]').click()
        menu.wait_for(state="detached", timeout=2000)
        pg.locator(".toast").filter(has_text="Copied 2").wait_for(timeout=3000)
        pg.wait_for_timeout(1500)
        copied = pg.evaluate("window.__copied")
        assert len(copied) == 1 and len(copied[0].split("\n")) == 2, copied
        # Follow channels: the action runs and the bar closes
        more.click()
        menu.locator('[data-sb="dfollow"]').click()
        pg.locator(".toast").filter(has_text="Following").wait_for(timeout=3000)
        assert menu.count() == 0
        assert not errs, errs
        ctx.close()
        print(f"selbar menu ({label}) PASS")
    if not SHOTS:
        print(f"selbar menu screenshots in {shots}")


def check_toast_once(browser):
    """One click = one toast and one request: the 1 s refresh of the Downloads page must not replay the toast."""
    watch = """() => { window.__toasts = 0; new MutationObserver((ms) => { for (const m of ms) for (const n of m.addedNodes)
        if (n.nodeType === 1 && (n.matches('.toast') || n.querySelector('.toast'))) window.__toasts += 1; })
        .observe(document.body, { childList: true, subtree: true }); }"""
    for mode in ("preview", "real"):
        ctx = browser.new_context(locale="en-US", viewport={"width": 1280, "height": 800})
        ctx.add_init_script(f"localStorage.setItem('zm.mode', '{mode}'); localStorage.setItem('zm.lang', 'en')")
        pg = ctx.new_page()
        errs = []
        pg.on("pageerror", lambda e: errs.append(str(e)))
        pg.goto(BASE + "/#downloads")
        if mode == "real":
            pg.get_by_text("ZM engine", exact=False).first.wait_for(timeout=8000)
            pg.evaluate("""fetch('/api/jobs', { method: 'POST', headers: { 'X-ZM': '1', 'Content-Type': 'application/json' },
                body: JSON.stringify({ urls: ['https://example.invalid/zm-toast-1', 'https://example.invalid/zm-toast-2'], quality: 'Best', route: 'Auto' }) })""")
        pg.locator(".card.pad-0 .table-row.sel-row").nth(1).wait_for(timeout=8000)
        pg.evaluate(watch)

        def once(name, act, method, want):
            reqs = []
            on_req = lambda r: reqs.append(r.url) if "/api/jobs" in r.url and r.method == method else None
            pg.on("request", on_req)
            pg.evaluate("window.__toasts = 0")
            act()
            pg.wait_for_timeout(3500)  # spans several 1 s refreshes
            pg.remove_listener("request", on_req)
            n = pg.evaluate("window.__toasts")
            assert n == 1, (mode, name, "toasts", n)
            assert len(reqs) == want, (mode, name, reqs)

        def bulk_delete():
            rows = pg.locator(".card.pad-0 .table-row.sel-row")
            rows.nth(0).locator('[data-act="selrow"]').click(force=True)
            rows.nth(1).locator('[data-act="selrow"]').click(force=True)
            pg.locator('#selbar [data-sb="ddel"]').click()
            pg.locator('.dlg [data-act="dlgok"]').click()
        srv = mode == "real"
        once("bulk delete", bulk_delete, "DELETE", 2 if srv else 0)
        pg.fill("#urlText", "https://example.invalid/zm-batch-1.mp4;https://example.invalid/zm-batch-2.mp4")
        once("batch download", lambda: pg.locator('[data-act="add"]').click(), "POST", 1 if srv else 0)
        pg.fill("#urlText", "https://example.invalid/zm-single.mp4")
        once("single download", lambda: pg.locator('[data-act="add"]').click(), "POST", 1 if srv else 0)
        once("batch hint", lambda: pg.locator('[data-act="batch"]').click(), "POST", 0)
        assert not errs, errs
        ctx.close()
        print(f"toast once ({mode}) PASS")


with sync_playwright() as pw:
    browser = pw.chromium.launch(channel="chrome")
    ctx = browser.new_context(accept_downloads=True, locale="en-US", viewport={"width": 1280, "height": 800})
    page = ctx.new_page()
    errors, dialogs = [], []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.on("dialog", lambda d: (dialogs.append(d.type), d.dismiss()))

    # Real must look exactly like Preview: same chrome and page frames, only the data differs.
    SIG = """() => ['.sidebar', '.topbar', '.footerbar', '.page-header', '.discover-toolbar', '.filter-tabs', '.dl-bar', '.table-head', '.seg-row']
        .map((q) => q + '=' + [...new Set([...document.querySelectorAll(q + ', ' + q + ' *')].flatMap((e) => [...e.classList]))].sort().join('.')).join('|')"""
    PAGES = ["downloads", "discover", "following", "library", "api", "settings", "logs", "updates"]
    preview = {}
    for key in PAGES:
        page.goto(BASE + "/#" + key)
        page.locator(".page-header").first.wait_for(timeout=5000)
        if key in ("discover", "library"):
            page.locator(".discover-toolbar").first.wait_for(timeout=5000)
        page.wait_for_timeout(100)
        preview[key] = page.evaluate(SIG)
        assert page.locator(".storage-card").count() == 1 and f"ZM · v{json.loads((ROOT / 'apps/shell/tauri.conf.json').read_text())['version']}" in page.locator(".ver-mini").inner_text(), key

    page.goto(BASE + "/#downloads")
    page.locator('[data-act="mode"]').click()
    page.get_by_text("ZM engine", exact=False).first.wait_for(timeout=8000)
    assert page.locator('[data-act="reconnect"]').count() == 0

    for key in PAGES:
        page.goto(BASE + "/#" + key)
        page.locator(".page-header").first.wait_for(timeout=5000)
        if key in ("discover", "library"):
            page.locator(".discover-toolbar").first.wait_for(timeout=5000)
        page.wait_for_timeout(100)
        assert page.locator(".storage-card").count() == 1, ("storage card missing in Real", key)
        real = page.evaluate(SIG)
        # an empty Real list has no rows: compare only the frame classes both modes render
        for part_p, part_r in zip(preview[key].split("|"), real.split("|")):
            kp, vp = part_p.split("=", 1)
            kr, vr = part_r.split("=", 1)
            assert set(vr.split(".")) <= set(vp.split(".")) | {"", "real"}, (key, kp, vr, vp)
    page.goto(BASE + "/#updates")
    assert "Check for updates" in page.locator("main").inner_text()
    page.locator('[data-act="upcheck"]').click()
    page.get_by_text("Update checks are turned off", exact=False).first.wait_for(timeout=3000)
    print("real matches preview PASS")
    page.goto(BASE + "/#downloads")

    # rejected input comes back as a localized message, nothing is queued
    page.fill("#urlText", "https://192.168.1.1/a.mp4")
    page.locator('[data-act="add"]').click()
    page.get_by_text("Private hosts are blocked", exact=False).wait_for(timeout=5000)

    # a real download, saved to the browser
    page.select_option("#method", "HTTPS")
    page.fill("#urlText", FILE)
    with page.expect_download(timeout=60000) as dl:
        page.locator('[data-act="add"]').click()
    name = dl.value.suggested_filename
    assert name.endswith(".mp4"), name
    path = dl.value.path()
    assert os.path.getsize(path) > 100_000
    page.get_by_text("Completed", exact=False).first.wait_for(timeout=10000)
    print("download", name, os.path.getsize(path), "bytes PASS")

    # library lists the server file
    page.goto(BASE + "/#library")
    page.locator('[data-act="lsel"]').first.wait_for(timeout=5000)
    print("library PASS")

    # live discovery
    page.goto(BASE + "/#discover")
    opts = page.locator("#dPlat option").all_inner_texts()
    assert len(opts) >= 30, opts
    assert page.locator("#dPlat").input_value() == "all", "default source must be All platforms"
    labels = {o.split(" · ")[0]: o for o in opts}  # link-only sources carry a " · link only" marker
    for name in ["Facebook", "Instagram", "X / Twitter", "Vimeo", "Kuaishou", "Xiaohongshu", "Mango TV", "Internet Archive"]:
        assert name in labels, name
    for name in ["Facebook", "Douyin", "Weibo", "Mango TV"]:
        assert " · " in labels[name], labels[name]
    for name in ["Twitch", "Pinterest", "Vimeo", "Tencent Video"]:
        assert " · " not in labels[name], labels[name]
    print("discover platforms", len(opts), "PASS")
    page.select_option("#dPlat", "Wikimedia")
    page.fill("#dq", "cat video")  # searches by itself shortly after typing
    page.locator('[data-act="dl"]').first.wait_for(timeout=30000)
    assert page.locator('[data-act="follow"]').count() == page.locator('[data-act="dl"]').count()
    print("discover", page.locator('[data-act="dl"]').count(), "results PASS")
    # readable facts under each result (length / size / views / age) and the quality picker that drives size estimates
    assert page.locator(".d-meta .d-meta-item").count() > 0, "result facts missing"
    assert page.locator(".d-quality #quality").count() == 1
    print("discover facts PASS")

    # the last search survives leaving the page and a reload (state in memory + localStorage zm.discover.v1)
    TITLES = "() => [...document.querySelectorAll('.page-stack .table-row [style*=\"font-weight:600\"]')].map((e) => e.textContent.trim())"
    before = page.evaluate(TITLES)
    assert len(before) >= 1, "no result titles to compare"
    page.wait_for_timeout(600)  # the cache is written shortly after the search ends
    page.locator('a.nav-btn[href="#downloads"]').click()
    page.wait_for_function("location.hash === '#downloads'")
    page.locator('a.nav-btn[href="#discover"]').click()
    page.locator('[data-act="dl"]').first.wait_for(timeout=3000)  # no new search: the same list is back at once
    assert page.input_value("#dq") == "cat video" and page.input_value("#dPlat") == "Wikimedia"
    assert set(before) <= set(page.evaluate(TITLES)), "results changed after switching pages"  # scrolling may append more pages, never drop any
    page.locator('[data-act="rank"][data-k="views"]').click()
    page.wait_for_timeout(600)
    saved = page.evaluate("JSON.parse(localStorage.getItem('zm.discover.v1') || 'null')")
    assert saved and saved["dq"] == "cat video" and saved["dRank"] == "views" and 0 < len(saved["res"]["items"]) <= 200, saved and list(saved)
    ranked = page.evaluate(TITLES)
    page.reload()
    page.get_by_text("ZM engine", exact=False).first.wait_for(timeout=8000)
    page.locator('[data-act="dl"]').first.wait_for(timeout=5000)
    assert page.input_value("#dq") == "cat video" and page.input_value("#dPlat") == "Wikimedia"
    assert "active" in page.locator('[data-act="rank"][data-k="views"]').get_attribute("class")
    assert set(ranked) <= set(page.evaluate(TITLES)), "results lost after reload"
    # an old cache is marked as such and offers Refresh, without searching on its own
    # (aged by an init script, because the old document rewrites the cache when it unloads)
    page.add_init_script("""try { if (sessionStorage.getItem('zmAge')) { sessionStorage.removeItem('zmAge');
        const j = JSON.parse(localStorage.getItem('zm.discover.v1')); j.res.ts -= 10 * 60 * 1000; localStorage.setItem('zm.discover.v1', JSON.stringify(j)); } } catch (e) {}""")
    page.evaluate("sessionStorage.setItem('zmAge', '1')")
    page.reload()
    page.get_by_text("ZM engine", exact=False).first.wait_for(timeout=8000)
    page.locator(".d-stale").wait_for(timeout=5000)
    assert "min ago" in page.locator(".d-stale").inner_text()
    assert page.locator('[data-act="drefresh"]').count() == 1
    page.locator('[data-act="drefresh"]').click()
    page.locator('[data-act="dl"]').first.wait_for(timeout=30000)
    page.wait_for_function("document.querySelectorAll('.d-stale').length === 0", timeout=30000)
    # a search still running when the user leaves the page lands in the cache and shows on return
    # This assertion exercises navigation during an in-flight request. Keep it
    # independent of a second live Wikimedia search or provider rate limits.
    pending = []
    page.route("**/api/discover", lambda route: pending.append(route), times=1)
    def finish_search(route):
        assert route.request.post_data_json["q"] == "dog video"
        route.fulfill(json={"items": [{"source": "Wikimedia", "title": "Dog video",
                                      "url": "https://example.org/dog.mp4"}], "next": None})
    page.fill("#dq", "dog video")
    page.press("#dq", "Enter")
    page.locator('a.nav-btn[href="#downloads"]').click()
    page.wait_for_function("location.hash === '#downloads'")
    assert pending, "search should still be in flight"
    finish_search(pending.pop())
    page.wait_for_function("JSON.parse(localStorage.getItem('zm.discover.v1'))?.res?.q === 'dog video'", timeout=5000)
    page.locator('a.nav-btn[href="#discover"]').click()
    page.locator('[data-act="dl"]').first.wait_for(timeout=3000)
    assert page.input_value("#dq") == "dog video" and page.get_by_text("Searching", exact=False).count() == 0
    # Clear removes keyword, results and the stored copy
    page.locator('[data-act="dclear"]').click()
    assert page.input_value("#dq") == "" and page.locator('[data-act="dl"]').count() == 0
    page.wait_for_timeout(600)
    kept = page.evaluate("JSON.parse(localStorage.getItem('zm.discover.v1') || 'null')")
    assert not kept or not kept.get("res"), kept
    page.reload()
    page.get_by_text("ZM engine", exact=False).first.wait_for(timeout=8000)
    assert page.input_value("#dq") == "" and page.locator('[data-act="dl"]').count() == 0
    # search once more so the next checks (follow, ...) have results
    page.select_option("#dPlat", "Wikimedia")
    page.fill("#dq", "cat video")
    page.locator('[data-act="dl"]').first.wait_for(timeout=30000)
    print("discover persists PASS")

    # a followed channel is still there after a reload
    page.locator('[data-act="follow"]').first.click()
    page.goto(BASE + "/#following")
    page.wait_for_timeout(200)
    rows = page.locator(".table-row").count()
    assert rows >= 1, "follow added nothing"
    page.reload()
    page.get_by_text("ZM engine", exact=False).first.wait_for(timeout=8000)
    page.goto(BASE + "/#following")
    page.wait_for_timeout(300)
    assert page.locator(".table-row").count() == rows, "followed channels lost on reload"
    print("following persists PASS")

    # paste button reads the clipboard into the URL box
    page.goto(BASE + "/#downloads")
    assert page.locator('[data-act="paste"]').count() == 1
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    page.evaluate("navigator.clipboard.writeText('https://example.com/a.mp4')")
    page.locator('[data-act="paste"]').click()
    page.wait_for_function("document.getElementById('urlText').value.includes('example.com/a.mp4')", timeout=3000)
    page.fill("#urlText", "")
    print("paste PASS")

    # a title known up front (Discover) is what the Downloads row shows, even for a job that then fails
    page.goto(BASE + "/#downloads")
    page.get_by_text("ZM engine", exact=False).first.wait_for(timeout=8000)
    made = page.evaluate("""fetch('/api/jobs', { method: 'POST', headers: { 'X-ZM': '1', 'Content-Type': 'application/json' },
        body: JSON.stringify({ urls: ['https://example.invalid/zm-title-check'], titles: ['Tiêu đề thật của video'], quality: 'Best', route: 'Auto' }) })
        .then((r) => r.status)""")
    assert made in (200, 201, 202), made
    page.locator(".table-row", has_text="Tiêu đề thật của video").first.wait_for(timeout=8000)
    page.reload()
    page.locator(".table-row", has_text="Tiêu đề thật của video").first.wait_for(timeout=8000)
    assert page.locator(".table-row", has_text="zm-title-check").count() == 0, "the URL tail replaced the title"
    print("titles in downloads PASS")

    # API settings: ZM Autolink is the default and needs a key, the server says so
    page.goto(BASE + "/#api")
    assert page.locator("#provider").input_value() == "zm"
    page.locator('[data-act="apitest"]').click()
    page.get_by_text("Enter your API key", exact=False).first.wait_for(timeout=5000)
    print("api test PASS")

    # proxy tab: validation, HTTPS option, then the server refuses a private proxy address
    page.locator('[data-act="apitab"][data-k="proxy"]').click()
    page.locator('[data-act="pxon"]').click()
    assert page.locator('[data-act="pxtype"]').count() == 3
    page.locator('[data-act="pxtest"]').click()
    page.get_by_text("Enter a valid proxy", exact=False).first.wait_for(timeout=5000)
    page.locator('[data-act="pxtype"][data-k="https"]').click()
    page.fill("#pxhost", "127.0.0.1")
    page.fill("#pxport", "8443")
    page.locator('[data-act="pxtest"]').click()
    page.get_by_text("does not connect to private", exact=False).first.wait_for(timeout=8000)
    page.locator('[data-act="pxon"]').click()  # off again
    print("proxy test PASS")

    # request log lists what this page sent
    page.locator('[data-act="apitab"][data-k="logs"]').click()
    page.get_by_text("/api/proxy/test", exact=False).first.wait_for(timeout=5000)
    print("request log PASS")

    check_player(browser)
    check_app(browser)
    check_infinite_discover(browser)
    check_chunked_lists(browser)
    check_multiselect(browser)
    check_row_numbers(browser)
    check_selbar_menu(browser)
    check_toast_once(browser)

    # layout stays inside the viewport at every size
    for key in ["downloads", "discover", "library", "api"]:
        page.goto(BASE + "/#" + key)
        for w in [320, 390, 768, 1440, 2560]:
            page.set_viewport_size({"width": w, "height": 900})
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), (key, w)
    assert not errors, errors
    assert not dialogs, dialogs
    browser.close()
print("ALL PASS")
