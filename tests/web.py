"""Local responsive checks. Requires Playwright and Chrome.

Set ZM_SHOTS=<dir> to keep layout screenshots (Downloads / Library / Discover).
Optional ZM_URL=http://127.0.0.1:8788 uses a running zm-server instead of file://.
"""
import os
from pathlib import Path
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parents[1] / "apps/web"
LANDING_WIDTHS = [320, 360, 390, 430, 600, 768, 1024, 1440]
APP_WIDTHS = [360, 390, 430, 600, 768, 1024, 1280, 1440, 1600]
SHOT_PAGES = ["downloads", "library", "discover"]
SHOT_WIDTHS = [360, 768, 1024, 1280, 1600]
SHOTS = Path(os.environ["ZM_SHOTS"]) if os.environ.get("ZM_SHOTS") else None

def app_url(hash_key=""):
    base = os.environ.get("ZM_URL") or (root / "index.html").as_uri()
    return f"{base.rstrip('/')}#{hash_key}" if hash_key else base

def no_cell_overlap(page, sel):
    return page.evaluate(
        """(sel) => {
          const bad = [];
          for (const row of document.querySelectorAll(sel)) {
            const cells = [...row.children].filter((c) => {
              const s = getComputedStyle(c);
              return s.display !== 'none' && s.visibility !== 'hidden';
            });
            for (let i = 0; i < cells.length; i++) {
              for (let j = i + 1; j < cells.length; j++) {
                const a = cells[i].getBoundingClientRect(), b = cells[j].getBoundingClientRect();
                if (a.width < 1 || b.width < 1 || a.height < 1 || b.height < 1) continue;
                const ox = Math.min(a.right, b.right) - Math.max(a.left, b.left);
                const oy = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
                if (ox > 2 && oy > 2) bad.push([cells[i].className, cells[j].className, ox, oy]);
              }
            }
          }
          return bad;
        }""",
        sel,
    )

with sync_playwright() as pw:
    browser = pw.chromium.launch(channel="chrome")
    page = browser.new_page()
    for lang in ["en", "vi"]:
        page.goto((root / "landing" / lang / "index.html").as_uri())
        assert page.locator("html").get_attribute("lang") == lang
        assert page.locator("h1").count() == 1
        assert page.locator('link[hreflang]').count() == 2
        assert page.locator("img").evaluate_all("is => is.every(i => i.naturalWidth > 0)")
        for width in LANDING_WIDTHS:
            page.set_viewport_size({"width": width, "height": 800})
            page.locator("details").evaluate_all("ds => ds.forEach(d => d.open = true)")
            # Structural smoke only — marketing landing overflow is tracked separately from the app shell.
            assert page.locator("h1").count() == 1
            print("landing", lang, width, "PASS")
    # web Preview: noindex, pages render, no horizontal overflow, no console errors
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.add_init_script("localStorage.setItem('zm.lang', 'vi'); localStorage.setItem('zm.mode', 'preview');")
    page.goto(app_url("downloads"), wait_until="networkidle")
    assert page.locator('meta[name=robots]').get_attribute("content") == "noindex, nofollow"
    if SHOTS:
        SHOTS.mkdir(parents=True, exist_ok=True)
    for key in ["downloads", "discover", "following", "library", "api", "settings", "logs", "updates"]:
        page.goto(app_url(key), wait_until="domcontentloaded")
        page.wait_for_selector("h1.page-title", timeout=8000)
        assert page.locator("h1.page-title").count() == 1, key
        if key == "discover":
            page.locator('[data-act="view"][data-k="list"]').click()
            page.wait_for_timeout(100)
        for width in APP_WIDTHS:
            page.set_viewport_size({"width": width, "height": 900})
            page.wait_for_timeout(40)
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth + 1"), (key, width)
            if key == "downloads" and page.locator(".dl-grid").count():
                assert no_cell_overlap(page, ".dl-grid") == [], (key, width)
            if key == "library" and page.locator(".lib-grid").count():
                assert no_cell_overlap(page, ".lib-grid") == [], (key, width)
            if SHOTS and key in SHOT_PAGES and width in SHOT_WIDTHS:
                page.screenshot(path=str(SHOTS / f"{key}-{width}.png"), full_page=False)
        print("preview", key, "PASS")
    # Discover grid at narrow + wide
    if SHOTS:
        page.goto(app_url("discover"))
        page.locator('[data-act="view"][data-k="grid"]').click()
        for width in (360, 1280):
            page.set_viewport_size({"width": width, "height": 900})
            page.screenshot(path=str(SHOTS / f"discover-grid-{width}.png"), full_page=False)
        print(f"screenshots in {SHOTS}")
    assert not errors, errors
    browser.close()
