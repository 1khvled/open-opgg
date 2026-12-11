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
   keeps the HUD's own catalog panel out of the OCR frame. If the BitBlt frame
   is black (exclusive fullscreen), `capture_wgc` uses Windows Graphics Capture
   on the game window instead; WGC reads the composed DirectX surface and does
   not need the desktop DC. A `OPEN_OPGG_MAYHEM_FORCE_WGC` test switch forces
   that path without a fullscreen game.
3. The champion build feed publishes `stratumLolItemBuildV3` (core item ids)
   and the `lol-skill-data` order from the OP.GG champion payload; the order is
   re-sent when the champion level changes so the skill panel can open its next
   slot. The built-in Windows OCR engine for the **League client locale** (from
   `/riotclient/region-locale`, e.g. fr-FR, cached per locale) reads the frame.
   Only title-sized words (>= 12 px) are matched against the 276-entry
   `lol-api-champion.op.gg/api/meta/aram-augments` catalog in English **and**
   the client locale, using exact, containment, Jaro-Winkler and per-word
   overlap matching. Sliding 1..4-word windows handle adjacent titles that OCR
   merges; hits on the same horizontal slot keep the best score, so a shorter
   name such as "Détermination du titan" is not displaced by
   "Détermination du héraut de l'aube". Descriptions and rarity labels are
   ignored, and short words cannot partial-match longer names.
4. If the full frame produces fewer than three matches, the middle 90% x 60%
   band is OCR'd separately. Large card art can make the full-frame OCR return
   no lines at all; the title band is the clean input (this is what makes the
   real Hexgate screenshot work).
5. Three matches become a real `lol:mayhem.gepEvent` payload (id, key, name,
   recognizedText, score, rect), cached in `AppState.mayhem_event` and published
   through `__status`. The official React panel renders the three cards.

No game-process access, no injection, no upload: the frame stays in memory and
OCR is local. Borderless/windowed is required; exclusive-fullscreen BitBlt can
return a black frame, in which case WGC takes over.

## 2.4.0 robustness fixes

