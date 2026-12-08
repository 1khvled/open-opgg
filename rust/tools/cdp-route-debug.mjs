const list = await fetch('http://127.0.0.1:9222/json').then(r => r.json());
const page = list.find(p => p.title === 'OP.GG');
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0; const pending = new Map(); const events = [];
ws.addEventListener('message', (ev) => { const m = JSON.parse(ev.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); return; } if (m.method === 'Runtime.exceptionThrown' || m.method === 'Runtime.consoleAPICalled' || m.method === 'Log.entryAdded') events.push(m); });
const send = (method, params = {}) => new Promise((resolve) => { const n = ++id; pending.set(n, resolve); ws.send(JSON.stringify({ id: n, method, params })); });
await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
await send('Runtime.enable'); await send('Log.enable');
const route = process.argv[2] || '#/OP.GG/lol/live/ingame';
await send('Runtime.evaluate', { expression: 'location.hash=' + JSON.stringify(route), returnByValue: true });
await new Promise(r => setTimeout(r, 7000));
const res = await send('Runtime.evaluate', { expression: "JSON.stringify({h:location.hash,text:document.body.innerText.slice(0,500)})", returnByValue: true });
console.log('STATE ' + res.result.result.value);
for (const e of events.slice(-12)) {
  if (e.method === 'Runtime.exceptionThrown') console.log('EXC ' + JSON.stringify(e.params.exceptionDetails).slice(0,800));
  else if (e.method === 'Runtime.consoleAPICalled') console.log('CONSOLE ' + e.params.type + ' ' + JSON.stringify(e.params.args.map(a => a.value || a.description || a.type)).slice(0,600));
  else console.log('LOG ' + JSON.stringify(e.params.entry).slice(0,600));
}
ws.close();
