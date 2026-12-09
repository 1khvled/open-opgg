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
      │    lol:mayhem.gepEvent        (when supplied)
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

## Keeping the served shim in sync

`assets/renderer/` is gitignored and recreated by `import-assets.mjs`, which
copies `src/renderer-shim.js` once. `npm run dev` and `npm run build` now run
`tools/sync-shim.mjs` first; editing the shim without it silently served the
old bridge.

## Verified (no League client — mock push)

```
window.__opggDebug.status({ "lol:game.phase": "InProgress", "lol:game.queueId": 2400,
  "lol:game.mapId": "KIWI", ... });
window.__opggDebug.emit("lol-overlay-skill-size", { width: 1366, height: 768, ... });
window.__opggDebug.emit("overlay-reset", null);
```

Result at 1366x768: `overlay-main` 1366x768, root 27,023 chars, and the shipped
panels render — gold diff, augment panel and, with a valid
`lol:mayhem.gepEvent`, the three augment-choice cards:

```
E  Titan's Resolve    Situationnel      178/198
B  Apex Inventor      Dépend de la compo  81/198
A  Back To Basics     Choix fiable       46/198
```

Screenshot: `docs/verify/official-overlay-mock.png`.

The same assertion runs against the **installed** 2.1.0 build
(`%LOCALAPPDATA%\Open OP.GG\open-opgg.exe`): root 28,402, `cards:true`, and
no `open-opgg` process left after the test. `tools/headless-smoke.ps1` repeats
it automatically and reports 266.0 MB / 8 processes after closing the overlay.

## Mayhem augment choices

The renderer reads `lol:mayhem.gepEvent` (three matches with `id`, `key`,
`name`, `rect`, `recognizedText`, `score`) and
`lol:mayhem.pickedAugment`. The shipped app obtains these from Overwolf's GEP
package, which is not available to a plain Rust/Tauri process. Without it the
official augment panel still renders the champion's augment catalog and stats
(`/api/contents/stats/champions/{id}/aram-augments`), but it cannot know which
three cards the game offered. Wiring a local GEP/OCR source is the remaining
step for the choice cards.
