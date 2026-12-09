import { readFileSync } from 'node:fs';
const spec = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const list = await fetch('http://127.0.0.1:9222/json').then(r => r.json());
const page = list.find(p => p.title === 'OP.GG') || list.find(p => p.url.includes('index.html'));
if (!page) { console.error('no main page'); process.exit(1); }
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0; const pending = new Map();
ws.addEventListener('message', (ev) => { const m = JSON.parse(ev.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } });
const send = (method, params = {}) => new Promise((resolve) => { const n = ++id; pending.set(n, resolve); ws.send(JSON.stringify({ id: n, method, params })); });
await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
const inner = "window.__CALL_RESULT='pending';window.__TAURI__.core.invoke('opgg_invoke',{channel:" + JSON.stringify(spec.channel) + ",args:" + JSON.stringify(spec.args || []) + "}).then(function(r){window.__CALL_RESULT=JSON.stringify(r)}).catch(function(e){window.__CALL_RESULT='ERR '+e});";
const outer = "window.__CALL_RESULT=null;(function(){var s=document.createElement('script');s.textContent=" + JSON.stringify(inner) + ";document.head.appendChild(s)})();'injected'";
await send('Runtime.evaluate', { expression: outer, returnByValue: true });
let value = 'pending';
for (let i = 0; i < 60; i += 1) {
  await new Promise((r) => setTimeout(r, 250));
  const res = await send('Runtime.evaluate', { expression: 'window.__CALL_RESULT', returnByValue: true });
  value = res && res.result && res.result.result ? res.result.result.value : null;
  if (value !== 'pending' && value !== null) break;
}
console.log(value);
ws.close();
