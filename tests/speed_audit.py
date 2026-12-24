#!/usr/bin/env python3
"""Multi-platform download speed audit. NOT part of CI.

Starts zm-server (or uses ZM_URL), submits ~20 diverse public video/audio jobs,
records per-job peak/avg speed, and prints a summary table.

    # Auto-start release server with temp data dir:
    python3 tests/speed_audit.py

    # Against an already-running server:
    ZM_URL=http://127.0.0.1:8792 python3 tests/speed_audit.py --no-server

Needs only the Python standard library + a built `target/release/zm-server`
(or `target/debug/zm-server`). Failures that are ACCESS/PROTECTED/NO_MEDIA are
expected for login-walled samples and are listed separately from speed bugs.
"""
from __future__ import annotations

import argparse
import http.cookiejar
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BIND = "127.0.0.1:8792"

# ~20 diverse public / short samples. Prefer CC / well-known / docs-report URLs.
# Login-walled links may return ACCESS — counted separately, not as speed bugs.
SAMPLES = [
    # Video — larger YouTube exercises googlevideo multi-conn (may TIMEOUT by design)
    ("YouTube", "https://www.youtube.com/watch?v=jNQXAC9IVRw", "video"),  # Me at the Zoo
    ("YouTube", "https://www.youtube.com/watch?v=aqz-KE-bpKQ", "video"),  # Big Buck Bunny
    ("Internet Archive", "https://archive.org/details/PrelingerBroadcastIntro", "video"),
    ("Archive Direct", "https://archive.org/download/BigBuckBunny_328/BigBuckBunny_512kb.mp4", "video"),
    ("Wikimedia", "https://commons.wikimedia.org/wiki/File:Short_video_of_native_cock_and_hens.webm", "video"),
    ("TED", "https://www.ted.com/talks/ken_robinson_says_schools_kill_creativity", "video"),
    ("Dailymotion", "https://www.dailymotion.com/video/x82yrc4", "video"),
    ("Twitch (clip)", "https://clips.twitch.tv/FaintLightGullWholeWheat", "video"),
    ("Reddit", "https://www.reddit.com/r/videos/comments/6rrwyj/that_small_heart_attack/", "video"),
    ("TikTok", "https://www.tiktok.com/@yeuphimzz/video/7237370304337628442", "video"),
    ("Direct HTTPS", "https://upload.wikimedia.org/wikipedia/commons/transcoded/c/c4/Short_video_of_native_cock_and_hens.webm/Short_video_of_native_cock_and_hens.webm.480p.vp9.webm", "video"),
    ("Bilibili", "https://www.bilibili.com/video/BV1VRaN6XEbx/", "video"),
    ("Facebook", "https://www.facebook.com/100033620354545/videos/106560053808006/", "video"),
    ("X", "https://x.com/historyinmemes/status/1790637656616943991", "video"),
    ("Pinterest", "https://www.pinterest.com/pin/14073817580645581/", "video"),
    ("Huangguo", "https://huangguo.com/videos/sanliunanyoushengcun", "video"),
    # Audio / music
    ("SoundCloud", "https://soundcloud.com/csgoost/ct-10-seconds-until-round-ends", "audio"),
    ("SoundCloud", "https://soundcloud.com/alanwalker/faded", "audio"),
    ("Telegram", "https://t.me/telegram/441", "video"),
    ("Internet Archive", "https://archive.org/details/testmp3testfile", "audio"),
]

ACCESS_CODES = {
    "ACCESS",
    "PROTECTED",
    "PLAYER",
    "VERIFICATION",
    "LOGIN",
    "BLOCKED",
    "NO_MEDIA",
    "DIRECT_LINK",
    "LOCAL_ONLY",
}


def server_bin() -> Path:
    for p in (
        ROOT / "target" / "release" / "zm-server",
        ROOT / "target" / "debug" / "zm-server",
    ):
        if p.is_file() and os.access(p, os.X_OK):
            return p
    raise SystemExit("zm-server not found — build with: cargo build --release -p zm-server")


