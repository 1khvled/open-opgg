(() => {
  const players = [
    { summonerName: 'OverlaySmoke', riotIdGameName: 'OverlaySmoke', championName: 'Milio', rawChampionName: 'game_character_displayname_Milio', team: 'ORDER', level: 5, items: [{ itemID: 3070, displayName: 'Tear of the Goddess' }], scores: { kills: 0, deaths: 0, assists: 0, creepScore: 12 } },
    { summonerName: 'Zed', riotIdGameName: 'Zed', championName: 'Zed', rawChampionName: 'game_character_displayname_Zed', team: 'ORDER', level: 5, items: [], scores: { kills: 1, deaths: 0, assists: 0, creepScore: 20 } },
    { summonerName: 'Swain', riotIdGameName: 'Swain', championName: 'Swain', rawChampionName: 'game_character_displayname_Swain', team: 'ORDER', level: 5, items: [], scores: { kills: 0, deaths: 1, assists: 1, creepScore: 18 } },
    { summonerName: 'Ahri', riotIdGameName: 'Ahri', championName: 'Ahri', rawChampionName: 'game_character_displayname_Ahri', team: 'ORDER', level: 5, items: [], scores: { kills: 1, deaths: 0, assists: 1, creepScore: 15 } },
    { summonerName: 'Samira', riotIdGameName: 'Samira', championName: 'Samira', rawChampionName: 'game_character_displayname_Samira', team: 'ORDER', level: 5, items: [], scores: { kills: 0, deaths: 2, assists: 0, creepScore: 10 } },
    { summonerName: 'Enemy1', riotIdGameName: 'Enemy1', championName: 'Garen', rawChampionName: 'game_character_displayname_Garen', team: 'CHAOS', level: 5, items: [], scores: { kills: 0, deaths: 0, assists: 0, creepScore: 9 } }
  ];
  const status = {
    'lol:config.phase': 'InProgress',
    'lol:config.region.webRegion': 'euw',
    'lol:game.phase': 'InProgress',
    'lol:game.queueId': 2400,
    'lol:game.mapId': 'KIWI',
    'lol:game.gameId': 1,
    'lol:game.summoner.gameName': 'OverlaySmoke',
    'lol:game.summoner.displayName': 'OverlaySmoke',
    'lol:game.summoner.puuid': '00000000-0000-0000-0000-000000000000',
    'lol:game:live:ingame': true,
    'lol:game:live:player_list': players,
    'lol:game:live:active_player': {
      summonerName: 'OverlaySmoke', riotIdGameName: 'OverlaySmoke', level: 5, currentGold: 1400,
      championStats: { abilityPower: 40, armor: 32, attackDamage: 55, attackSpeed: 0.65, critChance: 0, health: 900, healthMax: 900, magicResist: 32, moveSpeed: 340, resourceValue: 400, resourceMax: 400 },
      abilities: { Q: { abilityLevel: 1 }, W: { abilityLevel: 1 }, E: { abilityLevel: 1 }, R: { abilityLevel: 0 } },
      fullRunes: { keystone: { id: 8214 } }
    },
    'lol:game:live:stats': { abilityPower: 40, armor: 32, attackDamage: 55, attackSpeed: 0.65, critChance: 0, health: 900, healthMax: 900, magicResist: 32, moveSpeed: 340, resourceValue: 400, resourceMax: 400 },
    'lol:game:live:event_data': { Events: [] },
    'lol:game:live:diff': { time: 480, gameTime: 480, cs: 42, gold: 3200, position: 'M' },
    'lol:mayhem.gepConfirmed': true,
    'lol:mayhem.gepEvent': {
      locale: 'en_US', candidateCount: 3, recognizedCount: 3, complete: true,
      matches: [
        { id: 1001, key: 'ARAM_ImTheJuggernaut', name: "Titan's Resolve", recognizedText: "Titan's Resolve", score: 0.95, rect: { x: 100, y: 240, width: 280, height: 344 } },
        { id: 1002, key: 'ARAM_ApexInventor', name: 'Apex Inventor', recognizedText: 'Apex Inventor', score: 0.95, rect: { x: 400, y: 240, width: 280, height: 344 } },
        { id: 1004, key: 'ARAM_BacktoBasics', name: 'Back To Basics', recognizedText: 'Back To Basics', score: 0.95, rect: { x: 700, y: 240, width: 280, height: 344 } }
      ]
    }
  };
  window.__opggDebug.status(status);
  window.__opggDebug.emit('lol-overlay-skill-size', { width: 1366, height: 768, scaleFactor: 1, globalScale: 1, minimapScale: 1, flipMiniMap: false });
  window.__opggDebug.emit('overlay-reset', null);
  window.__opggDebug.emit('overlay-page', '/lol');
  return 'overlay mock pushed';
})()