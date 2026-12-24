#!/usr/bin/env python3
"""Capture UI previews for docs/previews/ (Preview mode, Vietnamese).

Uses Playwright + Chrome against a running zm-server (ZM_URL, default :8788).
Desktop = wide web viewport (same UI as Tauri WebView). Mobile = 390×844.
"""
from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs" / "previews"
BASE = os.environ.get("ZM_URL", "http://127.0.0.1:8788").rstrip("/")

WEB = {"width": 1440, "height": 900}
DESKTOP = {"width": 1280, "height": 800}
MOBILE = {"width": 390, "height": 844}


def shot(page, name: str) -> Path:
    OUT.mkdir(parents=True, exist_ok=True)
    path = OUT / f"{name}.png"
    page.wait_for_timeout(350)
    page.screenshot(path=str(path), full_page=False)
    print("wrote", path.relative_to(ROOT), path.stat().st_size)
    return path


def goto(page, hash_key: str):
    page.goto(f"{BASE}/#{hash_key}", wait_until="domcontentloaded")
    page.wait_for_selector("h1.page-title", timeout=10000)
    page.wait_for_timeout(200)


def optimize(path: Path) -> Path:
    """Keep readable PNG; soft-resize only if huge. (WebP optional via ZM_WEBP=1.)"""
    if os.environ.get("ZM_WEBP") == "1":
        webp = path.with_suffix(".webp")
        try:
            subprocess.run(
                ["cwebp", "-q", "82", "-m", "6", str(path), "-o", str(webp)],
                check=True,
                capture_output=True,
            )
        except (FileNotFoundError, subprocess.CalledProcessError) as e:
            print("cwebp skip", path.name, e)
            return path
        if webp.exists() and webp.stat().st_size < path.stat().st_size * 0.85:
            path.unlink(missing_ok=True)
            print("webp", webp.relative_to(ROOT), webp.stat().st_size)
            return webp
        webp.unlink(missing_ok=True)
    if path.stat().st_size > 900_000:
        tmp = path.with_suffix(".tmp.png")
        subprocess.run(
            ["sips", "-Z", "1600", "-s", "format", "png", str(path), "--out", str(tmp)],
            check=False,
            capture_output=True,
        )
        if tmp.exists() and tmp.stat().st_size and tmp.stat().st_size < path.stat().st_size:
            tmp.replace(path)
        else:
            tmp.unlink(missing_ok=True)
    return path


def inject_player(page):
    """Build a Preview-looking player modal (sample jobs have no real media)."""
    page.evaluate(
        """() => {
      document.querySelector('.player-backdrop')?.remove();
      const el = document.createElement('div');
      el.className = 'player-backdrop';
      el.innerHTML = `<div class="player card" role="dialog" aria-modal="true" aria-labelledby="plTitle" tabindex="-1">
        <div class="player-head"><div style="min-width:0;flex:1"><h2 id="plTitle" class="truncate" title="上海夜景 | 城市治愈系延时">上海夜景 | 城市治愈系延时</h2><span class="plat-pill">Douyin</span></div>
        <button class="row-act-btn" data-pl="close" aria-label="Đóng">✕</button></div>
        <div class="player-stage video"><div class="player-cover" style="display:flex;align-items:center;justify-content:center;min-height:280px;background:linear-gradient(135deg,#1a2a22,#0d1511);color:#c8d5cc;font-size:14px">Preview · video player</div>
        <video controls style="width:100%;max-height:360px;display:none"></video></div>
        <div class="player-foot"><a class="btn-soft" href="#">Lưu tệp</a><button class="btn-outline" data-pl="close">Đóng</button></div>
      </div>`;
      document.body.appendChild(el);
    }"""
    )


