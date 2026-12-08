import https from 'node:https';
import { readFileSync, writeFileSync, appendFileSync } from 'node:fs';
import { join } from 'node:path';

const dir = 'D:/Projects/open-opgg/rust/tools/mock-lcu';
const logPath = join(dir, 'requests.log');
writeFileSync(logPath, '');
const PORT = Number(process.env.MOCK_LCU_PORT || 29999);
const championId = Number(process.env.MOCK_CHAMPION || 103);

const summoner = {
  accountId: 123, displayName: 'MockSummoner', gameName: 'Mock', tagLine: 'TEST',
  puuid: 'mock-puuid-0001', summonerId: 123, summonerLevel: 100, profileIconId: 1,
};

function log(entry) { appendFileSync(logPath, JSON.stringify(entry) + '\n'); }

function json(res, code, value) {
  const body = JSON.stringify(value);
  res.writeHead(code, { 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) });
  res.end(body);
}

const server = https.createServer({
  key: readFileSync(join(dir, 'key.pem')),
  cert: readFileSync(join(dir, 'cert.pem')),
}, (req, res) => {
  let raw = '';
  req.on('data', (c) => { raw += c; });
  req.on('end', () => {
    let body = null;
    try { body = raw ? JSON.parse(raw) : null; } catch { body = raw; }
    log({ at: new Date().toISOString(), method: req.method, url: req.url, auth: req.headers.authorization || null, body });
    const url = (req.url || '').split('?')[0];

    if (url === '/lol-summoner/v1/current-summoner') return json(res, 200, summoner);
    if (url === '/lol-gameflow/v1/gameflow-phase') return json(res, 200, 'ChampSelect');
    if (url === '/lol-gameflow/v1/session') {
      return json(res, 200, { gameData: { queue: { id: 420, mapId: '11' }, mapId: 11 }, map: { id: 11 } });
    }
    if (url === '/lol-champ-select/v1/session') {
      return json(res, 200, {
        localPlayerCellId: 0, queueId: 420, mapId: 11,
        myTeam: [{ cellId: 0, championId, championPickIntent: championId, assignedPosition: 'MIDDLE', summonerId: 123 }],
        theirTeam: [],
        actions: [[{ type: 'pick', actorCellId: 0, championId, completed: true }]],
        timer: { phase: 'BAN_PICK' },
      });
    }
    if (url === '/lol-matchmaking/v1/ready-check') return json(res, 200, { state: 'InProgress' });
    if (url === '/lol-matchmaking/v1/ready-check/accept' && req.method === 'POST') { res.writeHead(204); return res.end(); }
    if (url === '/lol-perks/v1/pages' || url === '/lol-perks/v1/currentpage') {
      if (req.method === 'POST') return json(res, 200, { id: 9001, ...(body || {}), current: true });
      return json(res, 200, []);
    }
    if (url.startsWith('/lol-perks/v1/pages/') && req.method === 'DELETE') { res.writeHead(204); return res.end(); }
    if (url === '/lol-champ-select/v1/session/my-selection' && req.method === 'PATCH') { res.writeHead(204); return res.end(); }
    if (/^\/lol-item-sets\/v1\/item-sets\/[^/]+\/sets$/.test(url)) {
      if (req.method === 'PUT') { res.writeHead(204); return res.end(); }
      return json(res, 200, { itemSets: [] });
    }
    if (/^\/lol-champions\/v1\/inventories\/[^/]+\/champions\/\d+$/.test(url)) {
      return json(res, 200, { id: championId, name: 'Ahri', alias: 'Ahri', title: 'the Nine-Tailed Fox' });
    }
    if (url === '/lol-chat/v1/friends' || url.startsWith('/lol-inventory/')) return json(res, 200, []);
    return json(res, 200, {});
  });
});

server.listen(PORT, '127.0.0.1', () => {
  console.log('mock LCU listening on ' + PORT + ' champion=' + championId);
});
