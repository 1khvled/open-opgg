import { writeFileSync } from 'node:fs';
const out = process.argv[2] || 'D:/Projects/open-opgg/docs/verify/official-overlay-ocr.png';
const list = await fetch('http://127.0.0.1:9222/json').then((r) => r.json());
const page = list.find((p) => p.url.includes('overlay/index.html'));
if (!page) { console.error('no overlay page'); process.exit(1); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0;
const pending = new Map();
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
});
const send = (method, params = {}) => new Promise((resolve) => {
  const n = ++id;
  pending.set(n, resolve);
  ws.send(JSON.stringify({ id: n, method, params }));
});
await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
await send('Page.enable');
const shot = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
writeFileSync(out, Buffer.from(shot.result.data, 'base64'));
console.log('SAVED ' + out + ' ' + shot.result.data.length);
ws.close();
