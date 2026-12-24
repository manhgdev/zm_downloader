#!/usr/bin/env python3
"""Audit Discover keyword-search metadata coverage. NOT part of CI.

For each keyword-search source, call POST /api/discover a couple of times and report what
fraction of hits carry duration, views/plays, published date, thumbnail and channel/author.

    cargo build -p zm-server
    ZM_DATA_DIR=$(mktemp -d) ZM_BIND=127.0.0.1:8792 ./target/debug/zm-server &
    ZM_URL=http://127.0.0.1:8792 python3 tests/discover_audit.py

Needs only the Python standard library and a running zm-server with network access. Results
depend on live upstream APIs (geo, rate limits, markup), so treat failures as leads, not CI.
"""
from __future__ import annotations

import http.cookiejar
import json
import os
import sys
import time
import urllib.error
import urllib.request

BASE = os.environ.get("ZM_URL", "http://127.0.0.1:8792").rstrip("/") + "/api"
jar = http.cookiejar.CookieJar()
opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))

# (API source name, keywords…) — every Source::has_keyword_search platform.
SOURCES = [
    ("YouTube", ["me at the zoo", "nature documentary"]),
    ("TikTok", ["cat", "cooking"]),
    ("Bilibili", ["猫", "纪录片"]),
    ("Dailymotion", ["cat", "short film"]),
    ("SoundCloud", ["ambient", "lofi"]),
    ("PeerTube", ["blender", "open source"]),
    ("Mixcloud", ["ambient", "jazz"]),
    ("Audius", ["ambient", "hip hop"]),
    ("Internet Archive", ["prelinger", "nasa"]),
    ("Wikimedia", ["video", "wildlife"]),
    ("NASA", ["earth", "apollo"]),
    ("Vimeo", ["short", "nature"]),
    ("Twitch", ["highlight", "gaming"]),
    ("Bandcamp", ["ambient", "jazz"]),
    ("Bluesky", ["video", "music"]),
    ("Tencent Video", ["猫", "纪录片"]),
    ("iQIYI", ["猫", "纪录片"]),
    ("Youku", ["猫", "纪录片"]),
    ("TED", ["science", "climate"]),
    ("Huangguo", ["甜宠", "穿越"]),
    ("Hongguo", ["甜宠", "穿越"]),
]


def call(path: str, body=None, timeout: float = 90):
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
    except Exception as e:
        return 0, {"code": type(e).__name__, "msg": str(e)}


def has_date(raw) -> bool:
    if raw is None:
        return False
    s = str(raw).strip()
    if not s:
        return False
    # Episode counters like "全51集" / "已上线 51 集" are not publish dates.
    if "\u96c6" in s and not any(ch in s for ch in "-/T:"):
        return False
    return True


def pct(n: int, d: int) -> str:
    if d <= 0:
        return "—"
    return f"{100.0 * n / d:5.1f}%"


def audit_source(name: str, keywords: list[str]) -> dict:
    items = []
    errors = []
    for q in keywords:
        st, data = call("/discover", {"source": name, "q": q, "offset": 0, "route": "auto"})
        if st != 200 or not isinstance(data, dict):
            errors.append(f"{q}: HTTP {st} {(data or {}).get('code')}")
            continue
        batch = data.get("items") or []
        if not batch:
            err = data.get("errors") or data.get("code") or "empty"
            errors.append(f"{q}: {err}")
        items.extend(batch)
        time.sleep(0.3)
    n = len(items)
    def count(pred):
        return sum(1 for it in items if pred(it))
    return {
        "source": name,
        "n": n,
        "duration": count(lambda it: isinstance(it.get("duration"), (int, float)) and it["duration"] > 0),
        "views": count(lambda it: isinstance(it.get("views"), (int, float)) and it["views"] >= 0),
        "date": count(lambda it: has_date(it.get("date"))),
        "thumb": count(lambda it: bool(it.get("thumb"))),
        "author": count(lambda it: bool((it.get("author") or "").strip())),
        "errors": errors,
    }


def main() -> int:
    st, health = call("/health")
    if st != 200:
        print(f"zm-server not reachable at {BASE} (health={st})", file=sys.stderr)
        return 1
    print(f"# Discover metadata audit against {BASE}  (health ok={health.get('ok')})")
    print()
    header = f"{'Source':<18} {'N':>4}  {'dur':>7}  {'views':>7}  {'date':>7}  {'thumb':>7}  {'author':>7}"
    print(header)
    print("-" * len(header))
    rows = []
    for name, kws in SOURCES:
        row = audit_source(name, kws)
        rows.append(row)
        print(
            f"{row['source']:<18} {row['n']:>4}  {pct(row['duration'], row['n']):>7}  "
            f"{pct(row['views'], row['n']):>7}  {pct(row['date'], row['n']):>7}  "
            f"{pct(row['thumb'], row['n']):>7}  {pct(row['author'], row['n']):>7}"
        )
        if row["errors"]:
            for e in row["errors"][:3]:
                print(f"  ! {e}")
    print()
    print("JSON summary:")
    print(json.dumps(rows, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
