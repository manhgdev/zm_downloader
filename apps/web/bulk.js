/* Shared collection preview. The server remains authoritative for job admission. */
window.ZMBulk = ({ S, root, t, esc, render, api, srvOn, apiPayload, youtubeCollection, youtubeVideo,
  followURL, platformOf, qualityOf, reasonOf, syncJobs, fmtDur, toast }) => {
  const cache = 'zm.bulk.v1';
  const fresh = () => ({ mode: '', text: '', rows: [], title: '', limit: 1000, skip: true, order: 'source', kind: '', quality: '', page: 0, note: '', template: '{title}', channel: '', organize: false });
  let b = fresh(), controller, sending = false, optionsOpen = false;
  const key = raw => {
    const yt = youtubeVideo(raw);
    if (yt) return 'yt:' + yt;
    const u = followURL(raw);
    if (!u) return '';
    const source = platformOf(u);
    const id = ({ TikTok: /\/(?:video|photo)\/(\d+)/, Douyin: /\/(?:video|note)\/(\d+)/,
      Instagram: /\/(?:reel|p|tv)\/([\w-]+)/, Facebook: /\/(?:reel|videos)\/(\d+)/, Bilibili: /\/video\/([\w-]+)/ })[source]?.exec(u.pathname)?.[1];
    if (id) return source + ':' + id + (source === 'Bilibili' ? ':' + (u.searchParams.get('p') || '1') : '');
    return u.href;
  };
  const known = () => new Set(S.jobs.filter(j => j.state !== 'err').map(j => key(j.url)));
  const save = () => {
    if (!srvOn()) return;
    // Never keep pasted signed file URLs or browser credentials in a scan snapshot.
    try {
      localStorage.removeItem(cache);
      if (!b.rows.length) return;
      const safe = raw => { const u = followURL(raw); return u && [...u.searchParams.keys()].every(k => ['v','p','list'].includes(k)); };
      if ((b.mode === 'collection' && !safe(b.text)) || !b.rows.every(x => safe(x.url))) return;
      localStorage.setItem(cache, JSON.stringify({ ...b, text: b.mode === 'batch' ? b.rows.map(x => x.url).join('\n') : b.text, rows: b.rows.map(({thumb, ...x}) => x) }));
    } catch { /* storage can be disabled */ }
  };
  const reset = () => { controller?.abort(); controller = null; optionsOpen = false; b = fresh(); };
  function open(mode, url = '') {
    if (sending) return;
    controller?.abort(); controller = null;
    if (mode !== b.mode || url) {
      optionsOpen = false;
      b = { ...fresh(), mode, organize: mode === 'collection', text: url || S.urlText };
      if (mode && !b.text && srvOn()) {
        try {
          const saved = JSON.parse(localStorage.getItem(cache));
          if (saved?.mode === mode && Array.isArray(saved.rows) && saved.rows.every((x,i) => x && x.index === i && followURL(x.url))) {
            b = { ...fresh(), ...saved, organize: saved.organize ?? mode === 'collection', page: 0, note: t('Restored preview · results may be partial', 'Đã khôi phục danh sách · có thể chưa đầy đủ') };
          }
        } catch { /* ignore damaged snapshots */ }
      }
    }
    render();
  }
  const classify = x => {
    const p = new URL(x.url).pathname;
    if (b.mode === 'collection' && youtubeVideo(x.url) && /\/shorts\/?$/.test(b.text)) return 'short';
    if (/\/(shorts|reel|reels)\//i.test(p)) return 'short';
    if (/\.(jpg|jpeg|png|webp|gif)$/i.test(p) || /\/photo\//.test(p)) return 'image';
    if (/\.(mp3|m4a|aac|flac|ogg|wav|opus)$/i.test(p)) return 'audio';
    if (/\.(mp4|mkv|webm|mov|m3u8|mpd)$/i.test(p) || /\/video(s)?\//.test(p) || youtubeVideo(x.url)) return 'video';
    return '';
  };
  function addRows(items) {
    const seen = new Set(b.rows.map(x => key(x.url)));
    for (const x of items) {
      const id = x && !x.restricted && key(x.url);
      if (!id || seen.has(id) || (b.mode === 'collection' && b.rows.length >= b.limit)) continue;
      seen.add(id);
      b.rows.push({ ...x, index: b.rows.length, selected: true, kind: classify(x), date: /^\d{4}-\d\d-\d\d/.test(x.date) ? x.date.slice(0,10) : '' });
    }
  }
  async function fetchCollection(url, limit, signal) {
    // Only retry idempotent scans. A lost /jobs response may already represent accepted jobs.
    for (let attempt = 0; ; attempt++) {
      try { return await api('/collections', 'POST', { url, limit, ...apiPayload() }, signal); }
      catch (e) {
        if (signal.aborted || attempt || !['NET','CONNECT','TIMEOUT','HTTP502','HTTP503','HTTP504'].includes(e.code)) throw e;
        await new Promise(resolve => setTimeout(resolve, 1500));
        if (signal.aborted) throw e;
      }
    }
  }
  async function scan() {
    if (!srvOn() || controller || sending) return;
    for (const k of ['min','max','views','likes','from','to','kind']) b[k] = '';
    b.order = 'source';
    const urls = window.ZMLinks(b.text).urls;
    b.rows = []; b.title = ''; b.page = 0; b.note = '';
    save();
    if (b.mode === 'batch') {
      addRows(urls.map(url => ({ url, title: '', source: platformOf(new URL(url)) })));
      if (!b.rows.length) b.note = t('No valid public links.', 'Không có liên kết công khai hợp lệ.');
      save(); return render();
    }
    if (urls.length !== 1 || !followURL(urls[0])) { b.note = t('Enter one channel or playlist URL.', 'Nhập một link kênh hoặc playlist.'); return render(); }
    const url = youtubeCollection(urls[0]) || urls[0], c = controller = new AbortController();
    b.text = url;
    const max = Math.min(1000, Math.max(1, Math.floor(+b.limit || 1000)));
    b.limit = max;
    render();
    try {
      // Return a usable first screen while the native extractor follows continuation pages.
      if (max > 30 && platformOf(new URL(url)) === 'YouTube') {
        const first = await fetchCollection(url,30,c.signal);
        if (c !== controller) return;
        b.title = first.title || '';
        addRows(first.items.slice(0,30));
        save(); render();
        if (first.items.length < 30) {
          b.note = t('The source may return only part of this collection.', 'Nguồn có thể chỉ trả về một phần danh sách.');
          return;
        }
      }
      const r = await fetchCollection(url,max,c.signal);
      if (c !== controller) return;
      b.title = r.title || '';
      addRows(r.items.slice(0,max));
      b.note = t('The source may return only part of this collection.', 'Nguồn có thể chỉ trả về một phần danh sách.');
    } catch (e) {
      if (c === controller) b.note = reasonOf(e.code) + (b.rows.length ? t(' · Partial results',' · Danh sách chưa đầy đủ') : t(' · Try Browser Capture and import TXT.',' · Thử Browser Capture rồi nhập TXT.'));
    } finally {
      if (c === controller) { controller = null; save(); render(); }
    }
  }
  function filtered() {
    const done = b.skip ? known() : new Set();
    const rows = b.rows.filter(x => !done.has(key(x.url)) && (!b.kind || b.kind === x.kind)
      && (!b.from || x.date && x.date >= b.from) && (!b.to || x.date && x.date <= b.to)
      && (!b.min || x.duration != null && x.duration >= +b.min) && (!b.max || x.duration != null && x.duration <= +b.max)
      && (!b.views || x.views != null && x.views >= +b.views) && (!b.likes || x.likes != null && x.likes >= +b.likes));
    if (b.order === 'popular') rows.sort((a,d) => (d.views ?? -1) - (a.views ?? -1));
    if (['new','old'].includes(b.order)) rows.sort((a,d) => !a.date || !d.date ? !!d.date - !!a.date : a.date.localeCompare(d.date) * (b.order === 'new' ? -1 : 1));
    return rows;
  }
  async function enqueue(rows, quality, progress, active = () => true) {
    const result = { ok: 0, bad: 0, first: '', accepted: new Set() };
    const settings = { quality, route: 'Auto', ...apiPayload() };
    if (progress && S.srv?.app && b.organize) {
      settings.export = { channel: (b.channel || b.title || 'Batch').slice(0,180), template: b.template.slice(0,120),
        metadata: !!b.metadata, thumbnail: !!b.thumbnail, subtitle: !!b.subtitle };
    }
    for (let i = 0; i < rows.length && srvOn() && active(); i += 20) {
      const part = rows.slice(i,i+20);
      try {
        const r = await api('/jobs','POST',{ ...settings, urls: part.map(x => x.url), titles: part.map(x => x.title || '') });
        for (const j of r.jobs || []) result.accepted.add(key(j.url));
        result.ok += r.jobs?.length || 0;
        const error = r.errors?.[0]?.code;
        result.first ||= error;
        progress?.(result);
        if (r.errors?.some(x => ['QUEUE_FULL','RATE','DISK'].includes(x.code))) break;
      } catch (e) { result.first ||= e.code || 'CONNECT'; break; }
    }
    result.bad = rows.length - result.ok;
    if (srvOn()) await syncJobs();
    return result;
  }
  async function send() {
    if (!srvOn() || sending) return;
    controller?.abort(); controller = null;
    const rows = filtered().filter(x => x.selected);
    if (!rows.length) return;
    const current = b;
    sending = true;
    const progress = r => {
      if (current !== b) return;
      b.note = t('Queued','Đã thêm') + ' ' + r.ok + ' / ' + rows.length;
      for (const x of rows) if (x.selected && r.accepted.has(key(x.url))) x.selected = false;
      save(); render();
    };
    try {
      progress({ ok: 0, accepted: new Set() });
      const r = await enqueue(rows,b.quality || qualityOf(),progress,() => current === b);
      if (current === b && r.bad) b.note += ' · ' + reasonOf(r.first || 'CONNECT');
    } finally { sending = false; render(); }
  }
  const input = (k,l,type='number') => `<label>${l}<input id="bulk-${k}" data-bulk="${k}" type="${type}" ${type === 'number' ? 'min="0"' : ''} value="${esc(b[k] || '')}"></label>`;
  const select = (k,l,opts) => `<label>${l}<select data-bulk="${k}">${opts.map(([v,label]) => `<option value="${v}" ${b[k] === v ? 'selected' : ''}>${esc(label)}</option>`).join('')}</select></label>`;
  const button = (act,label,off=false,primary=false) => `<button class="btn-${primary?'primary':'outline'} sm" data-act="bulk${act}" ${off?'disabled':''}>${label}</button>`;
  function panel() {
    if (!b.mode) return '';
    const batch = b.mode === 'batch', rows = filtered(), count = rows.filter(x => x.selected).length;
    const pages = Math.max(1,Math.ceil(rows.length/40));
    b.page = Math.min(b.page,pages-1);
    const has = k => b.rows.some(x => x[k] != null && x[k] !== '');
    const filters = ['from','to','min','max','views','likes','kind'].filter(k => b[k]).length;
    return `<section class="card pad-sm bulk ${batch?'':'collection-panel'}">
      <div class="bulk-line bulk-heading"><strong>${batch?t('Batch download','Tải hàng loạt'):t('Channel / Profile / Playlist','Kênh / Profile / Playlist')}</strong>
      <span class="topbar-spacer"></span>${button('close',t('Close','Đóng'),sending)}</div>
      ${!batch ? `<input type="url" inputmode="url" autocomplete="off" autocapitalize="none" spellcheck="false" id="bulk-text" data-bulk="text" aria-label="URL" placeholder="${t('Paste channel or playlist URL','Dán link kênh hoặc playlist')}" value="${esc(b.text)}" ${controller||sending?'disabled':''}>` : `<textarea id="bulk-text" data-bulk="text" rows="${batch?4:2}" aria-label="URL" placeholder="${batch?t('Paste links or import TXT / CSV','Dán liên kết hoặc nhập TXT / CSV'):'https://www.youtube.com/@channel'}" ${controller || sending?'disabled':''}>${esc(b.text)}</textarea>`}
      <div class="bulk-line bulk-scan">${batch?`<label class="btn-outline sm">TXT / CSV<input hidden type="file" accept=".txt,.csv" id="bulk-file" ${sending?'disabled':''}></label>`:input('limit',t('Scan limit (1–1000)','Giới hạn quét (1–1000)'))}
      ${controller?button('stop',t('Stop scan','Dừng quét')):button('scan',batch?t('Preview','Xem danh sách'):t('Scan','Quét'),sending || !srvOn(),true)}
      ${!srvOn()?t('Connect to the engine in Real mode.', 'Kết nối engine ở chế độ Thực.'):''}</div>
      <div role="status">${b.title?`<strong>${esc(b.title)}</strong> `:''}${controller?t('Scanning…','Đang quét…')+' '+b.rows.length:esc(b.note)}</div>
      ${b.rows.length?`<div class="bulk-mobile-tools">
        <span>${rows.length} / ${b.rows.length} ${t('items','mục')}</span>
        <button class="btn-outline sm" data-act="bulkoptions" aria-expanded="${optionsOpen}" aria-controls="bulk-options">${t('Filters & settings','Lọc & tùy chọn')}${filters?' ('+filters+')':''} ${optionsOpen?'▴':'▾'}</button>
      </div>
      <div id="bulk-options" class="bulk-options${optionsOpen?' open':''}"><div class="bulk-line bulk-filters">
        ${has('date')?input('from',t('From','Từ'),'date')+input('to',t('To','Đến'),'date'):''}
        ${has('duration')?input('min',t('Min sec','Giây tối thiểu'))+input('max',t('Max sec','Giây tối đa')):''}
        ${has('views')?input('views',t('Min views','Lượt xem tối thiểu')):''}${has('likes')?input('likes',t('Min likes','Lượt thích tối thiểu')):''}
        ${select('kind',t('Type','Loại'),[['',t('All','Tất cả')],...['video','short','audio','image'].filter(k=>b.rows.some(x=>x.kind===k)).map(k=>[k,k==='short'?'Shorts / Reels':k])])}
        ${select('order',t('Sort','Sắp xếp'),[['source',t('Original','Thứ tự nguồn')],...(has('date')?[['new',t('Newest','Mới nhất')],['old',t('Oldest','Cũ nhất')]]:[]),...(has('views')?[['popular',t('Popular','Phổ biến')]]:[])])}
        ${select('quality',t('Quality','Chất lượng'),[['',t('Default','Mặc định')+' · '+qualityOf()],...['Auto','4K','1440p','1080p','720p','480p','360p','Audio'].map(k=>[k,k])])}
        <label><input type="checkbox" data-bulk="skip" ${b.skip?'checked':''}> ${t('Skip queued and completed','Bỏ qua mục đang tải và đã tải')}</label>
      </div>
      ${S.srv?.app?`<div class="bulk-line bulk-storage">
      <label><input type="checkbox" data-bulk="organize" ${b.organize?'checked':''}> ${t('Save in a subfolder (Collections)','Lưu vào thư mục riêng (Collections)')}</label>
      ${b.organize?`${input('channel',t('Folder (default: channel)','Thư mục (mặc định tên kênh)'),'text')}
      ${input('template',t('Name','Tên')+' · {title} {channel} {source}','text')}
      ${[['metadata','JSON'],['thumbnail',t('Thumbnail','Ảnh bìa')],['subtitle','Bilibili SRT']].map(([k,l])=>`<label><input type="checkbox" data-bulk="${k}" ${b[k]?'checked':''}>${l}</label>`).join('')}`:''}</div>`:''}
      </div>
      <div class="bulk-line bulk-actions${optionsOpen?' expanded':''}"><b>${rows.length} / ${b.rows.length}</b>${button('all',t('Select all','Chọn tất cả'),sending)}${button('none',t('Clear selection','Bỏ chọn'),sending)}
      ${button('send',t('Queue selected','Tải đã chọn')+' ('+count+')',!count||sending||!srvOn(),true)}
      ${button('export',t('Export metadata','Xuất metadata'),!count)}</div>
      <div class="bulk-list">${!rows.length?`<p class="page-sub">${t('No matches. Check filters and skipped items.','Không có mục phù hợp. Kiểm tra bộ lọc và mục đã bỏ qua.')}</p>`:''}${rows.slice(b.page*40,b.page*40+40).map(x=>`<label class="bulk-row"><input type="checkbox" data-row="${x.index}" ${x.selected?'checked':''} ${sending?'disabled':''}>
      ${followURL(x.thumb)?.protocol==='https:'?`<img loading="lazy" referrerpolicy="no-referrer" src="${esc(x.thumb)}" alt="">`:''}
      <span class="truncate"><span class="bulk-title">${esc(x.title||x.url)}</span><small>${esc([x.source,x.date,x.duration!=null?fmtDur(x.duration):'',x.views!=null?'▶ '+x.views:''].filter(Boolean).join(' · '))}</small></span></label>`).join('')}</div>
      ${pages>1?`<div class="bulk-line bulk-pages">${button('prev','‹',!b.page)} ${b.page+1} / ${pages} ${button('next','›',b.page+1>=pages)}</div>`:''}`:''}
    </section>`;
  }
  root.addEventListener('input', e => {
    const el = e.target, k = el.dataset.bulk;
    if (!k) return;
    b[k] = el.type === 'checkbox' ? el.checked : el.value;
    if (k === 'text') {
      if (b.rows.length) { b.rows = []; b.title = ''; b.note = ''; render(); }
      return;
    }
    if (['from','to','min','max','views','likes','kind','order','skip'].includes(k)) {
      b.page = 0;
      const list = root.querySelector('.bulk-list');
      if (list) list.scrollTop = 0;
    }
  });
  root.addEventListener('change', async e => {
    const el = e.target;
    if (el.tagName === 'SELECT' && el.dataset.bulk) b[el.dataset.bulk] = el.value;
    if (el.id === 'bulk-file' && el.files[0]) {
      const file = el.files[0], current = b;
      if (file.size > 8*1024*1024) return toast(t('File over 8 MB','Tệp vượt 8 MB'),'warn');
      try {
        const raw = await file.text();
        if (current !== b || sending) return;
        b.text = /\.csv$/i.test(file.name) ? raw.replace(/"((?:[^"]|"")*)"|[,;\t]/g,(m,v)=>v===undefined?'\n':'\n'+v.replaceAll('""','"')+'\n') : raw;
        return scan();
      } catch { return toast(t('Cannot read file','Không đọc được tệp'),'warn'); }
    }
    if (el.dataset.row !== undefined) {
      const row = b.rows[+el.dataset.row];
      if (!row) return;
      row.selected = el.checked;
    } else if (!el.dataset.bulk || ['text','limit','channel','template'].includes(el.dataset.bulk)) return;
    save(); render();
  });
  const actions = {
    batch: () => open('batch'), collection: () => open('collection'),
    bulkoptions: () => { optionsOpen = !optionsOpen; render(); },
    bulkclose: () => { reset(); render(); }, bulkscan: scan, bulksend: send,
    bulkstop: () => { controller?.abort(); controller = null; b.note = t('Stopped','Đã dừng'); render(); },
    bulkprev: () => { b.page--; root.querySelector('.bulk-list').scrollTop = 0; render(); }, bulknext: () => { b.page++; root.querySelector('.bulk-list').scrollTop = 0; render(); },
    bulkall: () => { filtered().forEach(x => x.selected = true); save(); render(); },
    bulknone: () => { filtered().forEach(x => x.selected = false); save(); render(); },
    bulkexport: () => {
      const data = filtered().filter(x => x.selected).map(({index,selected,...x})=>x);
      const a = document.createElement('a');
      a.href = URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:'application/json'}));
      a.download = 'zm-collection.json'; a.click(); setTimeout(()=>URL.revokeObjectURL(a.href),1000);
    },
  };
  return { panel, actions, reset, open, key, known, enqueue };
};
