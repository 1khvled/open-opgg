# Rust bridge audit — what the League pages actually call at runtime

Audit of OP.GG for Desktop **3.4.4** renderer (`D:/Projects/opgg-asar/assets/react`) driven in
headless Chrome against a local mirror of the bridge, compared with the Rust bridge in
`rust/src-tauri/src/main.rs` (`opgg_invoke` / `opgg_send`), `champion.rs`, and the client-side
bridge `rust/src/renderer-shim.js` (which answers a number of channels locally and never reaches Rust).

- Audit copy of the test bridge, on its own port/profile: `D:/Projects/audit-opgg/opgg-ui-server-audit.mjs` (port **5179**), `opgg-ui-shim-audit.js`
- Runtime log: `D:/Projects/audit-server.log`
- Raw captures: `D:/Projects/audit-opgg/capture-routes.json`, `capture-routes2.json`, `capture-routes3.json`, screenshots `shot-*.png` / `r2-*.png` / `r3-*.png` / `r4-*.png`
- Static channel inventory from all shipped bundles: `D:/Projects/audit-opgg/channels-static.json`, routes: `routes-static.json`

No LoL client was running during the audit, so live-only channels (friends, end-of-game, spectate,
remote draft) could not be exercised; they are marked **not exercised** and were assessed from the
shipped bundle + the real Electron main process (`assets/main/main.js`).

---

## 1. How the app actually routes and boots

- Router is **hash-based**: `#/OP.GG/lol/home`. `history.pushState` does nothing; `location.hash = ...` is the working navigation.
- Boot lands on `#/OP.GG/main/home` (multi-game launcher). The League onboarding tile is an `<a href="#/OP.GG/lol/home">League of Legends / OP.GG Service</a>`. Clicking it navigates to the League shell — **no `launcher-run`, no store write** was triggered by that click (only the normal `launcher-list`/`launcher-playing` polling).
- `rust/src/renderer-shim.js` already force-redirects `/main/home` → `/lol/home` after 1.4 s, so the multi-game launcher never shows in the Rust build.

## 2. Per-page result (League routes)

| Route | Renders | Bridge calls it makes |
|---|---|---|
| `#/OP.GG/lol/home` | ✅ full | boot set only (see §3) |
| `#/OP.GG/lol/champions` | ✅ tier list with live data | none beyond boot (direct `lol-api-champion` HTTP) |
| `#/OP.GG/lol/champions/ahri` | ✅ with real build (see §5) | `get-champion-data`, `get-perk-page`, `send(update-perk-page)` |
| `#/OP.GG/lol/champions/103` | ❌ error boundary | — (route takes a champion **name**, not id; see §6) |
| `#/OP.GG/lol/combos` | ⬛ blank | none — route does not exist in 3.4.4 (only `/lol/media/combos`) |
| `#/OP.GG/lol/aram-mayhem` | ✅ | none beyond boot (direct HTTP) |
| `#/OP.GG/lol/modes/aram` | ✅ (redirects to `/modes/aram/498`) | none beyond boot |
| `#/OP.GG/lol/modes/classic/103` | ✅ full champion page | `get-champion-data`, `get-perk-page` (cached after first champion) |
| `#/OP.GG/lol/buff-nerf` | ✅ | none beyond boot |
| `#/OP.GG/lol/live/multisearch` | ✅ empty state | none beyond boot |
| `#/OP.GG/lol/stats` | ✅ "Please launch League of Legends first" gate | none beyond boot |
| `#/OP.GG/lol/quickplay` | ✅ | none beyond boot |
| `#/OP.GG/lol/collections` | ✅ (gate) | `call-lcu` ×2 |
| `#/OP.GG/lol/champion-expertise` | ✅ | none beyond boot |
| `#/OP.GG/lol/live-op-champions` | ✅ | none beyond boot |

**Main pages render without a fatal error**, given the bridge answers `get-champion-data` /
`get-perk-page`. The two failures are route-usage issues, not bridge issues (§6).

