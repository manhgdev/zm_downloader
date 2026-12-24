#!/usr/bin/env python3
"""Real-network platform sweep. NOT part of CI.

For every platform it finds a short public item (Discover search, or a fixed link for the
platforms that cannot be searched), downloads it through a running zm-server and prints a
table: platform, URL, route, result (OK / error code), bytes, title check.

    ZM_DATA_DIR=$(mktemp -d) ZM_BIND=127.0.0.1:8791 ZM_PER_IP_HOURLY=1000 ./target/debug/zm-server &
    ZM_URL=http://127.0.0.1:8791 python3 tests/platform_sweep.py [Platform ...] [--max-sec 120] [--tries 3]

Needs only the Python standard library. Results depend on the live sites (geo, rate limits,
changing markup), so a failure here is a lead to investigate, not a CI failure. Platforms that
need a login are expected to report a specific code (ACCESS, PROTECTED, ...) rather than a bare 403.
"""
import http.cookiejar
import json
import os
import sys
import time
import urllib.error
import urllib.request

BASE = os.environ.get("ZM_URL", "http://127.0.0.1:8791").rstrip("/") + "/api"
jar = http.cookiejar.CookieJar()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))


def call(path, body=None, timeout=120):
    req = urllib.request.Request(
        BASE + path,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"X-ZM": "1", "Content-Type": "application/json"},
        method="POST" if body is not None else "GET",
    )
    try:
        with opener.open(req, timeout=timeout) as r:
            return r.status, json.loads(r.read() or b"null")
    except urllib.error.HTTPError as e:
        try:
            return e.code, json.loads(e.read())
        except Exception:
            return e.code, None
    except Exception as e:  # connection problems
        return 0, {"code": type(e).__name__}


# (platform name as shown by the app, Discover source, keyword) - searchable platforms.
SEARCH = [
    ("YouTube", "YouTube", "me at the zoo"),
    ("Bilibili", "Bilibili", "cat"),
    ("Dailymotion", "Dailymotion", "short film"),
    ("SoundCloud", "SoundCloud", "ambient"),
    ("Vimeo", "Vimeo", "short"),
    ("Twitch", "Twitch", "minecraft"),
    ("Pinterest (search)", "Pinterest", "cat"),
    ("Bandcamp", "Bandcamp", "ambient"),
    ("Bluesky", "Bluesky", "video"),
    ("PeerTube", "PeerTube", "blender"),
    ("Mixcloud", "Mixcloud", "ambient"),
    ("Audius", "Audius", "ambient"),
    ("Internet Archive", "Internet Archive", "PrelingerBroadcastIntro"),
    ("Wikimedia", "Wikimedia", "video"),
    ("NASA", "NASA", "earth"),
    ("TED", "TED", "science"),
    ("Tencent Video", "Tencent Video", "cat"),
    ("iQIYI", "iQIYI", "cat"),
    ("Youku", "Youku", "cat"),
    ("Huangguo", "Huangguo", "cat"),
    ("Hongguo", "Hongguo", "cat"),
    ("TikTok", "TikTok", "cat"),
]
# Link-only platforms: public links that may or may not still resolve. Override with
# ZM_LINKS='{"Facebook":"https://..."}' to test fresh ones.
LINKS = {
    "Facebook": "https://www.facebook.com/watch/?v=10153231379946729",
    "Instagram": "https://www.instagram.com/p/aye83DjauH/",
    "Threads": "https://www.threads.net/@zuck/post/C6OxQ0000AA",
    "X": "https://twitter.com/Interior/status/463440424141459456",
    "Pinterest": "https://www.pinterest.com/pin/664281013778109217/",
    "Reddit": "https://www.reddit.com/r/videos/comments/6rrwyj/that_small_heart_attack/",
    "Telegram": "https://t.me/telegram/441",
    "TikTok (link)": "https://www.tiktok.com/@scout2015/video/6718335390845095173",
    "Twitch (clip)": "https://clips.twitch.tv/FaintLightGullWholeWheat",
    "Douyin": "https://www.douyin.com/video/6961737553342991651",
    "Kuaishou": "https://v.kuaishou.com/Jv220ZUV",
    # Without a fresh share link (?xsec_token=...) Xiaohongshu answers ACCESS.
    "Xiaohongshu": "https://www.xiaohongshu.com/discovery/item/674051740000000007027a15",
    "Weibo": "https://weibo.com/3905382233/LEZDodaiW",
    "Weibo (tv)": "https://weibo.com/tv/show/1034:4797699866951785",
    "Tencent Video (link)": "https://v.qq.com/x/page/q326831cny0.html",
    "Mango TV": "https://www.mgtv.com/b/427837/15591647.html",
}
LINKS.update(json.loads(os.environ.get("ZM_LINKS", "{}")))