def capture_suite(page, prefix: str, size: dict, *, is_mobile: bool = False):
    page.set_viewport_size(size)
    page.evaluate("window.scrollTo(0, 0); document.querySelector('main,.main,#app')?.scrollTo?.(0,0)")

    # Downloads — mixed states from Preview sample data
    goto(page, "downloads")
    page.evaluate("window.scrollTo(0, 0)")
    page.wait_for_selector(".table-row, .dl-grid, h1.page-title", timeout=8000)
    page.evaluate(
        """() => {
      const h = document.querySelector('h1.page-title');
      if (h) h.scrollIntoView({ block: 'start' });
      window.scrollTo(0, 0);
      const main = document.querySelector('.main, main, #app .content, .content');
      if (main) main.scrollTop = 0;
    }"""
    )
    page.wait_for_timeout(300)
    shot(page, f"{prefix}-downloads")

    # Multi-select bar on Downloads (checkbox may be tiny on mobile)
    rows = page.locator(".card.pad-0 .sel-row")
    if rows.count() >= 2:
        try:
            rows.nth(0).locator('[data-act="selrow"]').click(force=True, timeout=2000)
            page.locator("#selbar").wait_for(timeout=4000)
            rows.nth(1).locator('[data-act="selrow"]').click(force=True, timeout=2000)
            page.wait_for_timeout(200)
            shot(page, f"{prefix}-downloads-select")
            page.keyboard.press("Escape")
            page.wait_for_timeout(250)
        except Exception as e:
            print(f"skip {prefix} select:", e)
            page.keyboard.press("Escape")
            page.wait_for_timeout(150)

    # Discover with meta (list view)
    goto(page, "discover")
    if page.locator('[data-act="view"][data-k="list"]').count():
        page.locator('[data-act="view"][data-k="list"]').click()
        page.wait_for_timeout(150)
    page.wait_for_selector(".sel-row, .sel-card, .discover-grid", timeout=8000)
    shot(page, f"{prefix}-discover")

    # Library list + detail
    goto(page, "library")
    page.wait_for_selector("h1.page-title", timeout=8000)
    page.wait_for_timeout(400)
    first = page.locator('[data-act="lsel"]').first
    if first.count():
        try:
            first.click(force=True, timeout=3000)
            page.wait_for_timeout(250)
        except Exception as e:
            print(f"skip {prefix} library detail:", e)
    shot(page, f"{prefix}-library")

    # Settings / storage
    goto(page, "settings")
    page.wait_for_selector("h1.page-title", timeout=8000)
    shot(page, f"{prefix}-settings")

    # Player modal (synthetic Preview chrome — same layout as Real)
    if not is_mobile:
        goto(page, "downloads")
        inject_player(page)
        page.wait_for_selector(".player-backdrop .player", timeout=3000)
        shot(page, f"{prefix}-player")
        page.evaluate("document.querySelector('.player-backdrop')?.remove()")
    else:
        goto(page, "downloads")
        inject_player(page)
        page.wait_for_selector(".player-backdrop .player", timeout=3000)
        shot(page, f"{prefix}-player")
        page.evaluate("document.querySelector('.player-backdrop')?.remove()")


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="chrome")
        ctx = browser.new_context(locale="vi-VN", viewport=WEB)
        ctx.add_init_script(
            "localStorage.setItem('zm.lang', 'vi'); localStorage.setItem('zm.mode', 'preview');"
        )
        page = ctx.new_page()
        errs = []
        page.on("pageerror", lambda e: errs.append(str(e)))

        # warm-up + confirm server
        page.goto(BASE + "/", wait_until="domcontentloaded")
        page.wait_for_selector("#app, .sidebar, h1.page-title", timeout=12000)

        capture_suite(page, "web", WEB)
        capture_suite(page, "desktop", DESKTOP)
        ctx.close()

        # Fresh mobile context (device metrics) — resizing a desktop page leaves a blank main pane
        mctx = browser.new_context(
            locale="vi-VN",
            viewport=MOBILE,
            is_mobile=True,
            has_touch=True,
            device_scale_factor=2,
        )
        mctx.add_init_script(
            "localStorage.setItem('zm.lang', 'vi'); localStorage.setItem('zm.mode', 'preview');"
        )
        mpage = mctx.new_page()
        mpage.on("pageerror", lambda e: errs.append(str(e)))
        mpage.goto(BASE + "/", wait_until="domcontentloaded")
        mpage.wait_for_selector("h1.page-title, .sidebar, #app", timeout=12000)
        capture_suite(mpage, "mobile", MOBILE, is_mobile=True)
        mctx.close()

        if errs:
            print("page errors:", errs, file=sys.stderr)

        browser.close()

    # Optimize all PNGs → WebP when helpful
    finals = []
    for p in sorted(OUT.glob("*.png")):
        finals.append(optimize(p))
    print("---")
    for p in sorted(OUT.iterdir()):
        if p.suffix.lower() in {".png", ".webp"}:
            print(f"{p.name}\t{p.stat().st_size}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
