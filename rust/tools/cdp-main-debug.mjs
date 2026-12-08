const list = await fetch('http://127.0.0.1:9222/json').then(r => r.json());
const page = list.find(p => p.title === 'OP.GG');
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0; const pending = new Map(); const events = [];
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); return; }
  if (m.method === 'Runtime.exceptionThrown' || m.method === 'Runtime.consoleAPICalled' || m.method === 'Log.entryAdded' || m.method === 'Network.responseReceived') events.push(m);
});
const send = (method, params = {}) => new Promise((resolve) => { const n = ++id; pending.set(n, resolve); ws.send(JSON.stringify({ id: n, method, params })); });
await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
await send('Runtime.enable'); await send('Log.enable'); await send('Network.enable');
await send('Page.reload', { ignoreCache: true });
await new Promise(r => setTimeout(r, 9000));
const res = await send('Runtime.evaluate', { expression: "JSON.stringify({hash:location.hash, root:document.getElementById('root')?document.getElementById('root').innerHTML.length:0, text:document.body.innerText.slice(0,140)})", returnByValue: true });
console.log('STATE ' + res.result.result.value);
const ipc = events.filter(e => e.method === 'Network.responseReceived' && (e.params.response.url || '').includes('ipc.localhost'));
console.log('IPC_RESPONSES ' + ipc.length);
for (const e of ipc.slice(0, 12)) console.log('IPC ' + e.params.response.status + ' ' + e.params.response.url.slice(0, 160));
const errs = events.filter(e => e.method === 'Runtime.exceptionThrown' || (e.method === 'Log.entryAdded' && e.params.entry.level === 'error'));
for (const e of errs.slice(0, 12)) console.log('ERR ' + JSON.stringify(e.params).slice(0, 700));
ws.close();
