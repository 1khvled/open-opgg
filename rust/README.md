# Open OP.GG — Rust desktop shell

This is the Rust rewrite of the Electron app. It replaces Electron's main
process, preload and native modules with a Tauri 2 / WebView2 core, while the
renderer is the real OP.GG desktop renderer recovered from the locally
installed OP.GG 3.4.4 package.

The result is the same UI and the same page routes, with no Electron runtime,
no ads and no telemetry.

## Layout

    rust/
      src-tauri/
        src/
          main.rs           app bootstrap, window, tray, overlay, bridge dispatch
          store.rs          atomic JSON settings store (electron-store surface)
          lcu.rs            League Client discovery + authenticated LCU client
          champion.rs       OP.GG champion-data aggregator and rune conversion
        src/renderer-shim.js  window.app / window.api / window.game bridge
        assets/renderer/   imported renderer (NOT committed, see below)
        tauri.conf.json
      tools/
        import-assets.mjs   extracts + decompresses the official renderer
        capture-window.ps1  screenshot helper for verification
      package.json          Tauri CLI only (no runtime Node dependency)

## Why the renderer is imported, not committed

The official renderer is proprietary OP.GG frontend code. It is copied from
the user's own installed OP.GG package into assets/renderer for local personal
use, and that directory is gitignored. The Rust source, bridge and build
scripts are the project's own MIT code.

## Build

Prerequisites: Rust stable, Node 18+, Microsoft Edge WebView2 (built into
Windows 10/11), and OP.GG for Desktop installed locally for the renderer
assets.

1. Extract the installed app.asar:

    npx -y @electron/asar extract "C:\Users\<you>\AppData\Local\Programs\OP.GG\resources\app.asar" D:\opgg-asar

2. Import and decompress the renderer:

    cd rust
    node tools/import-assets.mjs D:\opgg-asar D:\Projects\open-opgg

3. Install the build tool and run:

    npm install
    npm run dev

4. Package the installer:

    npm run build

The installer is written under rust/src-tauri/target/release/bundle/nsis/.

## Bridge

The renderer expects the Electron preload surface. src/renderer-shim.js
re-implements it on Tauri commands:

- window.app      status, store, file cache, i18n, member, update stubs
- window.api      invoke/send/sendSync/on, openExternal, platform
- window.game     connect/execute/checkInstalled + LoL helpers
- window.recorderApi and window.RevEngine  compatibility stubs

Synchronous reads (statusGet, storeGet, fileCacheGet, sendSync) are fed by
window.__OPGG_BOOTSTRAP__, injected by an initialization script before the
renderer bundle executes. Asynchronous calls cross the Rust boundary through
opgg_invoke and opgg_send.

## Implemented

- undecorated 1280x832 window, exact renderer, tray, single instance
- settings store, i18n catalogue loading, locale change persistence
- LCU process/lockfile discovery, authenticated requests, polling
- current summoner, gameflow, champion select, ready check
- auto-accept
- champion-data aggregation for ranked/classic/ARAM/URF/Arena
- rune page conversion + apply through the League client
- summoner spell apply
- overlay window (transparent, always-on-top, click-through by default)
- Ctrl+G / Ctrl+Shift+O overlay toggle, Shift+Tab click-through
- opgg:// deep links, tray menu, telemetry/ad request blocking

## Resource usage

Measured on Windows 11, 4 logical cores, 1366x768, 1280x720 window. The
official OP.GG Electron app was measured on the same machine at its loading /
error screen because its remote renderer failed to mount; treat 510 MB as an
Electron floor, not a full-UI number.

| App / state | Processes | Working set | Private commit | Idle CPU (4 cores) |
| --- | --- | --- | --- | --- |
| Rust, home, fresh focused | 8 | 555 MB | 333 MB | 0.16 % |
| Rust, champions, fresh focused | 8 | 607 MB | 391 MB | 0.47 % |
| Rust, after idle trim (focus lost) | 8 | 284-339 MB | 300-390 MB | 0.12 % |
| Rust, final release + mock LCU (overlay off) | 7 | 113.7 MB | 302.5 MB | 0.12 % |
| Electron minimal harness + same renderer | 4 | 425 MB | 422 MB | 0.59 % |
| Electron OP.GG, loading/error screen | 14 | 510 MB | 310 MB | 5.31 % |

The Rust process itself is about 43-46 MB working set; the rest is WebView2 /
Chromium. The trim is triggered when the main window loses focus: it calls
EmptyWorkingSet / SetProcessWorkingSetSize on the Rust + WebView2 process tree.
Pages fault back in on demand, so the first interaction after a long background
period can take a moment. The overlay is lazy: it is created on first toggle and
destroyed when hidden, which is why the idle tree is 8 processes, not 9.

Reductions measured against the baselines:

- idle CPU: 0.12-0.16 % vs 5.31 % official / 0.59 % minimal Electron harness
- background working set: 284-339 MB vs 425 MB same-renderer harness
  (~20-33 % less); final mock-LCU smoke settled at 113.7 MB after trim
- vs official OP.GG: 284-339 MB vs its 510 MB error-screen floor
- processes: 7-8 vs 14 official / 4 minimal harness

A fresh focused Rust load (555-607 MB) is not below the 425 MB minimal
Electron harness; the win is CPU, background memory and removing Node/Overwolf.
The official app is heavier still because of its extra services. Reproduce with rust/tools/measure-variant.ps1 and
rust/tools/trim-tree.ps1.

## Verification

- cargo build (debug) and cargo build --release both pass.
- rust/tools/check-assets.mjs: 9/9 checks, 231 bundle chunks.
- rust/tools/verify-routes.mjs drives the real app over CDP and writes
  docs/verify/rust-routes/<route>.png plus a body-text/route table.
- Set OPEN_OPGG_HEADLESS=1 to start the app without showing a window for
  automated CDP checks; the overlay is created hidden in that mode too.
- Titlebar drag: data-tauri-drag-region was verified by moving the window
  70 -> 170 px with a simulated drag.
- Release build: 2 min 13 s, installer
  rust/src-tauri/target/release/bundle/nsis/Open OP.GG_2.0.0_x64-setup.exe (11.8 MB, SHA256
  29E6425E47FAB7B0CFAA1183CD4821CD20AD78C1DFF5C80F9948BF29E123800C).
- Route sweep: 11 League routes, 0 broken images. Screenshots in
  docs/verify/rust-routes/. Home 996 chars, champions 3,711, Ahri 1,773,
  modes 5,125, ARAM Mayhem 1,671, buff/nerf 2,469, multisearch 1,381.
- Overlay: #/lol, root 5,734 chars, lazy create/destroy.
- Release headless: 294.2 MB working set, 7 processes in the final smoke;
  430.2 MB after a full route sweep. Hidden-idle: 302.5 MB.
  Idle CPU 0.04-0.16 %.
- Performance evidence: docs/rust-performance.md.
- Real-client verification: docs/rust-live-client-verification.md (current-summoner,
  call-lcu, practice game, real auto-runes/items/spells, overlay payload).
- Mock LCU verification: docs/rust-lcu-verification.md (repeatable without League).

## Remaining work

- live League-client test for auto-runes/spells/items and overlay HUD data
- member login end-to-end (module and login window are wired)
- recorder and screenshot features
- signed NSIS installer (unsigned installer builds today)
- portable build
- window-state restore and Electron-parity DPI/scale behaviour
