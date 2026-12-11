# Performance measurements — 2026-12-08

Machine: Windows 11, 4 logical cores, 1366x768, DPI 96, 1280x720 window.
Method: PowerShell process-tree walk from the app PID (children included),
WorkingSet64 summed, PrivateMemorySize64 summed, CPU sampled over 10 s and
normalised to 4 cores. The Electron sample is the official OP.GG 3.4.4 at its
loading/error screen because its remote renderer could not mount on this
network; it is an Electron floor, not a full-UI number.

| App / state | Processes | Working set | Private commit | Idle CPU |
| --- | ---: | ---: | ---: | ---: |
| Rust, home, fresh focused | 8 | 554.8 MB | 333.2 MB | 0.16 % |
| Rust, champions, fresh focused | 8 | 606.9 MB | 390.9 MB | 0.47 % |
| Rust, after idle trim | 8 | 283.7-338.9 MB | 300-390 MB | 0.12 % |
| Rust, headless/idle (hidden) | 7 | 302.5 MB | - | - |
| Rust, release headless after route sweep | 8 | 430.2 MB | 462.7 MB | 0.04 % |
| Rust, release headless final smoke | 7 | 294.2 MB | - | - |
| Rust, final release + mock LCU (overlay off) | 7 | 113.7 MB | 302.5 MB | 0.12 % |
| Rust 2.1.0, headless + overlay HUD mock (cards) | 8 | 266.0 MB | - | - |
| Rust 2.2.1, OCR HUD + auto-hide (English, BitBlt) | 8 | 145.6 MB | - | - |
| Rust 2.2.1, OCR HUD + auto-hide (French, BitBlt) | 8 | 263.7 MB | - | - |
| Rust 2.2.1, OCR HUD + auto-hide (English, forced WGC) | 8 | 155.6 MB | - | - |
| Rust 2.2.1 installed, French OCR smoke | 8 | 241.8 MB | - | - |
| Rust 2.2.1, real frame + forced WGC watcher | 8 | 233.5 MB | - | - |
| Rust 2.2.1 installed, real frame + WGC | 8 | 239.8 MB | - | - |
| Rust 2.2.2, real frame + WGC + item/skill feed | 8 | 280.6 MB | - | - |
| Rust 2.2.2 installed, same | 8 | 283.6 MB | - | - |
| Rust 2.3.0, real frame + WGC + diagnostics | 8 | 247.3 MB | - | - |
| Rust 2.3.0 installed, same | 8 | 266.1 MB | - | - |
| Rust 2.4.0, real frame + WGC + fixes | 8 | 271.3 MB | - | - |
| Rust 2.4.0 installed, same | 8 | 195.8 MB | - | - |
| Rust 2.4.1, scaled/ambiguity/capture guard | 8 | 228.1 MB | - | - |
| Rust 2.4.1 installed, same | 8 | 220.7 MB | - | - |
| Rust 2.4.2 lifecycle fixes | 8 | 193.3 MB | - | - |
| Rust 2.4.2 installed, same | 8 | 131.8 MB | - | - |
| Rust 2.4.3 live-game gating (real-frame smoke) | 8 | 256.6 MB | - | - |
| Rust 2.4.3 installed boot (Rust process only) | 1 | 12.2 MB | - | - |
| Rust 2.4.4 release real-frame smoke | 8 | 224.4 MB | - | - |
| Rust 2.4.4 installed, same | 8 | 236.1 MB | - | - |
| Electron minimal harness + same renderer | 4 | 424.8 MB | 421.6 MB | 0.59 % |
| Electron OP.GG, loading/error | 14 | 510.2 MB | 309.5 MB | 5.31 % |

Notes:
- Idle CPU before LCU throttling was ~4 % of 4 cores; process discovery is now
  every 5 s and polling every 3 s while League is closed.
- Single-process Chromium reached 468 MB but 1.37 % CPU and was rejected as an
  unsupported/risky mode.
- --disable-gpu (574 MB / 1.45 %), --in-process-gpu (594 MB / 3.24 %),
  --enable-low-end-device-mode (557 MB / 0.39 %) and WebView2 LOW memory target
  (592 MB / 5.51 %) were all rejected.
- The idle trim is EmptyWorkingSet + SetProcessWorkingSetSize(-1,-1) on the
  Rust and WebView2 process tree, triggered by the main window losing focus.
  Pages fault back in on demand.

Release build 2.4.1: 5 min 52 s, NSIS installer 11,928,742 bytes
(Open OP.GG_2.4.1_x64-setup.exe, SHA256 BE686BA6...7FAB46).

The manual update check was run against the published `v2.4.2` release:
`{"current":"2.4.2","latest":"v2.4.2","status":"idle"}`, so the endpoint and
version comparison work. The generated NSIS script includes `webview2.nsh`
(download bootstrapper), so the installer provisions WebView2 itself.

Release build 2.4.2: 8 min 38 s, NSIS installer 11,928,541 bytes
(Open OP.GG_2.4.2_x64-setup.exe, SHA256 97BEE2C1...9D30FD). The installed
real-frame run measured 131.8 MB after the idle trim.

Release build 2.4.3: 14 min 25 s (cold target + concurrent live test),
NSIS installer 11,930,593 bytes (Open OP.GG_2.4.3_x64-setup.exe, SHA256
2798C406...C9556AD). settings.json 80,527 bytes.

Release build 2.4.4: 2 min 28 s (warm target), NSIS installer 11,929,902
bytes (Open OP.GG_2.4.4_x64-setup.exe, SHA256 0DBDDFDE...C475CC).
settings.json 81,216 bytes. Focus lifecycle test passes; the HUD is hidden at
the OS level when the game is backgrounded.
Build artifacts were removed after installation (project 15.69 GB -> 132 MB);
the installer and portable exe remain in `release/` and on the Desktop.

Settings migration: `settings.json` was 5,374,685 bytes because dead
`fileCache.*` blobs were persisted (and injected into every window). The
renderer never read them back. 2.4.0 purges them on startup and ignores new
file-cache writes: the file is now 81,172 bytes, and the overlay bootstrap no
longer carries the 5 MB blob.

The 2.2.1 Mayhem smoke runs the OCR watcher against a mock LCU, renders the
three augment cards, then auto-hides the overlay: 145.6 MB / 8 processes in
English (BitBlt), 263.7 MB in French, 155.6 MB with forced WGC, and 241.8 MB
for the installed French build after the post-publish working-set trim. All
remain below the 510 MB Electron floor. The real-frame WGC watcher measured
233.5 MB (release) and 239.8 MB (installed) while rendering the three real
cards and the gold/benchmark/augment panels. With the item/skill feed (2.2.2)
the same real-frame WGC smoke measured 280.6 MB release / 283.6 MB installed,
with 3 item icons and a visible skill icon.

Electron same-renderer harness: Electron 33.2.1, BrowserWindow 1280x720
show:false, webSecurity:false, backgroundThrottling:false, loading the same
real OP.GG renderer from localhost:5178. Rust final smoke 294.2 MB is ~31 %
lower than that 424.8 MB Electron harness; CPU 0.04-0.16 % vs 0.59 %. The
official OP.GG app is heavier still (510 MB / 5.31 %) because of its extra
services and Overwolf/updater work.
