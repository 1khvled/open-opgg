import https from 'node:https';
import { readFileSync, writeFileSync, appendFileSync } from 'node:fs';
import { join } from 'node:path';

const dir = 'D:/Projects/open-opgg/rust/tools/mock-lcu';
const logPath = join(dir, 'requests.log');
writeFileSync(logPath, '');
const PORT = Number(process.env.MOCK_LCU_PORT || 29999);
const championId = Number(process.env.MOCK_CHAMPION || 103);
const queueId = Number(process.env.MOCK_QUEUE || 420);
const mapId = process.env.MOCK_MAP || '11';
const phasePath = join(dir, 'phase.txt');
let phase = process.env.MOCK_PHASE || 'ChampSelect';
let level = Number(process.env.MOCK_LEVEL || 3);
let dead = process.env.MOCK_DEAD === 'true';
if (process.env.MOCK_PHASE_FILE !== '0') {
  try { phase = readFileSync(phasePath, 'utf8').trim() || phase; } catch {}
}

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
    if (url === '/__phase') {
      const value = new URL(req.url, 'https://mock').searchParams.get('value');
      if (value) { phase = value; writeFileSync(phasePath, value); }
      return json(res, 200, { phase });
    }
    if (url === '/__state') {
      const params = new URL(req.url, 'https://mock').searchParams;
      if (params.get('level')) level = Number(params.get('level'));
      if (params.get('dead')) dead = params.get('dead') === 'true';
      return json(res, 200, { level, dead });
    }

    if (url === '/liveclientdata/allgamedata') {
      return json(res, 200, {
        activePlayer: {
          summonerName: 'Mock', riotIdGameName: 'Mock', level, currentGold: 500,
          championStats: { abilityPower: 20 }, abilities: { Q: { abilityLevel: 1 }, W: { abilityLevel: 1 }, E: { abilityLevel: 1 }, R: { abilityLevel: 0 } },
          fullRunes: {},
        },
        allPlayers: [{
          summonerName: 'Mock', riotIdGameName: 'Mock', championName: 'Ahri',
          rawChampionName: 'game_character_displayname_Ahri', team: 'ORDER', level,
          isDead: dead, items: [], scores: { kills: 0, deaths: 0, assists: 0, creepScore: 5 },
        }],
        events: { Events: [] },
        gameData: { gameTime: 60, gameMode: 'KIWI', mapName: 'Map11', mapNumber: 11 },
      });
    }
    if (url === '/riotclient/region-locale') {
      return json(res, 200, { locale: process.env.MOCK_LOCALE || 'en_US', region: 'EUW' });
    }
    if (url === '/lol-summoner/v1/current-summoner') return json(res, 200, summoner);
    if (url === '/lol-gameflow/v1/gameflow-phase') return json(res, 200, phase);
    if (url === '/lol-gameflow/v1/session') {
      return json(res, 200, {
        gameData: {
          gameId: 9001,
          isCustomGame: false,
          queue: { id: queueId, mapId },
          mapId,
          playerChampionSelections: [{ championId, puuid: summoner.puuid, spell1Id: 4, spell2Id: 32 }],
        },
        map: { id: mapId },
      });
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
