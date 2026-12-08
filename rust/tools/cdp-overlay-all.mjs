const list = await fetch('http://127.0.0.1:9222/json').then(r=>r.json());
const pages = list.filter(p=>p.url.includes('overlay/index.html'));
console.log('overlay pages', pages.length);
for (const page of pages) {
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  let id=0; const pending=new Map();
  ws.addEventListener('message',ev=>{const m=JSON.parse(ev.data); if(m.id&&pending.has(m.id)){pending.get(m.id)(m);pending.delete(m.id);}});
  const send=(method,params={})=>new Promise(res=>{const n=++id;pending.set(n,res);ws.send(JSON.stringify({id:n,method,params}));});
  await new Promise((r,j)=>{ws.addEventListener('open',r);ws.addEventListener('error',j);});
  const a=await send('Runtime.evaluate',{expression:"document.body.appendChild(document.createElement('div')).id='hudtest';'appended'",returnByValue:true});
  const b=await send('Runtime.evaluate',{expression:"document.getElementById('hudtest')? 'yes':'no'",returnByValue:true});
  console.log(page.id, page.url, JSON.stringify(a.result), JSON.stringify(b.result));
  ws.close();
}
