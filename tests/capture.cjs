// Test the function injected by the activeTab-only popup without installing an extension.
const fs = require('node:fs');
const vm = require('node:vm');
const assert = require('node:assert/strict');
const source = fs.readFileSync(require.resolve('../apps/capture/popup.js'),'utf8').split('(async () =>')[0];
const ctx = {
  URL, location: { hostname: 'www.tiktok.com' },
  document: {
    links: ['https://www.tiktok.com/@one/video/123?ref=abc','https://www.tiktok.com/@one/video/123','https://other.example/@one/video/1'].map(href=>({href})),
    querySelectorAll: () => [{ currentSrc: 'blob:https://example.org/test' }, { src: 'https://media.example.org/video.mp4' }],
  },
  performance: {getEntriesByType: () => [{name:'https://cdn.example.org/music.css'}, {name:'https://cdn.example.org/master.m3u8'}]},
};
const links = vm.runInNewContext(source + '\nvisibleLinks()',ctx);
assert.deepEqual(Array.from(links[0]), ['https://www.tiktok.com/@one/video/123']);
assert.deepEqual(Array.from(links[1]), ['https://cdn.example.org/master.m3u8','https://media.example.org/video.mp4']);
console.log('Capture filtering passed');
