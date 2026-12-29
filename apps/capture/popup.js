// Runs only in the active tab after a user gesture. No cookies, headers, page scripts or background observers.
function visibleLinks() {
  const posts = new Set(), media = new Set();
  const source = location.hostname.match(/(?:^|\.)(youtube\.com|instagram\.com|facebook\.com|tiktok\.com|douyin\.com|bilibili\.com)$/)?.[1];
  function parse(raw) {
    try {
      const u = new URL(raw);
      if (u.protocol === 'https:' && !u.username && !u.password) { u.hash = ''; return u; }
    } catch { /* skip non-URLs */ }
  }
  for (const a of document.links) {
    const u = parse(a.href);
    if (!source || !u || !(u.hostname === source || u.hostname.endsWith('.'+source))) continue;
    const path = u.pathname;
    const match = {
      'youtube.com': /^\/(shorts|live)\/|^\/watch$/,
      'instagram.com': /^\/(?:[^/]+\/)?(p|reel|tv)\//,
      'facebook.com': /^\/reel\/|\/videos\/\d+|^\/watch\/?$|\/posts\//,
      'tiktok.com': /\/(video|photo)\/\d+/,
      'douyin.com': /^\/(video|note)\/\d+/,
      'bilibili.com': /^\/video\/(BV|av)/,
    }[source];
    if (!match.test(path)) continue;
    for (const k of [...u.searchParams.keys()]) if (!['v','p'].includes(k)) u.searchParams.delete(k);
    if (/^\/watch\/?$/.test(path) && !u.searchParams.has('v')) continue;
    posts.add(u.href);
  }
  const resources = performance.getEntriesByType('resource').map(x => x.name);
  for (const el of document.querySelectorAll('video,audio,video source,audio source')) {
    if (!el.mediaKeys && !el.parentElement?.mediaKeys) resources.push(el.currentSrc || el.src);
  }
  for (const raw of resources) {
    const u = parse(raw);
    if (u && /\.(mp4|webm|mov|m3u8|mpd|m4a|mp3|ogg|wav)$/i.test(u.pathname)) media.add(u.href);
  }
  return [[...posts],[...media]];
}
(async () => {
  const $ = s => document.querySelector(s);
  const t = (en,vi) => navigator.language.startsWith('vi') ? vi : en;
  $('#help').textContent = t('Only public content you can download. Review links before importing into Batch download. Media URLs may contain temporary access tokens.', 'Chỉ dùng nội dung công khai bạn được quyền tải. Kiểm tra link trước khi nhập vào Tải hàng loạt. URL media có thể chứa mã truy cập tạm thời.');
  $('#copy').textContent = t('Copy links','Sao chép link');
  $('#kind').add(new Option(t('Posts on page','Bài trên trang'),'0'));
  $('#kind').add(new Option(t('Media resources','Tệp media'),'1'));
  $('#copy').disabled = $('#save').disabled = true;
  try {
    const [tab] = await chrome.tabs.query({active:true,currentWindow:true});
    const [{result}] = await chrome.scripting.executeScript({target:{tabId:tab.id},func:visibleLinks});
    const show = () => {
      const rows = result[$('#kind').value];
      $('textarea').value = rows.join('\n');
      $('#count').textContent = rows.length + ' URLs';
      $('#copy').disabled = $('#save').disabled = !rows.length;
      $('#status').textContent = '';
    };
    $('#kind').onchange = show;
    show();
    $('#copy').onclick = async () => {
      try { await navigator.clipboard.writeText($('textarea').value); $('#status').textContent = t('Copied','Đã sao chép'); }
      catch { $('textarea').select(); $('#status').textContent = t('Press Ctrl/Cmd+C','Nhấn Ctrl/Cmd+C'); }
    };
    $('#save').onclick = () => {
      const a = document.createElement('a');
      a.href = URL.createObjectURL(new Blob([$('textarea').value], {type:'text/plain'}));
      a.download = 'zm-links.txt'; a.click(); setTimeout(()=>URL.revokeObjectURL(a.href),1000);
    };
  } catch { $('#status').textContent = t('Open a public web page first.','Hãy mở một trang web công khai.'); }
})();