## 3. Channels actually called (runtime, League pages)

Legend for **Rust status**: *implemented* = real arm in `opgg_invoke`/`opgg_send`; *stub* = answered by
`renderer-shim.js` with canned data (Rust never sees it); *missing* = falls through
`_ => Ok(Value::Null)` / no `opgg_send` arm.

### invoke

| channel | pages seen | payload observed | Rust status | priority | notes |
|---|---|---|---|---|---|
| `get-champion-data` | `/lol/champions/:name`, `/lol/modes/:mode/:id` | `["",103,430,false,"GLOBAL","emerald_plus",-1,"",""]` (single array arg) | implemented (`champion.rs`) | **P0** | Renderer hard-fails to its 503 screen unless `res.data.summary` is non-null (ChampionsV3). Return shape `{queueId,lane,data,tips,liveOP,summary}` is correct. |
| `get-perk-page` | same pages, fires right after champion data | `{page:0,lane:"mid"}` | implemented | **P0** | Must return a rune page object; renderer shows "No recommended runes" when null. Verified end-to-end: shape `{id,name,primaryStyleId,subStyleId,selectedPerkIds[]}` renders. `lane` arg is ignored by Rust (build index is global, not per-lane) — P2. |
| `call-lcu` | `/lol/collections` | `{method:"GET",url:"/lol-game-data/assets/v1/skins.json"}`, `{..."/lol-inventory/v1/inventory?inventoryTypes=[\"CHAMPION_SKIN\"]"}` | implemented | **P0** | Works; needs the client running for real data. |
| `current-summoner` | boot | — | implemented | **P0** | — |
| `is-lol-running` | boot / live gate | — | implemented | **P0** | Drives the "/stats" gate. |
| `geo-info` | boot | — | stub (shim → `"US"`) | P2 | Real handler reads geo from main; `get-region-league` (Rust) covers the other path. |
| `launcher-playing` | boot + ~every 2 s (34 calls / 90 s) | — | stub (shim → `{}`) | P2 | Polled constantly; Rust returns null if ever reached. Real shape `{status, launcherPlaying, processNames}`. |
| `launcher-list` | boot | — | stub | P3 | Launcher-only. |
| `chatbot-status` | boot | — | stub (`{enabled:false,status:"idle"}`) | P3 | — |
| `initial-game-detection` | boot | — | stub (null) | P2 | Real informs live-game detection. |
| `lol:remote-draft:route-active` | **every route** | `false` | stub (false) | P1 | Real toggles the local remote-draft HTTP bridge used by the overlay; a static `false` disables that feature. |
| `setHeight` | boot | `981` | implemented | P2 | — |

### send

| channel | pages seen | Rust status | priority | notes |
|---|---|---|---|---|
| `i18n-changed` | all | implemented | P0 | — |
| `app-log:write` | all | implemented | P2 | — |
| `app-mounted` | boot | **missing** (silently dropped) | P3 | Harmless; real main uses it for first-paint telemetry. |
| `default-window` | boot | implemented | P2 | — |
| `update-perk-page` | `/lol/champions/:name` (and mode pages) | **missing** — Rust only has `game:update-perk-page` / `game:update-perk-pages` | **P0** | Payload `{lane, page, clicked, resumeAuto}`. This is the *auto-apply* path fired whenever the selected rune build changes. With the channel name mismatch the rune page is never pushed to the client — silent feature loss, no error. |
| `set-perk-page` | rune click | implemented | P1 | Works for explicit clicks. |
| `lol-champion-refresh` | live champion | implemented (no-op) | P2 | Real re-fetches ingame data. |

### sendSync

| channel | pages seen | Rust status | priority | notes |
|---|---|---|---|---|
| `geo` | all (every status tick) | implemented in shim (`JSON.stringify(boot.geo)`) | P0 | — |
| `locale` | all | implemented in shim | P1 | — |
| `opgg-summoner` | all | implemented in shim | P1 | — |

