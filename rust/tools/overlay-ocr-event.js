(async () => {
  const event = await window.__TAURI__.core.invoke('opgg_invoke', { channel: 'mayhem:event', args: [] });
  if (!event || !event.matches || event.matches.length < 3) return 'no cached OCR event';
  const players = [
    { summonerName: 'OCR', riotIdGameName: 'OCR', championName: 'Milio', rawChampionName: 'game_character_displayname_Milio', team: 'ORDER', level: 3, items: [], scores: { kills: 0, deaths: 0, assists: 0, creepScore: 5 } }
  ];
  window.__opggDebug.status({
    'lol:game.phase': 'InProgress',
    'lol:game.queueId': 2400,
    'lol:game.mapId': 'KIWI',
    'lol:game.gameId': 1,
    'lol:game.summoner.gameName': 'OCR',
    'lol:game:live:ingame': true,
    'lol:game:live:player_list': players,
    'lol:game:live:active_player': { summonerName: 'OCR', riotIdGameName: 'OCR', level: 3, championName: 'Milio', rawChampionName: 'game_character_displayname_Milio', currentGold: 500 },
    'lol:game:live:stats': { abilityPower: 20 },
    'lol:game:live:event_data': { Events: [] },
    'lol:game:live:diff': { time: 120, gameTime: 120, cs: 5, gold: 500, position: 'M' },
    'lol:mayhem.gepEvent': event,
    'lol:mayhem.gepConfirmed': true
  });
  window.__opggDebug.emit('overlay-reset', null);
  return 'event pushed: ' + event.matches.map((m) => m.name).join(' | ');
})()