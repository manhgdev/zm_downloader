"""Exercise actual MP4 bytes and byte ranges in WebKit using synthetic H.264 and AV1 videos."""
import json
import os
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parents[1]
with tempfile.TemporaryDirectory(prefix="zm-ios-player-") as temp:
    data = Path(temp)
    jobs = []
    for i, codec, source in [(1, "libx264", "YouTube"), (2, "libsvtav1", "TikTok")]:
        folder = data / str(i) / "1"
        folder.mkdir(parents=True)
        path = folder / f"ZM-fixture{i}-1080p-0123456789.mp4"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "testsrc=duration=3:size=160x90:rate=10", "-c:v", codec, "-pix_fmt", "yuv420p",
                        *(["-preset", "12"] if i == 2 else []), "-movflags", "+faststart", str(path)], check=True)
        jobs.append({"id": i, "owner": "local", "ip": "127.0.0.1", "state": "done", "url": f"https://example.org/clip{i}",
                     "title": f"Fixture {i}", "quality": "1080p", "route": "Native", "source": source,
                     "file": str(path), "size": path.stat().st_size, "created": int(time.time()), "finished": int(time.time())})
    (data / "library.json").write_text(json.dumps(jobs))
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    env = dict(os.environ, ZM_LOCAL="1", ZM_DATA_DIR=str(data), ZM_BIND=f"127.0.0.1:{port}", ZM_UPDATE_URL="off")
    proc = subprocess.Popen([str(root / "target/debug/zm-server")], env=env, cwd=root, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try:
                urllib.request.urlopen(base + "/api/health", timeout=1)
                break
            except OSError:
                time.sleep(.1)
        for i, expected in [(1, "h264"), (2, "av1")]:
            result = json.load(urllib.request.urlopen(base + f"/api/jobs/{i}/probe"))
            assert expected in result["codecs"], result
        with sync_playwright() as p:
            browser = p.webkit.launch()
            context = browser.new_context(**p.devices["iPhone 13"])
            context.add_init_script("localStorage.setItem('zm.mode','real');localStorage.setItem('zm.lang','en')")
            # Model an iPhone without AV1 decoding. H.264 still uses the real decoder.
            context.add_init_script("""const realCanPlay=HTMLMediaElement.prototype.canPlayType;
            HTMLMediaElement.prototype.canPlayType=function(type){return type.includes('av01')?'':realCanPlay.call(this,type)};""")
            page = context.new_page()
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.goto(base + "/#downloads")
            row = page.locator(".table-row", has_text="Fixture 1")
            row.locator('button[data-act="play"]').last.click()
            page.wait_for_function("document.querySelector('.player video')?.videoWidth === 160")
            page.wait_for_function("document.querySelector('.player video')?.currentTime > 0.1")
            page.evaluate("document.querySelector('.player video').currentTime=1.5")
            page.wait_for_function("document.querySelector('.player video')?.currentTime>=1.5 && !document.querySelector('.player video').seeking")
            page.locator('[data-pl="close"]').last.click()
            page.locator(".table-row", has_text="Fixture 2").locator('button[data-act="play"]').last.click()
            page.wait_for_selector('[data-pl="compatible"]:visible')
            assert "H.264/AAC" in page.locator('.player-msg').inner_text()
            assert page.locator(".player video").is_hidden()
            queued = []
            def enqueue(route):
                queued.append(route.request.post_data_json)
                route.fulfill(json={"jobs": [], "errors": []})
            page.route("**/api/jobs", enqueue)
            page.locator('[data-pl="compatible"]').click()
            assert queued[0]["urls"] == ["https://example.org/clip2"]
            assert not errors, errors
            browser.close()
            print("PASS: actual H.264 playback, seeking, codec probe, AV1 recovery and requeue in iPhone WebKit")
    finally:
        proc.terminate()
        proc.wait(timeout=10)