### status keys read (`app.statusGet`)

| key | pages | Rust `status_map` | priority | notes |
|---|---|---|---|---|
| `lol:game.phase` | live, buff-nerf, modes, TFT logic | **absent** (Rust publishes `lol:config.phase` instead) | **P1** | The shipped `LoL.*.bundle.js` gates TFT item-select and live sections on `lol:game.phase`; every read returns `undefined`. |
| `games.status` | after first LoL route | absent | P2 | Launcher/detection status object. |
| `ga.deviceIdReason` | boot, all | absent | P3 | Analytics only. |
| `app.remoteDraftStage` | boot | present | — | — |
| `lol:config.region.webRegion` | boot | present | — | — |

> `statusGet` in Rust only checks a flat map. Add `lol:game.phase` (same value as `phase`), and consider
> aliasing every flat key into the nested object shape the real preload also answers
> (e.g. `lol:config.region.region`, which the real app sets).

## 4. Channel inventory the LoL bundles reference (static scan)

These appear in the League-facing bundles but were **not exercised** (need a running client / the
specific page). Status vs Rust is given for planning:

| channel | bundle | Rust | priority |
|---|---|---|---|
| `lol-friends`, `lol-add-friend`, `lol-invite-player` | Duo | missing | P1 (My Page / Duo) |
| `mypage-career` | main.js handle, MyPage | missing | P1 |
| `update-champion-lane` | LiveChampion3 (send) | missing | P1 — lane switch on champion page sends this; real main re-fetches `getChampionData`. Without it, changing lane does nothing. |
| `lol:remote-draft:set-enabled` | SideV2Game | missing | P1 (overlay/remote draft) |
| `remove-item-set` | DesktopApp | missing | P2 (item set cleanup) |
| `lol-collections` | main.js handle | missing | P2 |
| `jade-apply-mastery` | LiveChampion3 | missing | P2 (JADE mode) |
| `setRuneFromDeeplink` | DeferredAppUi | missing | P2 (`opgg://runes` deep link) |
| `online-status` | LoL, DesktopApp (send) | missing | P2 |
| `aram-bench-clicked` | LiveChampion3 | missing | P3 (analytics ping) |
| `save-image`, `start-download`, `start-extract`, `copy-folder`, `hw`, `app-log:export`, `app-reset:run` | launcher/settings bundles | missing | P2/P3 |
| `valorant-*`, `tft-*`, `stratum:*`, `recorder:*`, `pal*`, `rso-*` | other games/overlay | mostly stub/missing | out of scope for League parity |

## 5. Champion detail: exact contract that Rust must satisfy

Runtime payload (one array arg — `ChampionQuery::from_args` already flattens it correctly):

```json
["", 103, 430, false, "GLOBAL", "emerald_plus", -1, "", ""]
```

- `queue 430` → the real main maps it to API mode **`ranked`** (only 4300/4310/JADE map to `classic`). Rust's `mode_for` does the same. ✔
- Real URL for that payload: `https://lol-api-champion.op.gg/api/GLOBAL/champions/ranked/103/mid?tier=emerald_plus&target_champion=&version=&role=&is_more=true`
  — **`target_champion` must be empty, not `-1`** (with `-1` the endpoint 404s). Rust already emits an empty string when `target < 0`. ✔
- Response envelope: `{queueId, lane, data, tips, liveOP, summary}` where `data` is the inner API payload (has `data.summary`, `rune_pages[].builds[]`, `summoner_spells`, items…). Rust returns exactly that. ✔
- `rune_pages` is populated only in **ranked** mode (5 pages for Ahri); `classic` returns `classic_runes` and an empty `rune_pages`. So a build list on the champion page depends on keeping 430 → ranked.
- Verified: with `get-champion-data` + `get-perk-page` returning real data, `/lol/champions/ahri` renders the full page (win rates, item builds, runes; screenshot `r4-champion-ahri.png`).
- `tips`: real host is `https://desktop-app-data.op.gg/tips/en/tips_103.json` (same as Rust) but it currently answers **403** from this network, so tips stay null in both implementations.
- `liveOP`: real main additionally fetches `https://desktop-app-data.op.gg/analytics/KR/champion_stats.json` (200 OK, 232 KB) for `liveOP`. Rust hard-codes `null` — acceptable stub, P2.

