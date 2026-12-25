// Extract share targets without loading pasted HTML or decoding signed query values.
(() => {
  'use strict';
  const host = /^(?:[\p{L}\p{N}_-]+\.)+(?:[\p{L}]{2,}|xn--[a-z0-9-]+|\d{1,3})(?=[:/?#]|$)/iu;
  const split = /[;,](?=(?:https?:\/\/|\/\/|(?:[\p{L}\p{N}_-]+\.)+[\p{L}]{2,}(?:[:/?#]|$)))/iu;
  function extract(input) {
    const urls = new Set(), invalid = [];
    const text = String(input).replace(/<!--[^]*?-->/g, ' ')
      .replace(/<a\b[^>]*?\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>[^]*?<\/a>/gi,
        (_, a, b, c) => ' ' + (a || b || c || '').replace(/&amp;|&#38;|&#x26;/gi, '&') + ' ')
      .replace(/<(?:a|video|audio|source|iframe|img)\b[^>]*?\b(?:href|src)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>/gi,
        (_, a, b, c) => ' ' + (a || b || c || '').replace(/&amp;|&#38;|&#x26;/gi, '&') + ' ')
      .replace(/\[[^\]\n]*\]\(\s*<?([^\s<>]+?)>?(?:\s+"[^"]*")?\)(?=$|[\s,;.，。])/g, ' $1 ')
      .replace(/([,;])(?=\s|$)/g, ' ');
    for (let token of text.split(/[\s<>"“”‘’，。；、【】]+/u)) {
      token = token.replace(/^[(']+/, '');
      if (!/^https?:\/\//i.test(token)) token = token.replace(/^[^/?#]*?[：:]((?:https?:\/\/|www\.).*)$/i, '$1');
      if (/^https?%3a%2f%2f/i.test(token)) {
        try { token = decodeURIComponent(token); } catch { invalid.push(token); continue; }
      }
      for (let raw of token.split(split)) {
        if (!raw || (!/^(?:https?:\/\/|\/\/|www\.)/i.test(raw) && !host.test(raw))) continue;
        if (!raw.includes('?')) raw = raw.replace(/[.'。]+$/, '');
        while (raw.endsWith(')') && raw.split(')').length > raw.split('(').length) raw = raw.slice(0, -1);
        try {
          const u = new URL(/^https?:\/\//i.test(raw) ? raw : 'https://' + raw.replace(/^\/\//, ''));
          if (u.username || u.password || !u.hostname.replace(/\.$/, '').match(/[.:]/) || u.href.length > 8192) throw Error();
          u.hash = '';
          urls.add(u.href);
        } catch { invalid.push(raw); }
      }
    }
    return { urls: [...urls], invalid };
  }
  globalThis.ZMLinks = extract;
})();
