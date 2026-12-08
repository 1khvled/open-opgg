const list = await fetch('http://127.0.0.1:9222/json').then(r => r.json());
const page = list.find(p => p.url.includes('overlay/index.html'));
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0; const pending = new Map(); const events = [];
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); return; }
  if (m.method === 'Runtime.exceptionThrown' || m.method === 'Runtime.consoleAPICalled' || m.method === 'Log.entryAdded') events.push(m);
});
const send = (method, params = {}) => new Promise((resolve) => { const n = ++id; pending.set(n, resolve); ws.send(JSON.stringify({ id: n, method, params })); });
await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
await send('Runtime.enable'); await send('Log.enable'); await send('Page.enable');
await send('Page.reload', { ignoreCache: true });
await new Promise(r => setTimeout(r, 6000));
const res = await send('Runtime.evaluate', { expression: "JSON.stringify({boot:!!window.__OPGG_BOOTSTRAP__, api:typeof window.api, app:typeof window.app, game:typeof window.game, tauri:!!window.__TAURI__, root:document.getElementById('root')?document.getElementById('root').innerHTML.slice(0,300):null, text:document.body.innerText.slice(0,200)})", returnByValue: true });
console.log('STATE ' + res.result.result.value);
for (const e of events.slice(0, 25)) {
  if (e.method === 'Runtime.exceptionThrown') console.log('EXC ' + JSON.stringify(e.params.exceptionDetails).slice(0, 1200));
  else if (e.method === 'Runtime.consoleAPICalled') console.log('CONSOLE ' + e.params.type + ' ' + JSON.stringify(e.params.args.map(a => a.value || a.description || a.type)).slice(0, 800));
  else console.log('LOG ' + JSON.stringify(e.params.entry).slice(0, 800));
}
ws.close();
