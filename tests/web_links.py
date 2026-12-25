"""Run against a local zm-server. Mock enqueue so batch tests do not contact sites."""
import os
from playwright.sync_api import sync_playwright

base = os.environ.get("ZM_URL", "http://127.0.0.1:8080")
with sync_playwright() as pw:
    browser = pw.chromium.launch(channel="chrome")
    ctx = browser.new_context(locale="en-US")
    ctx.add_init_script("localStorage.setItem('zm.mode','real')")
    page = ctx.new_page()
    page.set_default_timeout(8000)
    errors, batches = [], []
    page.on("pageerror", lambda e: errors.append(str(e)))

    def jobs(route):
        if route.request.method == 'GET':
            return route.continue_()
        urls = route.request.post_data_json["urls"]
        batches.append(urls)
        route.fulfill(json={"jobs": [{"url": u} for u in urls], "errors": []})

    page.route("**/api/jobs", jobs)
    page.goto(base + "/#downloads")
    page.wait_for_selector('[data-act="analyze"]')
    page.fill('#urlText', 'See [click](https://example.net/file.mp4?auth=1%2B2) ' +
              ';'.join(f'example.org/{i}' for i in range(44)) + ' example.org/1')
    page.click('[data-act="add"]')
    page.wait_for_function("document.querySelector('#urlText').value === ''")
    assert list(map(len, batches)) == [20, 20, 5], batches
    assert batches[0][0] == "https://example.net/file.mp4?auth=1%2B2"
    page.route("**/api/analyze", lambda route: route.fulfill(json={"items": [
        {"url": f"https://cdn.example.org/{i}.mp4", "source": "cdn.example.org",
         "title": f"Media {i}", "format": "mp4", "quality": "720p"} for i in range(3)]}))
    for width in (390, 1280):
        page.set_viewport_size({"width": width, "height": 800})
        page.fill('#urlText', 'www.example.org/watch')
        page.click('[data-act="analyze"]')
        page.wait_for_selector('.media-choice')
        assert page.locator('.media-choice').count() == 3
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        if width == 390:
            page.locator('[data-media="1"]').check()
            page.click('[data-act="pickmedia"]')
        else:
            page.click('[data-act="allmedia"]')
        page.wait_for_timeout(250)
    assert batches[-2] == ["https://cdn.example.org/1.mp4"] and len(batches[-1]) == 3
    assert not errors, errors
    print("PASS · 45 URLs, selection, download all, phone and desktop")
    browser.close()
