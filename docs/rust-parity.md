# Rust rewrite — parity checklist

Ground truth: OP.GG for Desktop 3.4.4 (installed) and its local renderer.
The renderer is the real one, so every route below is already pixel-identical
once the Rust bridge answers its calls.

## Routes

- [x] /lol/home
- [x] /lol/champions
- [x] /lol/champions/:championName (aggregator implemented)
- [x] /lol/combos — route does not exist in 3.4.4 (audit)
- [x] /lol/live-op-champions — rendered 1,150 chars
- [ ] /lol/live-op-champions/v2
- [x] /lol/aram-mayhem — rendered 1,671 chars
- [x] /lol/buff-nerf — rendered 2,469 chars
- [x] /lol/modes/:mode?/:championId? — rendered 5,125 chars (/modes/aram/498)
- [~] /lol/live/recommendation — 566 chars, settings-style shell
- [ ] /lol/live/recommendation/v2
- [x] /lol/live/multisearch — rendered 1,381 chars
- [ ] /lol/live/champion/v3
- [ ] /lol/live/ingame
- [ ] /lol/live/end-of-game
- [ ] /lol/match-detail
- [~] /lol/stats — shell renders; content needs signed-in client
- [~] /lol/collections — shell renders; desktop-api proxy verified, content needs signed-in client
- [~] /lol/quickplay — shell renders; content needs signed-in client
- [ ] /lol/quickplay/v2
- [x] /lol/patch-notes — 20,121 chars
- [ ] /lol/media/:type?
- [ ] /lol/champion-expertise
- [ ] /lol/brawl-tiers
- [ ] /lol/swarm
- [ ] /lol/swarm/tiers
- [ ] /lol/jungle-camp-ranking
- [ ] /lol/dooms-bot-ranking
- [x] /lol/settings — settings shell renders

## Shell

- [x] main window, minimise/close
- [x] titlebar drag via data-tauri-drag-region (verified: window moved 70->170 px)
- [x] tray with open / overlay / settings / quit
- [x] single instance
- [x] opgg:// deep links
- [x] settings persistence
- [x] i18n catalogue loading
- [x] telemetry/ad blocking
- [x] overlay boot route #/lol (verified 27,023-char root with panels)
- [x] idle working-set trim on focus loss
- [x] lazy overlay destroy (saves ~50 MB when hidden)
- [x] side ad rail removed
- [ ] window state restore
- [ ] scale / DPI behaviour matching Electron

## League Client

- [x] process + lockfile discovery
- [x] authenticated HTTPS client (self-signed)
- [x] current summoner
- [x] gameflow phase
- [x] champion select session
- [x] ready check polling
- [x] auto-accept
- [x] auto-runes / auto-spells / auto-item-set module (mock LCU verified)
- [x] manual rune apply
- [x] manual spell apply
- [x] auto-runes on lock (verified against mock LCU: POST /lol-perks/v1/pages)
- [x] auto item sets (verified against mock LCU: PUT /lol-item-sets)
- [ ] auto pick / ban
- [x] friends / invite handlers (not live-tested)
- [ ] spectate
- [x] end-of-game stats command
- [ ] champion select event push

## Overlay

- [x] transparent frameless window
- [x] always on top, skip taskbar
- [x] click-through toggle
- [x] global hotkeys
- [x] dock to League window (overlay.rs)
- [x] per-game HUD data push (champions payload verified on overlay; native injection separate)
- [x] official overlay panels render: gold diff, benchmark, augment tier,
      item build (3 real items) and skill (icon after level-4 refresh)
- [x] official status contract: app.status() nested keys + statusWatch("set", {key,value})
- [x] full-screen overlay fitted to the League game window (primary monitor fallback)
- [x] auto show on InProgress, auto hide when the game ends
- [x] three augment-choice cards render from a mock lol:mayhem.gepEvent
- [x] live OCR source for the offered augments (Windows OCR + 276-card catalog)
- [x] champion item build pushed to stratumLolItemBuildV3
- [x] skill order pushed through lol-skill-data and re-sent on level change
- [x] augment levels 1/3, 7, 11, 15, death-gated after the first screen
- [x] death identity normalized across summoner/riot IDs; tier watermark
      handles skipped levels