## 6. Crashes / errors

- **No window errors and no unhandled rejections attributable to the bridge.** The only recurring rejection is
  `AxiosError 400 https://desktop-api.op.gg/event/referral/execute` (telemetry). `renderer-shim.js` blocks
  GTM/GA/Zendesk etc. but **not** `desktop-api.op.gg/event/*` — add it to the blocklist (P2, cosmetic noise only).
- `#/OP.GG/lol/champions/103` → **error boundary** ("Looks like there's been an error!"). Cause: the route
  segment is a champion *name*; `103` is unknown, not a bridge failure. Use `#/OP.GG/lol/champions/ahri`.
- `#/OP.GG/lol/combos` → **blank page**. `/lol/combos` is not a route in 3.4.4 (the string only exists inside
  the MediaContent bundle as `/lol/media/combos`). `docs/rust-parity.md` lists it — that checklist entry is wrong.
- One 404 asset: `favicon.ico` (harmless). One 403 asset: `…/launcher/games/AI_CHATBOT.jpg` (missing in 3.4.4, cosmetic).
- React logs `{} ` and `이미지 로딩 중 오류 발생` once per boot — pre-existing in the bundle, appears in the real app too.

## 7. Top 10 gaps to close, in order

1. **`send:update-perk-page`** — Rust listens on `game:update-perk-page`; the renderer sends the bare channel. Runes are never auto-applied when the recommended build changes. (P0, one-line arm alias.)
2. **`statusGet("lol:game.phase")`** — publish it (mirror of `phase`). Every live/TFT gate reads it. (P1.)
3. **`invoke:update-champion-lane`** — lane change on the champion page is silently ignored without it; real main re-runs `getChampionData`. (P1.)
4. **`lol:remote-draft:route-active`** — currently a static `false` in the shim; overlay/remote-draft stays permanently off. (P1 if overlay parity is in scope.)
5. **`mypage-career` + `lol-friends` / `lol-add-friend` / `lol-invite-player`** — My Page and Duo are entirely dead without them. (P1.)
6. **`get-perk-page` per-lane cache** — Rust indexes one flat build list and ignores the `lane` arg; a lane switch or a race with `get-champion-data` returns the wrong page or null ("No recommended runes"). (P2.)
7. **`liveOP`** — return `analytics/KR/champion_stats.json` data instead of `null` (endpoint is reachable). (P2.)
8. **Telemetry blocklist** — add `desktop-api.op.gg/event/*` so the referral 400 rejection disappears. (P2.)
9. **`online-status`**, **`games.status`**, **`remove-item-set`**, **`lol:remote-draft:set-enabled`**, **`lol-collections`** — remaining parity arms that currently fall through to `Ok(null)`. (P2.)
10. **`launcher-playing` / `launcher-list` / `geo-info` are shim stubs, not Rust** — fine for the LoL-only build, but they should be documented as intentional stubs, and `launcher-playing` should return `{}` (not `null`) if it ever reaches Rust, because it is polled every ~2 s. (P2.)

### Fix-ups that are *not* gaps (verified correct)

- `get-champion-data` payload parsing, queue→mode mapping, `target_champion` empty-string rule, and the response envelope all match the shipped main process.
- `get-perk-page` response shape renders the rune panel correctly once data exists.
- `call-lcu` covers the two LCU paths `/lol/collections` uses.
- `sendSync` (`geo`, `locale`, `opgg-summoner`) and the `update-spell-set`/`spell`/`set-perk-page` arms line up with what the renderer emits.