def candidates(items, n):
    """Shortest downloadable items first (restricted ones are skipped; a known duration wins)."""
    ok = [i for i in items if not i.get("restricted")]
    timed = sorted((i for i in ok if (i.get("duration") or 0) > 0), key=lambda i: i["duration"])
    rest = [i for i in ok if i not in timed]
    return (timed + rest)[:n]


def download(url, title, max_sec):
    st, d = call("/jobs", {"urls": [url], "titles": [title], "quality": "Auto", "route": "auto"})
    if not d or not d.get("jobs"):
        err = (d or {}).get("errors") or [{"code": f"HTTP{st}"}]
        return err[0]["code"], 0, "", ""
    job = d["jobs"][0]
    first_title = job["title"]
    end = time.time() + max_sec
    while time.time() < end:
        time.sleep(1.5)
        _, lst = call("/jobs")
        cur = next((j for j in (lst or {}).get("jobs", []) if j["id"] == job["id"]), None)
        if cur and cur["state"] in ("done", "failed", "cancelled"):
            size = (cur.get("file") or {}).get("size", cur.get("bytes", 0))
            code = "OK" if cur["state"] == "done" else (cur.get("code") or cur["state"])
            return code, size, cur["title"], first_title
    call(f"/jobs/{job['id']}/cancel", {})
    return "TIMEOUT", 0, "", first_title


def main():
    argv = sys.argv[1:]
    opts = {"--max-sec": 120, "--tries": 3}
    names = []
    i = 0
    while i < len(argv):
        if argv[i] in opts:
            opts[argv[i]] = int(argv[i + 1])
            i += 2
        else:
            names.append(argv[i])
            i += 1
    max_sec, tries = opts["--max-sec"], opts["--tries"]
    want = {a.lower() for a in names}
    rows = []

    def take(name):
        return not want or name.lower() in want

    for name, source, q in SEARCH:
        if not take(name):
            continue
        st, d = call("/discover", {"source": source, "q": q, "route": "auto"}, timeout=90)
        items = candidates((d or {}).get("items", []), tries) if st == 200 else []
        if not items:
            rows.append((name, "-", "discover", (d or {}).get("code", f"HTTP{st}"), 0, ""))
            continue
        last = None
        for item in items:  # first success wins; otherwise the last failure is reported
            code, size, title, first = download(item["url"], item["title"], max_sec)
            last = (name, item["url"], "discover", code, size, title or first)
            if code == "OK":
                break
        rows.append(last)
    for name, url in LINKS.items():
        if not take(name):
            continue
        code, size, title, first = download(url, "", max_sec)
        rows.append((name, url, "link", code, size, title or first))

    print(f"{'Platform':<17} {'Route':<9} {'Result':<14} {'Bytes':>11}  Title / URL")
    for name, url, route, code, size, title in rows:
        print(f"{name:<17} {route:<9} {code:<14} {size:>11}  {title[:48]}  <{url[:70]}>")
    ok = sum(1 for r in rows if r[3] == "OK")
    print(f"\n{ok}/{len(rows)} downloaded")


if __name__ == "__main__":
    main()
