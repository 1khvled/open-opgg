# AGENTS.md — Open OP.GG

This repository contains two apps:

- Root: the original Electron implementation (`src/`, `electron-builder`).
- `rust/`: the active rewrite. Tauri 2 + WebView2 + Rust backend, no Electron runtime.

Work on `rust/` unless the task is explicitly about the Electron app.

## Layout

    rust/
      src-tauri/src/
        main.rs        bootstrap, windows, tray, overlay, IPC dispatch
        store.rs       atomic JSON settings store (electron-store surface)
        lcu.rs         League Client discovery, lockfile auth, gameflow polling
        champion.rs    OP.GG champion-data aggregation + rune conversion
        auto.rs        auto runes / items / spells / accept
        member.rs      member.op.gg cookie jar + login window
        overlay.rs     overlay window geometry / click-through / docking
      src/renderer-shim.js   window.app / window.api / window.game bridge + CORS proxy
      src-tauri/assets/renderer/   official OP.GG 3.4.4 renderer (GITIGNORED)
      tools/                 build, import, smoke, CDP and capture scripts

## Build

Prerequisites: Rust stable, Node 18+, WebView2 (bundled with Windows 10/11), and a locally installed OP.GG for Desktop to supply renderer assets.

    cd rust
    node tools/import-assets.mjs <path-to-extracted-app.asar> D:\Projects\open-opgg
    npm install
    npm run dev
    npm run build        # NSIS installer under src-tauri/target/release/bundle/nsis/

`assets/renderer/` is proprietary OP.GG frontend code. Never commit it, never
bundle it into the repository, and never publish an installer that contains it
without checking with the owner. `tools/import-assets.mjs` recreates it locally.

## Verification

- `tools/smoke-test.ps1` — build + launch + route/hash checks.
- `tools/headless-smoke.ps1` — release smoke without opening a visible window.
- `tools/verify-routes.mjs` — walks the League routes and checks images/text.
- `tools/cdp-call.mjs`, `tools/cdp-eval.mjs`, `tools/cdp-overlay-eval.mjs` —
  drive the app over CDP (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`).
- `docs/rust-parity.md` — feature checklist and known gaps.
- `docs/rust-performance.md` — measured RAM/CPU.

Always close any window, tab or browser process you start. Never kill the
user's League client or their own app instance.

## Runtime rules

- LCU: read `C:\Riot Games\League of Legends\lockfile`, basic auth
  `riot:<token>` over `https://127.0.0.1:<port>`. Re-read it every session.
- Never inject into the League or game process. The overlay is a separate
  transparent, always-on-top, click-through WebView2 window.
- `desktop-api.op.gg` calls from the renderer must go through the Rust proxy
  (`http-proxy`) to avoid CORS. Keep telemetry/tracking blocked.
- Keep the Electron preload surface (`window.app`, `window.api`, `window.game`)
  compatible; the official renderer is unmodified.

## Known gaps (as of the Rust 2.4.0 build)

- Overlay window renders the official HUD (gold diff, augment catalog, bench,
  item/skill shells) and fits the game window. The three offered Mayhem cards
  are detected locally with Windows OCR (`mayhem.rs`) at levels 1/3, 7, 11, 15
  and while dead; no Overwolf GEP or game-process access. BitBlt is used first,
  with a Windows Graphics Capture fallback for exclusive-fullscreen frames and
  a middle-band crop for large card art. See `docs/rust-overlay.md`.
- `stats`, `collections` and `quickplay` need a signed-in member session.
- OCR accuracy/latency in a live match is still unmeasured. The watcher writes
  structured diagnostics to `%APPDATA%\open-opgg\logs\mayhem.jsonl`; read
  them from the first real game before making 1:1 claims.
- Live 5v5 observer panels are unverified; Practice Tool has no observer feed.
- Native DirectX overlay hooking is intentionally not implemented.

## Secrets

Do not commit tokens, cookies, lockfiles, member credentials, or personal
settings. `*.exe`, build output and `assets/renderer/` are ignored.