- [x] low-confidence two-card frame rejected and saved as a failure crop
- [x] OCR title/slot thresholds scale with resolution (720p and 1440p 3/3)
- [x] per-slot ambiguity rejection (second catalog entry within 0.03)
- [x] capture-in-progress guard blocks auto-show/replay
- [x] update check uses the Cargo release version, not the renderer spoof
- [x] overlay flags cleared on Destroyed (no stale visible state)
- [x] overlay:ready replay replaces the fixed 1400 ms delay
- [x] game-window move/resize re-docks the HUD every 2 s
- [x] global Shift+Tab hijack removed
- [x] OCR watcher caches the event and restores it if the overlay is recreated
- [x] BitBlt capture with a Windows Graphics Capture fallback for black
      exclusive-fullscreen frames
- [x] middle-band crop fallback when the full frame OCR returns no lines
- [x] overlay:set-enabled semantics: enables the service without creating a window
- [x] overlay:toggle creates/shows on hotkey; lazy memory preserved

## Data

- [x] champion tier list (renderer direct API, CORS * verified)
- [x] champion detail aggregator
- [x] rune page extraction
- [x] summoner spell extraction
- [x] item set extraction (champion::item_set)
- [ ] tips (403 from this network)
- [ ] leaderboard
- [x] multi-search page rendered
- [ ] summoner profile / match history
- [x] buff-nerf page rendered; patch/media shells

## Distribution

- [x] NSIS installer: release/Open OP.GG Setup 2.4.4.exe
  (11,929,902 bytes, SHA256 0DBDDFDE...C475CC); installed 2.4.4 verified
- [x] live-match fixes: foreground-gated capture, HUD hide/show on focus,
      120 s tier deadline, 3 s gameTime gate, 1.8% title threshold,
      line_heights/frame_size diagnostics
- [x] HUD hide uses Win32 ShowWindow(SW_HIDE); OS visibility drives the
      watcher; show → hide → show → hide test passes
- [x] RCLIENT lobby window excluded from game-window selection
- [x] GitHub release v2.4.4 published with setup + portable assets
- [x] live update check verified against v2.4.3 (same code path proved with
      v2.4.2: current/latest equal -> status idle, real repo URL)
- [x] WebView2 download bootstrapper present in the generated NSIS script
      (webview2.nsh); no manual runtime install needed
- [ ] portable build
- [x] app icon and metadata
- [x] headless smoke test (routes, overlay, memory)
- [x] update check module (GitHub releases, no auto-install)

## Verification — 2026-12-09 (OCR augment cards)

- Synthetic 1000x300 frame: OCR matched `Titan's Resolve`, `Apex Inventor`,
  `Back To Basics` exactly (score 1.0 each).
- Mock LCU `InProgress` + live level 3: watcher captured a test window,
  published `lol:mayhem.gepEvent`; official overlay `cards:true`, root 24,124.
- Level 7 alive: no capture, `cards:false`; level 7 + `isDead:true`: capture,
  publish, `cards:true`.
- `__phase=EndOfGame`: overlay auto-hid.
- French `MOCK_LOCALE=fr_FR` + French frame: `HUD_OK` with
  "Détermination du titan", "Super-inventeur", "Retour aux bases";
  `AUTO_HIDE_OK`.
- Real Hexgate Mayhem screenshot (Growth Spurt / Dawnbringer's Resolve /
  Recursion): full-frame OCR returned no lines, the middle-band crop matched
  ids 1401/1020/1068 at score 1.0; `tools/mayhem-real-frame.ps1` asserts it.
- WGC forced path: `mayhem-smoke.ps1 -Wgc` -> `HUD_OK`, `AUTO_HIDE_OK`.
- Production watcher + forced WGC on the real frame (`mayhem-smoke.ps1
  -Real`): Growth Spurt/Dawnbringer's Resolve/Recursion cards; gold diff,
  benchmark (CS/Min + Gold/Min), augment, item build (3 icons) and skill
  (1 visible icon after level-4 refresh) panels true; `AUTO_HIDE_OK`;
  247.3 MB release / 266.1 MB installed. Diagnostics: `source=wgc-test
  capture_ms=606 ocr_ms=121 total_ms=778 hits=3`.