class Api:
    def __init__(self, base: str):
        self.base = base.rstrip("/") + "/api"
        jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))

    def call(self, path, body=None, timeout=60):
        req = urllib.request.Request(
            self.base + path,
            data=json.dumps(body).encode() if body is not None else None,
            headers={"X-ZM": "1", "Content-Type": "application/json"},
            method="POST" if body is not None else "GET",
        )
        try:
            with self.opener.open(req, timeout=timeout) as r:
                raw = r.read() or b"null"
                if not raw.strip().startswith((b"{", b"[", b'"')):
                    return r.status, None
                return r.status, json.loads(raw)
        except urllib.error.HTTPError as e:
            try:
                return e.code, json.loads(e.read())
            except Exception:
                return e.code, None
        except Exception as e:
            return 0, {"code": type(e).__name__}

    def health(self, timeout=3):
        st, _ = self.call("/health", timeout=timeout)
        return st


def wait_ready(api: Api, deadline: float) -> None:
    while time.time() < deadline:
        if api.health() == 200:
            return
        time.sleep(0.25)
    raise SystemExit("server did not become ready")


def download(api: Api, url: str, title: str, max_sec: float):
    """Submit one job; return dict with code, bytes, peak/avg MiB/s, duration, route."""
    st, d = api.call(
        "/jobs",
        {"urls": [url], "titles": [title], "quality": "Auto", "route": "auto"},
    )
    if not d or not d.get("jobs"):
        err = (d or {}).get("errors") or [{"code": f"HTTP{st}"}]
        return {
            "code": err[0].get("code", f"HTTP{st}"),
            "bytes": 0,
            "peak": 0.0,
            "avg": 0.0,
            "secs": 0.0,
            "route": "",
            "title": "",
            "state": "failed",
        }
    job = d["jobs"][0]
    jid = job["id"]
    route = job.get("route") or job.get("source") or ""
    started = time.time()
    end = started + max_sec
    peak = 0.0
    last_b, last_t = 0, started
    samples = []
    while time.time() < end:
        time.sleep(0.75)
        _, lst = api.call("/jobs")
        cur = next((j for j in (lst or {}).get("jobs", []) if j["id"] == jid), None)
        if not cur:
            continue
        now = time.time()
        b = int(cur.get("bytes") or 0)
        spd = float(cur.get("speed") or 0)  # bytes/s from server EMA
        if spd > 0:
            peak = max(peak, spd)
        dt = now - last_t
        if dt >= 0.5 and b >= last_b:
            inst = (b - last_b) / dt
            if inst > 0:
                peak = max(peak, inst)
                samples.append(inst)
        last_b, last_t = b, now
        if cur["state"] in ("done", "failed", "cancelled"):
            size = (cur.get("file") or {}).get("size", cur.get("bytes", 0)) or 0
            secs = max(now - started, 0.001)
            code = "OK" if cur["state"] == "done" else (cur.get("code") or cur["state"])
            avg = (size / secs) if code == "OK" and size else (sum(samples) / len(samples) if samples else 0.0)
            return {
                "code": code,
                "bytes": int(size),
                "peak": peak,
                "avg": avg,
                "secs": secs,
                "route": route or cur.get("source") or "",
                "title": cur.get("title") or job.get("title") or "",
                "state": cur["state"],
            }
    api.call(f"/jobs/{jid}/cancel", {})
    secs = max(time.time() - started, 0.001)
    return {
        "code": "TIMEOUT",
        "bytes": last_b,
        "peak": peak,
        "avg": last_b / secs,
        "secs": secs,
        "route": route,
        "title": job.get("title") or "",
        "state": "cancelled",
    }


def mib(n: float) -> str:
    return f"{n / 1048576.0:6.2f}"


