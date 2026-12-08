# Live League-client verification — 2026-12-08

Real Riot Client + League client were launched on this machine. The Riot Client
was already signed in; League was started through
POST /product-launcher/v1/products/league_of_legends/patchlines/live.

## Real shell calls

- LCU lockfile: C:\Riot Games\League of Legends\lockfile (real port/token)
- current-summoner: gameName "Khaled Tebboune", tagLine "FREE", level 264
- call-lcu GET /lol-gameflow/v1/gameflow-phase -> "ChampSelect" then "InProgress"
- App bridge current-summoner returned the same real object.

## Real practice game

Custom lobby:
POST /lol-lobby/v2/lobby
{"queueId":3140,"isCustom":true,"customGameLobby":{
  "lobbyName":"OPGG Practice","lobbyPassword":"",
  "configuration":{"mapId":11,"gameMode":"PRACTICETOOL",
    "gameTypeConfig":{"id":1},"spectatorPolicy":"AllAllowed","teamSize":5,
    "maxPlayerCount":0,"gameServerRegion":"","spectatorDelayEnabled":false,
    "hidePublicly":false}}}

Matchmaking search moved the client to ChampSelect. The app then picked Ahri
through the LCU action, and the real client state showed championId 103.

## Real auto actions (no mock)

- Runes: /lol-perks/v1/pages contained a current page named "OP.GG Runes 1"
  with primaryStyleId 8100, subStyleId 8200 and the Ahri perk ids
  [8112,8139,8140,8106,8210,8226,5005,5008,5001].
- Spells: /lol-champ-select/v1/session/my-selection had spell1Id 14,
  spell2Id 4.
- Items: /lol-item-sets/v1/item-sets/<summoner>/sets contained an
  "OP.GG Ahri" set with priority true and starter/boots/core/situational blocks.
- Overlay: #/lol, root 5,734; window.__OPGG_LAST_CHAMPIONS =
  {"lane":"mid","queue":3140,"champ":103}.

## Live game data

With the practice game InProgress, the app polled
https://127.0.0.1:2999/liveclientdata/allgamedata and published
game:live:player_list (1 player), game:live:active_player, game:live:stats,
game:live:summoners, game:live:ingame=true. The live/ingame route then reached
its "observer data not available for this mode" state, because Practice Tool
has no spectator/observer feed. A 5v5 game is needed for that route's final
render.

## Limits

- Practice Tool does not expose the observer feed, so live/ingame cannot show
  its full 5v5 panels from this test.
- The game was terminated and the League/Riot processes were closed after the
  test; no game or app process is left running.

## Member / desktop-api path (2026-12-08 later pass)

- member:login now creates a real login window after the browser arguments were
  aligned with the main/overlay webviews. It loads
  https://member.op.gg/accounts/login?redirect_url=... (verified via CDP).
- The Rust http-proxy arm was added for desktop-api.op.gg and desktop.op.gg
  (event/tracking URLs rejected). The shim routes fetch and XHR through it.
- Verified from the renderer:
  fetch('https://desktop-api.op.gg/collection/stat/skin/own/meta')
  -> OK 200, body starts [{"key":1000,"count":0},{"key":1001,"count":86272},...]
  XMLHttpRequest to the same URL -> OK 200 with the same body (the first
  attempt failed because status is a read-only getter; the proxy now defines
  instance properties).

## Current blocker

After a full Riot Client restart the League client came up unauthenticated
("You are not logged in") even though the Riot client window was open. The
stats/collections/quickplay gates and a live 5v5 therefore need the account
signed in (and OP.GG member login needs credentials/2FA). The real LCU
automation run earlier in this session was performed while the client was
signed in and is recorded above.

## Final release repeat (build 21:24:10)

- member:login returned true and opened
  https://member.op.gg/accounts/login?redirect_url=... (verified via CDP).
- From the release renderer:
  fetch(desktop-api.op.gg/collection/stat/skin/own/meta) -> OK, JSON array
  XMLHttpRequest to the same URL -> OK 200 (instance status/readyState
  properties now defined explicitly).
- Final installer: 11,855,338 bytes,
  SHA256 29E6425E47FAB7B0CFAA1183CD4821CD20AD78C1DFF5C80F9948BF29E123800C.

## Blocked on account sign-in

Stats, collections, quickplay and the live 5v5 observer panels need a
signed-in League account (and OP.GG member login itself needs credentials/2FA).
The later League client restart came up "You are not logged in", so those
particular routes cannot be completed without the user signing in.