- Death detection normalizes summoner/riot IDs (trim, lowercase, strip #tag)
  and matches any name field on both the active player and the player list.
- A tier watermark triggers on level crossings, not exact equality, so a
  skipped 6→8 level still opens the level-7 capture.
- The catalog and OCR engine are warmed at the InProgress transition, before
  the overlay is hidden; the client locale catalog is fetched first.
- Crop retry runs when the full frame has three hits but one is below the
  confidence threshold.
- `fileCache.*` is purged from settings and new cache writes are ignored; the
  store dropped from 5.37 MB to 81 KB and the 5 MB bootstrap blob is gone.
- `mayhem-low-confidence.ps1` proves a two-card frame is rejected
  (`published:false`, `reason:fewer-than-3`), saved as a failure crop, and the
  HUD stays empty.

### 2.4.4 OS-level hide

- Tauri's `window.hide()` left the transparent/no-activate overlay visible
  according to `IsWindowVisible`; the focus watcher kept logging but the HUD
  stayed on screen. The hide path now calls Win32 `ShowWindow(SW_HIDE)`
  directly, and the watcher uses OS visibility instead of Tauri's cached flag.
- `mayhem-focus-lifecycle.ps1` drives a test-only focus file and proves
  show → hide → show → hide at the OS level (`FOCUS_LIFECYCLE_OK`).
- `find_league_window` now excludes the `RCLIENT` lobby window, so the HUD
  can never dock to or capture the League client instead of the game.
- Test-only overrides: `OPEN_OPGG_LEAGUE_TITLE` (fake game window) and
  `OPEN_OPGG_FORCE_FOCUS_FILE` (focus lifecycle). Neither is set in
  production.

### 2.4.3 live-match fixes

The first real Mayhem match (1366×768, fr_FR) exposed two issues that the
synthetic smokes could not:

- While the game was alt-tabbed, BitBlt read the desktop/browser underneath
  and the tier-1 retry loop kept OCRing it every ~2 s. Captures are now
  gated on `is_league_foreground()`; the HUD hides when the game loses focus
  and re-shows when it returns. Pending tiers get a 120 s deadline instead of
  retrying forever.
- The loading screen reports level 1 before the match starts. A `gameTime`
  gate (>= 3 s) skips it, so the first capture lands on the augment offer.
- The live card titles measured ~14–15 px at 768p; the 2.1% height filter
  (~16 px) dropped two of the three French titles (`Corps céleste`,
  `Surcharge`) while `Sniper` passed. The threshold is now 1.8% (≈14 px).

Failure entries now log `line_heights` and `frame_size` so the next live
miss can be diagnosed from `mayhem.jsonl` without guessing.

### 2.4.2 lifecycle fixes

- Closing the HUD by any path (close button, parent destroy) now clears
  `overlay_visible`/`overlay_auto` in the `Destroyed` event, so the next
  toggle shows the HUD instead of trying to hide a dead window.
- The global `Shift+Tab` shortcut was removed: it stole a game key and only
  ever set the HUD permanently click-through. The overlay is click-through by
  default, and Ctrl+G / Ctrl+Shift+O / tray still toggle it.
- State replay no longer sleeps a fixed 1400 ms: the shim posts
  `overlay:ready` after the bundle mounts, and the core replays immediately
  with a 3 s polling fallback.
- A 2 s geometry watcher re-docks the full-screen HUD when the game window is
  moved or resized; it is skipped while hidden or during a capture.

### 2.4.1 audit follow-ups

- Title-height and slot-spacing thresholds scale with the captured frame
  (2.1% of height, `60 * width/1920`), so 720p and 1440p offers both work;
  verified 3/3 at 1280×720 and 2560×1440.
- A card slot is rejected when a second catalog entry lands within 0.03 at the
  same x/y. A missing card is preferred over a confident wrong one.
- `capture_in_progress` blocks auto-show/replay while the HUD is hidden for a
  capture, preventing the overlay from re-appearing mid-BitBlt.
- The update check now uses the real Cargo release version instead of the
  renderer's spoofed `3.4.4`.

## Real-match diagnostics

Every capture writes one JSON object to
`%APPDATA%\open-opgg\logs\mayhem.jsonl`:

```json
{"at":"...","event":"ocr","level":3,"dead":false,"source":"wgc",
 "capture_ms":917,"ocr_ms":123,"total_ms":1758,"catalog":277,
 "hits":[{"id":1401,"name":"Growth Spurt","score":1.0,"x":66}],
 "confident":true,"published":true}
```

- `source` is `bitblt`, `wgc`, `screen-test` or `wgc-test`.
- `capture_ms` / `ocr_ms` / `total_ms` are wall-clock measurements.
- `confident` requires exactly three hits, each `score >= 0.9`, in three
  distinct horizontal slots. Low-confidence results are **not published**; they
  are logged with `published:false`, `reason`, and (up to three per game) a
  cropped `mayhem-fail-*.png` next to the log.
- `mayhem:diagnostics` returns the last 50 entries; the file rotates at 5 MB.

This is the data needed to measure OCR accuracy and latency in a real match
instead of guessing from screenshots.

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
- **Real Mayhem frame** (Hexgate screenshot: Growth Spurt, Dawnbringer's
  Resolve, Recursion): full-frame OCR returns no lines, the middle-band crop
  returns all three and `detect` matches ids 1401/1020/1068 at score 1.0.
  `tools/mayhem-real-frame.ps1` asserts this against the release and the
  installed build. The screenshot is a test fixture
  (`docs/verify/mayhem-real-frame.png`), not shipped with the app. Source:
  https://hexgate.app/blog/aram-mayhem-overlay
- **WGC path**: `mayhem-smoke.ps1 -Wgc` forces Windows Graphics Capture on the
  synthetic window; `HUD_OK`, `AUTO_HIDE_OK`.
- **Production watcher + WGC + real frame**: `mayhem-smoke.ps1 -Real` displays
  `mayhem-real-frame.png` fullscreen, forces WGC, and runs the actual watcher.
  Cards: Growth Spurt (D), Dawnbringer's Resolve (E), Recursion (S). Panels:
  gold diff, benchmark (CS/Min + Gold/Min) and augment catalog all true;
  `AUTO_HIDE_OK`. The item panel renders the champion's three recommended
  items (store `stratumLolItemBuildV3`), and the skill panel shows a skill
  icon after the level-4 next-ability refresh. 280.6 MB release / 283.6 MB
  installed with the item/skill feed. Screenshots: `official-overlay-real.png` and
  `official-overlay-real-composite.png`.
- French client locale (fr_FR): cards render as "Détermination du titan",
  "Super-inventeur", "Retour aux bases"; smoke `HUD_OK`, `AUTO_HIDE_OK`.
- Release 2.2.1: HUD `cards:true`, `AUTO_HIDE_OK`, working set trimmed to
  145.6 MB / 8 processes (English BitBlt), 263.7 MB (French) and 155.6 MB
  (forced WGC); the installed 2.2.1 French build passes at 241.8 MB.
- Release 2.2.2: item/skill feed active; real-frame WGC smoke shows
  `itemIcons:3`, `skillVisible:1`, 280.6 MB release / 283.6 MB installed.
- Release 2.3.0: diagnostics + confidence gate. Real-frame WGC smoke:
  `DIAG source=wgc-test capture_ms=606 ocr_ms=121 total_ms=778 hits=3`,
  `AUTO_HIDE_OK`, 247.3 MB release / 266.1 MB installed.
- WGC forced path: `mayhem-smoke.ps1 -Wgc` -> `HUD_OK`, `AUTO_HIDE_OK`.
- `mayhem-smoke.ps1 -Locale fr_FR` covers the localized path; the English
  default remains `en_US`.

Screenshots: `docs/verify/official-overlay-ocr.png` (OCR-driven cards) and
`docs/verify/official-overlay-mock.png` (mock event).
