/* ZM Universal Downloader: the one interface for Web, Desktop (apps/shell) and Mobile.
 *  - Preview: offline sample data, no network calls.
 *  - Real: talks to the ZM engine through `/api/*` (apps/server). The desktop/mobile shell runs the same server on the device.
 *    Without a server (static hosting) Real falls back to direct HTTPS files fetched by the browser.
 * Credentials stay in memory only. Language, Real/Preview mode, download method, non-secret API config and followed channels live in localStorage.
 * Pages: Downloads, Discover, Following, Library; System: API & Proxy, Settings, Logs, Updates. Real and Preview render the same pages. */
(() => {
  'use strict';
  const I = window.ZMIcons;
  const root = document.getElementById('app');

  /* ---------- i18n ---------- */
  const store = {
    get(k) { try { return localStorage.getItem(k); } catch { return null; } },
    set(k, v) { try { localStorage.setItem(k, v); } catch { /* storage may be blocked */ } },
  };
  let lang = store.get('zm.lang') || ((navigator.language || '').toLowerCase().startsWith('vi') ? 'vi' : 'en');
  const t = (en, vi) => (lang === 'vi' ? vi : en);
  const dec = (s) => (lang === 'vi' ? s : s.replace(/,/g, '.'));
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

  const PAGES = [
    ['downloads', 'Downloads', 'Tải xuống', 'Download'],
    ['discover', 'Discover', 'Khám phá', 'Compass'],
    ['following', 'Following', 'Theo dõi', 'Rss'],
    ['library', 'Library', 'Thư viện', 'Folder'],
  ];
  const SYSTEM = [
    ['api', 'API & Proxy', 'API & Proxy', 'Code'],
    ['settings', 'Settings', 'Cài đặt', 'Settings'],
    ['logs', 'Logs', 'Nhật ký', 'LogLines'],
    ['updates', 'Updates', 'Cập nhật', 'RotateCw'],
  ];

  /* ---------- sample data (deterministic, labelled as Preview) ---------- */
  const MB = 1e6, GB = 1e9;
  const sampleJobs = () => [
    { id: 1, title: '4K Mountain Landscape – Relaxing Nature Film', src: 'YouTube', scene: 0, dur: '12:08', qual: 'MP4 • 4K (2160p)', total: 1.82 * GB, bytes: 1.25 * GB, speed: 28.4 * MB, state: 'run' },
    { id: 2, title: '【4K修复】你的名字 (完整版)', src: 'Bilibili', scene: 1, dur: '24:17', qual: 'MP4 • 1080p', total: 1.36 * GB, bytes: 562 * MB, speed: 0, state: 'pause' },
    { id: 3, title: 'Aesthetic Café Vlog • Morning #cafe #vlog #daily', src: 'TikTok', scene: 2, dur: '01:02', qual: 'MP4 • 720p', total: 44.8 * MB, bytes: 34 * MB, speed: 6.2 * MB, state: 'run' },
    { id: 4, title: '上海夜景 | 城市治愈系延时', src: 'Douyin', scene: 3, dur: '00:58', qual: 'MP4 • 1080p', total: 96.4 * MB, bytes: 96.4 * MB, speed: 0, state: 'done' },
    { id: 5, title: '长相思 第一季 (Full HD)', src: 'Huangguo', scene: 4, dur: '12 ep', qual: 'MP4 • 1080p', total: 5.0 * GB, bytes: 398 * MB, speed: 0, state: 'err', reason: 'đường phát không cung cấp luồng tải được.' },
    { id: 6, title: 'Lofi Study Beats – 2 giờ nhạc tập trung', src: 'YouTube', scene: 5, dur: '2:03:11', qual: 'MP4 • 1080p', total: 2.4 * GB, bytes: 0, speed: 0, state: 'queue' },
  ];
  const DISCOVER = [
    { id: 'd1', title: 'Khám phá Vườn quốc gia Hoàng Liên – Thiên nhiên kỳ vĩ', src: 'YouTube', ch: 'Vietnam Nature', scene: 0, dur: '14:26', views: 2.4e6, age: [3, 'd'], tags: ['Thiên nhiên', 'Khám phá', 'Việt Nam', '4K'] },
    { id: 'd2', title: 'Aesthetic Café Vlog • Một ngày yên bình ở Sài Gòn', src: 'TikTok', ch: 'cafenhay', scene: 2, dur: '07:58', views: 1.1e6, age: [5, 'd'], tags: ['Café', 'Vlog', 'Sài Gòn', 'Lifestyle'] },
    { id: 'd3', title: '上海夜景 | 城市生活纪实 · 外滩与陆家嘴', src: 'Bilibili', ch: '城市记录者', scene: 3, dur: '12:03', views: 876e3, age: [6, 'd'], tags: ['城市生活', '上海', '夜景', '纪实'] },
    { id: 'd4', title: 'Ha Long Bay Travel Guide 2024 – Things to Do & Best Views', src: 'YouTube', ch: 'Travel With Liam', scene: 5, dur: '18:40', views: 3.7e6, age: [2, 'w'], tags: ['Du lịch', 'Hạ Long', 'Travel', 'Việt Nam'] },
    { id: 'd5', title: '长相思 第二季 · 精彩片段 | 小夭与涂山璟重逢', src: 'Huangguo', ch: '古装剧集精选', scene: 4, dur: '03:25', views: 2.9e6, age: [4, 'w'], tags: ['古装', '剧情', '长相思', '电视剧'] },
  ];
  const SAMPLE_CHANNELS = [
    { id: 'c1', name: 'Nature Relaxation 4K', handle: '@NatureRelaxation4K', src: 'YouTube', av: 0, cat: ['Thiên nhiên', 'Nature'], scan: 15, fresh: 3, mode: 'auto' },
    { id: 'c2', name: 'Aesthetic Café Vlog', handle: '@aestheticcafe', src: 'TikTok', av: 1, cat: ['Vlog', 'Vlog'], scan: 15, fresh: 2, mode: 'smart' },
    { id: 'c3', name: '【4K修复】你的名字', handle: '@kiminonawa_4k', src: 'Bilibili', av: 2, cat: ['Phim & Anime', 'Film & Anime'], scan: 30, fresh: 1, mode: 'notify' },
    { id: 'c4', name: '上海夜景 | 城市治愈系', handle: '@shanghai_night', src: 'Douyin', av: 3, cat: ['Du lịch', 'Travel'], scan: 15, fresh: 2, mode: 'auto' },
    { id: 'c5', name: '长相思 第一季', handle: '@changxiangsi', src: 'YouTube', av: 4, cat: ['Phim truyền hình', 'TV series'], scan: 60, fresh: 1, mode: 'smart' },
    { id: 'c6', name: 'Café & Lifestyle', handle: '@cafe_lifestyle', src: 'YouTube', av: 5, cat: ['Phong cách sống', 'Lifestyle'], scan: 30, fresh: 3, mode: 'notify' },
  ];
  const FRESH = [
    { title: 'Alps 4K – Piano Relaxing Music', ch: 'Nature Relaxation 4K', src: 'YouTube', scene: 0, dur: '12:08', q: '4K', size: 1.82 * GB, ago: [12, 'h'] },
    { title: 'Aesthetic Café Vlog #cafe', ch: 'Aesthetic Café Vlog', src: 'TikTok', scene: 2, dur: '01:02', q: '1080p', size: 44.8 * MB, ago: [13, 'h'] },
    { title: '【4K修复】你的名字 (完整版)', ch: '你的名字_4K', src: 'Bilibili', scene: 1, dur: '24:17', q: '1080p', size: 1.36 * GB, ago: [16, 'h'] },
    { title: '上海夜景 | 城市治愈系延时', ch: '上海夜景', src: 'Douyin', scene: 3, dur: '00:58', q: '1080p', size: 96.4 * MB, ago: [18, 'h'] },
  ];
  const SAMPLE_LIB = [
    { id: 'l1', kind: 'video', title: '4K Mountain Landscape – Relaxing Nature Film', src: 'YouTube', scene: 0, dur: '12:08', when: ['Hôm nay 14:26', 'Today 14:26'], ts: 8, size: 1.82 * GB, folder: 'Video/Thiên nhiên', res: '4K (2160p)', tags: ['4K', 'Thiên nhiên', 'Thư giãn'] },
    { id: 'l2', kind: 'video', title: '【4K修复】你的名字 (完整版)', src: 'Bilibili', scene: 1, dur: '24:17', when: ['Hôm nay 13:57', 'Today 13:57'], ts: 7, size: 1.36 * GB, folder: 'Video/Phim', res: '1080p', tags: ['Anime'] },
    { id: 'l3', kind: 'video', title: 'Aesthetic Café Vlog • #vlog #daily', src: 'TikTok', scene: 2, dur: '01:02', when: ['Hôm nay 11:20', 'Today 11:20'], ts: 6, size: 44.8 * MB, folder: 'Video/Vlog', res: '720p', tags: ['Vlog', 'Café'] },
    { id: 'l4', kind: 'video', title: '上海夜景 | 城市治愈系延时', src: 'Douyin', scene: 3, dur: '00:58', when: ['Hôm qua 21:14', 'Yesterday 21:14'], ts: 5, size: 96.4 * MB, folder: 'Video/Thành phố', res: '1080p', tags: ['Timelapse'] },
    { id: 'l5', kind: 'video', title: '长相思 第一季 (Full HD)', src: 'Huangguo', scene: 4, dur: '12 ep', when: ['Hôm qua 19:03', 'Yesterday 19:03'], ts: 4, size: 18.6 * GB, folder: 'Video/Phim bộ', res: '1080p', tags: ['Series'] },
    { id: 'l6', kind: 'video', title: 'Ocean Waves & Relaxing Music', src: 'YouTube', scene: 5, dur: '08:34', when: ['01/04/2025 16:27', '04/01/2025 16:27'], ts: 3, size: 1.24 * GB, folder: 'Video/Thư giãn', res: '1080p', tags: ['Ambient'] },
    { id: 'l7', kind: 'audio', title: 'Forest Ambience – Birds and Wind', src: 'YouTube', scene: 6, dur: '04:29', when: ['30/03/2025 09:41', '03/30/2025 09:41'], ts: 2, size: 689 * MB, folder: 'Audio/Âm thanh nền', res: 'M4A', tags: ['Ambient'] },
    { id: 'l8', kind: 'video', title: 'Sunset Timelapse 4K', src: 'YouTube', scene: 7, dur: '03:11', when: ['29/03/2025 18:06', '03/29/2025 18:06'], ts: 1, size: 512 * MB, folder: 'Video/Time-lapse', res: '4K (2160p)', tags: ['Timelapse'] },
  ];
  const API_LOG = [
    ['GET', 'api.ipify.org (via proxy)', '14:27:36', 200], ['GET', 'www.youtube.com/watch (via proxy)', '14:26:11', 200], ['GET', 'www.tiktok.com/@user/video (via proxy)', '14:24:58', 200],
    ['GET', 'vm.tiktok.com (via proxy)', '14:21:07', 200], ['GET', 'api.ipify.org (via proxy)', '14:19:12', 200],
  ];
  const LOGS = [
    ['info', 'queue', 'task 1 started (preview)'], ['info', 'net', 'preview mode: network disabled'], ['warn', 'storage', 'preview sandbox, no files written'],
    ['info', 'discover', 'sample catalog loaded: 5 items'], ['info', 'watch', 'auto sync enabled, every 15 min (simulated)'],
  ];

  /* ---------- state ---------- */
  const S = {
    page: 'downloads',
    compact: false,
    mode: 'preview', channels: structuredClone(SAMPLE_CHANNELS), lib: structuredClone(SAMPLE_LIB),
    jobs: sampleJobs(), nextId: 7, filter: 0, method: (['Auto', 'HTTPS', 'Native', 'Autolink'].includes(store.get('zm.method')) ? store.get('zm.method') : 'Auto'), urlText: '', err: '', toast: '',
    dq: '', dPlat: 'all', dRank: 'trending', dView: 'list',
    autoSync: true, freq: 15, wFilter: 'all', checked: new Set(),
    lTab: 'video', lQ: '', lSrc: 'all', lSort: 'new', lSel: 'l1',
    sel: { page: '', ids: new Set(), anchor: null }, // multi-select of the list pages (see "multi-select" below)
    apiTab: 'config', provider: 'zm', showKey: false, showTok: false, showPass: false, ping: 128, apiOk: true, apiLog: [],
    pxOk: false, pxPing: 0, pxIp: '', pxMsg: '',
    // Network proxy for downloads and searches. Credentials live in S.secrets only (memory, never persisted).
    px: { on: false, type: 'http', host: '', port: '', user: '' },
    // ZM Autolink is the default provider; its preset mirrors the engine defaults.
    cfg: {
      zm: { name: 'ZM Autolink', url: 'https://api.zm.io.vn', ep: '/v1/social/autolink', method: 'POST', keyHeader: 'apikey', bearer: false, headers: [['Content-Type', 'application/json']] },
      custom: { name: 'Custom REST Provider', url: 'https://api.example.invalid', ep: '/v1/download', method: 'POST', keyHeader: 'Authorization', bearer: true, headers: [['Accept', 'application/json'], ['Content-Type', 'application/json']] },
    },
    set: { pasteDownload: store.get('zm.pasteDownload') !== 'false', conc: 3, resume: true, quality: '1080p', startup: true },
    upChecked: false, upInfo: null, upNotify: false, logLevel: 'all', gq: '', dlg: null, secrets: {}, // in-memory only, never persisted
    srv: null, dres: null, apiMsg: '', seen: new Set(), // srv: null = connecting, false = no server, object = /api/health
    // Local/app cookie import (never shown on a public server). Values never stay in S — only domain status.
    cookies: { items: [], domain: 'youtube.com', text: '', header: true, msg: '', busy: false },
    toastAct: null, // optional { act, label } button inside the toast (e.g. open Settings cookies)
    seenFail: new Set(), // job ids already notified as failed (syncJobs must not re-toast every poll)
    toldAccess: false, // ACCESS cookie toast: once per session
  };

  const isReal = () => S.mode === 'real';
  // Followed channels of the Real mode survive a restart (the browser or the app WebView keeps them).
  const CH_KEY = 'zm.following';
  const loadChannels = () => { try { const v = JSON.parse(store.get(CH_KEY) || '[]'); return Array.isArray(v) ? v.filter((c) => c && /^c[\w-]+$/.test(c.id) && typeof c.name === 'string').map((c) => ({
    ...c, cat: Array.isArray(c.cat) && c.cat.length === 2 ? c.cat : ['—', '—'],
    pending: Array.isArray(c.pending) ? c.pending.filter(x => x && typeof x.url === 'string') : [],
    seen: Array.isArray(c.seen) ? c.seen.slice(0, 80) : undefined,
    items: Array.isArray(c.items) ? c.items.slice(0, 20) : [],
  })) : []; } catch { return []; } };
  const FOLLOW_PREF = 'zm.following.prefs';
  const followID = () => 'c' + Array.from(crypto.getRandomValues(new Uint32Array(4)), (n) => n.toString(16).padStart(8, '0')).join('');
  const followFreq = (n) => [5, 15, 30, 60, 360, 1440].includes(+n) ? +n : 15;
  const loadFollowPrefs = () => {
    try { const p = JSON.parse(store.get(FOLLOW_PREF) || '{}') || {}; S.autoSync = p.autoSync !== false; S.freq = followFreq(p.freq); }
    catch { S.autoSync = true; S.freq = 15; }
  };
  let followMemoryOnly = false;
  const saveFollowing = () => {
    if (!isReal()) return;
    const data = JSON.stringify(S.channels), prefs = JSON.stringify({ autoSync: S.autoSync, freq: S.freq });
    store.set(CH_KEY, data); store.set(FOLLOW_PREF, prefs);
    followMemoryOnly = store.get(CH_KEY) !== data || store.get(FOLLOW_PREF) !== prefs;
  };
  const followURL = (raw) => {
    try {
      const u = new URL(raw);
      if (!/^https?:$/.test(u.protocol) || u.username || u.password || (u.port && u.protocol === 'http:') || privateHost(u.hostname)) return null;
      u.hash = ''; return u;
    } catch { return null; }
  };
  const youtubeCollection = (raw) => {
    const u = followURL(raw);
    if (!u || !['youtube.com', 'www.youtube.com', 'm.youtube.com'].includes(u.hostname)) return '';
    const list = u.searchParams.get('list');
    if (list && /^[\w-]{8,100}$/.test(list) && ['/playlist', '/watch'].includes(u.pathname)) return 'https://www.youtube.com/playlist?list=' + list;
    const m = u.pathname.match(/^\/(@[\w.%~-]+|(?:channel|user|c)\/[\w.%~-]+)(?:\/(?:featured|videos|shorts|streams))?\/?$/i);
    return m ? 'https://www.youtube.com/' + m[1] + (u.pathname.match(/\/(shorts|streams)\/?$/i)?.[0].replace(/\/$/, '') || '/videos') : '';
  };
  const youtubeVideo = (raw) => {
    const u = followURL(raw);
    if (!u) return '';
    const id = u.hostname === 'youtu.be' ? u.pathname.slice(1)
      : ['youtube.com', 'www.youtube.com', 'm.youtube.com'].includes(u.hostname)
        ? (u.pathname === '/watch' ? u.searchParams.get('v') : u.pathname.match(/^\/(?:shorts|live)\/([\w-]+)\/?$/)?.[1]) : '';
    return id && /^[\w-]{11}$/.test(id) ? id : '';
  };
  const scanUrl = (raw) => youtubeCollection(raw) || followURL(raw)?.href || '';
  // Establish a baseline without calling old items new. Without overlap (e.g. a reordered or
  // truncated collection), use the new list as a baseline rather than guessing publication order.
  const applyFollowingScan = (c, hits) => {
    const dedup = new Set();
    const entries = hits.flatMap((h) => {
      const youtube = !!youtubeCollection(c.url);
      const id = h && !h.restricted && (youtube ? youtubeVideo(h.url) : followURL(h.url)?.href);
      if (!id || dedup.has(id)) return [];
      dedup.add(id);
      return [{ id, url: youtube ? 'https://www.youtube.com/watch?v=' + id : id, title: String(h.title || id).slice(0, 180), sec: Number(h.duration) || 0 }];
    }).slice(0, 80);
    if (!entries.length) return null;
    const was = new Set(c.seen || []);
    const anchor = entries.findIndex((x) => was.has(x.id));
    const displayed = new Set((c.items || []).map((x) => x.id));
    const playlist = youtubeCollection(c.url).includes('/playlist?');
    const added = (!was.size || anchor < 0 ? [] : playlist || !youtubeCollection(c.url) ? entries : entries.slice(0, anchor))
      .filter((x) => !was.has(x.id) && !displayed.has(x.id));
    c.items = added.concat(c.items || []).slice(0, 20);
    c.seen = [...new Set([...dedup].slice(0, 80).concat(c.seen || []))].slice(0, 80);
    return { added, count: added.length, reset: was.size > 0 && anchor < 0 };
  };
  let followBusy = false, followNext = 0, followManual = false;
  const scanFollowing = async (force = false) => {
    if (force) {
      S.channels.forEach((c) => { if (scanUrl(c.url)) c.scanAt = 0; });
      followManual = true;
    }
    const now = Date.now();
    if (!srvOn() || followBusy || now < followNext || (document.hidden && !followManual) || (!S.autoSync && !followManual)) return;
    const c = S.channels.filter((x) => scanUrl(x.url) && (!x.scanAt || (S.autoSync && now - x.scanAt >= S.freq * 60_000)))
      .sort((a, b) => (a.scanAt || 0) - (b.scanAt || 0))[0];
    const refresh = () => { if (S.page === 'following' && canRefresh() && !S.dlg) render(); };
    if (!c) { if (followManual) { followManual = false; refresh(); } return; }
    const url = scanUrl(c.url);
    const generation = c.scanGeneration;
    followBusy = true; followNext = now + 5000;
    c.scanAt = now; saveFollowing(); refresh();
    try {
      // Only an explicit per-channel opt-in may enqueue new results.
      const auto = c.autoDownload === true;
      const collection = ['TikTok','Douyin','Instagram','Facebook','Bilibili'].includes(platformOf(new URL(url)));
      const r = collection ? await api('/collections','POST',{url,limit:80})
        : await api('/discover', 'POST', { source: 'All', q: url, offset: 0, route: 'native' });
      if (!isReal() || !S.channels.includes(c) || scanUrl(c.url) !== url || c.scanGeneration !== generation) return;
      const result = applyFollowingScan(c, Array.isArray(r?.items) ? r.items : []);
      c.scanError = result ? '' : 'NO_MEDIA';
      if (result) { c.lastOK = Date.now(); c.rebased = result.reset; }
      if (auto && c.autoDownload && result && !result.reset && !followMemoryOnly) {
        const known = bulk.known();
        const pending = [...(c.pending || []), ...result.added].filter(x => {
          const id = bulk.key(x.url);
          return id && !known.has(id) && known.add(id);
        });
        c.pending = pending;
        saveFollowing();
        if (pending.length) {
          const active = () => S.channels.includes(c) && c.autoDownload && c.scanGeneration === generation && scanUrl(c.url) === url && (S.autoSync || followManual);
          const r = await bulk.enqueue(pending,qualityOf(),null,active);
          if (active()) {
            c.pending = pending.filter(x => !r.accepted.has(bulk.key(x.url)));
            if (r.bad) c.scanError = r.first || 'CONNECT';
          }
        }
      }
    } catch (e) {
      if (isReal() && S.channels.includes(c) && scanUrl(c.url) === url) c.scanError = e.code || 'CONNECT';
    } finally { followBusy = false; saveFollowing(); refresh(); }
  };
  const LIMIT = 512 * 1024 * 1024; // browser memory guard for Real HTTPS downloads

  /* ---------- Discover cache ----------
   * The last search (keyword, platform, ranking, view, results with partial errors, scroll, time) lives in memory (S) and in
   * localStorage, so switching pages or reloading brings the same list back. Only the last search is kept, at most D_MAX items. */
  const DKEY = 'zm.discover.v1', D_MAX = 200, D_STALE = 3 * 60 * 1000, D_LIVE_MAX = 1000; // D_LIVE_MAX: infinite scroll stops here (memory and DOM size)
  let dScroll = 0, dSaveTimer = 0, dSeq = 0; // dSeq: id of the newest search, so an older answer never overwrites a newer one
  const discoverSnapshot = () => {
    const d = S.dres, cut = !!d && d.items.length > D_MAX;
    return { v: 1, dq: S.dq, dPlat: S.dPlat, dRank: S.dRank, dView: S.dView, scroll: Math.round(dScroll),
      res: d && d.items.length ? { q: d.q, plat: d.plat, items: d.items.slice(0, D_MAX), next: cut ? null : d.next ?? null, cursors: cut ? null : d.cursors || null, done: !cut && d.next == null, errors: d.errors || [], ts: d.ts || Date.now() } : null };
  };
  const saveDiscover = (now) => {
    clearTimeout(dSaveTimer);
    const run = () => {
      const snap = discoverSnapshot();
      try {
        if (!snap.dq && !snap.res && snap.dPlat === 'all' && snap.dRank === 'trending' && snap.dView === 'list') { localStorage.removeItem(DKEY); return; }
        try { localStorage.setItem(DKEY, JSON.stringify(snap)); } catch { // quota: keep the settings, drop the list
          snap.res = null; localStorage.setItem(DKEY, JSON.stringify(snap));
        }
      } catch { /* storage may be blocked or full */ }
    };
    if (now) run(); else dSaveTimer = setTimeout(run, 400);
  };
  const loadDiscover = () => {
    try {
      const j = JSON.parse(store.get(DKEY) || 'null');
      if (!j || j.v !== 1) return;
      if (typeof j.dq === 'string') S.dq = j.dq.slice(0, 8192);
      if (DISCOVER_SOURCES.some(([v]) => v === j.dPlat)) S.dPlat = j.dPlat;
      if (['trending', 'views', 'new', 'long', 'short'].includes(j.dRank)) S.dRank = j.dRank;
      if (['grid', 'list'].includes(j.dView)) S.dView = j.dView;
      dScroll = Number.isFinite(+j.scroll) ? Math.max(0, +j.scroll) : 0;
      const r = j.res;
      if (r && Array.isArray(r.items)) {
        const items = r.items.filter((x) => x && typeof x === 'object' && typeof x.title === 'string').slice(0, D_MAX);
        const cur = r.cursors && typeof r.cursors === 'object' && !Array.isArray(r.cursors) ? r.cursors : null;
        const next = Number.isFinite(r.next) ? r.next : null;
        if (items.length) S.dres = { items, next, cursors: cur, done: r.done === undefined ? next == null : !!r.done && next == null, moreErr: '', errors: Array.isArray(r.errors) ? r.errors : [], q: String(r.q || ''), plat: String(r.plat || 'all'), ts: +r.ts || 0, loading: false, err: '' };
      }
    } catch { /* corrupted entry: start empty */ }
  };
  // Forget the results and the keyword (and the saved copy). `prefs` also puts platform, ranking and view back to the defaults.
  const clearDiscover = (prefs) => {
    dSeq += 1; clearTimeout(discoverTimer); clearTimeout(dSaveTimer);
    S.dres = null; S.dq = ''; dScroll = 0;
    if (prefs) { S.dPlat = 'all'; S.dRank = 'trending'; S.dView = 'list'; }
    try { localStorage.removeItem(DKEY); } catch { /* storage may be blocked */ }
  };


  /* ---------- ZM server (Real mode) ---------- */
  const REASONS = {
    URL: ['Invalid URL.', 'Liên kết không hợp lệ.'], HTTPS: ['Only https:// links are accepted.', 'Chỉ nhận liên kết https://.'],
    PRIVATE: ['Private hosts are blocked.', 'Đã chặn địa chỉ mạng nội bộ.'], DUP: ['Already in the list.', 'Đã có trong danh sách.'],
    RATE: ['Too many requests. Try again later.', 'Quá nhiều yêu cầu. Hãy thử lại sau.'],
    QUEUE_FULL: ['The waiting queue is full. Wait for some downloads to start.', 'Hàng đợi đã đầy. Hãy đợi bớt lượt tải bắt đầu.'],
    LIMIT: ['The file is larger than this server allows.', 'Tệp lớn hơn giới hạn của máy chủ.'],
    DISK: ['The server storage is full. Try again later.', 'Kho lưu trữ của máy chủ đã đầy. Hãy thử lại sau.'],
    INTERRUPTED: ['The app was closed before this finished. Retry to start again.', 'Ứng dụng đã đóng trước khi tải xong. Bấm thử lại để tải lại.'],
    UPDATE_FEED: ['Could not read the update feed.', 'Không đọc được nguồn cập nhật.'],
    CSRF: ['Request rejected. Reload the page.', 'Yêu cầu bị từ chối. Hãy tải lại trang.'],
    API_KEY: ['Enter your API key in API & Proxy, then retry.', 'Nhập khóa tại API & Proxy, sau đó thử lại.'],
    KEY_FORMAT: ['Check the key for spaces or line breaks.', 'Kiểm tra khoảng trắng hoặc xuống dòng trong khóa.'],
    API_URL: ['Use an HTTPS origin and relative paths.', 'Nhập máy chủ HTTPS và đường dẫn tương đối.'],
    API_HEADER: ['Invalid authentication header.', 'Header xác thực không hợp lệ.'],
    API_MAP: ['Check the response field mapping.', 'Kiểm tra tên trường trong phản hồi API.'],
    API_JSON: ['Invalid JSON response.', 'API trả về JSON không hợp lệ.'],
    API_REJECTED: ['Provider rejected the request.', 'Nhà cung cấp từ chối yêu cầu.'],
    API_401: ['The provider rejected the API key.', 'Dịch vụ API từ chối khóa đã nhập.'],
    401: ['The source requires authentication.', 'Nguồn yêu cầu đăng nhập.'], 402: ['Payment required.', 'Nguồn yêu cầu thanh toán.'],
    403: ['The source refused the download (403). The link may have expired, or the site blocks this network or region. Retry later or use a proxy.', 'Nguồn từ chối cho tải (403). Liên kết có thể đã hết hạn hoặc trang chặn mạng/khu vực này. Thử lại sau hoặc dùng proxy.'],
    BLOCKED: ['Network blocked (403/401 or IP). Change IP / proxy, or try Autolink.', 'Bị chặn mạng (403/401 hoặc IP). Đổi IP / proxy, hoặc thử Autolink.'],
    BOT: ['Blocked as bot / IP. Change IP or use a proxy, then retry.', 'Bị chặn bot / IP. Đổi IP hoặc dùng proxy rồi thử lại.'],
    429: ['Rate limited. Wait, change IP or use a proxy, then retry.', 'Bị giới hạn tốc độ. Chờ, đổi IP hoặc dùng proxy rồi thử lại.'],
    HLS_LIVE: ['Live streams cannot be downloaded.', 'Không tải được luồng phát trực tiếp.'],
    REDIRECT: ['The source redirected somewhere that is not allowed.', 'Nguồn chuyển hướng tới nơi không được phép.'],
    SIZE: ['The transfer ended early or the size did not match. Retry.', 'Tệp tải về bị ngắt hoặc sai kích thước. Hãy thử lại.'],
    HTTP: ['The source answered with an unexpected response.', 'Nguồn trả về phản hồi không mong đợi.'],
    404: ['File not found.', 'Không tìm thấy tệp trên máy chủ nguồn.'], TIMEOUT: ['Request timed out.', 'Yêu cầu đã hết thời gian chờ.'],
    SERVER: ['The source server is temporarily unavailable.', 'Máy chủ nguồn tạm thời không phản hồi.'],
    DNS: ['Could not reach the source.', 'Không kết nối được tới nguồn.'], NET: ['Could not reach the source.', 'Không kết nối được tới nguồn.'], CONNECT: ['Could not reach the source.', 'Không kết nối được tới nguồn.'],
    NO_MEDIA: ['No playable media matched this keyword. Try another word or paste a link.', 'Từ khóa này không có video/audio phù hợp. Thử từ khóa khác hoặc dán link.'],
    DASH_LAYOUT: ['This DASH layout is not supported.', 'Chưa hỗ trợ kiểu chia đoạn DASH này.'],
    NO_SOURCE: ['Could not extract media from this page. Check the link or try Autolink.', 'Không lấy được tệp từ trang này. Kiểm tra link hoặc thử Autolink.'],
    EXTRACT: ['Could not extract media from this page. Check the link or try Autolink.', 'Không lấy được tệp từ trang này. Kiểm tra link hoặc thử Autolink.'],
    PLAYER: ['The page did not expose a public media stream (usually VIP, DRM, or app-only signed playback — cookies cannot unlock this).', 'Trang phát không cung cấp luồng công khai (thường là VIP, DRM hoặc chỉ phát trong ứng dụng có chữ ký — cookie không mở được).'],
    SEPARATE_AV: ['Only silent video tracks available.', 'Nguồn chỉ trả video tách âm thanh.'], NO_AUDIO: ['No supported audio track available.', 'Không tìm thấy luồng âm thanh phù hợp.'],
    FORMAT: ['No format matches this quality. Switch quality to Auto, or try another level.', 'Không có định dạng phù hợp chất lượng này. Hãy chuyển chất lượng sang Auto, hoặc thử mức khác.'],
    MUX: ['Could not combine the media tracks. Try a different quality.', 'Không ghép được hình và tiếng. Hãy thử chất lượng khác.'],
    MEDIA_EXPIRED: ['Check the URL again to refresh the download link.', 'Kiểm tra lại URL để lấy liên kết tải mới.'],
    UNAVAILABLE: ['This item is unavailable.', 'Nội dung không còn khả dụng.'], ACCESS: ['Login required: this item is private, members-only, or truly age-gated behind a sign-in wall, so it cannot be downloaded anonymously. (IP/bot blocks use a different error — try proxy / change IP.)', 'Cần đăng nhập: nội dung riêng tư, chỉ hội viên, hoặc giới hạn tuổi thật sự đòi tài khoản — không tải ẩn danh được. (Chặn IP/bot báo lỗi khác — hãy thử proxy / đổi IP.)'],
    VERIFICATION: ['Captcha / human check required. Open in browser, or retry with another IP / proxy.', 'Cần captcha / xác minh. Mở trình duyệt, hoặc thử IP / proxy khác.'],
    PROTECTED: ['DRM-protected or encrypted stream (Widevine / FairPlay / paid VIP decryption): it cannot be downloaded.', 'Luồng được bảo vệ DRM (Widevine / FairPlay) hoặc mã hóa VIP trả phí: không thể tải.'],
    COOKIE_DOMAIN: ['Enter a valid site domain (for example youtube.com).', 'Nhập tên miền hợp lệ (ví dụ youtube.com).'],
    COOKIE_FORMAT: ['Could not parse cookies. Paste Netscape cookies.txt or a Cookie header (name=value; …).', 'Không đọc được cookie. Dán Netscape cookies.txt hoặc header Cookie (name=value; …).'],
    COOKIE_EMPTY: ['No cookies found in the pasted text.', 'Không thấy cookie trong nội dung đã dán.'],
    COOKIE_LIMIT: ['Too many cookies or the paste is too large.', 'Quá nhiều cookie hoặc nội dung dán quá lớn.'],
    PLAYLIST: ['Search for this playlist in Discover to choose videos.', 'Hãy tìm danh sách phát trong Khám phá để chọn video.'],
    PUBLIC_SEARCH: ['Public search is temporarily unavailable. Paste the video page URL.', 'Tìm công khai tạm không dùng được. Hãy dán URL trang video.'],
    TELEGRAM_SCOPE: ['Enter a public channel and a keyword, e.g. @telegram video.', 'Nhập tên kênh công khai và từ khóa, ví dụ @telegram video.'],
    TELEGRAM_PREVIEW: ['This channel has no accessible public web preview.', 'Không mở được trang xem trước công khai của kênh này.'],
    DIRECT_LINK: ['Keyword search is not available here. Paste a post or video link instead.', 'Không tìm bằng từ khóa trên nền tảng này. Hãy dán liên kết bài đăng hoặc video.'],
    KEYWORD: ['Enter 1–180 characters.', 'Nhập từ khóa từ 1 đến 180 ký tự.'], IO: ['The server could not write the file.', 'Máy chủ không ghi được tệp.'],
    GONE: ['The file has expired on the server.', 'Tệp đã hết hạn trên máy chủ.'], STATE: ['This action does not apply right now.', 'Thao tác này hiện không áp dụng.'],
    NOT_FOUND: ['Not found (it may have expired).', 'Không tìm thấy (có thể đã hết hạn).'],
    LOCAL_ONLY: ['Only the desktop app can open folders on this device.', 'Chỉ ứng dụng trên máy mới mở được thư mục trên thiết bị.'],
    UNSUPPORTED: ['This device cannot open the folder from the app.', 'Thiết bị này không mở được thư mục từ ứng dụng.'],
    REVEAL: ['Could not open the file manager.', 'Không mở được trình quản lý tệp.'],
    CLIPBOARD: ['Could not read the clipboard.', 'Không đọc được bộ nhớ tạm.'],
    CLIPBOARD_LIMIT: ['The clipboard text is too large to paste.', 'Nội dung bộ nhớ tạm quá lớn để dán.'],
    PROXY: ['Enter a valid proxy (http, socks5), for example host and port.', 'Nhập proxy hợp lệ (http, socks5), ví dụ máy chủ và cổng.'],
    PROXY_PRIVATE: ['This server does not connect to private or local proxy addresses.', 'Máy chủ không kết nối tới địa chỉ proxy nội bộ.'],
  };
  // Where an anonymous download often fails (login wall, bot check, DRM): Discover says so before you try.
  const RISKY = new Set(['Facebook', 'Instagram', 'Threads', 'X', 'Pinterest', 'Reddit', 'Telegram', 'Douyin', 'Kuaishou', 'Xiaohongshu', 'Weibo', 'Xigua Video', 'Mango TV', 'Tencent Video', 'iQIYI', 'Youku', 'Hongguo', 'Vimeo']);
  const reasonOf = (code) => { const r = REASONS[code]; return r ? t(r[0], r[1]) : `${t('Error', 'Lỗi')} ${code || ''}`.trim(); };
  async function api(path, method = 'GET', body, signal) {
    const r = await fetch('/api' + path, {
      method, signal, credentials: 'same-origin', cache: 'no-store',
      headers: { 'X-ZM': '1', ...(body ? { 'Content-Type': 'application/json' } : {}) },
      body: body ? JSON.stringify(body) : undefined,
    });
    let data = null;
    try { data = await r.json(); } catch { /* empty or non-JSON body */ }
    if (!(method === 'GET' && path === '/jobs') && path !== '/health') logApi(method, '/api' + path, r.status);
    if (r.ok || (data && (data.jobs || data.errors))) return data;
    const e = new Error(data && data.code ? data.code : 'HTTP ' + r.status);
    e.code = data && data.code ? data.code : 'HTTP' + r.status;
    throw e;
  }
  const srvOn = () => isReal() && !!S.srv;
  const qualityOf = () => ({ '2160p': '4K' }[S.set.quality] || S.set.quality);
  const pxValid = () => S.px.on && /^[^\s/@:?#]+$/.test(S.px.host.trim()) && /^\d{1,5}$/.test(S.px.port.trim()) && +S.px.port >= 1 && +S.px.port <= 65535;
  const pxUrl = () => {
    const { type, host, port, user } = S.px, pass = S.secrets.pxpass || '';
    const auth = user ? `${encodeURIComponent(user)}${pass ? ':' + encodeURIComponent(pass) : ''}@` : '';
    return `${type === 'socks5' ? 'socks5h' : type}://${auth}${host.trim()}:${port.trim()}`;
  };
  const apiPayload = () => {
    const out = pxValid() ? { proxy: pxUrl() } : {};
    const apiKey = (S.secrets.apikey || '').trim();
    if (apiKey) { const C = S.cfg[S.provider]; Object.assign(out, { apiKey, apiBase: C.url, apiEndpoint: C.ep, apiHeader: C.keyHeader }); }
    return out;
  };
  // Non-secret API connection fields (URL / endpoint / headers). Keys stay in S.secrets only.
  const CFG_KEY = 'zm.api.cfg';
  const saveApiCfg = () => {
    store.set(CFG_KEY, JSON.stringify({
      provider: S.provider,
      zm: { url: S.cfg.zm.url, ep: S.cfg.zm.ep, method: S.cfg.zm.method, headers: S.cfg.zm.headers },
      custom: { url: S.cfg.custom.url, ep: S.cfg.custom.ep, method: S.cfg.custom.method, headers: S.cfg.custom.headers },
    }));
  };
  const loadApiCfg = () => {
    try {
      const v = JSON.parse(store.get(CFG_KEY) || 'null');
      if (!v || typeof v !== 'object') return;
      if (v.provider === 'zm' || v.provider === 'custom') S.provider = v.provider;
      for (const k of ['zm', 'custom']) {
        const c = v[k];
        if (!c || !S.cfg[k]) continue;
        if (typeof c.url === 'string') S.cfg[k].url = c.url;
        if (typeof c.ep === 'string') S.cfg[k].ep = c.ep;
        if (c.method === 'GET' || c.method === 'POST') S.cfg[k].method = c.method;
        if (Array.isArray(c.headers)) S.cfg[k].headers = c.headers.map((h) => [String((h && h[0]) || ''), String((h && h[1]) || '')]);
      }
    } catch { /* ignore bad cache */ }
  };
  loadApiCfg();
  // Download route options. Auto is labelled "Standard / Tải tiêu chuẩn" (footer + Settings).
  const methodOpts = () => {
    const all = [['Auto', t('Standard', 'Tải tiêu chuẩn')], ['HTTPS', 'HTTPS'], ['Native', 'Native'], ['Autolink', 'ZM Autolink']];
    if (srvOn()) return all;
    return all.filter(([k]) => k === 'Auto' || k === 'HTTPS' || k === S.method);
  };
  const logApi = (m, p, c) => { S.apiLog.unshift({ m, p, tm: new Date().toLocaleTimeString(lang === 'vi' ? 'vi-VN' : 'en-US'), c }); S.apiLog.length = Math.min(S.apiLog.length, 30); };
  const SRV_STATE = { queued: 'queue', running: 'run', paused: 'pause', done: 'done', failed: 'err', cancelled: 'err' };
  // Length of results sent from Discover (by URL), so Downloads and Library can show it too.
  const DURS = (() => { try { return JSON.parse(store.get('zm.durs') || '{}') || {}; } catch { return {}; } })();
  const rememberDur = (url, sec) => {
    if (!url || !(sec > 0)) return;
    delete DURS[url]; DURS[url] = Math.round(sec);
    const keys = Object.keys(DURS);
    keys.slice(0, Math.max(0, keys.length - 300)).forEach((k) => delete DURS[k]);
    store.set('zm.durs', JSON.stringify(DURS));
  };
  const durOf = (url) => (DURS[url] > 0 ? fmtDur(DURS[url]) : '—');
  // Audio results (audio formats or audio-only platforms) have no video resolution to show.
  const AUDIO_EXT = /^(m4a|mp3|ogg|opus|wav|flac|aac)$/i;
  const qualOf = (v) => (v.quality === 'Audio' || AUDIO_SRC.has(v.source) || (v.file && AUDIO_EXT.test(v.file.ext || '')) ? 'Audio' : v.quality);
  const mapJob = (v) => ({
    id: v.id, srv: true, real: true, interrupted: v.code === 'INTERRUPTED', title: v.title, src: v.source, scene: v.id, dur: durOf(v.url),
    qual: v.file ? `${String(v.file.ext || '').toUpperCase() || 'FILE'} • ${qualOf(v)}` : `${qualOf(v)} • ${v.route}`, thumb: v.thumb || '',
    total: Number(v.total) > 0 ? Number(v.total) : 0, bytes: Number(v.bytes) || 0, speed: Number(v.speed) || 0, state: SRV_STATE[v.state] || 'queue',
    reason: v.state === 'failed' ? reasonOf(v.code) : v.state === 'cancelled' ? t('Cancelled.', 'Đã hủy.') : '',
    url: v.url, file: v.file, expires: v.expiresAt, created: v.createdAt,
    prio: !!v.priority, qpos: v.queuePos || 0,
  });
  const kindOfExt = (e) => (/^(m4a|mp3|ogg|opus|wav|flac|aac)$/i.test(e) ? 'audio' : /^(jpe?g|png|gif|webp)$/i.test(e) ? 'image' : 'video');
  const libOf = (j) => {
    const when = new Date(j.created * 1000), until = j.expires ? new Date(j.expires * 1000).toLocaleTimeString(lang === 'vi' ? 'vi-VN' : 'en-US', { hour: '2-digit', minute: '2-digit' }) : '';
    return {
      id: 'r' + j.id, jid: j.id, kind: kindOfExt(j.file.ext), title: j.title, src: j.src, scene: j.id, dur: j.dur || '—',
      when: [when.toLocaleString('vi-VN'), when.toLocaleString('en-US')], ts: j.created * 1000, size: j.file.size,
      folder: until ? `${t('Server until', 'Máy chủ đến')} ${until}` : t('Server', 'Máy chủ'), res: String(j.file.ext || '').toUpperCase(), tags: [],
      blobUrl: `/api/jobs/${j.id}/file`, playUrl: `/api/jobs/${j.id}/file?inline=1`, fname: j.file.name, thumb: j.thumb || '', ext: String(j.file.ext || '').toLowerCase(), url: j.url || '',
    };
  };
  // Re-read the free disk space (and the optional server quota) after files come or go.
  const refreshStorage = () => { if (S.srv) api('/health').then((h) => { if (S.srv && h) { S.srv.disk = h.disk; S.srv.quota = h.quota; render(); } }).catch(() => {}); };
  let syncing = false;
  let failToastAt = 0; // debounce non-ACCESS fail toasts across rapid sync ticks
  async function syncJobs(first) {
    if (!srvOn() || syncing) return;
    syncing = true;
    let data;
    try { data = await api('/jobs'); } catch { syncing = false; return; }
    syncing = false;
    if (!srvOn()) return;
    S.jobs = data.jobs.map(mapJob).reverse();
    // One toast per sync batch for newly failed jobs — never once-per-job spam, never every poll.
    let failCode = null;
    for (const j of S.jobs) {
      if (j.state === 'err' && j.srv && !first && !S.seenFail.has(j.id)) {
        S.seenFail.add(j.id);
        const raw = data.jobs.find((x) => x.id === j.id) || {};
        if (raw.state === 'cancelled') continue;
        const code = raw.code;
        if (!failCode && code) failCode = code;
      }
      if (j.state !== 'done' || S.seen.has(j.id)) continue;
      S.seen.add(j.id);
      refreshStorage();
      if (!first && j.file && !inApp()) save(`/api/jobs/${j.id}/file`, j.file.name); // the app already wrote it to Downloads; a browser gets the file now
    }
    if (failCode) toastJobFail(failCode);
    S.lib = S.jobs.filter((j) => j.state === 'done' && j.file).map(libOf);
    if (S.lSel && !S.lib.some((x) => x.id === S.lSel)) S.lSel = null;
    if (['downloads', 'library'].includes(S.page) && canRefresh()) render();
  }
  async function loadCookies() {
    if (!(S.srv && S.srv.cookies)) { S.cookies.items = []; return; }
    try {
      const d = await api('/cookies');
      S.cookies.items = Array.isArray(d.items) ? d.items : [];
      S.cookies.msg = '';
    } catch (e) {
      if (e.code === 'LOCAL_ONLY') S.cookies.items = [];
      else S.cookies.msg = reasonOf(e.code);
    }
  }
  async function connect() {
    S.srv = null;
    try { S.srv = await api('/health'); } catch { S.srv = false; }
    if (S.srv) { await syncJobs(true); await loadCookies(); void scanFollowing(); }
    render();
    // While connecting, Discover shows a short placeholder that clamps the scroll; the list is back now, so is the position.
    const m = document.getElementById('main');
    if (S.page === 'discover' && m && !m.scrollTop && dScroll > 0) m.scrollTop = dScroll;
  }
  // One parser serves pasted text, native clipboard, discovery and follow dialogs.
  const linkInput = window.ZMLinks;
  const singleLink = (raw) => {
    const { urls, invalid } = linkInput(raw);
    return urls.length === 1 && !invalid.length ? urls[0] : '';
  };
  let analysis = null;
  let externalFallback = false;
  async function inspectLinks() {
    const { urls, invalid } = linkInput(S.urlText);
    if (!urls.length) { S.err = reasonOf('URL'); return render(); }
    const state = analysis = { busy: true, items: [], selected: new Set(), errors: invalid.map((_, i) => '#' + (i + 1) + ' · ' + reasonOf('URL')) };
    S.err = ''; render();
    const pages = urls.map((url, i) => ({ url, i }));
    await pool(pages, async ({ url, i }) => {
      if (analysis !== state) return;
      try {
        const r = await api('/analyze', 'POST', { url, ...(pxValid() ? { proxy: pxUrl() } : {}) });
        pages[i].items = r.items;
      } catch (e) { state.errors.push('#' + (i + 1) + ' ' + new URL(url).hostname + ' · ' + reasonOf(e.code)); }
    }, 3);
    if (analysis !== state) return;
    const seen = new Set();
    state.items = pages.flatMap((p) => p.items || []).filter((x) => !seen.has(x.url) && seen.add(x.url));
    state.busy = false;
    if (state.items.length === 1) state.selected.add(0);
    render();
  }
  function mediaPanel() {
    if (!analysis || !srvOn()) return '';
    const { items, selected, errors, busy } = analysis;
    return `<section class="card pad-sm media-panel" aria-live="polite">
      <div class="dl-bar"><b>${busy ? t('Looking for media…', 'Đang tìm nội dung…') : t(`${items.length} results`, `${items.length} kết quả`)}</b>
      <span class="topbar-spacer"></span>
      ${items.length ? `<button class="btn-outline sm" data-act="pickmedia" ${selected.size ? '' : 'disabled'}>${t('Download selected', 'Tải mục đã chọn')} (${selected.size})</button>
      <button class="btn-primary sm" data-act="allmedia">${t('Download all', 'Tải tất cả')}</button>` : ''}
      <button class="btn-outline sm" data-act="closemedia">${t('Close', 'Đóng')}</button></div>
      ${errors.map((x) => `<div role="alert">${esc(x)}</div>`).join('')}
      <div class="media-list">${items.map((x,i) => `<label class="media-choice">
        <input type="checkbox" data-media="${i}" ${selected.has(i) ? 'checked' : ''}>
        ${x.thumb && safeUrl(x.thumb) ? `<img src="${esc(x.thumb)}" alt="" loading="lazy" referrerpolicy="no-referrer">` : ''}
        <span><b>${esc(x.title)}</b><small>${esc([x.source, x.format, x.quality, new URL(x.url).pathname.split('/').pop()].filter(Boolean).join(' · '))}</small></span>
      </label>`).join('')}</div></section>`;
  }
  async function pickMedia(all) {
    if (!analysis || analysis.busy) return;
    const list = analysis.items.filter((_, i) => all || analysis.selected.has(i));
    if (!list.length) return;
    analysis = null; render();
    const n = await addServer(list.map(x => x.url), S.method, list.map(x => x.title));
    render();
    if (n) toast(t(`${n} queued`, `Đã thêm ${n} mục`), 'ok');
  }
  async function addServer(urls, route, titles, invalid = []) {
    const errors = invalid.map((_, i) => '#' + (i + 1) + ' · ' + reasonOf('URL'));
    const request = { quality: qualityOf(), route: route || S.method, ...apiPayload(), allowExternalFallback: externalFallback && S.method === 'Auto' };
    const original = S.urlText;
    let added = 0;
    for (let i = 0; i < urls.length; i += 20) {
      const part = urls.slice(i, i + 20);
      try {
        const d = await api('/jobs', 'POST', { ...request, urls: part, titles: (titles || []).slice(i, i + 20) });
        added += d.jobs?.length || 0;
        for (const e of d.errors || []) {
          const index = part.indexOf(e.url);
          errors.push(`#${i + index + 1} ${index >= 0 ? new URL(part[index]).hostname : ''} · ${reasonOf(e.code)}`);
        }
        if (d.errors?.length) toastJobFail(d.errors[0].code);
      } catch (e) {
        errors.push(...part.map((_, j) => '#' + (i + j + 1) + ' · ' + reasonOf(e.code)));
      }
    }
    S.err = errors.join('\n');
    if (added && S.urlText === original && !titles) S.urlText = invalid.join('; ');
    await syncJobs();
    return added;
  }
  let discoverTimer = 0;
  async function discoverSearch(more) {
    clearTimeout(discoverTimer);
    const q = singleLink(S.dq) || S.dq.trim();
    if (more && !(S.dres && !S.dres.loading && S.dres.next != null)) return; // infinite scroll: one page at a time, only while there is more
    if (!q && !more) return;
    const plat = more && S.dres && S.dres.plat ? S.dres.plat : S.dPlat;
    const d = more && S.dres ? S.dres : { items: [], next: null, cursors: null, done: false, moreErr: '', loading: false, err: '', q, plat };
    const id = ++dSeq; // the answer lands in `d` (and the cache) even if the user left the page; a newer search wins over this one
    const prev = more ? JSON.stringify([d.next, d.cursors]) : '';
    S.dres = d; d.loading = true; d.err = ''; d.moreErr = ''; render();
    try {
      // "All" pages by source: `cursors` holds the next offset of each source that still has results.
      const body = { source: plat === 'all' ? 'All' : plat, q: more ? d.q : q, offset: more ? d.next || 0 : 0, route: 'auto', ...apiPayload() };
      if (more && plat === 'all' && d.cursors) body.cursors = d.cursors;
      const r = await api('/discover', 'POST', body);
      if (id !== dSeq) return;
      const have = new Set(more ? d.items.map((x) => x.url) : []);
      const fresh = (r.items || []).filter((x) => x && x.url && !have.has(x.url) && have.add(x.url));
      d.items = more ? d.items.concat(fresh) : fresh;
      d.next = r.next ?? null; d.cursors = r.cursors && Object.keys(r.cursors).length ? r.cursors : null;
      // A cursor that did not move and brought nothing new would loop forever: treat it as the end.
      if (more && !fresh.length && JSON.stringify([d.next, d.cursors]) === prev) d.next = null;
      if (d.items.length >= D_LIVE_MAX) d.next = null;
      d.done = d.next == null;
      const errs = r.errors || [];
      d.errors = more ? (d.errors || []).concat(errs.filter((e) => !(d.errors || []).some((o) => o.source === e.source && o.code === e.code))) : errs;
      d.q = more ? d.q : q; d.plat = plat; d.ts = Date.now();
    } catch (e) { if (id !== dSeq) return; if (more) d.moreErr = reasonOf(e.code); else d.err = reasonOf(e.code); }
    d.loading = false; render(); saveDiscover();
  }
  const fmtDur = (s) => (s == null ? '—' : `${s >= 3600 ? Math.floor(s / 3600) + ':' : ''}${String(Math.floor(s / 60) % 60).padStart(2, '0')}:${String(Math.floor(s % 60)).padStart(2, '0')}`);
  const apiHead = () => (isReal() ? (S.apiOk ? t('Connection verified', 'Kết nối thành công') : t('Not verified', 'Chưa xác minh')) : (S.apiOk ? t('Simulated connection OK', 'Kết nối mô phỏng thành công') : t('Not tested', 'Chưa kiểm tra')));
  const apiSub = () => (isReal()
    ? (S.apiMsg || (S.apiOk ? `${S.ping} ms` : S.srv ? t('Configure and test the API.', 'Cấu hình và kiểm tra API.') : t('Connect the ZM server to test the API.', 'Kết nối máy chủ ZM để kiểm tra API.')))
    : t('Preview: no request leaves your browser.', 'Xem thử: không có yêu cầu nào rời khỏi trình duyệt.'));
  const pxHead = () => (S.pxOk ? t('Proxy is working', 'Proxy hoạt động') : pxValid() ? t('Proxy not tested', 'Chưa kiểm tra proxy') : t('Proxy off', 'Proxy đang tắt'));
  const pxSub = () => S.pxMsg || (S.pxOk ? (isReal() ? t(`Websites see ${S.pxIp || 'the proxy address'} · ${S.pxPing} ms`, `Website thấy địa chỉ ${S.pxIp || 'của proxy'} · ${S.pxPing} ms`) : t('Simulated: no request leaves your browser.', 'Mô phỏng: không có yêu cầu nào rời khỏi trình duyệt.'))
    : pxValid() ? t('Test the proxy before downloading.', 'Hãy kiểm tra proxy trước khi tải.')
    : isReal() && S.srv && S.srv.proxy ? t(`No proxy set here. The server uses ${S.srv.proxy}.`, `Chưa đặt proxy ở đây. Máy chủ đang dùng ${S.srv.proxy}.`)
    : t('Requests connect directly.', 'Yêu cầu kết nối trực tiếp.'));

  /* ---------- helpers ---------- */
  const fmtB = (n) => {
    const d = lang === 'vi' ? ',' : '.';
    const f = (x, p) => x.toFixed(p).replace('.', d);
    if (n >= 1e12) return `${f(n / 1e12, 1)} TB`;
    if (n >= GB) return `${f(n / GB, n >= 100 * GB ? 0 : 1)} GB`;
    if (n >= MB) return `${f(n / MB, n >= 100 * MB ? 0 : 1)} MB`;
    return `${f(n / 1e3, 0)} KB`;
  };
  const fmtSpeed = (n) => `${(n / MB).toFixed(1).replace('.', lang === 'vi' ? ',' : '.')} MB/s`;
  const fmtEta = (s) => { const h = String((s / 3600) | 0).padStart(2, '0'), m = String(((s % 3600) / 60) | 0).padStart(2, '0'), x = String(s % 60 | 0).padStart(2, '0'); return `${h}:${m}:${x}`; };
  const fmtViews = (v, plays) => {
    const d = lang === 'vi' ? ',' : '.';
    const [n, u] = v >= 1e6 ? [v / 1e6, lang === 'vi' ? ' Tr' : 'M'] : v >= 1e3 ? [v / 1e3, lang === 'vi' ? ' N' : 'K'] : [v, ''];
    const label = plays ? t('plays', 'lượt nghe') : t('views', 'lượt xem');
    return `${(u ? n.toFixed(1) : String(Math.round(n))).replace('.', d)}${u} ${label}`;
  };
  // Rough size from length and the chosen quality: average total bitrate (video + audio) in kbit/s.
  const EST_KBPS = { '2160p': 15000, '4K': 15000, '1440p': 8500, '1080p': 4500, '720p': 2500, '480p': 1200, '360p': 700, Audio: 128 };
  const AUDIO_SRC = new Set(['SoundCloud', 'Bandcamp', 'Audius', 'Mixcloud']);
  const qualities = () => [['2160p', '4K (2160p)'], ['1440p', '1440p'], ['1080p', '1080p'], ['720p', '720p'], ['480p', '480p'], ['360p', '360p'], ['Audio', t('Audio only', 'Chỉ âm thanh')]];
  // -> { bytes, exact } | null. Exact sizes come from the source; otherwise estimate (only when a length is known).
  const sizeOf = (x) => {
    if (x.size > 0) return { bytes: x.size, exact: true };
    if (!(x.sec > 0)) return null;
    const kbps = AUDIO_SRC.has(x.src) ? EST_KBPS.Audio : (EST_KBPS[S.set.quality] || EST_KBPS['1080p']);
    return { bytes: (x.sec * kbps * 1000) / 8, exact: false };
  };
  const fmtAge = (days) => {
    const [n, u] = days < 1 ? [Math.max(1, Math.round(days * 24)), 'h'] : days < 14 ? [Math.round(days), 'd'] : days < 60 ? [Math.round(days / 7), 'w'] : days < 730 ? [Math.round(days / 30), 'mo'] : [Math.round(days / 365), 'y'];
    return lang === 'vi' ? `${n} ${{ d: 'ngày', w: 'tuần', h: 'giờ', mo: 'tháng', y: 'năm' }[u]} trước` : `${n}${u} ago`;
  };
  const sel = (id, val, opts, bind) => `<select class="select-ctrl" id="${id}" data-bind="${bind || id}">${opts.map(([v, l]) => `<option value="${esc(v)}"${String(v) === String(val) ? ' selected' : ''}>${esc(l)}</option>`).join('')}</select>`;
  const sw = (act, on, label) => `<button class="switch-btn${on ? ' on' : ''}" data-act="${act}" role="switch" aria-checked="${on}" aria-label="${esc(label)}"><span class="switch-knob"></span></button>`;
  const chk = (act, on, label) => `<button class="chk-btn${on ? ' checked' : ''}" data-act="${act}" role="checkbox" aria-checked="${on}" aria-label="${esc(label)}">${on ? I.icon('Check', '#fff', 12) : ''}</button>`;
  const pageHead = (title, sub, actions = '') => `<div class="page-header"><div><h1 class="page-title">${title}</h1><p class="page-sub">${sub}</p></div><div class="header-actions">${actions}</div></div>`;
  const VERSION = '0.3.1';
  const verOf = () => (S.srv && S.srv.version) || VERSION;
  const inApp = () => !!(S.srv && S.srv.app);
  // The app already holds the files, so "Save file" becomes "Show in folder" (hidden where the OS cannot do it).
  const nativeInvoke = (command, args) => window.__TAURI__.core.invoke(command, args);
  const hasNativeBridge = () => !!window.__TAURI__?.core?.invoke;
  function openExternal(raw) {
    let url;
    try { url = new URL(raw); } catch { return; }
    if (!/^https?:$/.test(url.protocol) || url.username || url.password) return;
    if (inApp() && hasNativeBridge()) {
      nativeInvoke('open_external', { url: url.href }).catch(() => toast(t('Could not open this link.', 'Không mở được liên kết này.'), 'err'));
    } else window.open(url.href, '_blank', 'noopener,noreferrer');
  }
  document.addEventListener('click', (ev) => {
    const link = ev.target.closest?.('a[target="_blank"]');
    if (ev.defaultPrevented || !inApp() || !hasNativeBridge() || !link || !/^https?:$/.test(new URL(link.href).protocol)) return;
    ev.preventDefault();
    openExternal(link.href);
  });
  const dragAttrs = (id) => id ? ` draggable="true" data-drag-job="${id}"` : '';
  root.addEventListener('dragstart', (ev) => {
    const row = ev.target.closest?.('[data-drag-job]');
    if (!row || !ev.dataTransfer) return;
    const id = +row.dataset.dragJob;
    const job = S.jobs.find((j) => j.id === id && j.state === 'done');
    if (!job) { ev.preventDefault(); return; }
    if (inApp() && hasNativeBridge() && ['macos', 'windows'].includes(S.srv.os)) {
      ev.preventDefault();
      const selected = S.page === 'library'
        ? picked(S.lib, (x) => x.id).map((x) => x.jid)
        : picked(S.jobs, jobKey).map((x) => x.id);
      const ids = selected.includes(id) ? selected.filter((n) => S.jobs.some((j) => j.id === n && j.state === 'done')) : [id];
      nativeInvoke('native_drag', { ids }).catch(() => toast(t('Could not drag this file. Check that it still exists.', 'Không kéo được tệp. Hãy kiểm tra tệp còn tồn tại.'), 'err'));
      return;
    }
    const url = new URL(`/api/jobs/${id}/file`, location.href).href;
    ev.dataTransfer.effectAllowed = 'copy';
    ev.dataTransfer.setData('DownloadURL', `${MIME[job.file?.ext] || 'application/octet-stream'}:${(job.file?.name || job.title).replace(/:/g, '_')}:${url}`);
    ev.dataTransfer.setData('text/uri-list', url);
  });
  const canReveal = () => inApp() && S.srv.reveal !== false;
  const REVEAL_LBL = () => t('Show in folder', 'Mở thư mục');
  // Storage card and footer: made-up numbers in Preview, the real disk in the app, your files on a public server.
  const storage = () => {
    if (!isReal()) return { text: dec('482,3 GB / 1,0 TB'), right: `${t('Free', 'Còn trống')} ${dec('541,7 GB')}`, pct: 48, free: dec('541,7 GB') };
    if (S.srv && S.srv.disk) {
      const { total, free } = S.srv.disk;
      return { text: `${fmtB(total - free)} / ${fmtB(total)}`, right: `${t('Free', 'Còn trống')} ${fmtB(free)}`, pct: Math.min(100, ((total - free) / total) * 100), free: fmtB(free) };
    }
    if (S.srv && S.srv.quota) {
      const { used: u, max } = S.srv.quota;
      return { text: `${fmtB(u)} / ${fmtB(max)}`, right: `${t('Free', 'Còn trống')} ${fmtB(Math.max(0, max - u))}`, pct: Math.min(100, (u / max) * 100), free: fmtB(Math.max(0, max - u)) };
    }
    const used = S.lib.reduce((a, x) => a + (x.size || 0), 0), keep = S.srv ? (S.srv.ttl ? t(`Kept ${Math.round(S.srv.ttl / 3600)} h`, `Giữ ${Math.round(S.srv.ttl / 3600)} giờ`) : t('Until you delete', 'Đến khi bạn xóa')) : t('This browser', 'Trình duyệt này');
    return { text: fmtB(used), right: keep, pct: S.srv && S.srv.maxBytes ? Math.min(100, (used / S.srv.maxBytes) * 100) : 0, free: keep };
  };
  const plat = (p) => `<span class="platform-tag">${I.platformIcon(p, 14)}${esc(p)}</span>`;
  const empty = (a, b) => `<div class="empty-state"><strong>${a}</strong>${b}</div>`;
  // kind: 'ok' (done), 'err' (failed), 'warn' (needs attention) or 'info' (default).
  // Optional `act` = { act, label } renders a button inside the toast (e.g. open cookie settings).
  const toast = (msg, kind = 'info', act = null) => {
    S.toast = msg; S.toastKind = kind; S.toastAct = act; S.toastN = (S.toastN || 0) + 1;
    render(); clearTimeout(toast.h);
    toast.h = setTimeout(() => { S.toast = ''; S.toastAct = null; render(); }, act ? 6000 : 2800);
  };
  // ACCESS cookie CTA: at most once per session (addServer + many failed jobs must not spam it).
  const toastAccess = () => {
    if (S.toldAccess) return;
    S.toldAccess = true;
    if (!inApp()) return toast(reasonOf('ACCESS'), 'warn');
    toast(reasonOf('ACCESS'), 'warn', { act: 'gocookies', label: t('Add cookies in Settings', 'Thêm cookie trong Cài đặt') });
  };
  // Notable download failures: one meaningful toast; ACCESS is session-gated, others are debounced.
  const toastJobFail = (code) => {
    if (!code || code === 'CANCEL') return;
    if (code === 'ACCESS') { toastAccess(); return; }
    if (code !== 'BOT' && code !== 'BLOCKED') return;
    const now = Date.now();
    if (now - failToastAt < 4000) return;
    failToastAt = now;
    toast(reasonOf(code), 'warn');
  };
  // 1-based place in the waiting line: the server numbers its own jobs, local ones follow list order.
  const qposOf = (j) => (j.srv ? j.qpos : S.jobs.filter((x) => x.state === 'queue' && !x.srv).indexOf(j) + 1);
  const MATCH = [() => true, (j) => j.state === 'run', (j) => j.state === 'queue' || j.state === 'pause', (j) => j.state === 'done', (j) => j.state === 'err'];

  /* ---------- infinite scroll ----------
   * A sentinel (#moreSentinel) after the last row asks for more when it comes near the bottom of #main. render() rebuilds the DOM, so the
   * observer is re-attached after every render (and dropped when the page has no sentinel). Long Downloads/Library lists are windowed
   * on the client: above WINDOW_MIN rows only CHUNK rows are drawn, one more chunk per hit of the sentinel. */
  const HAS_IO = typeof IntersectionObserver === 'function';
  const CHUNK = 30, WINDOW_MIN = 50;
  const chunks = {}; // list name -> { key (filter state), n (rows drawn) }
  const windowed = (name, key, list) => {
    const c = chunks[name] || (chunks[name] = { key, n: CHUNK });
    if (c.key !== key) { c.key = key; c.n = CHUNK; } // another tab, filter or search starts from the top again
    const shown = list.length > WINDOW_MIN ? Math.min(list.length, c.n) : list.length;
    return { rows: list.slice(0, shown), more: shown < list.length, windowed: list.length > WINDOW_MIN };
  };
  const infiniteTail = (name, { loading, err, more, done, endText }) => {
    const act = name === 'discover' ? 'dmore' : 'cmore';
    if (loading) return `<div class="inf-row" role="status"><span class="inf-spin"></span>${t('Loading more…', 'Đang tải thêm…')}</div>`;
    if (err) return `<div class="inf-row err" role="alert">${I.icon('Alert', 'currentColor', 15)} <span>${esc(err)}</span><button class="btn-outline sm" data-act="${act}" data-k="${name}">${t('Retry', 'Thử lại')}</button></div>`;
    if (more) return HAS_IO ? `<div class="inf-sentinel" id="moreSentinel" data-k="${name}" aria-hidden="true"></div>` : `<div style="text-align:center;padding:10px"><button class="btn-outline" data-act="${act}" data-k="${name}">${t('Load more', 'Xem thêm')}</button></div>`;
    return done ? `<div class="inf-end">${esc(endText || t('End of results', 'Đã hết kết quả'))}</div>` : '';
  };
  let sentinelIO = null;
  function attachSentinel() {
    if (sentinelIO) { sentinelIO.disconnect(); sentinelIO = null; }
    const el = document.getElementById('moreSentinel'), m = document.getElementById('main');
    if (!HAS_IO || !el || !m) return;
    const k = el.dataset.k;
    sentinelIO = new IntersectionObserver((es) => {
      if (!es.some((e) => e.isIntersecting)) return;
      sentinelIO.disconnect(); sentinelIO = null; // one request per hit; the next render attaches a fresh sentinel
      if (k === 'discover') discoverSearch(true);
      else if (chunks[k]) { chunks[k].n += CHUNK; render(); }
    }, { root: m, rootMargin: '0px 0px 480px 0px' });
    sentinelIO.observe(el);
  }

  /* ---------- multi-select ----------
   * Downloads, Library and Discover share one selection, S.sel = { page, ids (row keys), anchor }. Every page calls selScope() with the ordered keys
   * of its filtered list (the whole list, not only the drawn chunk), which also drops keys that are gone, so the selection survives the 1 s refresh
   * and infinite-scroll chunks. It is cleared on page change, on filter/search change and after an action that changes the list.
   * Once something is selected a floating bar (#selbar, outside #app so the 1 s re-render never replays its animation) offers the bulk actions. */
  let selKeys = [];
  const selOn = () => S.sel.ids.size > 0 && S.sel.page === S.page;
  const selHas = (k) => S.sel.ids.has(k);
  function selReset() { S.sel.ids = new Set(); S.sel.anchor = null; }
  function selScope(page, keys) {
    if (S.sel.page !== page) { selReset(); S.sel.page = page; }
    selKeys = keys;
    if (S.sel.ids.size) { const ok = new Set(keys); S.sel.ids = new Set([...S.sel.ids].filter((k) => ok.has(k))); }
    if (S.sel.anchor != null && !keys.includes(S.sel.anchor)) S.sel.anchor = null;
  }
  function selToggle(k, range) {
    const s = S.sel;
    if (range && s.anchor != null && s.anchor !== k && selKeys.includes(s.anchor) && selKeys.includes(k)) {
      const a = selKeys.indexOf(s.anchor), b = selKeys.indexOf(k);
      selKeys.slice(Math.min(a, b), Math.max(a, b) + 1).forEach((x) => s.ids.add(x));
    } else if (s.ids.has(k)) s.ids.delete(k); else s.ids.add(k);
    s.anchor = k;
    render();
  }
  const selAll = () => { S.sel.ids = new Set(selKeys); S.sel.anchor = null; render(); };
  const selBox = (k, label) => {
    const on = selHas(k);
    return `<button class="chk-btn sel${on ? ' checked' : ''}" id="sc-${esc(encodeURIComponent(k))}" data-act="selrow" data-k="${esc(k)}" role="checkbox" aria-checked="${on}" aria-label="${esc(label)}">${on ? I.icon('Check', '#fff', 13) : ''}</button>`;
  };
  // "Select all" of the filtered list: checked / mixed / empty.
  const selHeadBox = () => {
    const n = selKeys.filter(selHas).length, all = n > 0 && n === selKeys.length, lbl = `${t('Select all', 'Chọn tất cả')} (${selKeys.length})`;
    return `<button class="chk-btn sel head${all ? ' checked' : n ? ' mixed' : ''}" id="sc-all" data-act="selall" role="checkbox" aria-checked="${all ? 'true' : n ? 'mixed' : 'false'}" aria-label="${lbl}" title="${lbl}"${selKeys.length ? '' : ' disabled'}>${all ? I.icon('Check', '#fff', 13) : n ? I.icon('Minus', '#fff', 13) : ''}</button>`;
  };
  const selRow = (k) => ({ cls: ` sel-row${selHas(k) ? ' selected' : ''}`, attr: ` data-sk="${esc(k)}"${selHas(k) ? ' aria-selected="true"' : ''}` });
  // Display order of the selected items (selKeys is the on-screen order).
  const picked = (arr, keyOf) => { const pos = new Map(selKeys.map((k, i) => [k, i])); return arr.filter((x) => selHas(keyOf(x))).sort((a, b) => pos.get(keyOf(a)) - pos.get(keyOf(b))); };
  const jobKey = (j) => String(j.id);
  const disKey = (x) => x.url || x.id;
  const jobsSel = () => picked(S.jobs, jobKey);
  const libSel = () => picked(S.lib, (x) => x.id);
  const disSel = () => picked(discoverItems(), disKey);
  const safeUrl = (u) => { try { const x = new URL(u); return /^https?:$/.test(x.protocol) ? x.href : ''; } catch { return ''; } };

  // Runs `fn` over `items` with at most `n` requests in flight. -> { done, failed }
  async function pool(items, fn, n = 4) {
    let i = 0, done = 0, failed = 0;
    const worker = async () => { while (i < items.length) { const it = items[i++]; try { await fn(it); done += 1; } catch { failed += 1; } } };
    await Promise.all(Array.from({ length: Math.min(n, items.length) }, worker));
    return { done, failed };
  }
  const bulkToast = (what, done, skipped) => toast(skipped ? t(`${what}: ${done} done, ${skipped} skipped`, `${what}: xong ${done}, bỏ qua ${skipped}`) : t(`${what}: ${done} done`, `${what}: xong ${done}`), skipped || !done ? 'warn' : 'ok');
  const copyText = async (txt) => {
    try { await navigator.clipboard.writeText(txt); return true; } catch { /* no permission: use the old way */ }
    const ta = document.createElement('textarea');
    ta.value = txt; ta.setAttribute('readonly', ''); ta.style.cssText = 'position:fixed;top:0;left:0;opacity:0';
    document.body.appendChild(ta); ta.select();
    let ok = false;
    try { ok = document.execCommand('copy'); } catch { /* blocked */ }
    ta.remove();
    return ok;
  };
  const copyLinks = async (urls, what) => {
    if (!urls.length) return toast(t('There is no link to copy.', 'Không có liên kết để sao chép.'), 'warn');
    if (await copyText(urls.join('\n'))) toast(t(`Copied ${urls.length} ${what}.`, `Đã sao chép ${urls.length} liên kết.`), 'ok');
    else toast(t('Could not copy. Allow clipboard access.', 'Không sao chép được. Hãy cho phép truy cập bộ nhớ tạm.'), 'err');
  };

  // Download-list actions. Server jobs go through /api/jobs/{id}/{action}; Preview and browser-only jobs are changed locally.
  const localPrio = (j, on) => {
    j.prio = on;
    S.jobs = S.jobs.filter((x) => x !== j);
    // On: before the first normal queued task. Off: back to its creation order among the normal ones.
    const at = S.jobs.findIndex((x) => x.state === 'queue' && !x.srv && !x.prio && (on || x.id > j.id));
    S.jobs.splice(at < 0 ? S.jobs.length : at, 0, j);
  };
  const localCtl = (j, act) => {
    if (act === 'pause') { j.state = 'pause'; j.speed = 0; if (j.ctl) j.ctl.abort(); }
    else if (act === 'cancel') { failJob(j, t('Cancelled.', 'Đã hủy.')); j.cancelled = true; if (j.ctl) j.ctl.abort(); }
    else if (act === 'prioritize' || act === 'deprioritize') localPrio(j, act === 'prioritize');
    else { j.state = 'queue'; j.reason = ''; j.cancelled = false; } // resume, retry
  };
  const jobCtl = (j, act) => (j.srv ? api(`/jobs/${j.id}/${act}`, 'POST') : Promise.resolve(localCtl(j, act)));
  async function jobsBulk(what, pick, act) {
    const js = jobsSel(), ok = js.filter(pick), skipped = js.length - ok.length;
    if (!ok.length) return;
    const r = await pool(ok, (j) => jobCtl(j, act));
    selReset();
    if (srvOn()) await syncJobs();
    render(); pump();
    bulkToast(what, r.done, skipped + r.failed);
  }
  // The server removes the record and deletes the file in one go (DELETE /api/jobs/{id}), so there is no separate "also delete files" choice.
  const gone = (e) => { if (e.code !== 'NOT_FOUND') throw e; };
  function jobsDelete(js) {
    if (!js.length) return;
    const n = js.length, files = js.some((j) => j.srv);
    openDialog({
      kind: 'confirm', title: t(`Delete ${n} download${n === 1 ? '' : 's'}?`, `Xóa ${n} lượt tải?`),
      msg: files ? t('The records are removed and their files are deleted from the server. Copies you already saved are untouched. This cannot be undone.', 'Bản ghi bị xóa và tệp của chúng bị xóa khỏi máy chủ. Bản bạn đã lưu không bị ảnh hưởng. Không thể hoàn tác.') : t('The records are removed from the list.', 'Các bản ghi sẽ bị xóa khỏi danh sách.'),
      ok: t('Delete', 'Xóa'), danger: true,
      onOk: () => { runJobsDelete(js); return ''; },
    });
  }
  async function runJobsDelete(js) {
    const ids = new Set(js.map((j) => j.id));
    js.forEach((j) => { if (j.ctl) { j.cancelled = true; j.ctl.abort(); } });
    S.jobs = S.jobs.filter((j) => !ids.has(j.id)); selReset(); render();
    const r = await pool(js.filter((j) => j.srv), (j) => api(`/jobs/${j.id}`, 'DELETE').catch(gone));
    if (srvOn()) { await syncJobs(); refreshStorage(); }
    toast(r.failed ? t(`Deleted ${js.length - r.failed}, ${r.failed} failed`, `Đã xóa ${js.length - r.failed}, lỗi ${r.failed}`) : t(`Deleted ${js.length}.`, `Đã xóa ${js.length}.`), r.failed ? 'warn' : 'ok');
  }
  function libDelete(ls) {
    if (!ls.length) return;
    const n = ls.length, files = ls.some((x) => x.jid);
    openDialog({
      kind: 'confirm', title: t(`Delete ${n} item${n === 1 ? '' : 's'}?`, `Xóa ${n} mục?`),
      msg: files ? t('The files are deleted from the server. Copies you already saved are untouched. This cannot be undone.', 'Tệp bị xóa khỏi máy chủ. Bản bạn đã lưu không bị ảnh hưởng. Không thể hoàn tác.') : t('The records are removed. Saved files are untouched.', 'Các bản ghi sẽ bị xóa. Tệp đã lưu không bị ảnh hưởng.'),
      ok: t('Delete', 'Xóa'), danger: true,
      onOk: () => { runLibDelete(ls); return ''; },
    });
  }
  async function runLibDelete(ls) {
    const ids = new Set(ls.map((x) => x.id)), jobs = ls.filter((x) => x.jid);
    ls.filter((x) => x.blobUrl && !x.jid).forEach((x) => URL.revokeObjectURL(x.blobUrl));
    S.lib = S.lib.filter((x) => !ids.has(x.id)); if (ids.has(S.lSel)) S.lSel = null;
    selReset(); render();
    const r = await pool(jobs, (x) => api(`/jobs/${x.jid}`, 'DELETE').catch(gone));
    if (jobs.length && srvOn()) { await syncJobs(); refreshStorage(); }
    toast(r.failed ? t(`Deleted ${ls.length - r.failed}, ${r.failed} failed`, `Đã xóa ${ls.length - r.failed}, lỗi ${r.failed}`)
      : jobs.length ? t(`Deleted ${ls.length} item(s) from the server. Copies you saved are untouched.`, `Đã xóa ${ls.length} mục khỏi máy chủ. Bản bạn đã lưu không bị ảnh hưởng.`) : t(`Removed ${ls.length} record(s). Saved files are untouched.`, `Đã xóa ${ls.length} bản ghi. Không đụng tới tệp đã lưu.`), r.failed ? 'warn' : 'ok');
  }
  // Queue many links on the server (at most 20 per request). Durations are remembered like the single Download button does.
  async function queueMany(list) {
    let ok = 0, bad = 0, first = '';
    for (let i = 0; i < list.length; i += 20) {
      const part = list.slice(i, i + 20);
      part.forEach((x) => rememberDur(x.url, x.sec));
      try {
        const d = await api('/jobs', 'POST', { urls: part.map((x) => x.url), titles: part.map((x) => x.title), quality: qualityOf(), route: 'Auto', ...apiPayload() });
        ok += d.jobs ? d.jobs.length : 0; bad += d.errors ? d.errors.length : 0;
        if (!first && d.errors && d.errors[0]) first = d.errors[0].code;
      } catch (e) { bad += part.length; first = first || e.code; }
    }
    await syncJobs();
    return { ok, bad, first };
  }
  const queueToast = (r) => toast(r.bad ? t(`${r.ok} queued, ${r.bad} not added: ${reasonOf(r.first)}`, `Đã thêm ${r.ok}, ${r.bad} không thêm được: ${reasonOf(r.first)}`) : t(`${r.ok} queued in Downloads.`, `Đã thêm ${r.ok} vào Tải xuống.`), r.bad || !r.ok ? 'warn' : 'ok');
  async function libRedownload() {
    const ls = libSel();
    if (srvOn()) {
      const r = await queueMany(ls.filter((x) => x.url).map((x) => ({ url: x.url, title: x.title })));
      selReset(); render(); return queueToast(r);
    }
    ls.forEach((x) => addJob(x.title, x.src, x.scene));
    selReset(); render();
    toast(t(`Queued ${ls.length} simulated task(s) in Downloads.`, `Đã thêm ${ls.length} tác vụ mô phỏng vào Tải xuống.`), 'ok');
  }
  async function disDownload() {
    const ds = disSel().filter((x) => !x.restricted);
    if (!ds.length) return;
    if (isReal()) {
      if (!srvOn()) return toast(t('Needs the ZM server.', 'Cần máy chủ ZM.'), 'warn');
      const r = await queueMany(ds.map((x) => { const it = S.dres.items[x.live]; return { url: it.url, title: it.title, sec: it.duration }; }));
      selReset(); render(); return queueToast(r);
    }
    ds.forEach((x) => addJob(x.title, x.src, x.scene));
    selReset(); render();
    toast(t(`Queued ${ds.length} simulated task(s) in Downloads.`, `Đã thêm ${ds.length} tác vụ mô phỏng vào Tải xuống.`), 'ok');
  }
  const followItem = (x) => {
    if (!x) return false;
    const url = isReal() && (youtubeCollection(x.url) || (!youtubeVideo(x.url) && scanUrl(S.dres?.q)));
    if (!url && !x.ch) return false;
    const name = x.ch || fileName(new URL(url));
    if (S.channels.some((c) => url ? scanUrl(c.url) === url : c.name === name && c.src === x.src)) return false;
    S.channels.push({ id: followID(), name, url: url || '', handle: url ? new URL(url).hostname : '', src: x.src, av: S.channels.length, cat: ['—', '—'], scan: S.freq, fresh: 0, mode: 'notify' });
    saveFollowing();
    return true;
  };
  // One followed channel per (platform, channel): several videos of the same channel count once.
  const followable = (ds) => { const seen = new Set(); return ds.filter((x) => x.ch && !S.channels.some((c) => c.name === x.ch && c.src === x.src) && !seen.has(x.src + '|' + x.ch) && seen.add(x.src + '|' + x.ch)); };

  const barAct = (id, ic, lbl, n, why, extra = {}) => ({ id, ic, lbl, n, why, ...extra });
  // Primary actions show only when they apply to the selection (n > 0). Under More, an action that does not apply stays listed,
  // disabled, with the reason (`why`); an action without a reason is left out instead.
  const push = (list, a) => { if (a.n > 0 || a.why) list.push(a); };
  const needOne = (what) => t(`Select exactly one ${what}.`, `Chỉ chọn đúng một ${what === 'item' ? 'mục' : what}.`);
  const barDownloads = () => {
    const js = jobsSel(), one = js.length === 1 ? js[0] : null, c = (f) => js.filter(f).length;
    const queued = js.filter((j) => j.state === 'queue'), allPrio = queued.length > 0 && queued.every((j) => j.prio);
    const main = [], more = [];
    push(main, barAct('dpause', 'Pause', t('Pause', 'Tạm dừng'), c((j) => j.state === 'run'), ''));
    push(main, barAct('dresume', 'Play', t('Resume', 'Tiếp tục'), c((j) => j.state === 'pause'), ''));
    push(main, barAct('dretry', 'RotateCw', t('Retry', 'Thử lại'), c((j) => j.state === 'err'), ''));
    push(more, barAct('dcancel', 'Ban', t('Cancel', 'Hủy'), c((j) => ['queue', 'run', 'pause'].includes(j.state)), t('Only queued, running or paused downloads can be cancelled.', 'Chỉ hủy được lượt tải đang chờ, đang tải hoặc tạm dừng.')));
    push(more, barAct('dprio', 'Flame', allPrio ? t('Remove priority', 'Bỏ ưu tiên') : t('Prioritize', 'Ưu tiên tải'), queued.length, t('Only queued downloads can be prioritized.', 'Chỉ ưu tiên được lượt tải đang chờ.')));
    push(more, barAct('dcopy', 'ListCopy', t('Copy links', 'Sao chép liên kết'), c((j) => j.url), t('The selected downloads have no link.', 'Các mục đã chọn không có liên kết.')));
    if (!(inApp() && !canReveal())) push(more, barAct('dopen', inApp() ? 'Folder' : 'Download', inApp() ? REVEAL_LBL() : t('Save file', 'Lưu tệp'), one && one.state === 'done' && (one.srv || one.blobUrl) ? 1 : 0, one ? t('This download has not finished.', 'Lượt tải này chưa xong.') : needOne(t('finished download', 'lượt tải đã xong'))));
    push(more, barAct('dplay', 'Monitor', t('Play', 'Phát'), one && playableJob(one) ? 1 : 0, one ? t('This download cannot be played here.', 'Không phát được mục này tại đây.') : needOne(t('playable download', 'mục phát được'))));
    push(main, barAct('ddel', 'Trash', t('Delete', 'Xóa'), js.length, '', { danger: true }));
    return { main, more };
  };
  const barLibrary = () => {
    const ls = libSel(), one = ls.length === 1 ? ls[0] : null;
    const redl = srvOn() ? ls.filter((x) => x.url).length : isReal() ? 0 : ls.length;
    const main = [], more = [];
    push(main, barAct('lredl', 'RotateCw', t('Download again', 'Tải lại'), redl, ''));
    if (!(inApp() && !canReveal())) push(more, barAct('lopen', inApp() ? 'Folder' : 'Download', inApp() ? REVEAL_LBL() : t('Save file', 'Lưu tệp'), one && (one.jid || one.blobUrl) ? 1 : 0, one ? t('This item has no file to save.', 'Mục này không có tệp để lưu.') : needOne('item')));
    push(more, barAct('lplay', 'Monitor', t('Play', 'Phát'), one && playableLib(one) ? 1 : 0, one ? t('This item cannot be played here.', 'Không phát được mục này tại đây.') : needOne('item')));
    push(more, barAct('lcopy', 'ListCopy', t('Copy list (links)', 'Sao chép danh sách (liên kết)'), ls.length, ''));
    push(main, barAct('ldelb', 'Trash', t('Delete', 'Xóa'), ls.length, '', { danger: true }));
    return { main, more };
  };
  const barDiscover = () => {
    const ds = disSel(), one = ds.length === 1 ? ds[0] : null;
    const main = [], more = [];
    push(main, barAct('ddl', 'Download', t('Download selected', 'Tải các mục đã chọn'), ds.filter((x) => !x.restricted).length, ''));
    push(more, barAct('dfollow', 'Bell', t('Follow channels', 'Theo dõi các kênh'), followable(ds).length, t('Their channels are already followed or unknown.', 'Kênh của các mục này đã theo dõi hoặc không rõ.')));
    push(more, barAct('dlinks', 'ListCopy', t('Copy links', 'Sao chép liên kết'), ds.filter((x) => safeUrl(x.url)).length, t('The selected items have no web link.', 'Các mục đã chọn không có liên kết web.')));
    push(more, barAct('dsite', 'External', t('Open on site', 'Mở trên trang gốc'), one && safeUrl(one.url) ? 1 : 0, one ? t('This item has no web link.', 'Mục này không có liên kết web.') : needOne('item')));
    return { main, more };
  };
  const barModel = () => {
    if (!selOn()) return null;
    const groups = S.page === 'downloads' ? barDownloads() : S.page === 'library' ? barLibrary() : S.page === 'discover' ? barDiscover() : null;
    return groups && { n: S.sel.ids.size, ...groups };
  };
  let barMore = false;
  const B = {
    clear: () => { barMore = false; selReset(); render(); },
    all: () => (selKeys.length && selKeys.every(selHas) ? B.clear() : selAll()),
    more: () => { barMore = !barMore; syncBar(); if (barMore) menuFocus(0); },
    dpause: () => jobsBulk(t('Paused', 'Đã tạm dừng'), (j) => j.state === 'run', 'pause'),
    dresume: () => jobsBulk(t('Resumed', 'Đã tiếp tục'), (j) => j.state === 'pause', 'resume'),
    dcancel: () => jobsBulk(t('Cancelled', 'Đã hủy'), (j) => ['queue', 'run', 'pause'].includes(j.state), 'cancel'),
    dretry: () => jobsBulk(t('Retried', 'Đã thử lại'), (j) => j.state === 'err', 'retry'),
    dprio: () => {
      const q = jobsSel().filter((j) => j.state === 'queue'), off = q.length > 0 && q.every((j) => j.prio);
      return jobsBulk(off ? t('Priority removed', 'Đã bỏ ưu tiên') : t('Prioritized', 'Đã ưu tiên'), (j) => j.state === 'queue' && (off || !j.prio), off ? 'deprioritize' : 'prioritize');
    },
    dcopy: () => copyLinks(jobsSel().map((j) => j.url).filter(Boolean), t('links', 'liên kết')),
    dopen: () => {
      const j = jobsSel()[0];
      if (!j) return;
      if (j.srv) return inApp() ? showInFolder(`/jobs/${j.id}/reveal`) : save(`/api/jobs/${j.id}/file`, j.file ? j.file.name : 'download');
      if (j.blobUrl) save(j.blobUrl, `ZM-${j.title}`);
    },
    dplay: () => { const it = playableJob(jobsSel()[0]); if (it) openPlayer(it); },
    ddel: () => jobsDelete(jobsSel()),
    lredl: () => libRedownload(),
    lopen: () => A.libsave({ dataset: { id: libSel()[0].id } }),
    lplay: () => { const it = playableLib(libSel()[0]); if (it) openPlayer(it); },
    lcopy: () => copyLinks(libSel().map((x) => x.url || x.title), t('lines', 'dòng')),
    ldelb: () => libDelete(libSel()),
    ddl: () => disDownload(),
    dfollow: () => {
      const add = followable(disSel());
      add.forEach((x) => followItem(x));
      selReset(); render();
      toast(t(`Following ${add.length} channel(s).`, `Đã theo dõi ${add.length} kênh.`), 'ok');
    },
    dlinks: () => copyLinks(disSel().map((x) => safeUrl(x.url)).filter(Boolean), t('links', 'liên kết')),
    dsite: () => { const u = safeUrl(disSel()[0] && disSel()[0].url); if (u) openExternal(u); },
  };

  // The floating bar. Rebuilt only when its markup changes, so hover tooltips and the slide-up animation are not disturbed by the 1 s refresh.
  let barSig = '', barTimer = 0, barRO = null;
  const barSize = (el) => document.documentElement.style.setProperty('--selbar-h', `${el ? Math.ceil(el.getBoundingClientRect().height) : 0}px`);
  const sbBtn = (a, n) => `<button class="sb-btn${a.danger ? ' danger' : ''}" data-sb="${a.id}" title="${esc(a.lbl)}" aria-label="${esc(a.lbl)}">${I.icon(a.ic, 'currentColor', 18)}${a.n > 0 && a.n < n ? `<span class="sb-n">${a.n}</span>` : ''}</button>`;
  const sbMenuItem = (a) => {
    const off = !(a.n > 0);
    return `<button class="sb-menu-item${a.danger ? ' danger' : ''}" role="menuitem" tabindex="-1" data-sb="${a.id}"${off ? ` aria-disabled="true" title="${esc(a.why)}"` : ''}>${I.icon(a.ic, 'currentColor', 16)}<span class="sb-menu-txt"><span>${esc(a.lbl)}</span>${off ? `<small>${esc(a.why)}</small>` : ''}</span>${a.n > 1 ? `<span class="sb-menu-n">${a.n}</span>` : ''}</button>`;
  };
  /* The More menu lives in its own layer outside #selbar (#sbMenu on <body>): the bar clips its content (overflow: hidden) and sits at the
   * bottom edge, so the menu is placed with fixed coordinates above the bar, or below it when there is more room, clamped to the viewport.
   * Like the bar it is rebuilt only when its markup changes, so the 1 s refresh neither closes it nor moves the keyboard focus. */
  let menuSig = '';
  const menuItems = () => [...document.querySelectorAll('#sbMenu .sb-menu-item')];
  const menuFocus = (i) => { const its = menuItems(); if (its.length) its[(i + its.length) % its.length].focus(); };
  function closeMenu(refocus) {
    barMore = false; syncBar();
    if (refocus) { const b = document.querySelector('#selbar [data-sb="more"]'); if (b) b.focus(); }
  }
  function placeMenu(el, btn) {
    const bar = btn.closest('.selbar-in').getBoundingClientRect(), b = btn.getBoundingClientRect();
    const vw = document.documentElement.clientWidth, vh = window.innerHeight, pad = 8, gap = 8;
    el.style.maxHeight = '';
    const w = el.offsetWidth, h = el.offsetHeight;
    const above = bar.top - gap - pad, below = vh - bar.bottom - gap - pad, up = above >= h || above >= below;
    const room = Math.max(0, up ? above : below), hh = Math.min(h, room);
    if (h > room) el.style.maxHeight = `${room}px`;
    el.style.left = `${Math.max(pad, Math.min(b.right - w, vw - w - pad))}px`;
    el.style.top = `${up ? bar.top - gap - hh : bar.bottom + gap}px`;
    el.classList.toggle('down', !up);
  }
  function syncMenu(m) {
    let el = document.getElementById('sbMenu');
    const btn = barMore && m && m.more.length && !S.dlg && !player ? document.querySelector('#selbar [data-sb="more"]') : null;
    if (!btn) {
      barMore = false;
      if (el) { el.remove(); menuSig = ''; }
      return;
    }
    if (!el) {
      el = document.createElement('div'); el.id = 'sbMenu'; el.className = 'sb-menu';
      el.setAttribute('role', 'menu'); el.setAttribute('aria-label', t('More actions', 'Thêm thao tác'));
      el.addEventListener('click', (ev) => {
        const b = ev.target.closest('[data-sb]');
        if (!b || b.getAttribute('aria-disabled') === 'true') return;
        closeMenu(false);
        if (B[b.dataset.sb]) B[b.dataset.sb](b, ev);
      });
      el.addEventListener('keydown', (ev) => {
        const its = menuItems(), i = its.indexOf(document.activeElement);
        if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') menuFocus(i + (ev.key === 'ArrowDown' ? 1 : -1));
        else if (ev.key === 'Home' || ev.key === 'End') menuFocus(ev.key === 'Home' ? 0 : -1);
        else if (ev.key === 'Escape' || ev.key === 'Tab') closeMenu(true);
        else return;
        ev.preventDefault(); ev.stopPropagation();
      });
      document.body.appendChild(el);
    }
    const html = m.more.map(sbMenuItem).join('');
    if (html !== menuSig) {
      const f = document.activeElement && el.contains(document.activeElement) ? document.activeElement.dataset.sb : '';
      el.innerHTML = html; menuSig = html;
      if (f) { const nf = el.querySelector(`[data-sb="${f}"]`); if (nf) nf.focus(); }
    }
    placeMenu(el, btn);
  }
  window.addEventListener('resize', () => { if (barMore) syncBar(); });
  function syncBar() {
    const m = barModel();
    let el = document.getElementById('selbar');
    clearTimeout(barTimer);
    if (!m) {
      barMore = false;
      syncMenu(null);
      document.documentElement.classList.remove('has-selbar');
      if (el && !el.classList.contains('out')) { el.classList.add('out'); barSig = ''; barTimer = setTimeout(() => { el.remove(); barSize(null); }, 170); }
      return;
    }
    if (!m.more.length) barMore = false;
    const moreHtml = m.more.length
      ? `<div class="sb-more${barMore ? ' open' : ''}"><button class="sb-btn" data-sb="more" title="${t('More actions', 'Thêm thao tác')}" aria-label="${t('More actions', 'Thêm thao tác')}" aria-expanded="${barMore}" aria-haspopup="menu" aria-controls="sbMenu">${I.icon('MoreH', 'currentColor', 18)}</button></div>`
      : '';
    const html = `<div class="selbar-in" role="toolbar" aria-label="${t('Actions for the selection', 'Thao tác với mục đã chọn')}">
      <button class="sb-btn sb-x" data-sb="clear" title="${t('Clear selection (Esc)', 'Bỏ chọn (Esc)')}" aria-label="${t('Clear selection', 'Bỏ chọn')}">${I.icon('Close', 'currentColor', 17)}</button>
      <span class="sb-count" role="status" aria-live="polite">${t(`${m.n} selected`, `Đã chọn ${m.n}`)}</span>
      <button class="sb-btn sb-all" data-sb="all" title="${t('Select all / none', 'Chọn tất cả / bỏ chọn')}" aria-label="${t('Select all', 'Chọn tất cả')}">${I.icon('CheckSquare', 'currentColor', 18)}</button>
      <span class="sb-sep"></span>
      <div class="sb-acts">${m.main.map((a) => sbBtn(a, m.n)).join('')}${moreHtml}</div></div>`;
    document.documentElement.classList.add('has-selbar');
    if (!el) {
      el = document.createElement('div'); el.id = 'selbar'; el.className = 'selbar';
      el.addEventListener('click', (ev) => {
        const b = ev.target.closest('[data-sb]');
        if (!b) return;
        const id = b.dataset.sb;
        if (id !== 'more') barMore = false;
        if (B[id]) B[id](b, ev);
      });
      el.addEventListener('keydown', (ev) => {
        if (!ev.target.closest('[data-sb="more"]') || (ev.key !== 'ArrowUp' && ev.key !== 'ArrowDown')) return;
        ev.preventDefault();
        if (!barMore) { barMore = true; syncBar(); }
        menuFocus(ev.key === 'ArrowUp' ? -1 : 0);
      });
      document.body.appendChild(el);
      if (typeof ResizeObserver === 'function') { barRO = new ResizeObserver(() => barSize(document.getElementById('selbar'))); barRO.observe(el); }
    }
    el.classList.remove('out');
    if (html !== barSig) {
      const f = document.activeElement && el.contains(document.activeElement) ? document.activeElement.dataset.sb : '';
      el.innerHTML = html; barSig = html;
      if (f) { const nf = el.querySelector(`[data-sb="${f}"]`); if (nf) nf.focus(); }
    }
    barSize(el);
    syncMenu(m);
  }
  const SEL_PAGES = new Set(['downloads', 'library', 'discover']);
  // Long press on a touch screen starts selecting; the click that follows the press must not also open or toggle anything.
  let lp = { timer: 0, x: 0, y: 0, fired: 0 };
  const lpCancel = () => clearTimeout(lp.timer);
  document.addEventListener('pointerdown', (ev) => {
    lpCancel();
    if (ev.pointerType === 'mouse' || !SEL_PAGES.has(S.page) || selOn()) return;
    const row = ev.target.closest && ev.target.closest('.sel-row');
    if (!row || ev.target.closest('button,a,input,select,textarea')) return;
    lp.x = ev.clientX; lp.y = ev.clientY;
    lp.timer = setTimeout(() => { lp.fired = Date.now(); if (navigator.vibrate) { try { navigator.vibrate(12); } catch { /* not allowed */ } } selToggle(row.dataset.sk, false); }, 480);
  });
  document.addEventListener('pointermove', (ev) => { if (lp.timer && Math.hypot(ev.clientX - lp.x, ev.clientY - lp.y) > 10) lpCancel(); });
  document.addEventListener('pointerup', lpCancel);
  document.addEventListener('pointercancel', lpCancel);
  document.addEventListener('contextmenu', (ev) => { if (Date.now() - lp.fired < 900 || (lp.timer && ev.target.closest && ev.target.closest('.sel-row'))) ev.preventDefault(); });
  // No text selection by shift+click ranges.
  document.addEventListener('mousedown', (ev) => { if (ev.shiftKey && ev.target.closest && ev.target.closest('.sel-row')) ev.preventDefault(); });
  document.addEventListener('pointerdown', (ev) => {
    if (!barMore) return;
    const bar = document.getElementById('selbar'), menu = document.getElementById('sbMenu');
    if (!(bar && bar.contains(ev.target)) && !(menu && menu.contains(ev.target))) { barMore = false; syncBar(); }
  }, true);
  document.addEventListener('keydown', (ev) => {
    if (S.dlg || player || ev.defaultPrevented) return;
    if (ev.key === 'Escape' && barMore) { closeMenu(true); return; }
    if (ev.key === 'Escape' && selOn()) { selReset(); render(); return; }
    if ((ev.ctrlKey || ev.metaKey) && !ev.altKey && ev.key.toLowerCase() === 'a' && SEL_PAGES.has(S.page) && selKeys.length) {
      const a = document.activeElement, m = document.getElementById('main');
      if (a && (a.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(a.tagName))) return; // let text fields select their own text
      if (a && a !== document.body && !(m && m.contains(a))) return;
      ev.preventDefault(); selAll();
    }
  });
  // A click on the body of a row toggles it while selecting (or with Ctrl/Cmd); buttons, links and fields inside keep their own job.
  root.addEventListener('click', (ev) => {
    if (Date.now() - lp.fired < 700) { ev.stopPropagation(); ev.preventDefault(); return; }
    if (!SEL_PAGES.has(S.page) || S.sel.page !== S.page) return;
    const row = ev.target.closest('.sel-row');
    if (!row || !root.contains(row) || ev.target.closest('button,a,input,select,textarea,video,audio,label')) return;
    if (!selOn() && !(ev.ctrlKey || ev.metaKey)) return;
    ev.stopPropagation(); ev.preventDefault();
    selToggle(row.dataset.sk, ev.shiftKey);
  }, true);

  /* ---------- pages ---------- */
  // Row number: 1-based position in the filtered, sorted list; chunks are drawn from the top, so the slice index is the list index.
  const rowNo = (i) => `<div class="row-no" aria-hidden="true">${i + 1}</div>`;
  const thumbNo = (i) => `<span class="thumb-no" aria-hidden="true">${i + 1}</span>`;
  const rowNoHead = () => `<div class="row-no" title="${t('Row number', 'Số thứ tự')}">#</div>`;
  function pageDownloads() {
    const f = [t('All', 'Tất cả'), t('Active', 'Đang tải'), t('Queue', 'Hàng đợi'), t('Done', 'Đã xong'), t('Errors', 'Lỗi')];
    const counts = f.map((_, i) => S.jobs.filter(MATCH[i]).length);
    const filtered = S.jobs.filter(MATCH[S.filter]);
    selScope('downloads', filtered.map(jobKey));
    const jl = windowed('downloads', 'f' + S.filter, filtered);
    const rows = jl.rows.map((j, i) => {
      const pct = j.total ? Math.min(100, (j.bytes / j.total) * 100) : 0;
      const unknown = !j.total && (j.state === 'run' || j.state === 'pause');
      const run = j.state === 'run';
      const progress = j.state === 'done'
        ? `<span class="badge-pill green">${I.greenCheck(13)} ${t('Completed', 'Đã hoàn thành')}</span>${j.total || j.bytes ? `<div class="prog-meta">${fmtB(j.total || j.bytes)}${j.dur && j.dur !== '—' ? ` · ${esc(j.dur)}` : ''}</div>` : ''}`
        : j.state === 'queue' ? `<div class="queue-badges"><span class="badge-pill queue">${I.icon('Clock', 'currentColor', 12)} ${t('Queued', 'Trong hàng đợi')}${qposOf(j) ? ` #${qposOf(j)}` : ''}</span>${j.prio ? `<span class="badge-pill prio">${I.icon('Flame', 'currentColor', 12)} ${t('Priority', 'Ưu tiên')}</span>` : ''}</div>`
        : j.state === 'err' ? `<div class="dl-err" title="${esc(j.reason || '')}"><span class="badge-pill danger">${t('Failed', 'Lỗi')}</span><div class="truncate prog-meta">${esc(j.reason || '')}</div></div>`
        : `<div class="dl-prog-stack"><div class="dl-prog-pct">${unknown ? (j.bytes ? '…' : '0%') : `${Math.round(pct)}%`}${j.state === 'pause' ? ` · ${t('Paused', 'Tạm dừng')}` : ''}</div><div class="progress-track"><div class="progress-fill${unknown && j.bytes ? ' indeterminate' : ''}" style="width:${unknown ? (j.bytes ? '35%' : '0%') : `${pct}%`}"></div></div><div class="prog-meta">${fmtB(j.bytes)}${j.total ? ' / ' + fmtB(j.total) : ''}${run ? `<span class="dl-speed-inline"> · ${fmtSpeed(j.speed)}</span>` : ''}</div></div>`;
      const it = playableJob(j), saves = j.state === 'done' && (j.srv || !!it);
      const lbl = run ? t('Pause', 'Tạm dừng') : j.state === 'done' ? (saves ? (inApp() ? REVEAL_LBL() : t('Save file', 'Lưu tệp')) : t('Open file', 'Mở tệp')) : j.state === 'err' ? t('Retry', 'Thử lại') : j.srv && j.state === 'queue' ? t('Cancel', 'Hủy') : t('Resume', 'Tiếp tục');
      const prioLbl = j.prio ? t('Remove priority', 'Bỏ ưu tiên') : t('Prioritize', 'Ưu tiên tải');
      const sr = selRow(jobKey(j));
      return `<div class="table-row dl-grid${sr.cls}"${sr.attr}${dragAttrs(j.srv && j.state === 'done' ? j.id : null)}>
        <div class="dl-chk">${selBox(jobKey(j), j.title)}</div>${rowNo(i)}
        <div class="dl-thumb">${thumbNo(i)}${mediaThumb(j, 64, 40, it, 'play')}</div>
        <div class="dl-content"><div class="truncate" style="font-weight:600" title="${esc(j.title)}">${esc(j.title)}</div>${plat(j.src)}</div>
        <div class="dl-format hide-sm"><span class="truncate" title="${esc(j.qual)}">${esc(j.qual)}</span></div>
        <div class="dl-progress col-prog">${progress}</div>
        <div class="dl-speed-col hide-sm">${run ? fmtSpeed(j.speed) : '—'}</div>
        <div class="dl-eta-col hide-md">${run && j.total && j.speed ? fmtEta(Math.max(0, (j.total - j.bytes) / j.speed)) : '—'}</div>
        <div class="dl-acts row-acts">
          ${it ? `<button class="row-act-btn play" data-act="play" data-id="${j.id}" title="${t('Play', 'Phát')}" aria-label="${t('Play', 'Phát')}: ${esc(j.title)}">${I.icon('Play', '#fff', 14)}</button>` : ''}
          ${j.state === 'queue' ? `<button class="row-act-btn${j.prio ? ' active' : ''}" data-act="prio" data-id="${j.id}" title="${prioLbl}" aria-label="${prioLbl}" aria-pressed="${j.prio ? 'true' : 'false'}">${I.icon('Flame', 'currentColor', 14)}</button>` : ''}
          ${saves && inApp() && !canReveal() ? '' : `<button class="row-act-btn" data-act="toggle" data-id="${j.id}" title="${lbl}" aria-label="${lbl}">${I.icon(run ? 'Pause' : saves ? (inApp() ? 'Folder' : 'Download') : j.srv && j.state === 'queue' ? 'Close' : 'Play', 'currentColor', 14)}</button>`}
          <button class="row-act-btn" data-act="remove" data-id="${j.id}" title="${t('Remove record', 'Xóa bản ghi')}" aria-label="${t('Remove record', 'Xóa bản ghi')}">${I.icon('Trash', 'currentColor', 14)}</button>
        </div></div>`;
    }).join('');
    return `<div class="page-stack">
      ${pageHead(t('Downloads', 'Tải xuống'), t('Download videos, audio and playlists from many platforms.', 'Tải video, âm thanh và playlist từ nhiều nền tảng.'),
        `<div class="bulk-line bulk-launch"><button class="btn-outline" data-act="collection">${t('Channel / Playlist','Kênh / Playlist')}</button><button class="btn-outline" aria-label="${t('Batch download','Tải hàng loạt')}" data-act="batch">${I.icon('Download', 'currentColor', 15)}<span>${t('Batch download', 'Tải hàng loạt')}</span></button></div>`)}
      ${S.jobs.some(j => j.interrupted) ? `<div class="notice-bar"><button class="btn-outline sm" data-act="recover">${t('Restart interrupted downloads','Tải lại các mục bị gián đoạn')} (${S.jobs.filter(j=>j.interrupted).length})</button></div>` : ''}
      ${bulk.panel()}
      <div class="card pad-sm dl-bar">
        <label class="input-box white dl-url">${I.icon('Link', '#7a8980', 15)}<input id="urlText" data-bind="urlText" value="${esc(S.urlText)}" placeholder="${t('Paste a video, playlist or channel URL…', 'Dán liên kết video, playlist hoặc danh sách liên kết vào đây…')}" aria-label="URL" autocomplete="off"></label>
        <button class="btn-outline" data-act="paste" title="${t('Paste from clipboard', 'Dán từ bộ nhớ tạm')}">${I.icon('ClipboardPaste', 'currentColor', 15)}<span class="hide-sm">${t('Paste', 'Dán')}</span></button>
        ${srvOn() ? `<button class="btn-outline" data-act="analyze" ${analysis?.busy ? 'disabled' : ''}>${t('Analyze', 'Phân tích')}</button>` : ''}
        ${sel('method', S.method, methodOpts())}
        <button class="btn-primary" data-act="add">${I.icon('Download', '#fff', 15)} ${t('Download', 'Tải xuống')}</button>
      </div>
      ${mediaPanel()}
      ${srvOn() && S.method === 'Auto' && (S.srv.provider || S.secrets.apikey) ? `<label class="fallback-option"><input type="checkbox" data-fallback ${externalFallback ? 'checked' : ''}> ${t('Allow sending other public URLs to Autolink if extraction fails', 'Cho phép gửi link website khác đến Autolink nếu không lấy được nội dung')}</label>` : ''}
      ${isReal() && S.srv === false ? `<div class="notice-bar" role="status">${I.icon('Info', 'currentColor', 15)} <span style="flex:1">${t('ZM server not connected. This page is served without the download engine, so only direct HTTPS file links work (browser limits).', 'Chưa kết nối máy chủ ZM. Trang này chạy không có công cụ tải, nên chỉ tải được liên kết HTTPS trực tiếp đến tệp (giới hạn của trình duyệt).')}</span><button class="btn-outline sm" data-act="reconnect">${t('Retry', 'Thử lại')}</button></div>` : ''}
      ${S.err ? `<div class="notice-bar" role="alert" style="color:var(--danger)">${I.icon('Alert', 'currentColor', 15)} ${esc(S.err)}</div>` : ''}
      <div class="filter-tabs" role="tablist">${f.map((l, i) => `<button class="filter-tab${i === S.filter ? ' active' : ''}" role="tab" aria-selected="${i === S.filter}" data-act="filter" data-i="${i}">${l} <span class="badge-pill${i === S.filter ? ' active-count' : ''}">${counts[i]}</span></button>`).join('')}</div>
      <div class="card pad-0">
        <div class="table-head dl-grid"><div class="dl-chk">${selHeadBox()}</div>${rowNoHead()}<div class="dl-content">${t('Content', 'Nội dung')}</div><div class="dl-format hide-sm">${t('Format / Quality', 'Định dạng / Chất lượng')}</div><div class="dl-progress col-prog">${t('Progress', 'Tiến độ')}</div><div class="dl-speed-col hide-sm">${t('Speed', 'Tốc độ')}</div><div class="dl-eta-col hide-md">${t('ETA', 'Còn lại')}</div><div class="dl-acts row-acts-head">${t('Actions', 'Thao tác')}</div></div>
        ${rows || empty(t('Nothing here yet', 'Chưa có tác vụ'), isReal() ? (S.srv ? t('Paste a video, audio or file link above. Separate several links with ;', 'Dán liên kết video, âm thanh hoặc tệp ở trên. Các link có thể cách nhau bằng khoảng trắng, xuống dòng, dấu phẩy hoặc chấm phẩy') : t('Paste a direct HTTPS file link above. Separate several links with ;', 'Dán liên kết HTTPS trực tiếp đến tệp ở trên. Các link có thể cách nhau bằng khoảng trắng, xuống dòng, dấu phẩy hoặc chấm phẩy')) : t('Paste a link above to add a sample task.', 'Dán liên kết ở trên để thêm tác vụ mẫu.'))}
        ${infiniteTail('downloads', { more: jl.more, done: jl.windowed, endText: t(`All ${counts[S.filter]} tasks shown`, `Đã hiển thị hết ${counts[S.filter]} tác vụ`) })}
      </div></div>`;
  }

  // Same order for Preview and Real: All, the 25 core platforms, then open archives. The sample catalog only has a few of them.
  const DISCOVER_LINK_ONLY = new Set(['Facebook', 'Instagram', 'X', 'Reddit', 'Douyin', 'Kuaishou', 'Xiaohongshu', 'Weibo', 'Xigua Video', 'Mango TV']);
  const DISCOVER_SOURCES = [
    ['all'], ['YouTube'], ['TikTok'], ['Facebook'], ['Bilibili'], ['Douyin'], ['Huangguo'], ['Hongguo', 'Hongguo (红果短剧)'], ['Kuaishou'], ['Xiaohongshu'], ['Instagram'], ['Threads'], ['X', 'X / Twitter'],
    ['Vimeo'], ['Dailymotion'], ['Twitch'], ['Bandcamp'], ['Bluesky'], ['TED'], ['SoundCloud'], ['Pinterest'], ['Reddit'], ['Telegram'],
    ['Weibo'], ['Xigua Video'], ['Youku'], ['iQIYI'], ['Tencent Video'], ['Mango TV'],
    ['Mixcloud'], ['Audius'], ['PeerTube'], ['Internet Archive'], ['Wikimedia'], ['NASA'],
  ];
  const discoverPartialText = (errs) => {
    const empty = errs.filter((e) => e.code === 'NO_MEDIA').map((e) => e.source);
    const other = errs.filter((e) => e.code !== 'NO_MEDIA').map((e) => `${e.source} (${reasonOf(e.code)})`);
    return [empty.length ? t('No results from: ', 'Không có kết quả: ') + empty.join(', ') : '', ...other].filter(Boolean).join('; ');
  };
  const discoverPartialErrors = (errs) => (errs || []).filter((e) => e.code !== 'DIRECT_LINK' && !(S.dPlat === 'all' && e.code === 'NO_MEDIA' && (e.source === 'Hongguo' || e.source === 'Huangguo')));
  const sourceOptions = () => DISCOVER_SOURCES.map(([v, l]) => [v, v === 'all' ? t('All platforms', 'Tất cả nền tảng') : (l || v) + (DISCOVER_LINK_ONLY.has(v) ? t(' · link only', ' · chỉ liên kết') : '')]);
  const DAYS = { d: 1, w: 7, h: 1 / 24 };
  // One card shape for sample and live results: { id, title, src, ch, scene, dur, views, ageD, tags, thumb, restricted, live }.
  const durSecs = (str) => { const p = String(str || '').split(':').map(Number); return p.length > 1 && p.every(Number.isFinite) ? p.reduce((a, n) => a * 60 + n, 0) : 0; };
  const ageDays = (raw) => {
    if (raw == null) return null;
    const s = String(raw).trim();
    if (!s) return null;
    let ms = Date.parse(s);
    if (Number.isNaN(ms) && /^\d{8}$/.test(s)) ms = Date.parse(`${s.slice(0, 4)}-${s.slice(4, 6)}-${s.slice(6, 8)}`);
    if (Number.isNaN(ms) && /^\d{9,13}$/.test(s)) { const n = +s; ms = (n >= 1e12 ? n : n * 1000); }
    if (Number.isNaN(ms)) {
      const m = s.match(/^(\d+)\s*(second|minute|hour|day|week|month|year)s?\s+ago$/i)
        || s.match(/^(\d+)\s*(giây|phút|giờ|ngày|tuần|tháng|năm)\s+trước$/i);
      if (m) {
        const n = +m[1], u = m[2].toLowerCase();
        const day = /second|giây/i.test(u) ? n / 86400 : /minute|phút/i.test(u) ? n / 1440 : /hour|giờ/i.test(u) ? n / 24
          : /day|ngày/i.test(u) ? n : /week|tuần/i.test(u) ? n * 7 : /month|tháng/i.test(u) ? n * 30 : n * 365;
        return Math.max(1 / 24, day);
      }
      return null;
    }
    return Math.max(1 / 24, (Date.now() - ms) / 864e5);
  };
  const discoverItems = () => {
    if (isReal()) {
      return S.dres ? S.dres.items.map((x, i) => ({ id: 'r' + i, live: i, title: x.title, src: x.source, ch: x.author || '', scene: i, dur: x.duration > 0 ? fmtDur(x.duration) : '', sec: x.duration, size: x.size, views: x.views, ageD: ageDays(x.date),
        tags: [x.license, x.format, x.quality].filter(Boolean), thumb: x.thumb, restricted: x.restricted, url: x.url })) : [];
    }
    const q = S.dq.trim().toLowerCase();
    return DISCOVER.filter((d) => (S.dPlat === 'all' || d.src === S.dPlat) && (!q || [d.title, d.ch, ...d.tags].join(' ').toLowerCase().includes(q)))
      .map((d) => ({ id: d.id, title: d.title, src: d.src, ch: d.ch, scene: d.scene, dur: d.dur, sec: durSecs(d.dur), views: d.views, ageD: d.age[0] * DAYS[d.age[1]], tags: d.tags, url: `https://duckduckgo.com/?q=${encodeURIComponent(`${d.title} ${d.src}`)}` }));
  };
  function pageDiscover() {
    const real = isReal(), d = S.dres;
    let items = discoverItems();
    // Top Views = raw view count. Trending = how well an item does among its own platform's results
    // (views relative to that platform's best), favouring newer uploads, so one big platform cannot fill the list.
    // Missing sort keys sink to the end (stable). Longest/Shortest use duration when present.
    const best = {};
    items.forEach((x) => { best[x.src] = Math.max(best[x.src] || 1, x.views || 0); });
    const top = Math.log10(Math.max(2, ...Object.values(best)));
    const score = (x) => (0.25 * ((x.views ?? 0) / best[x.src]) + 0.75 * (Math.log10((x.views ?? 0) + 1) / top)) / (1 + (x.ageD ?? 180) / 90);
    const missLast = (av, bv, desc) => {
      const am = av == null || Number.isNaN(av), bm = bv == null || Number.isNaN(bv);
      if (am && bm) return 0;
      if (am) return 1;
      if (bm) return -1;
      return desc ? bv - av : av - bv;
    };
    items = items.map((x, i) => ({ x, i })).sort((a, b) => {
      let c = 0;
      if (S.dRank === 'views') c = missLast(a.x.views, b.x.views, true);
      else if (S.dRank === 'new') c = missLast(a.x.ageD, b.x.ageD, false);
      else if (S.dRank === 'long') c = missLast(a.x.sec > 0 ? a.x.sec : null, b.x.sec > 0 ? b.x.sec : null, true);
      else if (S.dRank === 'short') c = missLast(a.x.sec > 0 ? a.x.sec : null, b.x.sec > 0 ? b.x.sec : null, false);
      else c = score(b.x) - score(a.x);
      return c || a.i - b.i;
    }).map(({ x }) => x);
    const n = items.length || 1;
    const pctMiss = (pred) => items.filter(pred).length / n;
    const rankHint = (() => {
      if (!items.length) return '';
      if (S.dRank === 'views' && pctMiss((x) => x.views == null) > 0.6) {
        return t('This source does not provide view counts — sorting may be inaccurate', 'Nguồn này không cung cấp lượt xem — sắp xếp có thể không chính xác');
      }
      if (S.dRank === 'new' && pctMiss((x) => x.ageD == null) > 0.6) {
        return t('This source does not provide publish dates — sorting may be inaccurate', 'Nguồn này không cung cấp ngày đăng — sắp xếp có thể không chính xác');
      }
      if ((S.dRank === 'long' || S.dRank === 'short') && pctMiss((x) => !(x.sec > 0)) > 0.6) {
        return t('This source does not provide duration — sorting may be inaccurate', 'Nguồn này không cung cấp thời lượng — sắp xếp có thể không chính xác');
      }
      if (S.dRank === 'trending' && pctMiss((x) => x.views == null) > 0.6 && pctMiss((x) => x.ageD == null) > 0.6) {
        return t('This source does not provide views/publish dates — sorting may be inaccurate', 'Nguồn này không cung cấp lượt xem/ngày đăng — sắp xếp có thể không chính xác');
      }
      return '';
    })();
    // Cover image with the length in the corner; hosts that block hotlinking get no referrer.
    const thumb = (x, w, h) => {
      const dur = x.dur && x.dur !== '—' ? x.dur : '';
      if (!x.thumb) return I.thumbnail(x.scene, dur, w, h);
      return `<div class="thumb-wrap d-thumb-wrap${w ? '' : ' wide'}" style="${w ? `width:${w}px;height:${h}px` : `width:100%;height:${h}px`}"><img src="${esc(x.thumb)}" alt="" loading="lazy" referrerpolicy="no-referrer" onerror="this.remove()">${dur ? `<span class="thumb-badge">${esc(dur)}</span>` : ''}</div>`;
    };
    // Readable facts under the title: length, size (≈ when estimated), views/plays, age. Missing facts are simply left out (never "—").
    const metaItem = (ic, txt, tip = '') => `<span class="d-meta-item"${tip ? ` title="${esc(tip)}"` : ''}>${I.icon(ic, 'currentColor', 13)}<span>${esc(txt)}</span></span>`;
    const meta = (x) => {
      const sz = sizeOf(x), dur = x.dur && x.dur !== '—' ? x.dur : '', plays = AUDIO_SRC.has(x.src);
      return [dur ? metaItem('Clock', dur, t('Duration', 'Thời lượng')) : '',
        sz ? metaItem('Database', `${sz.exact ? '' : '≈ '}${fmtB(sz.bytes)}`, sz.exact ? t('File size', 'Dung lượng tệp') : t('Estimated size at the selected quality', 'Dung lượng ước tính theo chất lượng đã chọn')) : '',
        x.views != null ? metaItem(plays ? 'Music' : 'Eye', fmtViews(x.views, plays)) : '',
        x.ageD != null ? metaItem('Calendar', fmtAge(x.ageD)) : ''].filter(Boolean).join('');
    };
    const watchUrl = (x) => { try { const u = new URL(x.url); return /^https?:$/.test(u.protocol) ? u.href : ''; } catch { return ''; } };
    const watch = (x) => (watchUrl(x) ? `<a class="btn-outline sm watch" href="${esc(watchUrl(x))}" target="_blank" rel="noopener noreferrer" title="${t('Open the original page to watch', 'Mở trang gốc để xem video')}">${I.icon('Play', 'currentColor', 13)} ${t('Watch', 'Xem')}</a>` : '');
    const riskyHint = t('Anonymous downloads from this site often fail: it may need a login, show a bot check or use DRM.', 'Tải ẩn danh từ trang này thường thất bại: có thể cần đăng nhập, có kiểm tra chống bot hoặc dùng DRM.');
    const actions = (x) => (x.restricted ? `${watch(x)}<span class="badge-pill danger">${esc(reasonOf(x.restricted))}</span>`
      : `${watch(x)}<button class="btn-outline sm" data-act="follow" data-id="${x.id}">${I.icon('Bell', 'currentColor', 13)} ${t('Follow', 'Theo dõi')}</button><button class="btn-primary sm" data-act="dl" data-id="${x.id}"${RISKY.has(x.src) ? ` title="${esc(riskyHint)}"` : ''}>${I.icon('Download', '#fff', 13)} ${t('Download', 'Tải xuống')}</button>${RISKY.has(x.src) && x.live != null ? `<span class="badge-pill prio" title="${esc(riskyHint)}">${t('May need login', 'Có thể cần đăng nhập')}</span>` : ''}`);
    selScope('discover', items.map(disKey));
    const body = S.dView === 'grid'
      ? `<div class="discover-grid">${items.map((x) => { const sr = selRow(disKey(x)); return `<div class="card pad-sm sel-card${sr.cls}"${sr.attr} style="display:flex;flex-direction:column;gap:8px"><div class="sel-top">${selBox(disKey(x), x.title)}</div>${thumb(x, 0, 130)}<div style="font-weight:600" class="truncate" title="${esc(x.title)}">${esc(x.title)}</div><div>${plat(x.src)} ${x.ch ? `<span style="color:var(--muted);font-size:12px">· ${esc(x.ch)}</span>` : ''}</div><div class="d-meta">${meta(x)}</div>${x.tags.length ? `<div class="d-tags">${x.tags.map((g) => `<span class="tag-chip">${esc(g)}</span>`).join('')}</div>` : ''}<div style="display:flex;gap:6px;flex-wrap:wrap">${actions(x)}</div></div>`; }).join('')}</div>`
      : `<div class="card pad-0"><div class="table-head d-sel-head dis-grid"><div class="dis-chk">${selHeadBox()}</div>${rowNoHead()}<div class="dis-content">${t('Results', 'Kết quả')} (${items.length})</div></div>${items.map((x, i) => { const sr = selRow(disKey(x)); return `<div class="table-row dis-grid${sr.cls}"${sr.attr}><div class="dis-chk">${selBox(disKey(x), x.title)}</div>${rowNo(i)}<div class="dis-thumb">${thumbNo(i)}${thumb(x, 92, 52)}</div><div class="dis-content"><div class="truncate" style="font-weight:600" title="${esc(x.title)}">${esc(x.title)}</div><div class="dis-sub">${plat(x.src)} ${x.ch ? `<span style="color:var(--muted);font-size:12px">| ${esc(x.ch)}</span>` : ''}</div><div class="d-meta">${meta(x)}${x.tags.map((g) => `<span class="tag-chip">${esc(g)}</span>`).join('')}</div></div><div class="d-actions dis-actions">${actions(x)}</div></div>`; }).join('')}</div>`;
    const linkHint = real && DISCOVER_LINK_ONLY.has(S.dPlat) ? `<div class="notice-bar" style="background:var(--subtle-bg)">${I.icon('Info', 'currentColor', 15)} ${esc(t('This platform does not offer public keyword search. Paste a post link in the box above and press Enter.', 'Nền tảng này không có tìm từ khóa công khai. Dán liên kết bài đăng ở ô trên rồi nhấn Enter.'))}</div>` : '';
    const telegramHint = real && S.dPlat === 'Telegram' ? `<div class="notice-bar" style="background:var(--subtle-bg)">${I.icon('Info', 'currentColor', 15)} ${esc(t('Search videos in one public channel, e.g. @telegram video. No sign-in required.', 'Tìm video trong một kênh công khai, ví dụ @telegram video. Không cần đăng nhập.'))}</div>` : '';
    const hongguoHint = real && S.dPlat === 'Hongguo' ? `<div class="notice-bar" style="background:var(--subtle-bg)">${I.icon('Info', 'currentColor', 15)} ${esc(t('Searches public catalog pages, not every series. Finding a title does not confirm a download.', 'Chỉ tìm trong các trang danh mục công khai, không bao phủ mọi bộ. Tìm thấy phim không có nghĩa là tải được.'))}</div>` : '';
    const pe = real && d ? discoverPartialErrors(d.errors) : [];
    const partial = pe.length ? `<div class="notice-bar" style="background:var(--subtle-bg)">${I.icon('Info', 'currentColor', 15)} ${esc(discoverPartialText(pe))}</div>` : '';
    // Infinite scroll: a sentinel at the end of the list asks for the next page; a spinner while fetching, an inline retry on error,
    // an end marker when no source has more. Without IntersectionObserver the manual button stays.
    const more = real && d && items.length ? infiniteTail('discover', { loading: d.loading, err: d.moreErr, more: d.next != null, done: d.done }) : '';
    // Cached results older than a few minutes are marked (never refetched silently); Refresh runs the search again.
    const ageMin = real && d && d.ts && !d.loading ? Math.floor((Date.now() - d.ts) / 60000) : 0;
    const stale = ageMin >= D_STALE / 60000 ? `<div class="notice-bar d-stale" style="background:var(--subtle-bg);display:flex;align-items:center;gap:8px;flex-wrap:wrap">${I.icon('Clock', 'currentColor', 15)} <span style="flex:1;min-width:180px">${esc(ageMin >= 60 ? t(`Previous search results • ${Math.floor(ageMin / 60)} h ago`, `Kết quả lần tìm trước • ${Math.floor(ageMin / 60)} giờ trước`) : t(`Previous search results • ${ageMin} min ago`, `Kết quả lần tìm trước • ${ageMin} phút trước`))}</span><button class="btn-outline sm" data-act="drefresh">${t('Refresh', 'Làm mới')}</button></div>` : '';
    let state;
    if (real && !S.srv) state = `<div class="card">${empty(t('Needs the ZM server', 'Cần máy chủ ZM'), t('Searching runs on the server. Open the app from a running zm-server to use Discover.', 'Việc tìm kiếm chạy trên máy chủ. Hãy mở ứng dụng từ zm-server đang chạy để dùng Khám phá.'))}</div>`;
    else if (real && !d) state = `<div class="card">${empty(t('Search to begin', 'Nhập từ khóa để bắt đầu'), t('Type a keyword for YouTube, Bilibili, Vimeo, TED and many others, or paste a post link. Facebook, Instagram and X accept links only.', 'Gõ từ khóa cho YouTube, Bilibili, Vimeo, TED và nhiều nền tảng khác, hoặc dán link bài đăng. Facebook, Instagram và X chỉ nhận link.'))}</div>`;
    else if (real && d.err) state = `<div class="notice-bar" role="alert" style="color:var(--danger)">${I.icon('Alert', 'currentColor', 15)} ${esc(d.err)}</div>`;
    else if (real && d.loading && !items.length) state = `<div class="card" style="color:var(--muted)">${t('Searching…', 'Đang tìm…')}</div>`;
    else {
      const allBar = items.length && S.dView === 'grid' ? `<div class="sel-all-bar">${selHeadBox()}<span>${t(`Select all (${items.length})`, `Chọn tất cả (${items.length})`)}</span></div>` : '';
      state = items.length ? `${stale}${partial}${allBar}${body}${more}`
        : `<div class="card">${empty(t('No results', 'Không có kết quả'), t('Try another keyword or platform. No ranking is faked.', 'Thử từ khóa hoặc nền tảng khác. Không có xếp hạng giả.'))}</div>`;
    }
    return `<div class="page-stack">
      ${pageHead(t('Discover', 'Khám phá'), real ? t('Search public sources or paste a post link, then send to Downloads.', 'Tìm nguồn công khai hoặc dán link, rồi gửi vào Tải xuống.') : t('Find trending videos across platforms.', 'Tìm video nổi bật từ nhiều nền tảng.'))}
      <div class="discover-toolbar">
        <div class="discover-toolbar-top">
          <div class="discover-search-group">
            <label class="input-box white discover-search">${I.icon('Search', '#7a8980', 15)}<input id="dq" data-bind="dq" value="${esc(S.dq)}" placeholder="${real && S.dPlat === 'Telegram' ? '@telegram video' : real ? t('Keyword or post link…', 'Từ khóa hoặc liên kết bài đăng…') : t('Video, topic, channel…', 'Video, chủ đề, tên kênh…')}" aria-label="${t('Search', 'Tìm kiếm')}" autocomplete="off"></label>
            ${S.dq || d ? `<button class="row-act-btn" data-act="dclear" title="${t('Clear results', 'Xóa kết quả')}" aria-label="${t('Clear results', 'Xóa kết quả')}">${I.icon('Trash', 'currentColor', 14)}</button>` : ''}
          </div>
          <div class="discover-toolbar-filters">
            ${sel('dPlat', S.dPlat, sourceOptions())}
            <span class="d-quality" title="${t('Quality used for downloads and size estimates', 'Chất lượng dùng khi tải và ước tính dung lượng')}">${I.icon('Hd', 'currentColor', 15)}${sel('quality', S.set.quality, qualities())}</span>
          </div>
        </div>
        <div class="discover-toolbar-row discover-toolbar-sorts">
          <div class="rank-capsule discover-rank-scroll" role="group">${[['trending', 'Flame', 'Trending', 'Trending'], ['views', 'ChartBar', 'Top Views', 'Top Views'], ['new', 'Clock', 'Newest', 'Mới nhất'], ['long', 'Layers', 'Longest', 'Dài nhất'], ['short', 'Bolt', 'Shortest', 'Ngắn nhất']].map(([k, ic, en, vi]) => `<button class="rank-btn${S.dRank === k ? ' active' : ''}" data-act="rank" data-k="${k}">${I.icon(ic, 'currentColor', 13)} ${t(en, vi)}</button>`).join('')}</div>
          <div class="rank-capsule discover-view-toggle"><button class="rank-btn${S.dView === 'grid' ? ' active' : ''}" data-act="view" data-k="grid" aria-label="Grid">${I.icon('Grid4', 'currentColor', 14)}</button><button class="rank-btn${S.dView === 'list' ? ' active' : ''}" data-act="view" data-k="list" aria-label="List">${I.icon('List', 'currentColor', 14)}</button></div>
        </div>
      </div>
      ${rankHint ? `<div class="notice-bar" style="background:var(--subtle-bg)">${I.icon('Info', 'currentColor', 15)} ${esc(rankHint)}</div>` : ''}${linkHint}${telegramHint}${hongguoHint}${state}</div>`;
  }

  const MODES = [['auto', 'Auto Download', 'Download'], ['smart', 'Smart Queue', 'Layers'], ['notify', 'Notify Only', 'Bell']];
  function pageFollowing() {
    const real = isReal();
    const allFresh = real ? S.channels.flatMap((c) => (c.items || []).map((x) => ({ ...x, c }))) : [];
    const news = [...new Map(allFresh.map((x) => [x.id, x])).values()];
    const scanLabel = (c) => !real ? t(`Every ${c.scan} min`, `Quét mỗi ${c.scan} phút`)
      : !c.url ? t('Add a channel link', 'Cần bổ sung link kênh')
      : !scanUrl(c.url) ? t('Scanning not supported', 'Chưa hỗ trợ quét')
      : c.scanError ? reasonOf(c.scanError)
      : c.rebased ? t('Baseline reset', 'Đã tạo lại mốc theo dõi')
      : c.lastOK ? new Date(c.lastOK).toLocaleString(lang === 'vi' ? 'vi-VN' : 'en-US') : t('Not scanned yet', 'Chưa quét');
    const plats = ['all', ...new Set(['YouTube', 'TikTok', 'Bilibili', 'Douyin', ...S.channels.map((c) => c.src)])];
    const cnt = (p) => S.channels.filter((c) => p === 'all' || c.src === p).length;
    const rows = S.channels.filter((c) => S.wFilter === 'all' || c.src === S.wFilter).map((c, i) => `<div class="table-row fol-grid">
      <div class="fol-chk">${chk('wchk', S.checked.has(c.id), c.name).replace('data-act="wchk"', `data-act="wchk" data-id="${c.id}"`)}</div>${rowNo(i)}
      <div class="fol-channel"><div class="fol-channel-inner">${I.avatar(c.av, 34)}<div class="fol-channel-text"><div class="truncate" style="font-weight:600">${esc(c.name)}</div><div class="truncate" style="font-size:11.5px;color:var(--muted)">${esc(c.handle)}</div>${real && c.url ? `<div class="bulk-line"><button class="follow-action" data-act="followauto" aria-pressed="${!!c.autoDownload}" data-id="${c.id}">${c.autoDownload?t('Auto: On','Tự tải: Bật'):t('Auto: Off','Tự tải: Tắt')}</button><button class="follow-action" data-act="followhistory" data-id="${c.id}">${t('History','Lịch sử')}</button></div>` : ''}</div></div></div>
      <div class="fol-plat hide-sm">${plat(c.src)}</div>
      <div class="fol-cat hide-md"><span class="tag-chip">${esc(t(c.cat[1], c.cat[0]))}</span></div>
      <div class="fol-scan hide-md">${I.icon('Clock', 'currentColor', 12)} ${esc(scanLabel(c))}</div>
      <div class="fol-new"><span class="badge-pill green">${real ? (c.items || []).length : c.fresh} ${t('new', 'video mới')}</span></div>
      <div class="fol-mode">${real ? `<button class="row-act-btn" data-act="followedit" data-id="${c.id}" aria-label="${t('Edit link', 'Sửa link')}">${I.icon('Link', 'currentColor', 14)}</button> <button class="row-act-btn" data-act="followremove" data-id="${c.id}" aria-label="${t('Unfollow', 'Bỏ theo dõi')}">${I.icon('Trash', 'currentColor', 14)}</button>` : sel('mode-' + c.id, c.mode, MODES.map(([k, l]) => [k, l]))}</div></div>`).join('');
    return `<div class="page-stack">
      ${pageHead(t('Following', 'Theo dõi'), t('Follow favorite channels and detect new content automatically.', 'Theo dõi kênh yêu thích, tự phát hiện nội dung mới.'))}
      <div class="notice-bar" style="background:var(--subtle-bg)">${I.icon('Info', 'currentColor', 15)} ${isReal() ? (followMemoryOnly ? t('Storage is blocked; changes may not survive reload.', 'Không ghi được bộ nhớ cục bộ; thay đổi có thể mất khi mở lại.') : t('Scans run while visible. Enable automatic downloads per channel. The first scan sets a baseline.', 'Quét khi app hoặc tab đang hiển thị. Bật tự tải riêng cho từng kênh. Lần quét đầu chỉ tạo mốc.')) : t('Preview: scans are simulated. No continuous background monitoring is claimed.', 'Xem thử: lượt quét chỉ mô phỏng. Không cam kết giám sát nền liên tục.')}</div>
      <div class="split-watchlist" ${real ? 'style="grid-template-columns:minmax(0,1fr)"' : ''}><div class="page-stack">
        <div class="card pad-sm" style="display:flex;align-items:center;gap:12px;flex-wrap:wrap"><b style="font-size:13px">${t('Auto Sync', 'Tự động đồng bộ (Auto Sync)')}</b>${sw('autosync', S.autoSync, 'Auto Sync')}
          <span style="color:var(--muted);font-size:12.5px">${t('Frequency', 'Tần suất đồng bộ')}</span>${sel('freq', S.freq, [[5, t('Every 5 min', 'Mỗi 5 phút')], [15, t('Every 15 min', 'Mỗi 15 phút')], [30, t('Every 30 min', 'Mỗi 30 phút')], [60, t('Every hour', 'Mỗi giờ')], [360,t('Every 6 hours','Mỗi 6 giờ')], [1440,t('Daily','Mỗi ngày')]])}
          <span class="topbar-spacer"></span>${real ? `<button class="btn-outline" data-act="followscan" ${!srvOn() || !S.channels.some((c) => scanUrl(c.url)) || followBusy || followManual ? 'disabled' : ''}>${followBusy || followManual ? t('Scanning…', 'Đang quét…') : t('Scan now', 'Quét ngay')}</button>` : ''}<button class="btn-primary" data-act="addch">${I.icon('Plus', '#fff', 15)} ${t('Add channel', 'Thêm kênh')}</button></div>
        <div class="filter-tabs">${plats.map((p) => `<button class="filter-tab${S.wFilter === p ? ' active' : ''}" data-act="wf" data-k="${p}">${p === 'all' ? t('All', 'Tất cả') : p} <span class="badge-pill${S.wFilter === p ? ' active-count' : ''}">${cnt(p)}</span></button>`).join('')}</div>
        <div class="card pad-0"><div class="table-head fol-grid"><div class="fol-chk"></div>${rowNoHead()}<div class="fol-channel">${t('Channel', 'Kênh')}</div><div class="fol-plat hide-sm">${t('Platform', 'Nền tảng')}</div><div class="fol-cat hide-md">${t('Category', 'Danh mục')}</div><div class="fol-scan hide-md">${t('Scan', 'Lịch quét')}</div><div class="fol-new">${t('New', 'Nội dung mới')}</div><div class="fol-mode">${real ? t('Actions', 'Thao tác') : t('Mode', 'Chế độ')}</div></div>${rows}</div></div>
        <div class="card"><div style="display:flex;justify-content:space-between;align-items:center"><h2 style="margin:0;font-size:16px">${t('New content', 'Nội dung mới')} <span class="badge-pill active-count">${real ? news.length : FRESH.length}</span></h2></div>
          <p class="page-sub" style="margin-bottom:8px">${t('Newly detected content from followed channels.', 'Các nội dung mới được phát hiện từ kênh bạn theo dõi.')}</p>
          ${real ? (news.map((x) => {
            const url = scanUrl(x.url);
            return url ? `<div class="table-row" style="padding:10px 0"><div style="flex:1;min-width:0"><div class="truncate">${esc(x.title)}</div><div class="truncate" style="font-size:11.5px;color:var(--muted)">${esc(x.c.name)}</div></div><a class="btn-outline sm" href="${esc(url)}" target="_blank" rel="noopener noreferrer">${t('Open', 'Mở')}</a> <button class="btn-outline sm" data-act="followingdl" data-id="${esc(x.id)}" ${srvOn() ? '' : 'disabled'}>${t('Download', 'Tải xuống')}</button></div>` : '';
          }).join('') || `<p class="page-sub">${t('No new videos since the baseline.', 'Chưa có video mới kể từ mốc theo dõi.')}</p>`) : ''}
          ${(real ? [] : FRESH).map((x) => `<div class="table-row" style="padding:10px 0">${I.thumbnail(x.scene, x.dur, 76, 46)}<div style="flex:1;min-width:0"><div class="truncate" style="font-weight:600" title="${esc(x.title)}">${esc(x.title)}</div><div style="font-size:11.5px;color:var(--muted)">${plat(x.src)} ${esc(x.ch)}</div><div style="font-size:11px;color:var(--muted)">${x.q} · ${fmtB(x.size)} · ${fmtAge(x.ago[0] * DAYS[x.ago[1]])}</div></div><button class="row-act-btn" data-act="freshdl" aria-label="${t('Download', 'Tải xuống')}">${I.icon('Download', 'currentColor', 14)}</button></div>`).join('')}</div>
      </div></div>`;
  }

  function pageLibrary() {
    const tabs = [['video', 'VideoCam', 'Video', 'Video'], ['audio', 'Music', 'Audio', 'Âm thanh'], ['image', 'ImagePic', 'Images', 'Hình ảnh'], ['playlist', 'Playlist', 'Playlists', 'Playlist']];
    const q = S.lQ.trim().toLowerCase();
    let items = S.lib.filter((x) => x.kind === S.lTab && (S.lSrc === 'all' || x.src === S.lSrc) && (!q || x.title.toLowerCase().includes(q)));
    items = [...items].sort((a, b) => (S.lSort === 'size' ? b.size - a.size : S.lSort === 'name' ? a.title.localeCompare(b.title) : b.ts - a.ts));
    const cur = S.lib.find((x) => x.id === S.lSel);
    const nTab = (k) => S.lib.filter((x) => x.kind === k).length;
    selScope('library', items.map((x) => x.id));
    const ll = windowed('library', [S.lTab, S.lSrc, S.lSort, q].join('|'), items);
    const rows = ll.rows.map((x, i) => { const sr = selRow(x.id); return `<div class="table-row lib-grid${sr.cls}${S.lSel === x.id ? ' focus' : ''}"${sr.attr}${dragAttrs(x.jid)} data-act="lsel" data-id="${x.id}" style="cursor:pointer">
      <div class="lib-chk">${selBox(x.id, x.title)}</div>${rowNo(i)}
      <div class="lib-thumb">${thumbNo(i)}${mediaThumb(x, 72, 44, playableLib(x), 'libplay')}</div>
      <div class="lib-content"><div class="truncate" style="font-weight:600" title="${esc(x.title)}">${esc(x.title)}</div>
        <div class="lib-meta"><span>${esc(x.src)} · ${fmtB(x.size)} · </span>${esc(t(x.when[1], x.when[0]))}</div></div>
      <div class="lib-src">${plat(x.src)}</div>
      <div class="lib-date">${esc(t(x.when[1], x.when[0]))}</div>
      <div class="lib-size">${fmtB(x.size)}</div>
      <div class="lib-folder truncate">${I.icon('Folder', '#7a8980', 12)} ${esc(x.folder)}</div>
      <div class="lib-acts"><button class="row-act-btn" data-act="ldel1" data-id="${x.id}" title="${t('Delete', 'Xóa')}" aria-label="${t('Delete', 'Xóa')}: ${esc(x.title)}">${I.icon('Trash', 'currentColor', 14)}</button></div></div>`; }).join('');
    const detail = cur ? `<div class="card" style="position:sticky;top:0"><div style="display:flex;justify-content:space-between;align-items:center"><h2 style="margin:0;font-size:15px">${t('Content details', 'Chi tiết nội dung')}</h2><button class="row-act-btn" data-act="lclose" aria-label="${t('Close', 'Đóng')}">${I.icon('Close', 'currentColor', 13)}</button></div>
      <div style="margin:10px 0">${mediaThumb(cur, 0, 150, playableLib(cur), 'libplay', true)}</div><div style="font-weight:700;font-size:14px">${esc(cur.title)}</div><div style="margin:4px 0 10px">${plat(cur.src)}</div>
      ${[[t('Type', 'Loại'), cur.jid ? `${cur.kind === 'audio' ? 'Audio' : cur.kind === 'image' ? t('Image', 'Hình ảnh') : 'Video'} (${cur.res})` : cur.kind === 'audio' ? 'Audio (M4A)' : 'Video (MP4)'], ...(cur.kind === 'audio' ? [] : [[t('Resolution', 'Độ phân giải'), cur.res]]), [t('Size', 'Kích thước'), fmtB(cur.size)], ...(cur.dur && cur.dur !== '—' ? [[t('Duration', 'Thời lượng'), cur.dur]] : []), [t('Downloaded', 'Ngày tải xuống'), t(cur.when[1], cur.when[0])], [cur.jid ? t('Stored', 'Lưu trữ') : t('Folder', 'Thư mục'), cur.folder]].map(([k, v]) => `<div class="kv-row" style="padding:4px 0"><span class="kv-key">${k}</span><span class="truncate">${esc(v)}</span></div>`).join('')}
      <div style="margin:10px 0 6px;font-weight:600;font-size:12.5px">${I.icon('Tag', 'currentColor', 13)} ${t('Tags', 'Thẻ')}</div><div style="display:flex;gap:5px;flex-wrap:wrap">${cur.tags.map((x) => `<span class="tag-chip">${esc(x)}</span>`).join('')}</div>
      <div style="display:flex;gap:8px;margin-top:14px">${playableLib(cur) ? `<button class="btn-primary" style="flex:1" data-act="libplay" data-id="${cur.id}">${I.icon('Play', '#fff', 13)} ${t('Play', 'Phát')}</button>` : ''}${inApp() && !canReveal() ? '' : `<button class="${playableLib(cur) ? 'btn-soft' : 'btn-primary'}" style="flex:1" data-act="libsave" data-id="${cur.id}">${I.icon(inApp() ? 'Folder' : 'Download', playableLib(cur) ? 'currentColor' : '#fff', 13)} ${inApp() ? REVEAL_LBL() : t('Save file', 'Lưu tệp')}</button>`}<button class="row-act-btn" style="width:38px;height:auto;flex-shrink:0" data-act="ldel1" data-id="${cur.id}" title="${t('Delete', 'Xóa')}" aria-label="${t('Delete', 'Xóa')}">${I.icon('Trash', 'currentColor', 15)}</button></div></div>`
      : `<div class="card detail-empty">${I.icon('VideoCam', '#9aa89f', 30)}<b>${t('No item selected', 'Chưa chọn nội dung')}</b><span>${S.lib.length ? t('Select an item in the list to see its details, play it or save the file.', 'Chọn một mục trong danh sách để xem chi tiết, phát hoặc lưu tệp.') : t('Finished downloads appear here with their details.', 'Các nội dung đã tải xong sẽ hiện ở đây cùng thông tin chi tiết.')}</span></div>`;
    return `<div class="page-stack">
      ${pageHead(t('Library', 'Thư viện'), t('Manage downloaded videos, audio, images and playlists.', 'Quản lý video, âm thanh, hình ảnh đã tải.'))}
      <div class="split-library"><div class="page-stack">
        <div class="card pad-seg"><div class="seg-row" role="tablist">${tabs.map(([k, ic, en, vi]) => `<button class="seg-btn${S.lTab === k ? ' active' : ''}" role="tab" aria-selected="${S.lTab === k}" data-act="ltab" data-k="${k}">${I.icon(ic, 'currentColor', 14)} ${t(en, vi)} (${nTab(k)})</button>`).join('')}</div></div>
        <div class="discover-toolbar library-toolbar"><label class="input-box white library-search">${I.icon('Search', '#7a8980', 15)}<input id="lQ" data-bind="lQ" value="${esc(S.lQ)}" placeholder="${t('Search library…', 'Tìm trong thư viện…')}" aria-label="${t('Search', 'Tìm kiếm')}" autocomplete="off"></label>
          ${sel('lSrc', S.lSrc, [['all', t('All sources', 'Tất cả nguồn')], ...[...new Set(['YouTube', 'Bilibili', 'TikTok', 'Douyin', 'Huangguo', ...S.lib.map((x) => x.src)])].map((x) => [x, x])])}
          ${sel('lSort', S.lSort, [['new', t('Sort: newest', 'Sắp xếp: mới nhất')], ['size', t('Sort: size', 'Sắp xếp: dung lượng')], ['name', t('Sort: name', 'Sắp xếp: tên')]])}</div>
        <div class="card pad-0 library-table"><div class="table-head lib-grid"><div class="lib-chk">${selHeadBox()}</div>${rowNoHead()}<div class="lib-content">${t('Content', 'Nội dung')}</div><div class="lib-src">${t('Source', 'Nguồn')}</div><div class="lib-date">${t('Date', 'Ngày tải')}</div><div class="lib-size">${t('Size', 'Kích thước')}</div><div class="lib-folder">${t('Folder', 'Thư mục')}</div><div class="lib-acts"></div></div>${rows || empty(t('Empty', 'Trống'), t('No items in this tab (Preview).', 'Chưa có mục nào trong tab này (Xem thử).'))}${infiniteTail('library', { more: ll.more, done: ll.windowed, endText: t(`All ${items.length} items shown`, `Đã hiển thị hết ${items.length} mục`) })}</div>
      </div>${detail}</div></div>`;
  }

  function pageApi() {
    const tabs = [['config', 'Settings', 'API settings', 'Cấu hình API'], ['proxy', 'Compass', 'Proxy', 'Proxy'], ['logs', 'FileText', 'Request log', 'Nhật ký yêu cầu']];
    const C = S.cfg[S.provider];
    const hdrs = C.headers.map(([k, v], i) => `<div style="display:flex;gap:8px;align-items:center"><label class="input-box white"><input value="${esc(k)}" data-hk="${i}" aria-label="Header name"></label><label class="input-box white"><input value="${esc(v)}" data-hv="${i}" aria-label="Header value"></label><button class="row-act-btn" data-act="hdel" data-i="${i}" aria-label="${t('Delete', 'Xóa')}">${I.icon('Trash', 'currentColor', 14)}</button></div>`).join('');
    const secret = (id, ic, on, act, label) => `<div class="field-group"><span class="field-label">${label}</span><label class="input-box white">${I.icon(ic, '#7a8980', 14)}<input id="${id}" data-bind="${id}" value="${esc(S.secrets[id] || '')}" type="${on ? 'text' : 'password'}" placeholder="${t('Kept in memory only', 'Chỉ giữ trong bộ nhớ')}" autocomplete="off" spellcheck="false" aria-label="${label}"><button class="row-act-btn" data-act="${act}" style="border:0;width:24px;height:24px" aria-label="${t('Show or hide', 'Hiện hoặc ẩn')}">${I.icon(on ? 'EyeOff' : 'Eye', 'currentColor', 14)}</button></label></div>`;
    const config = `<div class="card"><h2 style="margin:0;font-size:16px">${t('API settings', 'Cấu hình API')}</h2><p class="page-sub" style="margin-bottom:12px">${t('Connection settings for an authorized download provider.', 'Thiết lập thông tin kết nối đến nhà cung cấp API để tải xuống nội dung.')}</p>
      <div class="page-stack" style="gap:12px"><div class="field-group"><span class="field-label">${t('API provider', 'Nhà cung cấp API')}</span>${sel('provider', S.provider, [['zm', 'ZM Autolink'], ['custom', 'Custom REST Provider']])}</div>
      <div class="form-grid-2"><div class="field-group"><span class="field-label">API URL</span><label class="input-box white">${I.icon('Link', '#7a8980', 14)}<input id="apiUrl" data-bind="apiUrl" value="${esc(C.url)}" aria-label="API URL" autocomplete="off" spellcheck="false"></label></div><div class="field-group"><span class="field-label">Endpoint</span><label class="input-box white"><input id="apiEp" data-bind="apiEp" value="${esc(C.ep)}" aria-label="Endpoint" autocomplete="off" spellcheck="false"></label></div></div>
      <div class="field-group"><span class="field-label">${t('Method', 'Phương thức')}</span><div style="display:flex;gap:8px">${['GET', 'POST'].map((m) => `<button class="radio-pill${C.method === m ? ' active' : ''}" data-act="apim" data-k="${m}" role="radio" aria-checked="${C.method === m}"><span class="radio-dot"></span>${m}</button>`).join('')}</div></div>
      <div class="form-grid-2">${secret('apikey', 'Key', S.showKey, 'showkey', C.keyHeader === 'Authorization' ? 'API Key' : `API Key (${C.keyHeader})`)}${C.bearer ? secret('apitok', 'Shield', S.showTok, 'showtok', 'Bearer Token') : ''}</div>
      <div class="field-group"><span class="field-label">${t('Custom headers', 'Headers tùy chỉnh')}</span><div class="headers-box">${hdrs}<button class="btn-soft sm" style="align-self:flex-start" data-act="hadd">${I.icon('Plus', 'currentColor', 13)} ${t('Add header', 'Thêm header')}</button></div></div>
      <div style="display:flex;justify-content:flex-end;gap:10px;flex-wrap:wrap"><button class="btn-outline" data-act="apitest">${I.icon('Signal', 'currentColor', 14)} ${t('Test connection', 'Kiểm tra kết nối')}</button><button class="btn-primary" data-act="apisave">${I.icon('Save', '#fff', 14)} ${t('Save settings', 'Lưu cấu hình')}</button></div></div></div>`;
    const field = (id, label, value, ph, icon, type = 'text', extra = '') => `<div class="field-group"><span class="field-label">${label}</span><label class="input-box white">${icon ? I.icon(icon, '#7a8980', 14) : ''}<input id="${id}" data-bind="${id}" value="${esc(value)}" type="${type}" placeholder="${esc(ph)}" aria-label="${esc(label)}" autocomplete="off" spellcheck="false" ${extra}>${id === 'pxpass' ? `<button class="row-act-btn" data-act="showpass" style="border:0;width:24px;height:24px" aria-label="${t('Show or hide', 'Hiện hoặc ẩn')}">${I.icon(S.showPass ? 'EyeOff' : 'Eye', 'currentColor', 14)}</button>` : ''}</label></div>`;
    const bad = S.px.on && !pxValid() && S.pxMsg; // shown after Test or Apply, not while typing
    const proxyCard = `<div class="card"><div style="display:flex;justify-content:space-between;align-items:center;gap:12px"><div><h2 style="margin:0;font-size:16px">${t('Network proxy', 'Proxy mạng')}</h2><p class="page-sub" style="margin:2px 0 0">${t('Route downloads and searches through a proxy server, for example to change the region or the address websites see.', 'Định tuyến tải xuống và tìm kiếm qua máy chủ proxy, ví dụ để đổi khu vực hoặc địa chỉ mà website nhìn thấy.')}</p></div>${sw('pxon', S.px.on, t('Use proxy', 'Dùng proxy'))}</div>
      <hr class="rule"><div class="page-stack" style="gap:12px;${S.px.on ? '' : 'opacity:.55'}">
      <div class="field-group"><span class="field-label">${t('Type', 'Loại')}</span><div style="display:flex;gap:8px">${[['http', 'HTTP'], ['https', 'HTTPS'], ['socks5', 'SOCKS5']].map(([k, l]) => `<button class="radio-pill${S.px.type === k ? ' active' : ''}" data-act="pxtype" data-k="${k}" role="radio" aria-checked="${S.px.type === k}"><span class="radio-dot"></span>${l}</button>`).join('')}</div></div>
      <div class="form-grid-2">${field('pxhost', t('Host', 'Máy chủ'), S.px.host, 'proxy.example.com', 'Compass')}${field('pxport', t('Port', 'Cổng'), S.px.port, S.px.type === 'socks5' ? '1080' : '8080', '', 'text', 'inputmode="numeric" maxlength="5"')}</div>
      <div class="form-grid-2">${field('pxuser', t('Username (optional)', 'Tên đăng nhập (tùy chọn)'), S.px.user, '', 'Key')}${field('pxpass', t('Password (optional)', 'Mật khẩu (tùy chọn)'), S.secrets.pxpass || '', t('Kept in memory only', 'Chỉ giữ trong bộ nhớ'), 'Shield', S.showPass ? 'text' : 'password')}</div>
      ${bad ? `<div role="alert" style="color:var(--danger);font-size:12px">${esc(S.pxMsg)}</div>` : ''}
      <div class="notice-bar" style="background:var(--subtle-bg)">${I.icon('Shield', 'currentColor', 15)} ${t('Credentials stay in memory for this session and are sent only with your own requests. Only use proxies you are allowed to use.', 'Thông tin đăng nhập chỉ nằm trong bộ nhớ của phiên này và chỉ gửi kèm yêu cầu của bạn. Chỉ dùng proxy bạn được phép dùng.')}</div>
      <div style="display:flex;justify-content:flex-end;gap:10px;flex-wrap:wrap"><button class="btn-outline" data-act="pxtest">${I.icon('Signal', 'currentColor', 14)} ${t('Test proxy', 'Kiểm tra proxy')}</button><button class="btn-primary" data-act="pxsave">${I.icon('Save', '#fff', 14)} ${t('Apply', 'Áp dụng')}</button></div></div></div>`;
    const rows = isReal() ? S.apiLog.map((x) => [x.m, x.p, x.tm, x.c]) : API_LOG;
    const logRows = rows.map(([m, p, tm, c]) => apiLogRow(m, p, tm, c)).join('') || empty(t('No requests yet', 'Chưa có yêu cầu'), t('Requests this page sends to the ZM server appear here.', 'Các yêu cầu trang này gửi tới máy chủ ZM sẽ hiện ở đây.'));
    const logs = `<div class="card pad-0">${logRows}</div>`;
    return `<div class="page-stack">${pageHead('API & Proxy', t('Set up the download API, a network proxy, and review the requests this page makes.', 'Thiết lập API tải xuống, proxy mạng và xem các yêu cầu mà trang này gửi đi.'))}
      <div class="card pad-seg"><div class="seg-row" role="tablist">${tabs.map(([k, ic, en, vi]) => `<button class="seg-btn${S.apiTab === k ? ' active' : ''}" role="tab" aria-selected="${S.apiTab === k}" data-act="apitab" data-k="${k}">${I.icon(ic, 'currentColor', 14)} ${t(en, vi)}</button>`).join('')}</div></div>
      <div class="split-api"><div>${S.apiTab === 'config' ? config : S.apiTab === 'proxy' ? proxyCard : logs}</div>
      <div class="page-stack"><div class="card"><h2 style="margin:0 0 10px;font-size:15px">${t('Connection status', 'Trạng thái kết nối')}</h2>
        <div class="notice-bar" style="background:${S.apiOk ? 'var(--soft)' : 'var(--subtle-bg)'}">${S.apiOk ? I.greenCheck(22) : I.icon('Info', 'currentColor', 22)}<div><b>API · ${apiHead()}</b><div style="font-size:12px;color:var(--muted)">${esc(apiSub())}</div></div></div>
        <div class="notice-bar" style="margin-top:8px;background:${S.pxOk ? 'var(--soft)' : 'var(--subtle-bg)'}">${S.pxOk ? I.greenCheck(22) : I.icon('Info', 'currentColor', 22)}<div><b>Proxy · ${pxHead()}</b><div style="font-size:12px;color:var(--muted)">${esc(pxSub())}</div></div></div>
        <div class="kv-row" style="padding:8px 0">${I.icon('Signal', '#7a8980', 14)}<span class="kv-key">Ping</span><span class="badge-pill${S.apiOk ? ' green' : ''}">${S.apiOk ? S.ping + ' ms' : '—'}</span></div>
        <div class="kv-row" style="padding:8px 0">${I.icon('Compass', '#7a8980', 14)}<span class="kv-key">Proxy</span><span class="badge-pill${pxValid() ? ' green' : ''}">${pxValid() ? `${{ socks5: 'SOCKS5', https: 'HTTPS', http: 'HTTP' }[S.px.type]} ${esc(S.px.host.trim())}:${esc(S.px.port.trim())}` : t('Off', 'Tắt')}</span></div></div>
        <div class="card"><h2 style="margin:0 0 6px;font-size:15px">${t('Recent requests', 'Yêu cầu gần đây')}</h2>${rows.slice(0, 5).map(([m, p, tm, c]) => apiLogRow(m, p, tm, c)).join('') || `<div class="page-sub">${t('Nothing yet.', 'Chưa có.')}</div>`}</div></div></div></div>`;
  }
  const apiLogRow = (m, p, tm, c) => { const ok = c < 400; return `<div class="setting-row" style="flex-direction:row;align-items:center;padding:8px 6px"><span class="badge-pill ${ok ? 'green' : 'danger'}" style="min-width:48px;justify-content:center">${m}</span><div class="setting-text"><div class="setting-title truncate">${esc(p)}</div><div class="setting-desc">${tm} · ${c} (${ok ? t('Success', 'Thành công') : t('Error', 'Lỗi')})</div></div>${ok ? I.greenCheck(16) : I.icon('Alert', '#b83b32', 16)}</div>`; };

  function pageSettings() {
    const rows = [
      ['Folder', t('Default save folder', 'Thư mục lưu mặc định'), inApp() ? t('Finished files are saved in this folder.', 'Tệp tải xong được lưu trong thư mục này.') : t('The browser decides where finished files are saved.', 'Trình duyệt quyết định nơi lưu các tệp đã tải xong.'), `<span style="display:flex;gap:8px;align-items:center;min-width:0"><span class="badge-pill truncate" style="max-width:240px" title="${esc(inApp() ? S.srv.dir : 'Downloads')}">${esc(inApp() ? S.srv.dir.split(/[\\/]/).slice(-2).join('/') : 'Downloads')}</span>${inApp() ? `<button class="btn-outline" data-act="revealdir">${I.icon('Folder', 'currentColor', 14)} ${REVEAL_LBL()}</button>` : ''}</span>`],
      ['Download', t('Download mode', 'Chế độ tải'), t('Default method for new downloads (Standard tries direct first).', 'Phương thức mặc định cho lượt tải mới (Tải tiêu chuẩn ưu tiên tải trực tiếp).'), sel('setMethod', S.method, methodOpts(), 'method')],
      ['Layers', t('Concurrent downloads', 'Số luồng tải đồng thời'), t('Number of tasks that run at once (1 – 16).', 'Số tác vụ tải đồng thời (1 – 16).'), sel('conc', S.set.conc, [1, 2, 3, 4, 5, 8, 16].map((n) => [n, n]))],
      ['ClipboardPaste', t('Download on paste', 'Tải ngay khi dán'), t('In Downloads, paste links with Ctrl+V or ⌘V to start downloading. Saved automatically.', 'Ở tab Tải xuống, dán link bằng Ctrl+V hoặc ⌘V để tải ngay. Tùy chọn được lưu tự động.'), sw('set-pasteDownload', S.set.pasteDownload, t('Download on paste', 'Tải ngay khi dán'))],
      ['RotateCw', t('Auto resume', 'Tự động khôi phục'), t('Continue unfinished tasks after restart or network loss.', 'Tự động tiếp tục các tác vụ đang tải khi khởi động lại hoặc sau mất kết nối.'), sw('set-resume', S.set.resume, t('Auto resume', 'Tự động khôi phục'))],
      ['Hd', t('Default quality', 'Chất lượng mặc định'), t('Preferred quality when several options exist.', 'Chất lượng ưu tiên khi tải video (nếu có nhiều tùy chọn).'), sel('quality', S.set.quality, qualities())],
      ['GlobeLang', t('Language', 'Ngôn ngữ'), t('Interface language.', 'Ngôn ngữ hiển thị của ứng dụng.'), sel('lang', lang, [['vi', 'Tiếng Việt'], ['en', 'English']])],
      ['Sun', t('Theme', 'Giao diện'), t('Appearance mode.', 'Chế độ hiển thị của ứng dụng.'), sel('theme', 'light', [['light', t('Light', 'Sáng')]])],
    ];
    const cookieHelp = t(
      'Paste a Netscape cookies.txt export or the browser Cookie header for sites that need a login (YouTube age-restrict, private FB/IG/X, Bilibili, SoundCloud…). Cookies stay on this device only and are never sent to a public web server. DRM / paid VIP streams still cannot be unlocked.',
      'Dán Netscape cookies.txt hoặc header Cookie của trình duyệt cho các trang cần đăng nhập (YouTube giới hạn tuổi, FB/IG/X riêng tư, Bilibili, SoundCloud…). Cookie chỉ lưu trên thiết bị này, không gửi lên máy chủ công khai. Luồng DRM / VIP trả phí vẫn không mở được.'
    );
    const cookieRows = (S.cookies.items || []).map((it) => {
      const plats = (it.platforms || []).join(', ') || '—';
      const st = it.expired
        ? `<span class="badge-pill danger">${t('Expired', 'Hết hạn')}</span>`
        : `<span class="badge-pill green">${t('Has cookies', 'Có cookie')} · ${it.count}</span>`;
      return `<div class="setting-row"><span class="setting-icon-tile">${I.icon('Key', '#326b50', 16)}</span><div class="setting-text"><div class="setting-title">${esc(it.domain)}</div><div class="setting-desc">${esc(plats)}</div></div><span style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">${st}<button class="btn-outline sm" data-act="cookietest" data-domain="${esc(it.domain)}">${t('Test', 'Thử')}</button><button class="btn-outline sm" data-act="cookieclear" data-domain="${esc(it.domain)}">${t('Clear', 'Xóa')}</button></span></div>`;
    }).join('') || `<div class="page-sub" style="padding:8px 0">${t('No cookies imported yet.', 'Chưa nhập cookie nào.')}</div>`;
    const cookiesCard = (inApp() && S.srv && S.srv.cookies) ? `<div class="card" id="cookieSettings"><h2 style="margin:0;font-size:16px">${t('Accounts / Cookies', 'Tài khoản / Cookies')}</h2><p class="page-sub" style="margin-bottom:12px">${cookieHelp}</p><hr class="rule">
      ${cookieRows}<hr class="rule">
      <div class="setting-row" style="align-items:flex-start"><span class="setting-icon-tile">${I.icon('Key', '#326b50', 16)}</span><div class="setting-text" style="flex:1;min-width:0"><div class="setting-title">${t('Add cookies', 'Thêm cookie')}</div><div class="setting-desc">${t('Domain first, then paste. Prefer Netscape cookies.txt from a browser extension.', 'Nhập tên miền trước, rồi dán. Nên dùng Netscape cookies.txt từ tiện ích trình duyệt.')}</div>
        <div style="display:flex;flex-direction:column;gap:8px;margin-top:10px">
          <label class="input-box white"><span style="color:var(--muted);font-size:12px;min-width:72px">${t('Domain', 'Tên miền')}</span><input id="cookieDomain" data-bind="cookieDomain" value="${esc(S.cookies.domain)}" placeholder="youtube.com" autocomplete="off" spellcheck="false"></label>
          <label class="input-box white" style="align-items:flex-start"><span style="color:var(--muted);font-size:12px;min-width:72px;padding-top:6px">${t('Cookies', 'Cookies')}</span><textarea id="cookieText" data-bind="cookieText" rows="4" style="flex:1;min-width:0;border:0;background:transparent;resize:vertical;font:inherit;padding:6px 0" placeholder="SID=…; HSID=…  ${t('or Netscape cookies.txt', 'hoặc Netscape cookies.txt')}" autocomplete="off" spellcheck="false">${esc(S.cookies.text)}</textarea></label>
          <div style="display:flex;gap:10px;flex-wrap:wrap;align-items:center">
            <button class="btn-outline sm" data-act="cookiehdr" aria-pressed="${S.cookies.header ? 'true' : 'false'}">${S.cookies.header ? t('Mode: Cookie header', 'Chế độ: header Cookie') : t('Mode: Netscape cookies.txt', 'Chế độ: Netscape cookies.txt')}</button>
            <span style="flex:1"></span>
            <button class="btn-outline" data-act="cookieadd" ${S.cookies.busy ? 'disabled' : ''}>${I.icon('Save', 'currentColor', 14)} ${t('Save', 'Lưu')}</button>
          </div>
          ${S.cookies.msg ? `<div class="page-sub" style="color:var(--danger)">${esc(S.cookies.msg)}</div>` : ''}
        </div></div></div></div>` : '';
    return `<div class="page-stack max-980">${pageHead(t('Settings', 'Cài đặt'), t('Adjust downloads, appearance and system logs.', 'Tùy chỉnh tải xuống, giao diện và nhật ký.'))}
      <div class="card"><h2 style="margin:0;font-size:16px">${t('General & Downloads', 'Thiết lập chung & Tải xuống')}</h2><p class="page-sub" style="margin-bottom:6px">${t('Core options for storage, concurrency, quality and appearance.', 'Các thiết lập cốt lõi cho thư mục lưu, số luồng tải, chất lượng và giao diện.')}</p><hr class="rule">
      ${rows.map(([ic, ti, d, ctl]) => `<div class="setting-row"><span class="setting-icon-tile">${I.icon(ic, '#326b50', 16)}</span><div class="setting-text"><div class="setting-title">${ti}</div><div class="setting-desc">${d}</div></div>${ctl}</div>`).join('')}
      <hr class="rule"><div style="display:flex;gap:10px;justify-content:space-between;flex-wrap:wrap;margin-top:10px"><button class="btn-outline" data-act="reset">${I.icon('Refresh', 'currentColor', 14)} ${isReal() ? t('Clear session', 'Xóa phiên') : t('Reset sample data', 'Đặt lại dữ liệu mẫu')}</button><div style="display:flex;gap:8px"><button class="btn-outline" data-act="undo">${I.icon('Undo', 'currentColor', 14)} ${t('Undo', 'Hoàn tác')}</button><button class="btn-primary" data-act="save">${I.icon('Save', '#fff', 14)} ${t('Save changes', 'Lưu thay đổi')}</button></div></div></div>
      ${cookiesCard}</div>`;
  }

  const clock = (ms) => new Date(ms).toLocaleTimeString(lang === 'vi' ? 'vi-VN' : 'en-US', { hour12: false });
  // Real mode: events derived from this session's tasks and requests, never from sample data.
  const logRows = () => {
    if (!isReal()) return LOGS.map(([lv, mod, msg], i) => [lv, mod, msg, `00:0${i}:1${i}`]);
    const jobs = S.jobs.map((j) => [j.state === 'err' ? 'warn' : 'info', 'queue', `task ${j.id} ${j.state === 'err' ? 'failed' : j.state === 'done' ? 'completed' : 'queued'} (${j.src})${j.state === 'err' && j.reason ? `: ${j.reason}` : ''}`, j.created ? clock(j.created * 1000) : '—']);
    return jobs.concat(S.apiLog.map((x) => [x.c < 400 ? 'info' : 'warn', 'net', `${x.m} ${x.p} → ${x.c}`, x.tm]));
  };
  function pageLogs() {
    const levels = ['all', 'info', 'warn'];
    const rows = logRows().filter((l) => S.logLevel === 'all' || l[0] === S.logLevel).map(([lv, mod, msg, tm]) => `<div class="table-row"><span class="badge-pill${lv === 'warn' ? ' danger' : ' green'}" style="min-width:48px;justify-content:center">${lv}</span><code style="width:80px">${mod}</code><span style="flex:1">${esc(msg)}</span><span style="color:var(--muted);font-size:11.5px">${tm}</span></div>`).join('') || empty(t('No events yet', 'Chưa có sự kiện'), t('Events from this session appear here.', 'Sự kiện của phiên này sẽ hiện ở đây.'));
    return `<div class="page-stack max-980">${pageHead(t('Logs', 'Nhật ký'), isReal() ? t('Redacted events from this session. Nothing is stored permanently.', 'Sự kiện của phiên này đã che thông tin nhạy cảm. Không lưu lâu dài.') : t('Redacted sample events. This page keeps no persistent logs.', 'Sự kiện mẫu đã che thông tin nhạy cảm. Trang này không lưu nhật ký lâu dài.'))}
      <div class="filter-tabs">${levels.map((l) => `<button class="filter-tab${S.logLevel === l ? ' active' : ''}" data-act="loglv" data-k="${l}">${l === 'all' ? t('All', 'Tất cả') : l}</button>`).join('')}</div><div class="card pad-0">${rows}</div></div>`;
  }
  function pageUpdates() {
    const v = 'v' + verOf(), os = S.srv && S.srv.os, arch = S.srv && S.srv.arch;
    const platform = inApp()
      ? (os === 'macos' ? (arch === 'aarch64' ? 'macOS (Apple Silicon / arm64)' : 'macOS (Intel / x64)') : os === 'windows' ? 'Windows 10/11 (x64)' : os === 'linux' ? 'Linux (x64)' : `${os} (${arch})`)
      : t('Web (modern browser)', 'Web (trình duyệt hiện đại)');
    const engine = inApp() ? 'Rust Native • Tauri WebView • Telluride MP4/HLS' : 'Rust • Telluride MP4/HLS';
    const status = upText();
    const fresh = !!(S.upInfo && S.upInfo.newer);
    const info = [[t('Current version', 'Phiên bản hiện tại'), v], [t('Target platform', 'Nền tảng bản dựng'), platform], [t('Core engine', 'Nhân xử lý'), engine]];
    const notes = [
      t('One interface for Web, Desktop and Mobile: Downloads, Discover, Following, Library, API & Proxy and Settings.', 'Một giao diện dùng chung cho Web, Desktop và Mobile: Tải xuống, Khám phá, Theo dõi, Thư viện, API & Proxy và Cài đặt.'),
      t('Direct multi-platform extraction, HLS segment muxing, and automatic thumbnail caching.', 'Tải trực tiếp đa nền tảng, ghép luồng HLS và tự động lưu đệm ảnh thu nhỏ.'),
      t('Optional Custom REST Provider fallback and network proxy (HTTP, HTTPS, SOCKS5); keys stay in memory only.', 'Hỗ trợ Custom REST Provider dự phòng và proxy mạng (HTTP, HTTPS, SOCKS5); khóa chỉ nằm trong bộ nhớ.'),
    ];
    return `<div class="page-stack max-980">${pageHead(t('Software Update', 'Cập nhật'), t('Check build version, release channel, and recent improvements.', 'Kiểm tra phiên bản hiện tại, kênh phát hành và ghi chú nâng cấp.'))}
      <div class="card"><div style="display:flex;align-items:center;gap:14px;flex-wrap:wrap"><span class="logo-badge" style="width:46px;height:46px;font-size:18px">ZM</span>
        <div style="flex:1;min-width:200px"><div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap"><b style="font-size:16px">ZM Universal Downloader</b><span class="badge-pill green">${v}</span><span class="badge-pill">Stable</span></div>
        <div style="display:flex;align-items:center;gap:6px;margin-top:5px;color:var(--green-text);font-size:12.5px;font-weight:600">${I.greenCheck(14)} ${status}</div></div>
        ${fresh && S.upInfo.url ? `<button class="btn-primary" data-act="upopen">${I.icon('Download', '#fff', 14)} ${t('Get the update', 'Tải bản mới')}</button>` : `<button class="btn-primary" data-act="upcheck">${I.icon('RotateCw', '#fff', 14)} ${t('Check for updates', 'Kiểm tra cập nhật')}</button>`}</div>
        <div style="margin-top:14px;padding:12px;border:1px solid var(--soft-border);border-radius:9px;background:var(--subtle-bg)">${info.map(([k, x]) => `<div class="kv-row" style="padding:4px 0"><span class="kv-key" style="width:170px;flex:none">${k}</span><b style="font-weight:500;font-size:12.5px">${esc(x)}</b></div>`).join('')}</div>
        <hr class="rule"><div style="display:flex;align-items:center;gap:12px"><div style="flex:1"><div style="font-weight:600;font-size:13px">${t('Notify about new releases', 'Thông báo khi có bản cập nhật mới')}</div><div style="color:var(--muted);font-size:11.5px">${t('Only checks when requested or opted in. Never installs silently.', 'Chỉ kiểm tra khi bạn bật tùy chọn này, không tự ý cài đặt ngầm.')}</div></div>${sw('upnotify', S.upNotify, t('Notify about new releases', 'Thông báo khi có bản cập nhật mới'))}</div></div>
      <div class="card"><b style="font-size:15px">${t('Release highlights', 'Điểm mới trong phiên bản')} ${v}</b><hr class="rule">${notes.map((n) => `<div style="display:flex;align-items:center;gap:8px;padding:5px 0;font-size:12.5px">${I.greenCheck(13)} <span style="flex:1">${n}</span></div>`).join('')}</div></div>`;
  }

  // Result of the last update check (the server reads the latest GitHub Release, or ZM_UPDATE_URL if set).
  function upText() {
    const u = S.upInfo;
    if (u && u.error) return t('Could not check for updates right now.', 'Hiện chưa kiểm tra được cập nhật.');
    if (u && u.configured === false) return t('Update checks are turned off on this server (ZM_UPDATE_URL=off).', 'Máy chủ đã tắt kiểm tra cập nhật (ZM_UPDATE_URL=off).');
    if (u && u.newer) return `${t('New version available', 'Có phiên bản mới')}: v${u.latest}${u.notes ? ' • ' + u.notes : ''}`;
    if (S.upChecked) return t('Checked just now • You are on the latest release.', 'Vừa kiểm tra xong • Bạn đang dùng phiên bản mới nhất.');
    return inApp() ? t('Up to date • Native build.', 'Phiên bản hiện tại là bản ổn định mới nhất.') : t('Up to date • Web build.', 'Phiên bản hiện tại là bản ổn định mới nhất.');
  }

  /* ---------- shell ---------- */
  function shell(body) {
    const totalSpeed = S.jobs.filter((j) => j.state === 'run').reduce((a, j) => a + j.speed, 0);
    const active = S.jobs.filter((j) => j.state === 'run').length;
    const nav = (arr, sys) => arr.map(([k, en, vi, ic]) => {
      const badge = k === 'downloads' ? S.jobs.filter((j) => j.state !== 'done').length : k === 'following' ? S.channels.length : 0;
      return `<div class="nav-item-wrap${S.page === k ? ' active' : ''}"><span class="nav-indicator"></span><a class="nav-btn" href="#${k}" style="text-decoration:none" ${S.page === k ? 'aria-current="page"' : ''} title="${t(en, vi)}">${I.icon(ic, 'currentColor', 16)}<span class="nav-label">${t(en, vi)}</span>${badge && !S.compact ? `<span class="badge-pill">${badge}</span>` : ''}</a></div>`;
    }).join('');
    return `<aside class="sidebar${S.compact ? ' compact' : ''}"><div class="brand"><span class="logo-badge">ZM</span>${S.compact ? '' : `<div class="brand-text"><div class="brand-title">ZM Universal\nDownloader</div><div class="brand-sub">${t('PLATFORM-AWARE DOWNLOADS', 'TẢI NỘI DUNG ĐA NỀN TẢNG')}</div></div>`}</div>
      ${S.compact ? '' : `<div class="sys-heading">${t('MAIN', 'CHÍNH')}</div>`}${nav(PAGES)}<div class="sidebar-sep"></div>${S.compact ? '' : `<div class="sys-heading">${t('SYSTEM', 'HỆ THỐNG')}</div>`}${nav(SYSTEM)}
      ${S.compact ? '' : (() => { const st = storage(); return `<div class="sidebar-foot"><div class="storage-card"><div class="storage-top">${I.icon('HardDrive', 'currentColor', 13)}<span class="storage-used">${st.text}</span></div><div class="progress-track"><div class="progress-fill" style="width:${st.pct}%"></div></div></div><div class="ver-mini">ZM · v${verOf()}</div></div>`; })()}<div class="sidebar-end"></div></aside>
    <div class="workspace"><header class="topbar">
      <button class="icon-box-btn" data-act="back" aria-label="${t('Back', 'Quay lại')}">${I.icon('ChevronLeft', 'currentColor', 16)}</button>
      <label class="global-search">${I.icon('Search', '#7a8980', 15)}<input id="gq" data-bind="gq" value="${esc(S.gq)}" placeholder="${t('Search content, links or library…', 'Tìm kiếm nội dung, liên kết hoặc trong thư viện…')}" aria-label="${t('Search', 'Tìm kiếm')}" autocomplete="off"><span class="kbd-chip hide-sm">Ctrl + K</span></label>
      <span class="topbar-spacer"></span>
      <button class="mode-pill${isReal() ? ' real' : ''}" data-act="mode" title="${t('Switch mode', 'Đổi chế độ')}"><span class="mode-dot"></span><span class="hide-sm">${isReal() ? t('Real • Use preview', 'Thật • Dùng xem thử') : t('Preview • Use real', 'Xem thử • Dùng bản thật')}</span></button>
      <button class="lang-btn" data-act="lang" aria-label="${t('Switch language', 'Đổi ngôn ngữ')}">${lang === 'vi' ? 'VI' : 'EN'}</button>
      <button class="ghost-btn" data-act="bell" aria-label="${t('Notifications', 'Thông báo')}">${I.bellWithDot(18)}</button>
      <span class="avatar-pill hide-sm"><span class="ma-circle">MA</span></span></header>
    <main class="content-scroll" id="main" tabindex="-1">${body}</main>
    <footer class="footerbar"><span class="footer-item"><span class="engine-dot"></span> ${t('Engine', 'Công cụ tải')}: <b>${isReal() ? (S.srv ? (inApp() ? t('ZM engine (on this device)', 'ZM engine (trên thiết bị)') : t('ZM engine (server)', 'ZM engine (máy chủ)')) : S.srv === null ? t('Connecting…', 'Đang kết nối…') : t('Browser HTTPS', 'HTTPS trình duyệt')) : t('Simulated', 'Mô phỏng')}</b></span><span class="footer-sep hide-sm"></span><span class="footer-item hide-sm">${I.icon('Layers', 'currentColor', 13)} ${t('Mode', 'Chế độ')}: ${sel('ftMethod', S.method, methodOpts(), 'method')}</span><span class="footer-sep hide-sm"></span><span class="footer-item">${I.icon('Bolt', 'currentColor', 13)} ${t('Speed', 'Tốc độ tổng')}: <b>${fmtSpeed(totalSpeed)}</b> <span class="hide-sm">(${active})</span></span><span class="footer-sep hide-sm"></span><span class="footer-item hide-sm">${I.icon('HardDrive', 'currentColor', 13)} ${isReal() && !(S.srv && S.srv.disk) ? t('Kept', 'Lưu giữ') : t('Free', 'Dung lượng trống')}: <b>${storage().free}</b></span></footer></div>
    ${dialogHtml()}`;
  }
  // The toast lives outside #app: render() rebuilds #app every second, which would replay its slide-in as if it were raised again.
  let toastSig = '';
  function syncToast() {
    let host = document.getElementById('toastHost');
    if (!host) {
      host = document.createElement('div'); host.id = 'toastHost';
      host.addEventListener('click', (ev) => { const b = ev.target.closest('[data-act]'); const fn = b && A[b.dataset.act]; if (fn) fn(b, ev); });
      document.body.appendChild(host);
    }
    const html = S.toast ? `<div class="toast notice-bar ${S.toastKind || 'info'}" role="${S.toastKind === 'err' ? 'alert' : 'status'}">${S.toastKind === 'ok' ? I.icon('Check', 'currentColor', 16) : I.icon(S.toastKind === 'err' || S.toastKind === 'warn' ? 'Alert' : 'Info', 'currentColor', 16)} <span style="flex:1">${esc(S.toast)}</span>${S.toastAct ? `<button class="btn-outline sm" data-act="${esc(S.toastAct.act)}">${esc(S.toastAct.label)}</button>` : ''}</div>` : '';
    const sig = html && `${S.toastN}|${html}`;
    if (sig !== toastSig) { host.innerHTML = html; toastSig = sig; }
  }

  const PAGE_FN = { downloads: pageDownloads, discover: pageDiscover, following: pageFollowing, library: pageLibrary, api: pageApi, settings: pageSettings, logs: pageLogs, updates: pageUpdates };

  function render() {
    const a = document.activeElement;
    const keep = a && a.id && root.contains(a) ? { id: a.id, s: a.selectionStart, e: a.selectionEnd } : null;
    const scroll = document.getElementById('main');
    const top = scroll ? scroll.scrollTop : 0;
    const bulkTop = root.querySelector('.bulk-list')?.scrollTop;
    document.documentElement.lang = lang;
    document.title = `${t(...(PAGES.concat(SYSTEM).find((p) => p[0] === S.page).slice(1, 3)))} · ZM Universal Downloader`;
    root.innerHTML = shell(PAGE_FN[S.page]());
    const m = document.getElementById('main');
    if (m) m.scrollTop = top;
    const list = root.querySelector('.bulk-list');
    if (list && bulkTop) list.scrollTop = bulkTop;
    attachSentinel();
    syncBar();
    syncToast();
    if (S.dlg && !keep) { const f = document.getElementById(S.dlg.kind === 'prompt' ? 'dlgInput' : 'dlgOk'); if (f) f.focus(); }
    if (keep) {
      const el = document.getElementById(keep.id);
      if (el) { el.focus({ preventScroll: true }); try { el.setSelectionRange(keep.s, keep.e); } catch { /* not a text input */ } }
    }
  }

  /* ---------- actions ---------- */
  const platformOf = (u) => {
    const h = u.hostname.replace(/^www\./, '').toLowerCase();
    return [['youtube.com', 'YouTube'], ['youtu.be', 'YouTube'], ['tiktok.com', 'TikTok'], ['bilibili.com', 'Bilibili'], ['douyin.com', 'Douyin'], ['instagram.com', 'Instagram'], ['facebook.com', 'Facebook'], ['vimeo.com', 'Vimeo']].find(([d]) => h === d || h.endsWith('.' + d))?.[1] || h;
  };
  const addJob = (title, src, scene) => {
    S.jobs.push({ id: S.nextId++, title, src, scene, dur: '00:30', qual: 'MP4 • Auto', total: 100 * MB, bytes: 0, speed: 0, state: 'queue' });
  };
  const KNOWN = ['youtube.com', 'youtu.be', 'tiktok.com', 'bilibili.com', 'douyin.com', 'vimeo.com'];
  const isKnown = (u) => { const h = u.hostname.replace(/^www\./, '').toLowerCase(); return KNOWN.some((d) => h === d || h.endsWith('.' + d)); };
  const privateHost = (h0) => {
    const h = h0.replace(/^\[|\]$/g, '').toLowerCase();
    if (h === 'localhost' || h.endsWith('.localhost') || h.endsWith('.local') || h.endsWith('.internal') || h === '::1' || /^(fc|fd|fe80)/.test(h) && h.includes(':')) return true;
    const m = h.match(/^(\d+)\.(\d+)\.(\d+)\.(\d+)$/);
    if (!m) return false;
    const a = +m[1], b = +m[2];
    return a === 0 || a === 10 || a === 127 || (a === 169 && b === 254) || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 100 && b >= 64 && b <= 127);
  };
  const fileName = (u) => { try { return decodeURIComponent(u.pathname.split('/').filter(Boolean).pop() || 'media'); } catch { return 'media'; } };
  const kindOf = (type) => (/^audio\//.test(type) ? 'audio' : /^image\//.test(type) ? 'image' : 'video');
  const failJob = (j, reason) => { j.state = 'err'; j.speed = 0; j.reason = reason; };

  /* Real mode: direct HTTPS file download inside the browser. Platform pages need the ZM engine service. */
  async function startReal(j) {
    j.state = 'run'; j.bytes = 0; j.speed = 0; j.reason = '';
    const ctl = new AbortController();
    j.ctl = ctl;
    try {
      const r = await fetch(j.url, { signal: ctl.signal, credentials: 'omit', referrerPolicy: 'no-referrer', cache: 'no-store' });
      if (!r.ok) throw new Error('HTTP ' + r.status);
      const len = Number(r.headers.get('content-length')) || 0;
      if (len > LIMIT) throw new Error('LIMIT');
      const type = (r.headers.get('content-type') || 'application/octet-stream').split(';')[0];
      j.total = len; j.qual = type;
      const reader = r.body.getReader();
      const chunks = [];
      let last = performance.now(), lastB = 0;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        chunks.push(value); j.bytes += value.length;
        if (j.bytes > LIMIT) throw new Error('LIMIT');
        const now = performance.now();
        if (now - last >= 500) { j.speed = (j.bytes - lastB) / ((now - last) / 1000); last = now; lastB = j.bytes; }
      }
      const blob = new Blob(chunks, { type });
      j.total = j.bytes; j.state = 'done'; j.speed = 0; j.blobUrl = URL.createObjectURL(blob); j.mime = type; j.ctl = null;
      const name = fileName(new URL(j.url));
      S.lib.unshift({ id: 'r' + j.id, kind: kindOf(type), title: name, src: j.src, scene: j.scene, dur: '—', when: [new Date().toLocaleString('vi-VN'), new Date().toLocaleString('en-US')], ts: Date.now(), size: j.bytes, folder: 'Downloads', res: type, tags: [], blobUrl: j.blobUrl, fname: 'ZM-' + name });
      save(j.blobUrl, 'ZM-' + name);
    } catch (e) {
      if (j.state === 'pause') return render();
      failJob(j, e.message === 'LIMIT' ? t('Too large for the browser (limit 512 MiB).', 'Quá lớn cho trình duyệt (giới hạn 512 MiB).')
        : /^HTTP/.test(e.message) ? e.message
        : t('Blocked by the browser (CORS) or unreachable.', 'Bị trình duyệt chặn (CORS) hoặc không kết nối được.'));
    }
    render();
    pump();
  }
  const save = (href, name) => { const a = document.createElement('a'); a.href = href; a.download = name; a.rel = 'noopener'; document.body.appendChild(a); a.click(); a.remove(); };
  // App only: select a finished file in the OS file manager (`what` is 'reveal' or 'open'), or open the whole download folder.
  const where = () => (S.srv && S.srv.dir ? `${t('Files are saved in', 'Tệp được lưu trong')}: ${S.srv.dir}` : '');
  const showInFolder = (path, what = 'reveal') => {
    if (!canReveal()) { const w = where(); if (w) toast(w); return Promise.resolve(); }
    return api(path, 'POST').then(
      () => toast(what === 'open' ? t('Opened the file.', 'Đã mở tệp.') : t('Opened the folder.', 'Đã mở thư mục.'), 'ok'),
      (e) => { const w = e.code === 'UNSUPPORTED' ? where() : ''; if (w) toast(w); else toast(reasonOf(e.code), 'err'); },
    );
  };

  /* ---------- player: a modal outside #app, so list refreshes never interrupt playback ---------- */
  const MIME = { mp4: 'video/mp4', m4v: 'video/mp4', webm: 'video/webm', mkv: 'video/x-matroska', mov: 'video/quicktime', m4a: 'audio/mp4', mp3: 'audio/mpeg', ogg: 'audio/ogg', opus: 'audio/ogg', wav: 'audio/wav', flac: 'audio/flac', aac: 'audio/aac' };
  const playKindOf = (ext) => (AUDIO_EXT.test(ext) ? 'audio' : /^(mp4|m4v|webm|mkv|mov)$/i.test(ext) ? 'video' : '');
  // What the player needs for a finished download (row), or null: sample data, images and files that are not on this device.
  const playableJob = (j) => {
    if (!j || j.state !== 'done') return null;
    if (j.srv) {
      const ext = String((j.file && j.file.ext) || '').toLowerCase(), kind = playKindOf(ext);
      return kind ? { kind, ext, mime: MIME[ext], title: j.title, src: j.src, thumb: j.thumb, url: `/api/jobs/${j.id}/file?inline=1`, save: `/api/jobs/${j.id}/file`, name: j.file.name, jid: j.id, sourceUrl: j.url } : null;
    }
    const m = j.blobUrl && /^(audio|video)\//.exec(j.mime || '');
    return m ? { kind: m[1], ext: (j.mime.split('/')[1] || '').toLowerCase(), mime: j.mime, title: j.title, src: j.src, url: j.blobUrl, save: j.blobUrl, name: `ZM-${j.title}` } : null;
  };
  const playableLib = (x) => {
    if (!x || !x.blobUrl) return null;
    if (x.jid) { const kind = playKindOf(x.ext); return kind ? { kind, ext: x.ext, mime: MIME[x.ext], title: x.title, src: x.src, thumb: x.thumb, url: x.playUrl, save: x.blobUrl, name: x.fname, jid: x.jid, sourceUrl: x.url } : null; }
    const m = /^(audio|video)\//.exec(x.res || '');
    return m ? { kind: m[1], ext: x.res.split('/')[1].toLowerCase(), mime: x.res, title: x.title, src: x.src, url: x.blobUrl, save: x.blobUrl, name: x.fname } : null;
  };
  // A thumbnail (the real picture when the source gave one); playable items turn it into a Play button.
  const mediaThumb = (x, w, h, it, act, overlay = !!it) => {
    let html = I.thumbnail(x.scene, x.dur, w, h, overlay);
    if (x.thumb) html = html.replace('</svg>', `</svg><img style="position:absolute;inset:0" src="${esc(x.thumb)}" alt="" loading="lazy" referrerpolicy="no-referrer" onerror="this.remove()">`);
    return it ? `<button class="thumb-play" tabindex="-1" data-act="${act}" data-id="${x.id}" title="${t('Play', 'Phát')}" aria-label="${t('Play', 'Phát')}: ${esc(x.title)}">${html}</button>` : html;
  };
  let player = null;
  const closePlayer = () => {
    if (!player) return;
    const { el, media, onKey } = player;
    player = null;
    document.removeEventListener('keydown', onKey, true);
    if (media) { media.pause(); media.removeAttribute('src'); media.load(); }
    clearTimeout(playerTimer);
    el.remove();
  };
  let playerTimer;
  const openPlayer = (it) => {
    closePlayer();
    const media = document.createElement(it.kind);
    const ok = media.canPlayType(it.mime || '') !== '';
    const app = inApp() && it.jid; // the app's files are already on this device: offer the folder instead of a download
    const el = document.createElement('div');
    el.className = 'player-backdrop';
    el.innerHTML = `<div class="player card" role="dialog" aria-modal="true" aria-labelledby="plTitle" tabindex="-1">
      <div class="player-head"><div style="min-width:0;flex:1"><h2 id="plTitle" class="truncate" title="${esc(it.title)}">${esc(it.title)}</h2>${plat(it.src)}</div><button class="row-act-btn" data-pl="close" aria-label="${t('Close', 'Đóng')} (Esc)" title="${t('Close', 'Đóng')} (Esc)">${I.icon('Close', 'currentColor', 13)}</button></div>
      <div class="player-stage ${it.kind}"><div class="player-cover">${it.kind === 'audio' ? (it.thumb ? `<img src="${esc(it.thumb)}" alt="" referrerpolicy="no-referrer" onerror="this.remove()">` : '') + I.icon('Music', '#7a8980', 44) : ''}</div></div>
      <div class="player-msg" role="alert" hidden>${app ? (canReveal() ? t(`This viewer cannot play ${String(it.ext).toUpperCase()} files. Open the folder, or use your default player.`, `Không phát được tệp ${String(it.ext).toUpperCase()} tại đây. Hãy mở thư mục hoặc mở bằng trình phát mặc định.`) : t(`This viewer cannot play ${String(it.ext).toUpperCase()} files.`, `Không phát được tệp ${String(it.ext).toUpperCase()} tại đây.`)) : t(`This browser cannot play ${String(it.ext).toUpperCase()} files. Save the file and open it in a media player.`, `Trình duyệt này không phát được tệp ${String(it.ext).toUpperCase()}. Hãy lưu tệp rồi mở bằng trình phát khác.`)}</div>
      <div class="player-foot">${it.sourceUrl ? `<button class="btn-primary" data-pl="compatible" hidden>${t('Download a compatible copy', 'Tải lại bản tương thích')}</button>` : ''}${app ? (canReveal() ? `<button class="btn-outline" data-pl="open">${I.icon('Play', 'currentColor', 13)} ${t('Open with default player', 'Mở bằng trình phát mặc định')}</button><button class="btn-soft" data-pl="reveal">${I.icon('Folder', 'currentColor', 13)} ${REVEAL_LBL()}</button>` : '') : `<a class="btn-soft" data-pl="save" href="${esc(it.save)}" download="${esc(it.name || it.title)}">${I.icon('Download', 'currentColor', 13)} ${t('Save file', 'Lưu tệp')}</a>`}<button class="btn-outline" data-pl="close">${t('Close', 'Đóng')}</button></div></div>`;
    const stage = el.querySelector('.player-stage'), msg = el.querySelector('.player-msg');
    const fail = () => {
      clearTimeout(playerTimer);
      media.pause(); media.hidden = true; msg.hidden = false;
      const retry = el.querySelector('[data-pl="compatible"]'); if (retry) retry.hidden = false;
    };
    const iphone = S.srv?.os === 'ios' || /iPhone|iPad|iPod/.test(navigator.userAgent);
    if (iphone && it.jid && /^(mp4|m4v|webm|mov|mkv)$/.test(it.ext)) {
      api(`/jobs/${it.jid}/probe`).then((info) => {
        if (!el.isConnected || player?.el !== el) return;
        const types = { av1: 'video/mp4; codecs="av01.0.08M.08"', vp9: 'video/webm; codecs="vp09.00.10.08"', vp8: 'video/webm; codecs="vp8"', vorbis: 'audio/ogg; codecs="vorbis"' };
        if ((info.codecs || []).some((c) => types[c] && !media.canPlayType(types[c]))) {
          msg.textContent = t('This file uses a codec that may not play on this iPhone. Download a compatible H.264/AAC copy.', 'Tệp dùng codec có thể không phát được trên iPhone này. Hãy tải lại bản H.264/AAC tương thích.');
          fail();
        }
      }).catch(() => {});
    }
    if (ok) {
      media.controls = true; media.preload = 'metadata'; media.setAttribute('aria-label', it.title);
      if (it.kind === 'video') { media.playsInline = true; if (it.thumb) media.poster = it.thumb; }
      media.addEventListener('error', fail);
      media.addEventListener('playing', () => clearTimeout(playerTimer), { once: true });
      if (iphone) playerTimer = setTimeout(() => { if (!media.videoWidth && it.kind === 'video') fail(); }, 15000);
      media.src = it.url;
      stage.appendChild(media);
    } else msg.hidden = false;
    const onKey = (ev) => {
      if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); closePlayer(); return; }
      if (ev.key === ' ' && ok && !media.hidden && !ev.target.closest('button,a,input,video,audio')) { ev.preventDefault(); if (media.paused) media.play().catch(() => {}); else media.pause(); return; }
      if (ev.key !== 'Tab') return;
      const f = [...el.querySelectorAll('button,a[href],video[controls],audio[controls]')].filter((n) => !n.hidden);
      if (!f.length) return;
      const i = f.indexOf(document.activeElement), next = ev.shiftKey ? (i <= 0 ? f.length - 1 : i - 1) : (i === f.length - 1 ? 0 : i + 1);
      if (!el.contains(document.activeElement) || (ev.shiftKey ? i <= 0 : i === f.length - 1)) { ev.preventDefault(); f[next].focus(); }
    };
    el.addEventListener('click', (ev) => {
      if (ev.target === el || ev.target.closest('[data-pl="close"]')) return closePlayer();
      if (ev.target.closest('[data-pl="compatible"]')) {
        closePlayer();
        void addServer([it.sourceUrl], 'Native').then((n) => { if (n) toast(t('Compatible copy queued.', 'Đã thêm bản tương thích vào hàng đợi.'), 'ok'); });
        return;
      }
      const b = ev.target.closest('[data-pl="reveal"],[data-pl="open"]');
      if (b) showInFolder(`/jobs/${it.jid}/${b.dataset.pl}`, b.dataset.pl);
    });
    document.addEventListener('keydown', onKey, true);
    document.body.appendChild(el);
    player = { el, media: ok ? media : null, onKey };
    if (ok) { media.focus({ preventScroll: true }); media.play().catch(() => {}); } else el.querySelector('[data-pl="reveal"],[data-pl="save"],[data-pl="close"]:not(.row-act-btn)').focus();
  };
  function pump() {
    if (!isReal()) return;
    let active = S.jobs.filter((j) => j.state === 'run').length;
    S.jobs.filter((j) => j.state === 'queue' && j.real).forEach((j) => { if (active < S.set.conc) { active += 1; startReal(j); } });
  }
  let realQueue = null;
  const resetSession = (keepDiscover, switching = false) => {
    bulk.reset();
    if (!switching) S.jobs.forEach((j) => j.ctl && j.ctl.abort());
    S.jobs = isReal() ? [] : sampleJobs(); S.nextId = isReal() ? 1 : 7;
    S.channels = isReal() ? loadChannels() : structuredClone(SAMPLE_CHANNELS);
    followManual = false;
    if (isReal()) loadFollowPrefs();
    S.lib = isReal() ? [] : structuredClone(SAMPLE_LIB);
    S.lSel = isReal() ? null : 'l1'; selReset(); S.checked.clear();
    analysis = null; externalFallback = false;
    S.filter = 0; S.err = ''; S.urlText = ''; S.apiOk = !isReal(); S.apiMsg = ''; S.pxOk = false; S.pxMsg = '';
    S.seen = new Set(); S.seenFail = new Set(); S.toldAccess = false; failToastAt = 0;
    if (!keepDiscover) clearDiscover(true);
  };
  const openDialog = (d) => { S.dlg = { value: '', error: '', ...d }; render(); };
  const editFollow = (c) => openDialog({
    kind: 'prompt', title: c ? t('Edit channel link', 'Sửa liên kết kênh') : t('Add channel', 'Thêm kênh'),
    msg: t('Paste a public page, channel or playlist to check for new media.', 'Dán link trang công khai, kênh hoặc playlist để kiểm tra nội dung mới.'),
    value: c?.url || '', placeholder: 'https://www.youtube.com/@channel', ok: t('Save', 'Lưu'),
    onOk: (v) => {
      const u = followURL(singleLink(v));
      if (!u) return t('Enter a public web URL.', 'Nhập liên kết web công khai hợp lệ.');
      const key = youtubeCollection(u.href), src = platformOf(u), url = key || u.href;
      if (src === 'YouTube' && !key) return t('Use a channel or playlist link, not a video link.', 'Dùng link kênh hoặc playlist, không dùng link video lẻ.');
      if (S.channels.some((x) => x !== c && (youtubeCollection(x.url) || x.url) === url)) return t('Already followed.', 'Đã theo dõi liên kết này.');
      if (c) {
        if (c.url !== url) Object.assign(c, { url, src, autoDownload: false, pending: [], seen: undefined, items: [], scanAt: 0, lastOK: 0, scanError: '', rebased: false });
        c.handle = u.hostname;
      } else {
        if (S.channels.length >= 60) return t('Following is limited to 60 channels.', 'Tối đa 60 kênh theo dõi.');
        S.channels.push({ id: followID(), name: key && u.searchParams.has('list') ? 'Playlist ' + u.searchParams.get('list') : key ? decodeURIComponentSafe(key.split('/').slice(-2, -1)[0]) : fileName(u),
          url, handle: u.hostname, src, av: S.channels.length, cat: ['—', '—'], scan: S.freq, fresh: 0, mode: 'notify' });
      }
      saveFollowing(); queueMicrotask(() => scanFollowing()); return '';
    },
  });
  const decodeURIComponentSafe = (s) => { try { return decodeURIComponent(s); } catch { return s; } };
  const dialogHtml = () => {
    const d = S.dlg;
    if (!d) return '';
    return `<div class="dlg-backdrop" data-act="dlgcancel"><div class="dlg card" role="dialog" aria-modal="true" aria-labelledby="dlgTitle" data-stop="1">
      <h2 id="dlgTitle" style="margin:0 0 4px;font-size:16px">${esc(d.title)}</h2><p class="page-sub" style="margin:0 0 12px">${esc(d.msg)}</p>
      ${d.kind === 'prompt' ? `<label class="input-box white"><input id="dlgInput" data-bind="dlgValue" value="${esc(d.value)}" placeholder="${esc(d.placeholder || '')}" autocomplete="off" spellcheck="false"></label>` : ''}
      ${d.error ? `<div role="alert" style="color:var(--danger);font-size:12px;margin-top:8px">${esc(d.error)}</div>` : ''}
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:16px"><button class="btn-outline" data-act="dlgcancel">${t('Cancel', 'Hủy')}</button><button class="btn-primary${d.danger ? ' danger' : ''}" id="dlgOk" data-act="dlgok">${esc(d.ok || 'OK')}</button></div></div></div>`;
  };
  const bulk = window.ZMBulk({ S, root, t, esc, render, api, srvOn, apiPayload, youtubeCollection, youtubeVideo,
    followURL, platformOf, qualityOf, reasonOf, syncJobs, fmtDur, toast });
  const A = {
    ...bulk.actions,
    recover: async el => {
      el.disabled = true;
      await pool(S.jobs.filter(j => j.interrupted), j => jobCtl(j,'retry'));
      await syncJobs();
    },
    followhistory: el => {
      const c = S.channels.find(x => x.id === el.dataset.id);
      if (c?.url) { bulk.open('collection',c.url); location.hash = 'downloads'; }
    },
    followauto: el => {
      const c = S.channels.find(x => x.id === el.dataset.id);
      if (!c) return;
      c.scanGeneration = (c.scanGeneration || 0) + 1;
      c.autoDownload = !c.autoDownload;
      c.pending = [];
      if (c.autoDownload) { c.seen = undefined; c.scanAt = 0; }
      saveFollowing(); render(); void scanFollowing();
    },
    analyze: inspectLinks,
    closemedia: () => { analysis = null; render(); },
    pickmedia: () => pickMedia(false),
    allmedia: () => pickMedia(true),
    add() {
      const { urls: parts, invalid } = linkInput(S.urlText);
      analysis = null;
      if (!parts.length) { S.err = t('Enter a valid URL.', 'Nhập một URL hợp lệ.'); return render(); }
      if (srvOn() && parts.length === 1 && youtubeCollection(parts[0]) && !youtubeVideo(parts[0])) {
        bulk.open('collection', youtubeCollection(parts[0])); return bulk.actions.bulkscan();
      }
      if (srvOn()) { S.err = ''; addServer(parts, null, null, invalid).then((n) => { render(); if (n) toast(t('Added to the download queue.', 'Đã thêm vào hàng đợi tải xuống.'), 'ok'); }); return; }
      const errs = [];
      let added = 0;
      for (const raw of parts) {
        let u;
        try { u = new URL(raw); } catch { u = null; }
        if (!u || !/^https?:$/.test(u.protocol) || u.username || u.password || (isReal() && u.protocol !== 'https:')) { errs.push(isReal() ? t('Only https:// links are accepted.', 'Chỉ nhận liên kết https://.') : t('Enter a valid http(s) URL.', 'Nhập một URL http(s) hợp lệ.')); continue; }
        if (S.jobs.some((j) => j.url === u.href)) { errs.push(t('This link is already in the queue.', 'Liên kết này đã có trong hàng đợi.')); continue; }
        const job = { id: S.nextId++, title: fileName(u).slice(0, 80), src: platformOf(u), scene: S.nextId, dur: '—', qual: isReal() ? '—' : 'MP4 • Auto', total: isReal() ? 0 : 100 * MB, bytes: 0, speed: 0, state: 'queue', url: u.href, real: isReal() };
        if (isReal()) {
          if (privateHost(u.hostname)) failJob(job, t('Local and private addresses are blocked.', 'Chặn địa chỉ nội bộ và riêng tư.'));
          else if (isKnown(u)) failJob(job, t('Platform pages need the ZM engine service. Direct HTTPS file links work here.', 'Trang nền tảng cần dịch vụ ZM engine. Liên kết HTTPS trực tiếp đến tệp dùng được ở đây.'));
        }
        S.jobs.push(job);
        added += 1;
      }
      S.err = errs[0] || '';
      if (added) S.urlText = '';
      render();
      pump();
      if (added && !isReal()) toast(t('Added a simulated task.', 'Đã thêm tác vụ mô phỏng.'), 'ok');
    },
    filter: (el) => { S.filter = +el.dataset.i; selReset(); render(); },
    selrow: (el, ev) => { selToggle(el.dataset.k, !!(ev && ev.shiftKey)); },
    selall: () => B.all(),
    toggle: (el) => {
      const j = S.jobs.find((x) => x.id === +el.dataset.id);
      if (!j) return;
      if (j.srv) {
        if (j.state === 'done') return inApp() ? showInFolder(`/jobs/${j.id}/reveal`) : save(`/api/jobs/${j.id}/file`, j.file ? j.file.name : 'download');
        const act = j.state === 'run' ? 'pause' : j.state === 'pause' ? 'resume' : j.state === 'err' ? 'retry' : 'cancel';
        api(`/jobs/${j.id}/${act}`, 'POST').catch((e) => toast(reasonOf(e.code), 'err')).then(() => syncJobs());
        return;
      }
      if (j.state === 'done') { if (j.blobUrl) { if (playableJob(j)) save(j.blobUrl, `ZM-${j.title}`); else window.open(j.blobUrl, '_blank', 'noopener'); } return; }
      if (j.state === 'run') { j.state = 'pause'; j.speed = 0; if (j.ctl) j.ctl.abort(); } else j.state = 'queue';
      render(); pump();
    },
    prio: (el) => {
      const j = S.jobs.find((x) => x.id === +el.dataset.id);
      if (!j || j.state !== 'queue') return;
      const on = !j.prio;
      const done = () => toast(on ? t('Moved to the front of the queue.', 'Đã đưa lên đầu hàng đợi.') : t('Priority removed.', 'Đã bỏ ưu tiên.'), 'ok');
      if (j.srv) {
        api(`/jobs/${j.id}/${on ? 'prioritize' : 'deprioritize'}`, 'POST').then(done, (e) => toast(e.code === 'STATE' ? t('This download already started.', 'Lượt tải này đã bắt đầu.') : reasonOf(e.code), 'err')).then(() => syncJobs());
        return;
      }
      // Local and simulated tasks start in list order: keep priority ones ahead of the normal queue.
      j.prio = on;
      S.jobs = S.jobs.filter((x) => x !== j);
      // On: before the first normal queued task. Off: back to its creation order among the normal ones.
      const at = S.jobs.findIndex((x) => x.state === 'queue' && !x.srv && !x.prio && (on || x.id > j.id));
      S.jobs.splice(at < 0 ? S.jobs.length : at, 0, j);
      done(); pump();
    },
    remove: (el) => {
      const j = S.jobs.find((x) => x.id === +el.dataset.id);
      if (j && j.srv) { S.jobs = S.jobs.filter((x) => x !== j); render(); api(`/jobs/${j.id}`, 'DELETE').catch(() => {}).then(() => { syncJobs(); refreshStorage(); }); return; }
      if (j && j.ctl) j.ctl.abort(); S.jobs = S.jobs.filter((x) => x.id !== +el.dataset.id); render(); },
    reconnect: () => connect(),
    dmore: () => discoverSearch(true),
    cmore: (el) => { const c = chunks[el.dataset.k]; if (c) { c.n += CHUNK; render(); } }, // manual fallback without IntersectionObserver
    rank: (el) => { S.dRank = el.dataset.k; selReset(); render(); saveDiscover(); },
    view: (el) => { S.dView = el.dataset.k; selReset(); render(); saveDiscover(); },
    dclear: () => { clearDiscover(); selReset(); render(); const i = document.getElementById('dq'); if (i) i.focus(); },
    drefresh: () => {
      if (!S.dq.trim() && S.dres && S.dres.q) { S.dq = S.dres.q; S.dPlat = S.dres.plat || S.dPlat; }
      if (srvOn() && S.dq.trim()) discoverSearch(false);
    },
    follow: (el) => {
      const x = discoverItems().find((y) => y.id === el.dataset.id);
      if (!x) return;
      if (!followItem(x)) return toast(t('Already followed or missing channel information.', 'Kênh đã được theo dõi hoặc thiếu thông tin.'), 'warn');
      render();
      toast(t('Added to Following.', 'Đã thêm vào Theo dõi.'), 'ok');
    },
    dl: async (el) => {
      const x = discoverItems().find((y) => y.id === el.dataset.id);
      if (!x) return;
      if (x.live != null) {
        const it = S.dres.items[x.live];
        rememberDur(it.url, it.duration);
        const n = await addServer([it.url], 'Auto', [it.title]);
        render();
        return toast(n ? t('Queued in Downloads.', 'Đã thêm vào Tải xuống.') : S.err, n ? 'ok' : 'err');
      }
      addJob(x.title, x.src, x.scene);
      toast(t('Queued a simulated task in Downloads.', 'Đã thêm tác vụ mô phỏng vào Tải xuống.'), 'ok');
    },
    followingdl: async (el) => {
      const x = S.channels.flatMap((c) => c.items || []).find((it) => it.id === el.dataset.id);
      if (!x || !srvOn() || !scanUrl(x.url)) return;
      rememberDur(x.url, x.sec);
      const n = await addServer([x.url], 'Auto', [x.title]);
      toast(n ? t('Queued in Downloads.', 'Đã thêm vào Tải xuống.') : S.err, n ? 'ok' : 'err');
    },
    freshdl: () => toast(t('Simulated: nothing is downloaded in Preview.', 'Mô phỏng: bản xem thử không tải tệp thật.'), 'warn'),
    autosync: () => { S.autoSync = !S.autoSync; if (!S.autoSync) followManual = false; saveFollowing(); render(); if (S.autoSync) void scanFollowing(); },
    followscan: () => { void scanFollowing(true); render(); },
    followedit: (el) => editFollow(S.channels.find((c) => c.id === el.dataset.id)),
    followremove: (el) => {
      const c = S.channels.find((x) => x.id === el.dataset.id);
      if (c) openDialog({ kind: 'confirm', title: t('Unfollow?', 'Bỏ theo dõi?'), msg: c.name, ok: t('Unfollow', 'Bỏ theo dõi'), onOk: () => {
        S.channels = S.channels.filter((x) => x !== c); saveFollowing(); return '';
      } });
    },
    addch: () => editFollow(),
    wf: (el) => { S.wFilter = el.dataset.k; render(); },
    wchk: (el) => { const id = el.dataset.id; S.checked.has(id) ? S.checked.delete(id) : S.checked.add(id); render(); },
    ltab: (el) => { S.lTab = el.dataset.k; selReset(); render(); },
    lsel: (el, ev) => {
      if (ev.target.closest('.chk-btn,[data-act="ldel1"],.thumb-play')) return;
      if (selOn() || ev.shiftKey || ev.ctrlKey || ev.metaKey) { selToggle(el.dataset.id, ev.shiftKey); S.lSel = el.dataset.id; return; }
      S.lSel = el.dataset.id; render();
    },
    lclear: () => { selReset(); render(); },
    lclose: () => { S.lSel = null; render(); },
    ldel1: (el) => { const x = S.lib.find((y) => y.id === el.dataset.id); if (x) libDelete([x]); },
    ldel: () => libDelete(libSel().length ? libSel() : S.lib.filter((x) => selHas(x.id))),
    play: (el) => { const it = playableJob(S.jobs.find((x) => x.id === +el.dataset.id)); if (it) openPlayer(it); },
    libplay: (el) => { const x = S.lib.find((y) => y.id === el.dataset.id), it = playableLib(x); if (it) openPlayer(it); else if (x && x.blobUrl && x.kind !== 'image') window.open(x.playUrl || x.blobUrl, '_blank', 'noopener'); else toast(t('Sample item: there is no file to play.', 'Mục mẫu: không có tệp để phát.'), 'warn'); },
    revealdir: () => showInFolder('/reveal-dir', 'dir'),
    gocookies: () => { S.toast = ''; S.toastAct = null; location.hash = 'settings'; render(); requestAnimationFrame(() => { const el = document.getElementById('cookieSettings'); if (el) el.scrollIntoView({ behavior: 'smooth', block: 'start' }); }); },
    cookiehdr: () => { S.cookies.header = !S.cookies.header; render(); },
    cookieadd: async () => {
      if (!inApp() || !(S.srv && S.srv.cookies)) return toast(reasonOf('LOCAL_ONLY'), 'warn');
      const domain = (document.getElementById('cookieDomain') || {}).value || S.cookies.domain;
      const text = (document.getElementById('cookieText') || {}).value || S.cookies.text;
      S.cookies.domain = domain; S.cookies.text = text;
      if (!domain.trim() || !text.trim()) { S.cookies.msg = reasonOf('COOKIE_EMPTY'); return render(); }
      S.cookies.busy = true; S.cookies.msg = ''; render();
      try {
        const d = await api('/cookies', 'POST', { domain: domain.trim(), text, header: !!S.cookies.header });
        S.cookies.items = Array.isArray(d.items) ? d.items : [];
        S.cookies.text = ''; S.cookies.msg = '';
        toast(t('Cookies saved on this device.', 'Đã lưu cookie trên thiết bị này.'), 'ok');
      } catch (e) { S.cookies.msg = reasonOf(e.code); toast(S.cookies.msg, 'err'); }
      S.cookies.busy = false; render();
    },
    cookieclear: async (el) => {
      if (!inApp() || !(S.srv && S.srv.cookies)) return;
      const domain = el.dataset.domain;
      try {
        const d = await api('/cookies/clear', 'POST', { domain });
        S.cookies.items = Array.isArray(d.items) ? d.items : [];
        toast(t('Cookies cleared.', 'Đã xóa cookie.'), 'ok');
      } catch (e) { toast(reasonOf(e.code), 'err'); }
      render();
    },
    cookietest: async (el) => {
      if (!inApp() || !(S.srv && S.srv.cookies)) return;
      const domain = el.dataset.domain;
      try {
        const d = await api('/cookies/test', 'POST', { domain });
        toast(d.ok ? t(`Probe OK (HTTP ${d.status}).`, `Thử thành công (HTTP ${d.status}).`) : t(`Probe returned HTTP ${d.status}.`, `Thử trả về HTTP ${d.status}.`), d.ok ? 'ok' : 'warn');
      } catch (e) { toast(reasonOf(e.code), 'err'); }
    },
    libsave: (el) => { const x = S.lib.find((y) => y.id === el.dataset.id); if (x && x.jid && inApp()) showInFolder(`/jobs/${x.jid}/reveal`); else if (x && x.blobUrl) save(x.blobUrl, x.fname || x.title); else toast(t('Sample item: there is no file to save.', 'Mục mẫu: không có tệp để lưu.'), 'warn'); },
    apitab: (el) => { S.apiTab = el.dataset.k; render(); },
    apim: (el) => { S.cfg[S.provider].method = el.dataset.k; render(); },
    apiprov: (el) => { S.provider = el.dataset.k; render(); },
    showkey: () => { S.showKey = !S.showKey; render(); },
    showtok: () => { S.showTok = !S.showTok; render(); },
    hadd: () => { S.cfg[S.provider].headers.push(['', '']); render(); },
    hdel: (el) => { S.cfg[S.provider].headers.splice(+el.dataset.i, 1); render(); },
    pxon: () => { S.px.on = !S.px.on; S.pxOk = false; S.pxMsg = ''; render(); },
    pxtype: (el) => { S.px.type = el.dataset.k; S.pxOk = false; S.pxMsg = ''; render(); },
    showpass: () => { S.showPass = !S.showPass; render(); },
    apitest: () => {
      if (isReal() && !S.srv) return toast(t('Real API calls run on the ZM server, which this page is not connected to.', 'Lệnh gọi API thật chạy trên máy chủ ZM, trang này chưa kết nối tới.'), 'warn');
      if (isReal()) {
        S.apiMsg = t('Testing…', 'Đang kiểm tra…'); render();
        api('/provider/test', 'POST', apiPayload())
          .then((r) => { S.apiOk = true; S.ping = r.ms; S.apiMsg = ''; })
          .catch((e) => { S.apiOk = false; S.apiMsg = reasonOf(e.code); })
          .then(() => render());
        return;
      }
      S.ping = 80 + Math.floor(Math.random() * 90); S.apiOk = true; toast(t('Simulated test OK. No network request was made.', 'Kiểm tra mô phỏng thành công. Không có yêu cầu mạng nào.'), 'ok');
    },
    apisave: () => {
      const key = document.getElementById('apikey');
      const tok = document.getElementById('apitok');
      const url = document.getElementById('apiUrl');
      const ep = document.getElementById('apiEp');
      if (key) S.secrets.apikey = key.value;
      if (tok) S.secrets.apitok = tok.value;
      if (url) S.cfg[S.provider].url = url.value;
      if (ep) S.cfg[S.provider].ep = ep.value;
      saveApiCfg();
      toast(
        (S.secrets.apikey || '').trim()
          ? t('Settings saved. Connection fields are remembered; the API key stays in memory for this session only.', 'Đã lưu cấu hình. Thông tin kết nối được ghi nhớ; khóa API chỉ nằm trong bộ nhớ của phiên này.')
          : t('Settings saved. Add an API key to use Autolink fallback.', 'Đã lưu cấu hình. Nhập khóa API để dùng Autolink dự phòng.'),
        'ok',
      );
    },
    pxtest: () => {
      if (!pxValid()) { S.pxOk = false; S.pxMsg = reasonOf('PROXY'); return render(); }
      if (isReal() && !S.srv) return toast(t('Proxy tests run on the ZM server, which this page is not connected to.', 'Kiểm tra proxy chạy trên máy chủ ZM, trang này chưa kết nối tới.'), 'warn');
      if (isReal()) {
        S.pxMsg = t('Testing…', 'Đang kiểm tra…'); render();
        api('/proxy/test', 'POST', { proxy: pxUrl() })
          .then((r) => { S.pxOk = true; S.pxPing = r.ms; S.pxIp = r.ip || ''; S.pxMsg = ''; })
          .catch((e) => { S.pxOk = false; S.pxMsg = reasonOf(e.code); })
          .then(() => render());
        return;
      }
      S.pxPing = 80 + Math.floor(Math.random() * 90); S.pxOk = true; S.pxMsg = ''; S.pxIp = ''; toast(t('Simulated test OK. No network request was made.', 'Kiểm tra mô phỏng thành công. Không có yêu cầu mạng nào.'), 'ok');
    },
    pxsave: () => {
      if (S.px.on && !pxValid()) { S.pxMsg = reasonOf('PROXY'); return render(); }
      S.pxMsg = '';
      toast(!S.px.on ? t('Proxy is off. Requests connect directly.', 'Đã tắt proxy. Yêu cầu kết nối trực tiếp.') : isReal() ? t('Applied to new downloads and searches in this session.', 'Đã áp dụng cho lượt tải và tìm kiếm mới trong phiên này.') : t('Preview: nothing is sent anywhere.', 'Xem thử: không có gì được gửi đi.'), 'ok');
      render();
    },
    'set-pasteDownload': () => { S.set.pasteDownload = !S.set.pasteDownload; store.set('zm.pasteDownload', String(S.set.pasteDownload)); render(); },
    'set-resume': () => { S.set.resume = !S.set.resume; render(); },
    'set-startup': () => { S.set.startup = !S.set.startup; render(); },
    reset: () => {
      const run = async () => {
        if (srvOn()) await Promise.all(S.jobs.filter((j) => j.srv).map((j) => api(`/jobs/${j.id}`, 'DELETE').catch(() => {})));
        resetSession(); if (srvOn()) syncJobs(); toast(isReal() ? t('Session cleared.', 'Đã xóa phiên.') : t('Sample data reset.', 'Đã đặt lại dữ liệu mẫu.'), 'ok');
        return '';
      };
      if (!srvOn() || !S.jobs.some((j) => j.srv)) { run(); return; }
      openDialog({ kind: 'confirm', title: t('Clear everything?', 'Xóa toàn bộ?'), msg: t('This deletes every download in the list and its file from the disk. This cannot be undone.', 'Thao tác này xóa mọi lượt tải trong danh sách cùng tệp trên đĩa và không thể hoàn tác.'), ok: t('Delete all', 'Xóa tất cả'), danger: true, onOk: run });
    },
    undo: () => { S.set = { conc: 3, resume: true, quality: '1080p', startup: true }; render(); },
    save: () => toast(t('Applied to this session.', 'Đã áp dụng cho phiên này.'), 'ok'),
    upcheck: async () => {
      S.upChecked = true; S.upInfo = null;
      if (srvOn()) {
        try { S.upInfo = await api('/update'); } catch (e) { S.upInfo = { error: e.code }; }
      }
      toast(upText().replace(/^Checked just now • |^Vừa kiểm tra xong • /, ''), S.upInfo && S.upInfo.error ? 'err' : S.upInfo && S.upInfo.configured === false ? 'warn' : 'ok');
    },
    upopen: () => { const u = S.upInfo && S.upInfo.url; if (u) openExternal(u); },
    paste: async () => {
      // In the desktop app, read via /api/clipboard (native) so WebKit does not show a second "Paste" bubble.
      try {
        let txt = '';
        if (inApp() && S.srv && S.srv.clipboard) {
          const data = await api('/clipboard');
          txt = ((data && data.text) || '').trim();
        } else {
          txt = ((await navigator.clipboard.readText()) || '').trim();
        }
        if (!txt) { toast(t('The clipboard is empty.', 'Bộ nhớ tạm đang trống.'), 'warn'); return; }
        analysis = null;
        txt = txt.replace(/[\r\n]+/g, ' ');
        S.urlText = S.urlText.trim() ? `${S.urlText.trim()}; ${txt}` : txt; S.err = ''; render();
        const i = document.getElementById('urlText'); if (i) i.focus();
      } catch (e) {
        if (e && (e.code === 'CLIPBOARD' || e.code === 'CLIPBOARD_LIMIT' || e.code === 'UNSUPPORTED')) {
          toast(reasonOf(e.code), 'err');
        } else {
          toast(t('Allow clipboard access, or paste with Ctrl/Cmd+V.', 'Hãy cho phép truy cập bộ nhớ tạm, hoặc dán bằng Ctrl/Cmd+V.'), 'warn');
        }
      }
    },
    upnotify: () => { S.upNotify = !S.upNotify; render(); },
    loglv: (el) => { S.logLevel = el.dataset.k; render(); },
    back: () => history.back(),
    mode: () => {
      if (isReal()) realQueue = { jobs: S.jobs, lib: S.lib, nextId: S.nextId };
      S.mode = isReal() ? 'preview' : 'real';
      store.set('zm.mode', S.mode);
      resetSession(false, true);
      if (isReal()) {
        if (realQueue) Object.assign(S, realQueue);
        realQueue = null;
        void connect();
      }
      render();
    },
    dlgok: () => {
      const d = S.dlg;
      if (!d) return;
      const err = d.onOk(d.value || '');
      if (err) { d.error = err; return render(); }
      S.dlg = null; render(); pump();
    },
    dlgcancel: () => { S.dlg = null; render(); },
    bell: () => toast(t('No notifications.', 'Không có thông báo.')),
    lang: () => { lang = lang === 'vi' ? 'en' : 'vi'; store.set('zm.lang', lang); render(); },
  };

  root.addEventListener('click', (ev) => {
    const el = ev.target.closest('[data-act]');
    if (!el || !root.contains(el)) return;
    if (el.classList.contains('dlg-backdrop') && ev.target !== el) return;
    const fn = A[el.dataset.act];
    if (fn) fn(el, ev);
  });
  root.addEventListener('change', (ev) => {
    const el = ev.target;
    if (el.dataset.media !== undefined && analysis) {
      if (el.checked) analysis.selected.add(+el.dataset.media); else analysis.selected.delete(+el.dataset.media);
      const btn = root.querySelector('[data-act=pickmedia]');
      btn.disabled = !analysis.selected.size;
      btn.textContent = t('Download selected', 'Tải mục đã chọn') + ' (' + analysis.selected.size + ')';
      return;
    }
    if (el.hasAttribute('data-fallback')) { externalFallback = el.checked; return; }
    if (el.tagName === 'SELECT') selectBusy = false;
    const k = el.dataset.bind;
    // Text inputs fire `change` on blur, i.e. on mousedown of the button being clicked: re-rendering there would swallow that click.
    if (!k || ['urlText', 'dq', 'lQ', 'gq', 'dlgValue', 'pxhost', 'pxport', 'pxuser', 'pxpass', 'apikey', 'apitok', 'apiUrl', 'apiEp', 'cookieDomain', 'cookieText'].includes(k)) return;
    if (k === 'lang') { lang = el.value; store.set('zm.lang', lang); }
    else if (k === 'conc') S.set.conc = +el.value;
    else if (k === 'quality') S.set.quality = el.value;
    else if (k === 'freq') { S.freq = followFreq(el.value); saveFollowing(); }
    else if (k === 'method') { S.method = el.value; store.set('zm.method', S.method); }
    else if (k === 'provider') { S.provider = el.value; saveApiCfg(); }
    else if (k === 'dPlat' || k === 'lSrc' || k === 'lSort') { S[k] = el.value; selReset(); if (k === 'dPlat') saveDiscover(); if (k === 'dPlat' && srvOn() && S.dq.trim()) { render(); return discoverSearch(false); } }
    else if (k.startsWith('mode-')) { const c = S.channels.find((x) => x.id === k.slice(5)); if (c) c.mode = el.value; }
    render();
  });
  document.addEventListener('paste', (ev) => {
    const el = ev.target;
    const editable = el.closest?.('input, textarea, [contenteditable]:not([contenteditable="false"])');
    const instant = S.page === 'downloads' && !root.querySelector('.bulk') && S.set.pasteDownload && !S.dlg && (!editable || el.id === 'urlText');
    if (!instant && !['urlText','dq','dlgInput','gq'].includes(el.id)) return;
    const plain = ev.clipboardData?.getData('text/plain');
    const text = plain && linkInput(plain).urls.length ? plain : ev.clipboardData?.getData('text/html') || plain;
    if (!text) return;
    const { urls, invalid } = linkInput(text);
    if (!urls.length || invalid.length || el.id !== 'urlText' && urls.length !== 1) return;
    ev.preventDefault();
    if (instant) {
      analysis = null;
      S.urlText = urls.join('; ');
      S.err = '';
      A.add();
      return;
    }
    el.setRangeText([...urls, ...invalid].join('; '), el.selectionStart, el.selectionEnd, 'end');
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
  root.addEventListener('input', (ev) => {
    const el = ev.target;
    if (el.dataset.bind === 'dlgValue' && S.dlg) { S.dlg.value = el.value; return; }
    if (el.dataset.bind && ['urlText', 'dq', 'lQ', 'gq'].includes(el.dataset.bind)) {
      S[el.dataset.bind] = el.value;
      if (el.id === 'urlText' && analysis) { analysis = null; render(); }
      if (el.dataset.bind === 'dq' || el.dataset.bind === 'lQ') selReset();
      if (el.dataset.bind === 'dq') saveDiscover();
      if (el.dataset.bind === 'dq' && srvOn()) { clearTimeout(discoverTimer); if (S.dq.trim()) discoverTimer = setTimeout(() => discoverSearch(false), 800); return; }
      if (el.dataset.bind !== 'urlText') render();
    }
    if (el.dataset.bind === 'cookieDomain') S.cookies.domain = el.value;
    if (el.dataset.bind === 'cookieText') S.cookies.text = el.value;
    if (el.dataset.bind === 'apikey' || el.dataset.bind === 'apitok') S.secrets[el.dataset.bind] = el.value;
    if (el.dataset.bind === 'apiUrl') S.cfg[S.provider].url = el.value;
    if (el.dataset.bind === 'apiEp') S.cfg[S.provider].ep = el.value;
    if (el.dataset.hk !== undefined) S.cfg[S.provider].headers[+el.dataset.hk][0] = el.value;
    if (el.dataset.hv !== undefined) S.cfg[S.provider].headers[+el.dataset.hv][1] = el.value;
    const px = { pxhost: 'host', pxport: 'port', pxuser: 'user' }[el.dataset.bind];
    if (px) { S.px[px] = el.value; S.pxOk = false; S.pxMsg = ''; }
    if (el.dataset.bind === 'pxpass') { S.secrets.pxpass = el.value; S.pxOk = false; }
  });
  root.addEventListener('keydown', (ev) => {
    if (ev.key === 'Escape' && S.dlg) { A.dlgcancel(); return; }
    if (ev.key !== 'Enter') return;
    if (ev.target.id === 'dlgInput') { ev.preventDefault(); A.dlgok(); return; }
    if (ev.target.id === 'urlText') { ev.preventDefault(); A.add(); }
    if (ev.target.id === 'dq' && srvOn()) { ev.preventDefault(); discoverSearch(false); return; }
    if (ev.target.id === 'gq') { S.dq = S.gq; S.gq = ''; location.hash = 'discover'; render(); if (srvOn()) discoverSearch(false); }
  });
  document.addEventListener('keydown', (ev) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'k') { ev.preventDefault(); const g = document.getElementById('gq'); if (g) g.focus(); }
  });

  /* ---------- routing, sizing, simulation ---------- */
  let pressed = false; // do not swap the DOM while a pointer press is in flight, or the click is lost
  // Native <select> menus often blur the control while open (esp. WebView): keep a guard so polls cannot close them.
  let selectBusy = false;
  const canRefresh = () => {
    const a = document.activeElement;
    return !pressed && !selectBusy && !(a && a.tagName === 'SELECT');
  };
  document.addEventListener('pointerdown', (ev) => {
    clearTimeout(release.h);
    pressed = true;
    // OS select menus live outside the page: stay busy from open until change or a click elsewhere.
    if (ev.target && ev.target.closest && ev.target.closest('select')) selectBusy = true;
    else selectBusy = false;
  });
  // `click` fires after `pointerup`; keep the guard a moment longer so an async refresh cannot slip in between.
  const release = () => { clearTimeout(release.h); release.h = setTimeout(() => { pressed = false; }, 250); };
  document.addEventListener('pointerup', release);
  document.addEventListener('pointercancel', release);
  document.addEventListener('focusin', (ev) => {
    if (ev.target && ev.target.tagName === 'SELECT') selectBusy = true;
  });
  const route = () => {
    const k = location.hash.replace('#', '');
    const prev = S.page;
    S.page = PAGE_FN[k] ? k : 'downloads';
    if (S.page !== prev) { for (const n of Object.keys(chunks)) delete chunks[n]; selReset(); S.sel.page = S.page; } // a page visited again starts at its first chunk
    render();
    if (S.page !== prev || !route.ran) { const m = document.getElementById('main'); if (m) m.scrollTop = S.page === 'discover' ? dScroll : 0; } // Discover comes back where it was left
    route.ran = true;
  };
  document.addEventListener('scroll', (ev) => {
    if (S.page === 'discover' && ev.target && ev.target.id === 'main' && !(isReal() && S.srv === null)) { dScroll = ev.target.scrollTop; saveDiscover(); }
  }, true);
  window.addEventListener('pagehide', () => saveDiscover(true));
  setInterval(() => { void scanFollowing(); }, 5000);
  document.addEventListener('visibilitychange', () => { if (document.hidden) saveDiscover(true); });
  window.addEventListener('hashchange', route);
  const size = () => { const c = window.innerWidth < 960; if (c !== S.compact) { S.compact = c; render(); } };
  window.addEventListener('resize', size);
  S.compact = window.innerWidth < 960;

  setInterval(() => {
    if (document.hidden) return;
    if (srvOn()) { syncJobs(); return; }
    pump();
    let active = S.jobs.filter((j) => j.state === 'run').length;
    S.jobs.forEach((j) => {
      if (j.real) return;
      if (j.state === 'queue' && active < S.set.conc) { j.state = 'run'; active += 1; }
      if (j.state === 'run') {
        j.speed = (4 + (j.id % 5) * 4) * MB;
        j.bytes = Math.min(j.total, j.bytes + j.speed / 20); // slowed down so the demo stays visible
        if (j.bytes >= j.total) { j.state = 'done'; j.speed = 0; }
      }
    });
    if (S.page === 'downloads' && canRefresh()) render();
  }, 1000);

  // Inside the desktop/mobile app the same server runs on the device: go straight to Real mode.
  api('/health').then((h) => { if (h && (h.app || store.get('zm.mode') === 'real') && !isReal()) { S.mode = 'real'; resetSession(true); connect(); } }).catch(() => {});

  loadDiscover();
  route();
})();
