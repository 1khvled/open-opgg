# LCU + overlay verification — mock client

League of Legends was not running, so a mock LCU was used instead of the real
game client. It is a local HTTPS server with a self-signed certificate and a
lockfile at D:\Riot Games\League of Legends\lockfile:

    LeagueClientUx:12345:29999:mock-token:https

The app discovered it through the normal lockfile path. Requests in
docs/verify/mock-lcu-requests.log show the expected Basic auth user riot.

## Shell calls

current-summoner:

    {"accountId":123,"displayName":"MockSummoner","gameName":"Mock",
     "profileIconId":1,"puuid":"mock-puuid-0001","summonerId":123,
     "summonerLevel":100,"tagLine":"TEST"}

call-lcu (GET /lol-gameflow/v1/gameflow-phase):

    "ChampSelect"

## Auto actions observed at the mock

Ready check:

    POST /lol-matchmaking/v1/ready-check/accept

Auto-runes:

    POST /lol-perks/v1/pages
    {"current":true,"name":"OP.GG Runes 1","primaryStyleId":8100,
     "selectedPerkIds":[8112,8139,8140,8106,8210,8226,5005,5008,5001],
     "subStyleId":8200}

Auto-spells:

    PATCH /lol-champ-select/v1/session/my-selection
    {"spell1Id":14,"spell2Id":4}

Auto-items:

    PUT /lol-item-sets/v1/item-sets/123/sets
    {"itemSets":[{"title":"OP.GG 103","priority":true,
      "blocks":[Starter 1056/2003/2003, Boots 3020,
                Core 3118/4645/3157, Situational 3118]}]}

## Overlay data push

Overlay route: #/lol, root 5,734 chars.

window.__OPGG_LAST_CHAMPIONS on the overlay page after the poll broadcast:

    {"lane":"mid","queue":420,"hasSummary":true,"champ":103}

That is the real champion payload (Ahri) delivered to the overlay webview,
not just an empty shell. The overlay is still a transparent WebView2 HUD; the
native in-game injection layer is a separate remaining item.

## Limitation

This verifies the LCU client code, auth, polling and automation payloads
against a mock. It is not a live Riot client test; that needs League running.

## Final release repeat

The final release binary (20:35:54) repeated the same verification:
current-summoner returned MockSummoner, call-lcu returned "ChampSelect",
auto-accept/runes/spells/items all appeared in the mock log, and the overlay
received lane mid / queue 420 / champion 103 with a 5,734-char root.
Installer: 11,855,338 bytes, SHA256
29E6425E47FAB7B0CFAA1183CD4821CD20AD78C1DFF5C80F9948BF29E123800C.
