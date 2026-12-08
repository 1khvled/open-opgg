import { writeFileSync, mkdirSync } from 'node:fs';
const routes = [
  ['home', '#/OP.GG/lol/home'],
  ['champions', '#/OP.GG/lol/champions'],
  ['champion-ahri', '#/OP.GG/lol/champions/ahri'],
  ['modes-aram', '#/OP.GG/lol/modes/aram'],
  ['aram-mayhem', '#/OP.GG/lol/aram-mayhem'],
  ['buff-nerf', '#/OP.GG/lol/buff-nerf'],
  ['multisearch', '#/OP.GG/lol/live/multisearch'],
  ['op-champions', '#/OP.GG/lol/live-op-champions'],
  ['stats', '#/OP.GG/lol/stats'],
  ['collections', '#/OP.GG/lol/collections'],
  ['quickplay', '#/OP.GG/lol/quickplay'],
];
const list = await fetch('http://127.0.0.1:9222/json').then(r => r.json());
const page = list.find(p => p.title === 'OP.GG') || list.find(p => p.url.includes('index.html'));
if (!page) { console.error('no main page'); process.exit(1); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0; const pending = new Map();
ws.addEventListener('message', (ev) => { const m = JSON.parse(ev.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
const send = (method, params = {}) => new Promise((resolve) => { const n = ++id; pending.set(n, resolve); ws.send(JSON.stringify({ id: n, method, params })); });
await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
mkdirSync('D:/Projects/open-opgg/docs/verify/rust-routes', { recursive: true });
const rows = [];
for (const [slug, hash] of routes) {
  await send('Runtime.evaluate', { expression: 'location.hash=' + JSON.stringify(hash), returnByValue: true });
  await new Promise(r => setTimeout(r, 6500));
  const state = await send('Runtime.evaluate', { expression: "JSON.stringify({h:location.hash, text:document.body.innerText.slice(0,240), len:document.body.innerText.length, broken:[...document.images].filter(i=>i.complete&&i.naturalWidth===0).length})", returnByValue: true });
  let parsed = {};
  try { parsed = JSON.parse(state.result.result.value); } catch (e) { parsed = { error: String(e) }; }
  const shot = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
  if (shot.result && shot.result.data) writeFileSync('D:/Projects/open-opgg/docs/verify/rust-routes/' + slug + '.png', Buffer.from(shot.result.data, 'base64'));
  rows.push({ route: hash, hash: parsed.h, textLen: parsed.len, brokenImages: parsed.broken, sample: (parsed.text || '').replace(/\s+/g, ' ').slice(0, 90) });
}
console.table(rows);
ws.close();