- `mayhem:diagnostics` + `%APPDATA%\open-opgg\logs\mayhem.jsonl` capture
  source, capture/OCR/total latency, hits, confidence and publish decision;
  low-confidence results are skipped and saved as cropped failure PNGs (max 3
  per game).
- Scripts: `rust/tools/mayhem-smoke.ps1` (en_US default, `-Locale fr_FR`,
  `-Wgc`, `-Real`) and `rust/tools/mayhem-real-frame.ps1`.

## Verification — 2026-12-09 (overlay)

The official overlay now paints. With a mock status push (no League client):

- `overlay-main` 1366x768, root 27,023 chars.
- Panels: gold diff, Augmentation (all/silver/gold/prismatic filters), bench.
- With a valid `lol:mayhem.gepEvent`: three choice cards, E/B/A, 178/198,
  81/198, 46/198.
- Screenshot: `docs/verify/official-overlay-mock.png`.
- Main window unchanged: `#/OP.GG/main/home` renders 27,680 chars.
- `tools/headless-smoke.ps1` now pushes the same mock and asserts the card
  text: root 28,402, `cards:true`, 266.0 MB / 8 processes after closing the
  overlay.
- Route sweep after the shim change: 11/11 routes, 0 broken images, lengths
  1140 / 3719 / 1774 / 5125 / 1671 / 2470 / 1381 / 1150 / 552 / 552 / 540.

## Verification — 2026-12-08

Release build: `cargo build --release` + `npx tauri build` -> 2 min 13 s,
installer 11,855,338 bytes, SHA256 29E6425E...E123800C.

- `rust/tools/check-assets.mjs`: 9/9 PASS, 231 bundle chunks.
- `rust/tools/verify-routes.mjs`: 11 League routes, all hashes advanced,
  0 broken images. Screenshots in `docs/verify/rust-routes/`.
  home 996 chars, champions 3,711, Ahri 1,773, modes 5,125, ARAM Mayhem
  1,671, buff/nerf 2,469, multisearch 1,381, live-op 1,150.
- Overlay: `#/lol`, root 5,734 chars (`overlay-main`, 1920x1080 canvas).
  Lazy create/destroy verified: overlay adds a page only while enabled.
- Drag: simulated titlebar drag moved the window from x=70 to x=170.
- Release headless measurement: 430.2 MB working set / 462.7 MB private
  after a route sweep; 294.2 MB / 7 processes in the final overlay-off smoke;
  113.7 MB / 302.5 MB private / 0.12 % CPU in the final mock-LCU smoke.
  Final release route sweep: 11/11, 0 broken images.
- Electron floor: 510.2 MB, 5.31 % CPU, 14 processes at its error screen.

## LCU / overlay real-client verification

See docs/rust-live-client-verification.md. Real League client: current-summoner,
call-lcu, ChampSelect/InProgress, practice lobby (queue 3140), Ahri pick,
real auto-runes page "OP.GG Runes 1", real item set "OP.GG Ahri", real spells
14/4, overlay payload lane mid / queue 3140 / champ 103.

## Mock LCU verification

See docs/rust-lcu-verification.md. Mock lockfile + HTTPS LCU verified
current-summoner, call-lcu, auto-accept, auto-runes, auto-spells, auto-items,
and the overlay champion payload (lane mid, queue 420, Ahri id 103).

## Member / proxy pass

- http-proxy: fetch and XHR to desktop-api.op.gg return 200 from the renderer;
  XMLHttpRequest instance properties fixed.
- member:login opens the real https://member.op.gg login page in a WebView2
  window (browser args aligned with main/overlay).
- Stats/collections/quickplay and live 5v5 still need a signed-in Riot account;
  the later client restart came up unauthenticated.