def speed_ok(r: dict) -> bool:
    """Full OK, or TIMEOUT with clear multi-conn throughput on a large pull."""
    if r["code"] == "OK":
        return True
    if r["code"] == "TIMEOUT" and r["bytes"] >= 8 * 1048576 and r["peak"] >= 2 * 1048576:
        return True
    return False


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--no-server", action="store_true", help="use ZM_URL only; do not spawn zm-server")
    ap.add_argument("--bind", default=os.environ.get("ZM_BIND", DEFAULT_BIND))
    ap.add_argument("--max-sec", type=int, default=int(os.environ.get("ZM_MAX_SEC", "90")))
    ap.add_argument("--limit", type=int, default=0, help="only first N samples (0=all)")
    ap.add_argument("--json-out", default="", help="write raw results JSON to this path")
    args = ap.parse_args()

    samples = SAMPLES[: args.limit] if args.limit > 0 else SAMPLES
    proc = None
    data_dir = None
    base = os.environ.get("ZM_URL", f"http://{args.bind}").rstrip("/")

    if not args.no_server and "ZM_URL" not in os.environ:
        data_dir = tempfile.mkdtemp(prefix="zm-speed-")
        env = os.environ.copy()
        env.update(
            {
                "ZM_LOCAL": "1",
                "ZM_DATA_DIR": data_dir,
                "ZM_BIND": args.bind,
                "ZM_PER_IP_HOURLY": "5000",
                "ZM_MAX_RUNNING": env.get("ZM_MAX_RUNNING", "8"),
            }
        )
        bin_path = server_bin()
        proc = subprocess.Popen(
            [str(bin_path)],
            cwd=str(ROOT),
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        print(f"started {bin_path} on http://{args.bind} data={data_dir}", flush=True)
        base = f"http://{args.bind}"

    api = Api(base)
    try:
        wait_ready(api, time.time() + 15)
    except SystemExit:
        if proc:
            err = (proc.stderr.read() or b"").decode(errors="replace")[:800]
            proc.kill()
            print(err, file=sys.stderr)
        raise

    rows = []
    try:
        for i, (platform, url, kind) in enumerate(samples, 1):
            print(f"[{i}/{len(samples)}] {platform} ({kind}) …", flush=True)
            r = download(api, url, platform, args.max_sec)
            r["platform"] = platform
            r["kind"] = kind
            r["url"] = url
            rows.append(r)
            tag = r["code"]
            if r["code"] == "TIMEOUT" and speed_ok(r):
                tag = "TIMEOUT*"
            print(
                f"    -> {tag:<12} {mib(r['bytes'])} MiB  "
                f"peak {mib(r['peak'])} MiB/s  avg {mib(r['avg'])} MiB/s  "
                f"{r['secs']:.1f}s",
                flush=True,
            )
    finally:
        if proc:
            proc.send_signal(signal.SIGTERM)
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()

    # Summary table
    print()
    print(
        f"{'Platform':<18} {'Kind':<6} {'Result':<12} {'MiB':>7} "
        f"{'Peak':>8} {'Avg':>8} {'Sec':>6}  Title/URL"
    )
    print("-" * 100)
    ok = access = fail = 0
    by_plat: dict[str, list] = {}
    for r in rows:
        label = (r["title"] or r["url"])[:48]
        tag = r["code"]
        if r["code"] == "TIMEOUT" and speed_ok(r):
            tag = "TIMEOUT*"
        print(
            f"{r['platform']:<18} {r['kind']:<6} {tag:<12} "
            f"{mib(r['bytes'])} {mib(r['peak'])} {mib(r['avg'])} {r['secs']:6.1f}  {label}"
        )
        by_plat.setdefault(r["platform"], []).append(r)
        if speed_ok(r):
            ok += 1
        elif r["code"] in ACCESS_CODES:
            access += 1
        else:
            fail += 1

    print()
    print(f"speed-OK {ok}/{len(rows)}  |  access/expected {access}  |  other fail {fail}")
    print("(TIMEOUT* = cancelled after strong peak on a large file — speed path OK)")
    print("Peak by platform (best speed-OK job):")
    for plat, rs in sorted(by_plat.items()):
        best = max((x for x in rs if speed_ok(x)), key=lambda x: x["peak"], default=None)
        if best:
            print(f"  {plat:<18} peak {mib(best['peak'])} MiB/s  avg {mib(best['avg'])} MiB/s")
        else:
            codes = ",".join(sorted({x["code"] for x in rs}))
            print(f"  {plat:<18} no OK ({codes})")

    slow = [
        r
        for r in rows
        if speed_ok(r) and r["bytes"] >= 8 * 1048576 and r["avg"] < 0.35 * 1048576
    ]
    if slow:
        print()
        print("Slow speed-OK jobs (>8 MiB but avg < 0.35 MiB/s) — possible missing Range:")
        for r in slow:
            print(f"  {r['platform']}: avg {mib(r['avg'])} MiB/s  {r['url'][:70]}")

    if args.json_out:
        Path(args.json_out).write_text(json.dumps(rows, indent=2), encoding="utf-8")
        print(f"\nwrote {args.json_out}")

    unexplained = fail
    if unexplained > max(3, len(rows) // 3):
        sys.exit(2)


if __name__ == "__main__":
    main()
