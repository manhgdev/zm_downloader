/* Exact SVG icon set, platform badges, avatars, and scene thumbnails for the shared web UI */
window.ZMIcons = (() => {
  const PATHS = {
    Download: '<path d="M12 4v11m-4.5-4.5L12 15l4.5-4.5M4 17v2a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-2"/>',
    Compass: '<circle cx="12" cy="12" r="9"/><polygon points="15.8,8.2 13.5,13.5 8.2,15.8 10.5,10.5"/>',
    Rss: '<path d="M4 5a15 15 0 0 1 15 15M4 11a9 9 0 0 1 9 9"/><circle cx="5.5" cy="18.5" r="1.3"/>',
    Folder: '<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.3l2 2h8.7A1.5 1.5 0 0 1 21 8.5v9A1.5 1.5 0 0 1 19.5 19h-15A1.5 1.5 0 0 1 3 17.5z"/>',
    Code: '<path d="M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 5l-3 14"/>',
    Settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.08a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>',
    Search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-3.8-3.8"/>',
    Bell: '<path d="M18 8a6 6 0 1 0-12 0c0 7-3 8.5-3 8.5h18S18 15 18 8M13.7 20a2 2 0 0 1-3.4 0"/>',
    ChevronLeft: '<path d="M14.5 6.5L9 12l5.5 5.5"/>',
    ChevronDown: '<path d="M6.5 9.5L12 15l5.5-5.5"/>',
    ChevronRight: '<path d="M9.5 6.5L15 12l-5.5 5.5"/>',
    Link: '<path d="M10 13a4.5 4.5 0 0 0 6.4.4l2.3-2.3a4.5 4.5 0 0 0-6.4-6.4l-1.3 1.3"/><path d="M14 11a4.5 4.5 0 0 0-6.4-.4l-2.3 2.3a4.5 4.5 0 0 0 6.4 6.4l1.3-1.3"/>',
    Layers: '<polygon points="12,3 3,8 12,13 21,8"/><path d="M3 12.5l9 5 9-5M3 17l9 5 9-5"/>',
    Bolt: '<polygon points="13,2 4.5,13.5 11.5,13.5 10.5,22 19.5,10.5 12.5,10.5"/>',
    HardDrive: '<rect x="3" y="6" width="18" height="12" rx="2.5"/><path d="M3 13h18M7 15.8h.01M10.5 15.8h.01"/>',
    Pause: '<path d="M9 6.5v11M15 6.5v11"/>',
    Play: '<polygon points="8,6 18,12 8,18"/>',
    MoreH: '<circle cx="6" cy="12" r="1.1"/><circle cx="12" cy="12" r="1.1"/><circle cx="18" cy="12" r="1.1"/>',
    Check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
    Clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7.5V12l3 2"/>',
    Plus: '<path d="M12 5v14M5 12h14"/>',
    Trash: '<path d="M4 7h16M9 7V4.5A1.5 1.5 0 0 1 10.5 3h3A1.5 1.5 0 0 1 15 4.5V7M6.5 7l.8 12a1.5 1.5 0 0 0 1.5 1.4h6.4a1.5 1.5 0 0 0 1.5-1.4l.8-12M10 11v5.5M14 11v5.5"/>',
    Edit: '<path d="M15.5 4.5l4 4L8 20H4v-4zM13.5 6.5l4 4"/>',
    External: '<path d="M14 4h6v6M20 4l-8.5 8.5M18 13.5v5A1.5 1.5 0 0 1 16.5 20h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6h5"/>',
    Copy: '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5"/>',
    ClipboardPaste: '<path d="M15 2.5H9a1 1 0 0 0-1 1V5c0 .6.4 1 1 1h6c.6 0 1-.4 1-1V3.5c0-.6-.4-1-1-1z"/><path d="M8 4.5H6.5A1.5 1.5 0 0 0 5 6v14a1.5 1.5 0 0 0 1.5 1.5h11A1.5 1.5 0 0 0 19 20V6a1.5 1.5 0 0 0-1.5-1.5H16"/><path d="M12 11v6m0 0l-2.5-2.5M12 17l2.5-2.5"/>',
    Key: '<circle cx="8" cy="15" r="4"/><path d="M11 12l8.5-8.5M16 6l2.5 2.5M18.5 3.5L21 6"/>',
    Shield: '<path d="M12 3l8 3.5v5.5c0 5-3.4 8.3-8 9.8-4.6-1.5-8-4.8-8-9.8V6.5z"/><path d="M9 12.2l2 2 4-4.2"/>',
    Eye: '<path d="M2 12s3.8-6.5 10-6.5S22 12 22 12s-3.8 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="2.8"/>',
    EyeOff: '<path d="M3 3l18 18M10.6 10.6a2.5 2.5 0 0 0 3.5 3.5M9.4 5.4A10.6 10.6 0 0 1 12 5.5c6.2 0 10 6.5 10 6.5a17.5 17.5 0 0 1-3.8 4.6M6.3 6.3C3.7 8.1 2 12 2 12s3.8 6.5 10 6.5c1.5 0 2.9-.4 4.1-.9"/>',
    Refresh: '<path d="M20 11a8 8 0 0 0-14.5-4.6L4 8M4 4v4h4M4 13a8 8 0 0 0 14.5 4.6L20 16M20 20v-4h-4"/>',
    Hd: '<rect x="2.5" y="5.5" width="19" height="13" rx="2.5"/><path d="M6.5 9.5v5M10.5 9.5v5M6.5 12h4M13.5 9.5h2.2a2.5 2.5 0 0 1 0 5h-2.2z"/>',
    GlobeLang: '<path d="M4 6h9M8.5 4v2M5.5 6c.4 4 2.7 7 6.2 8.5M11.2 6c-.6 3.5-2.8 6.7-6.7 8.5M13.5 19.5l3.5-9 3.5 9M14.7 16.7h4.6"/>',
    Sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2.2M12 19.3v2.2M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2.5 12h2.2M19.3 12h2.2M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6"/>',
    OsWindow: '<rect x="3.5" y="4" width="17" height="16" rx="2"/><path d="M12 4v16M3.5 12h17"/>',
    Grid4: '<rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/>',
    List: '<path d="M8 6h12M8 12h12M8 18h12"/><circle cx="4.5" cy="6" r="1"/><circle cx="4.5" cy="12" r="1"/><circle cx="4.5" cy="18" r="1"/>',
    LogLines: '<path d="M5 7.5h14M5 12h14M5 16.5h10"/>',
    RotateCw: '<path d="M12 4.5a7.5 7.5 0 1 0 7.2 5.4"/><polyline points="11.5,1.8 14.8,4.6 11.5,7.4"/>',
    FileText: '<path d="M6 3h8.5L19 7.5V19a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M14 3v5h5M8 12h8M8 16h6"/>',
    Flame: '<path d="M12 3c2.5 3.2 5.5 5.6 5.5 10a5.5 5.5 0 1 1-11 0c0-2.6 1.2-4.6 2.7-6.2.2 1.8 1.2 2.8 2.3 3C11 7.6 11.2 5.2 12 3z"/>',
    ChartBar: '<path d="M5 19V12M10 19V6M15 19v-8M20 19V9"/>',
    Music: '<path d="M9 18V6l10-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="16.5" cy="16" r="2.5"/>',
    ImagePic: '<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9" r="1.5"/><path d="M21 15.5l-5-4.5L6 20"/>',
    Playlist: '<path d="M4 7h11M4 12h11M4 17h7M17 14v6l4-3z"/>',
    Tag: '<path d="M12.5 3H5a2 2 0 0 0-2 2v7.5l8.3 8.3a2 2 0 0 0 2.8 0l6.7-6.7a2 2 0 0 0 0-2.8z"/><circle cx="7.5" cy="7.5" r="1.2"/>',
    Close: '<path d="M6 6l12 12M18 6L6 18"/>',
    Info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
    Alert: '<circle cx="12" cy="12" r="9"/><path d="M12 7.5v5.5M12 16.2h.01"/>',
    Signal: '<circle cx="12" cy="12" r="2"/><path d="M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.5 5.5a9 9 0 0 0 0 13M18.5 5.5a9 9 0 0 1 0 13"/>',
    Save: '<path d="M5 4h11l4 4v11a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 19V5.5A1.5 1.5 0 0 1 5.5 4z"/><path d="M8 4v5h7V4M8 20v-6h8v6"/>',
    Undo: '<path d="M9 7L4 12l5 5"/><path d="M4 12h10a5 5 0 0 1 0 10h-2"/>',
    Sort: '<path d="M7 4v16M7 4L4 7m3-3l3 3M17 20V4m0 16l-3-3m3 3l3-3"/>',
    QueueAdd: '<path d="M4 7h11M4 12h11M4 17h7M17 14v6M14 17h6"/>',
    VideoCam: '<rect x="3" y="6" width="12.5" height="12" rx="2"/><polygon points="15.5,10 21,7 21,17 15.5,14"/>',
    Monitor: '<rect x="3" y="4" width="18" height="12.5" rx="2"/><path d="M8 20h8M12 16.5V20"/>',
    Database: '<ellipse cx="12" cy="6" rx="8" ry="3"/><path d="M4 6v6c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12v6c0 1.7 3.6 3 8 3s8-1.3 8-3v-6"/>',
    Calendar: '<rect x="3.5" y="5" width="17" height="15.5" rx="2"/><path d="M8 3.5v3M16 3.5v3M3.5 9.5h17"/>',
    CheckSquare: '<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><path d="M8 12.3l2.7 2.7L16 9.5"/>',
    Ban: '<circle cx="12" cy="12" r="9"/><path d="M5.6 5.6l12.8 12.8"/>',
    ListCopy: '<path d="M4 6h10M4 11h10M4 16h6"/><rect x="13.5" y="12.5" width="7" height="8" rx="1.6"/>',
    Minus: '<path d="M6 12h12"/>'
  };

  function icon(kind, hex = 'currentColor', size = 16) {
    return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="${hex}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" style="flex-shrink:0">${PATHS[kind] || PATHS.Info}</svg>`;
  }

  function bellWithDot(size = 18) {
    return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M18 8.5a6 6 0 1 0-12 0c0 6.5-2.8 8-2.8 8h17.6S18 15 18 8.5M13.7 19.8a2 2 0 0 1-3.4 0" stroke="#36483e" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/><circle cx="17.8" cy="5.2" r="3" fill="#2e8b57" stroke="#ffffff" stroke-width="1.2"/></svg>`;
  }

  function greenCheck(size = 14) {
    return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true" style="flex-shrink:0"><circle cx="12" cy="12" r="10" fill="#327a56"/><path d="M7.8 12.3l2.8 2.8 5.6-5.8" fill="none" stroke="#ffffff" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
  }

  const BRANDS = {
    facebook: ['#1877f2', 'f'], instagram: ['#c13584', 'I'], threads: ['#101010', '@'], x: ['#101010', 'X'], twitter: ['#101010', 'X'], twitch: ['#9146ff', 'T'],
    soundcloud: ['#ff5500', 'S'], pinterest: ['#e60023', 'P'], reddit: ['#ff4500', 'R'], telegram: ['#229ed9', 'T'], dailymotion: ['#0066dc', 'd'],
    kuaishou: ['#ff4906', 'K'], xiaohongshu: ['#ff2442', '书'], weibo: ['#e6162d', 'W'], 'xigua video': ['#f04142', 'X'], youku: ['#1a9cf3', 'Y'],
    iqiyi: ['#00be06', 'i'], 'tencent video': ['#ff7800', 'V'], 'mango tv': ['#ff6a00', 'M'], mixcloud: ['#5000ff', 'M'], audius: ['#cc0fe0', 'A'],
    peertube: ['#f1680d', 'P'], 'internet archive': ['#3a3a3a', 'A'], wikimedia: ['#006699', 'W'], nasa: ['#0b3d91', 'N'],
  };

  function platformIcon(platform, size = 15) {
    const low = String(platform || '').toLowerCase();
    let inner;
    if (low.includes('youtube')) {
      inner = '<rect x="2" y="4.5" width="20" height="15" rx="4.2" fill="#e52d27"/><polygon points="10,8.5 16,12 10,15.5" fill="#ffffff"/>';
    } else if (low.includes('bilibili')) {
      inner = '<path d="M7.5 3.5L10 6M16.5 3.5L14 6" stroke="#23ade5" stroke-width="2" stroke-linecap="round"/><rect x="3" y="6" width="18" height="13.5" rx="3.8" fill="#e8f7fd" stroke="#23ade5" stroke-width="1.8"/><circle cx="9" cy="12.5" r="1.3" fill="#23ade5"/><circle cx="15" cy="12.5" r="1.3" fill="#23ade5"/>';
    } else if (low.includes('tiktok') || low.includes('douyin')) {
      inner = '<rect x="2.5" y="2.5" width="19" height="19" rx="5" fill="#18191c"/><path d="M14 6.2v7.6a2.8 2.8 0 1 1-2.2-2.7" fill="none" stroke="#25f4ee" stroke-width="2" stroke-linecap="round"/><path d="M14.3 6.2c.6 1.8 1.9 2.9 3.5 3.1" fill="none" stroke="#fe2c55" stroke-width="2" stroke-linecap="round"/><path d="M14 6.5v7.3a2.8 2.8 0 1 1-2-2.7" fill="none" stroke="#ffffff" stroke-width="1.6" stroke-linecap="round"/>';
    } else if (low.includes('huangguo') || low.includes('huanguo') || low.includes('hongguo')) {
      inner = '<path d="M12 4.5c2-1.8 4.2-1.2 5 .3" stroke="#3b9c55" stroke-width="2" stroke-linecap="round" fill="none"/><circle cx="12" cy="13" r="7.5" fill="#f7941d"/><polygon points="10.4,10 15.2,13 10.4,16" fill="#ffffff"/>';
    } else if (low.includes('vimeo')) {
      inner = '<rect x="2.5" y="3.5" width="19" height="17" rx="4.5" fill="#1ab7ea"/><path d="M7.5 9.5l3 7.5h2.2l3.8-7.5" fill="none" stroke="#ffffff" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>';
    } else if (BRANDS[low.replace(/\s*\/.*$/, '')] || /^[a-z0-9]/.test(low)) {
      // Other platforms: a tile in the brand colour with its initial, so the long platform list stays scannable.
      const key = low.replace(/\s*\/.*$/, '');
      const [bg, ch] = BRANDS[key] || ['#326b50', String(platform || '?').trim().charAt(0).toUpperCase()];
      inner = `<rect x="2.5" y="3.5" width="19" height="17" rx="4.5" fill="${bg}"/><text x="12" y="16.2" text-anchor="middle" font-size="11" font-weight="700" font-family="system-ui,sans-serif" fill="#ffffff">${ch}</text>`;
    } else {
      inner = '<rect x="2.5" y="3.5" width="19" height="17" rx="4.5" fill="#326b50"/><polygon points="10,8.5 16,12 10,15.5" fill="#ffffff"/>';
    }
    return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true" style="flex-shrink:0">${inner}</svg>`;
  }

  const AVATARS = [
    '<circle cx="20" cy="20" r="20" fill="#7eb4d6"/><path d="M4 28l9-11 6 6 8-10 9 15v8H4z" fill="#3b7a57"/><path d="M13 17l3-4 4 4z" fill="#ffffff"/>',
    '<circle cx="20" cy="20" r="20" fill="#edd6c4"/><circle cx="20" cy="16" r="7" fill="#6b4b3e"/><circle cx="20" cy="17" r="5.5" fill="#f7e1d3"/><path d="M11 34c1.5-6 5-9 9-9s7.5 3 9 9" fill="#8b6553"/>',
    '<circle cx="20" cy="20" r="20" fill="#e5f5fc"/><rect x="9" y="12" width="22" height="16" rx="4.5" fill="#ffffff" stroke="#23ade5" stroke-width="2.2"/><path d="M15 8l3 4M25 8l-3 4" stroke="#23ade5" stroke-width="2.2" stroke-linecap="round"/><circle cx="16" cy="20" r="1.6" fill="#23ade5"/><circle cx="24" cy="20" r="1.6" fill="#23ade5"/>',
    '<circle cx="20" cy="20" r="20" fill="#1d2b4a"/><rect x="18" y="10" width="3" height="18" fill="#e67e90"/><rect x="12" y="16" width="4" height="12" fill="#5b86c6"/><rect x="24" y="14" width="4" height="14" fill="#7aa6e0"/><rect x="6" y="28" width="28" height="4" fill="#395b8e"/>',
    '<circle cx="20" cy="20" r="20" fill="#f4dce3"/><circle cx="20" cy="16" r="7.5" fill="#2c2529"/><circle cx="20" cy="17.5" r="5.3" fill="#fce8e4"/><path d="M11 35c2-6 5.2-8.8 9-8.8s7 2.8 9 8.8" fill="#d9a1b0"/>',
    '<circle cx="20" cy="20" r="20" fill="#d8b999"/><ellipse cx="20" cy="22" rx="9" ry="6" fill="#ffffff"/><ellipse cx="20" cy="21" rx="7" ry="4.2" fill="#9c6b43"/><path d="M18 19c1.5-1 2.5 1 4 0" stroke="#fff5eb" stroke-width="1.4" fill="none"/>'
  ];

  function avatar(idx, size = 34) {
    return `<svg width="${size}" height="${size}" viewBox="0 0 40 40" aria-hidden="true" style="flex-shrink:0;border-radius:50%">${AVATARS[(idx || 0) % 6]}</svg>`;
  }

  const SCENES = [
    '<rect width="160" height="92" rx="7" fill="#90b8db"/><path d="M0 58L38 20l26 24 34-30 42 36 20-12v54H0z" fill="#5e7f9c"/><polygon points="38,20 26,33 34,35 42,30 50,33" fill="#f4f8fb"/><polygon points="98,14 83,28 94,30 103,25 113,30" fill="#ffffff"/><rect y="60" width="160" height="32" fill="#3a6b63"/><path d="M0 64l14-16 11 16 12-19 13 19 10-13 11 13z" fill="#234832"/><path d="M0 70h160v22H0z" fill="#2d5b54" opacity="0.7"/>',
    '<rect width="160" height="92" rx="7" fill="#5aa5e2"/><circle cx="62" cy="40" r="22" fill="#eef7fd"/><circle cx="84" cy="44" r="18" fill="#ffffff"/><circle cx="44" cy="48" r="15" fill="#e1f1fc"/><path d="M22 10l48 48" stroke="#b9e6ff" stroke-width="2.5"/><rect y="66" width="160" height="26" fill="#355275"/><rect x="14" y="54" width="10" height="38" fill="#283f5b"/><rect x="30" y="58" width="14" height="34" fill="#3e5e84"/><circle cx="122" cy="52" r="6" fill="#222a38"/><rect x="116" y="58" width="12" height="34" rx="3" fill="#1c2330"/>',
    '<rect width="160" height="92" rx="7" fill="#8b6243"/><rect width="160" height="44" fill="#b79678"/><circle cx="26" cy="30" r="18" fill="#557548"/><ellipse cx="96" cy="66" rx="38" ry="13" fill="#eae3dc"/><ellipse cx="96" cy="54" rx="25" ry="10" fill="#ffffff"/><path d="M71 54v8c0 7 11 12 25 12s25-5 25-12v-8z" fill="#f5efe8"/><ellipse cx="96" cy="54" rx="22" ry="8" fill="#b67d50"/><path d="M90 53c4-4 8 4 12 0" stroke="#fff7ef" stroke-width="2.2" fill="none"/>',
    '<rect width="160" height="92" rx="7" fill="#16223b"/><rect x="108" y="14" width="4" height="52" fill="#e26b8a"/><circle cx="110" cy="30" r="5.5" fill="#f07b9b"/><circle cx="110" cy="48" r="7" fill="#e26b8a"/><rect x="82" y="28" width="11" height="38" fill="#3c6299"/><rect x="64" y="36" width="12" height="30" fill="#4f7bb8"/><rect x="124" y="24" width="12" height="42" fill="#385b8e"/><rect x="34" y="44" width="18" height="22" fill="#2d4973"/><rect y="66" width="160" height="26" fill="#1e3358"/><path d="M20 74h120" stroke="#f29db2" stroke-width="1.5" opacity="0.6"/>',
    '<rect width="160" height="92" rx="7" fill="#eed6df"/><circle cx="30" cy="24" r="16" fill="#f7b7cb" opacity="0.7"/><circle cx="134" cy="28" r="20" fill="#f5c3d3" opacity="0.7"/><ellipse cx="82" cy="36" rx="18" ry="20" fill="#231d21"/><ellipse cx="82" cy="38" rx="13" ry="15" fill="#fce8e3"/><path d="M54 92c5-22 15-33 28-33s23 11 28 33z" fill="#dce6e2"/><path d="M68 59l14 18 14-18" fill="#f2c4cf"/>',
    '<rect width="160" height="92" rx="7" fill="#1b7f9e"/><path d="M0 36c32-8 64 10 96 2s42-8 64 0v54H0z" fill="#2aa3bd"/><path d="M0 58c28-6 58 8 92 0s46-4 68 4v30H0z" fill="#7bd3df"/><path d="M0 72c30-5 65 5 100 0s40-2 60 3v17H0z" fill="#e6d6be"/>',
    '<rect width="160" height="92" rx="7" fill="#1e4d2b"/><circle cx="35" cy="35" r="28" fill="#2e6f3e"/><circle cx="80" cy="28" r="32" fill="#3d8b4f"/><circle cx="128" cy="36" r="28" fill="#2a6538"/><circle cx="60" cy="62" r="26" fill="#4ca15d"/><circle cx="108" cy="64" r="26" fill="#357a44"/>',
    '<rect width="160" height="92" rx="7" fill="#c95b63"/><rect y="28" width="160" height="36" fill="#f0945d"/><circle cx="92" cy="52" r="14" fill="#ffe49e"/><path d="M0 64l32-12 28 8 38-14 34 12 28-6v40H0z" fill="#3c2638"/>'
  ];

  function thumbnail(sceneIdx, badge, w, h, playOverlay = false, imgUrl = '') {
    const style = w ? `width:${w}px;height:${h}px` : `width:100%;height:${h}px`;
    const media = imgUrl
      ? `<img src="${imgUrl.replace(/"/g, '&quot;')}" alt="" loading="lazy" onerror="this.remove()">`
      : `<svg viewBox="0 0 160 92" preserveAspectRatio="xMidYMid slice" aria-hidden="true">${SCENES[Math.abs(sceneIdx || 0) % 8]}</svg>`;
    const bdg = badge && badge !== '—' ? `<span class="thumb-badge">${badge}</span>` : '';
    const play = playOverlay
      ? `<span class="thumb-play-overlay"><span class="thumb-play-circle">${icon('Play', '#ffffff', 16)}</span></span>`
      : '';
    return `<div class="thumb-wrap" style="${style}">${media}${play}${bdg}</div>`;
  }

  return { icon, bellWithDot, greenCheck, platformIcon, avatar, thumbnail };
})();
