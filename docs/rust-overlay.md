# Official overlay in the Rust build

The overlay window loads the shipped OP.GG renderer at `overlay/index.html`
(route `#/lol`). Until 2026-12-09 it mounted but painted nothing: the React
store is fed by `window.app.statusWatch`, and the Rust shim delivered the whole
status object instead of the `(type, { key, value })` mutations the store
expects. That is fixed.

## Data path

    LCU poller (main.rs)
      ├─ status_map()                  flat keys, dots are path separators
      │    lol:game.phase
      │    lol:game.queueId
      │    lol:game.mapId
      │    lol:game:live:player_list
      │    lol:game:live:active_player
      │    lol:game:live:diff
      │    lol:mayhem.gepEvent        (OCR watcher)
      └─ app.emit("opgg-push", { channel: "__status", data })

    renderer-shim.js
      ├─ statusPathSet() builds the nested object app.status() returns
      ├─ statusWatch(fn) -> fn("set", { key, value })   (official contract)
      └─ window.__opggDebug.status(obj) for mock/CI pushes

The poller emits status **after** the live-client block, so the overlay sees the
same game state the poller just read instead of a one-cycle-stale copy.

## Layout path

The official HUD is a full-screen layer whose panels are positioned in game
coordinates. Three pushes are required after the window is shown:

- `overlay-page` = `/lol`
- `lol-overlay-skill-size` = `{ width, height, scaleFactor, globalScale,
  minimapScale, flipMiniMap }`
- `overlay-reset` (builds the panel list; without it every panel stays empty)

`overlay::reset_overlay` now fits the window to the League game client area
(falls back to the primary monitor), so panels are never clipped by a 620x430
window. `overlay::show_no_activate` uses `SW_SHOWNOACTIVATE`, because a normal
show steals focus from exclusive-fullscreen games and minimizes them.

Auto behaviour: the poller shows the HUD when the phase becomes `InProgress`
(if the overlay service is enabled) and hides it again when the game leaves
in-game/champ-select. A manual tray/hotkey toggle clears the auto flag, so the
poller never closes a HUD the user opened on purpose.

## Mayhem augment cards without Overwolf GEP

The shipped app gets the three offered augments from Overwolf's GEP package. A
plain Rust process cannot load that package, so `src-tauri/src/mayhem.rs` reads
the cards from the screen:

1. `mayhem_watch` opens a capture window when the champion reaches an augment
   level: **1/3 (spawn), 7, 11, 15**. After the first screen, cards only appear
   while the player is dead, so the watcher reads `isDead` from the live client
   data and captures on death.
2. The overlay is hidden for ~180 ms, the League client rectangle is captured
   with GDI `BitBlt`, and the overlay is shown again without activating. This
   keeps the HUD's own catalog panel out of the OCR frame.
3. The built-in Windows OCR engine for the **League client locale** (from
   `/riotclient/region-locale`, e.g. fr-FR, cached per locale) reads the frame.
   Only title-sized words (>= 12 px) are matched against the 276-entry
   `lol-api-champion.op.gg/api/meta/aram-augments` catalog in English **and**
   the client locale, using exact, containment, Jaro-Winkler and per-word
   overlap matching. Sliding 1..4-word windows handle adjacent titles that OCR
   merges; hits on the same horizontal slot keep the best score, so a shorter
   name such as "Détermination du titan" is not displaced by
   "Détermination du héraut de l'aube". Descriptions and rarity labels are
   ignored, and short words cannot partial-match longer names.
4. Three matches become a real `lol:mayhem.gepEvent` payload (id, key, name,
   recognizedText, score, rect), cached in `AppState.mayhem_event` and published
   through `__status`. The official React panel renders the three cards.

No game-process access, no injection, no upload: the frame stays in memory and
OCR is local. Borderless/windowed is required; exclusive-fullscreen BitBlt can
return a black frame, in which case OCR simply finds nothing (the catalog panel
still works).

## Verified (no League client)

- Synthetic 1000x300 card frame: OCR finds exactly
  `Titan's Resolve`, `Apex Inventor`, `Back To Basics` (scores 1.0 each).
- Mock LCU phase `InProgress` + live level 3: the watcher captures a test
  window, publishes the event, and the official overlay shows the three cards
  (`cards:true`, root 24,124).
- Mock LCU level 7 while alive: no capture, `cards:false`.
- Mock LCU level 7 + `isDead:true`: capture, publish, `cards:true`.
- `__phase=EndOfGame`: the overlay auto-hides (no overlay page).
- `tools/mayhem-smoke.ps1` runs all of this against the release build
  (`-Exe <path>` also checks the installed build).
- French client locale (fr_FR): cards render as "Détermination du titan",
  "Super-inventeur", "Retour aux bases"; smoke `HUD_OK`, `AUTO_HIDE_OK`.
- Release 2.2.0: HUD `cards:true`, `AUTO_HIDE_OK`, working set trimmed to
  153.5 MB / 8 processes (English) and 241.2 MB (French); the installed 2.2.0
  French build passes the same smoke at 256.8 MB.
- `mayhem-smoke.ps1 -Locale fr_FR` covers the localized path; the English
  default remains `en_US`.

Screenshots: `docs/verify/official-overlay-ocr.png` (OCR-driven cards) and
`docs/verify/official-overlay-mock.png` (mock event).
