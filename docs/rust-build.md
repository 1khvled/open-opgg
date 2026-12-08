# Open OP.GG (Rust) — build, run, package

The Rust/Tauri 2 shell loads the renderer recovered from the locally installed
OP.GG 3.4.4 package. Nothing Electron ships; the renderer files are copied into
`rust/src-tauri/assets/renderer` (gitignored, personal use only).

Repo root: `D:\Projects\open-opgg`

---

## 1. One command

```powershell
powershell -ExecutionPolicy Bypass -File rust\tools\build.ps1
```

First run takes a while (extract the 210 MB asar, import ~400 renderer files,
cold Rust + LTO release build). Later runs are incremental.

Expected end of output:

```
Build output
  app exe    : D:\Projects\open-opgg\rust\src-tauri\target\release\open-opgg.exe (…)
  installer  : D:\Projects\open-opgg\rust\src-tauri\target\release\bundle\nsis\Open OP.GG_2.0.0_x64-setup.exe (…)
  silent install: "…\Open OP.GG_2.0.0_x64-setup.exe" /S
```

### What it does

| # | Step | Writes to |
|---|------|-----------|
| 1 | Finds `app.asar` (default `%LOCALAPPDATA%\Programs\OP.GG\resources\app.asar`) | — |
| 2 | Extracts it once with `npx -y @electron/asar@3.4.1` | `D:\Projects\opgg-asar` |
| 3 | `node tools/import-assets.mjs <extract-dir> <repo-dir>`, then `check-assets.mjs` | `rust/src-tauri/assets/renderer` |
| 4 | `npm install` when `rust\node_modules\@tauri-apps\cli` is missing | `rust/node_modules` |
| 5 | `npm run build` (= `tauri build`, NSIS target) | `rust/src-tauri/target/release` |

It never deletes anything outside those generated directories. If the extract
dir exists but is not an asar extraction, it stops instead of removing it.

### Switches

| Switch | Effect |
|--------|--------|
| `-SkipAssets` | Skip steps 2–3. Use when only Rust code changed (assets are already imported). |
| `-DebugBuild` | Build the debug profile (`tauri build --debug`). |
| `-AsarPath <path>` | `app.asar` file, or an OP.GG / `resources` folder. |
| `-ExtractDir <path>` | Scratch extraction dir (default `D:\Projects\opgg-asar`). |
| `-RepoDir <path>` | Repo root, if the script is copied elsewhere. |
| `-Reextract` | Force a fresh extraction (e.g. OP.GG updated). |
| `-AllowMissingWebView2` | Build even if the WebView2 runtime is not detected. |

## 2. Prerequisites

| Requirement | Check | Notes |
|-------------|-------|-------|
| Rust stable (1.77+) | `cargo -V` | https://rustup.rs |
| Node 18+ | `node -v` | needed for `npx @electron/asar` and the Tauri CLI |
| WebView2 runtime | — | ships with Windows 10/11 + Edge; else install the Evergreen runtime |
| OP.GG for Desktop installed | — | source of the renderer assets |

`build.ps1` checks all four up front and fails with an actionable message
instead of halfway through a build.

## 3. Manual equivalent

```powershell
npx -y @electron/asar@3.4.1 extract "$env:LOCALAPPDATA\Programs\OP.GG\resources\app.asar" D:\Projects\opgg-asar
cd D:\Projects\open-opgg
node rust\tools\import-assets.mjs D:\Projects\opgg-asar D:\Projects\open-opgg
node rust\tools\check-assets.mjs
cd rust
npm install
npm run build
```

`check-assets.mjs` prints a pass/fail table. It requires `index.html`,
`shim.js`, `app.94a444a1.js`, `overlay/index.html`, `i18n/v3/en/app.json`, the
shim wiring in both HTML entries, and at least 100 `*.bundle.js` chunks. Exits
1 on anything missing.

## 4. Run

```powershell
cd rust
npm run dev            # tauri dev, hot Rust rebuild
```

Built binary (no npm needed):

```
D:\Projects\open-opgg\rust\src-tauri\target\release\open-opgg.exe
D:\Projects\open-opgg\rust\src-tauri\target\debug\open-opgg.exe
```

Closing the window hides to the tray; quit from the tray menu.

## 5. Smoke test

```powershell
powershell -ExecutionPolicy Bypass -File rust\tools\smoke-test.ps1                    # debug exe
powershell -ExecutionPolicy Bypass -File rust\tools\smoke-test.ps1 -Configuration release
```

It:

1. refuses to run if another process already owns a window titled `OP.GG`
   (the capture helper finds windows by title, so it would grab the wrong app);
   override with `-Force`;
2. starts `target\<config>\open-opgg.exe` and waits up to 20 s
   (`-TimeoutSeconds`) for a visible window titled `OP.GG` belonging to that PID;
3. waits 1.5 s for the renderer to paint, screenshots it to
   `D:\Projects\open-opgg\docs\verify\rust-smoke.png` (`-OutFile` overrides);
4. verifies the process is still alive;
5. tails `%APPDATA%\open-opgg\logs\renderer.log`;
6. stops **only the PID it started** — never by image name — and reports a
   non-zero exit code on any failure.

Useful switches: `-SkipCapture`, `-KeepRunning`, `-ExePath <exe>`.

> `capture-window.ps1` calls `FindWindow($null, "OP.GG")`. Windows PowerShell
> 5.1 marshals `$null` as an empty string, so it searches for class `""` and
> finds nothing. The smoke test tries it first and falls back to a
> PID-targeted `PrintWindow` capture, which is also immune to the
> wrong-window problem. Fixing the helper is a one-line change
> (`$null` -> `[NullString]::Value`) but it is left as-is on purpose.

## 6. Installer

Exact output path, per-user NSIS:

```
D:\Projects\open-opgg\rust\src-tauri\target\release\bundle\nsis\Open OP.GG_2.0.0_x64-setup.exe
```

The file name follows `productName` + `version` + arch from
`rust/src-tauri/tauri.conf.json`, so it becomes e.g.
`Open OP.GG_2.1.0_x64-setup.exe` after a version bump. `build.ps1` always
prints the real path; the folder is the stable part.

```powershell
& "D:\Projects\open-opgg\rust\src-tauri\target\release\bundle\nsis\Open OP.GG_2.0.0_x64-setup.exe"
# unattended
& "D:\Projects\open-opgg\rust\src-tauri\target\release\bundle\nsis\Open OP.GG_2.0.0_x64-setup.exe" /S
```

`installMode` is `currentUser`, so it installs under
`%LOCALAPPDATA%\Open OP.GG` without elevation, and uninstalls from
"Apps & features". Installing over a previous build replaces the binaries;
settings live in `%APPDATA%\open-opgg` and are kept.

## 7. Rebuilding

| What changed | Command |
|--------------|---------|
| Rust in `src-tauri/src/*.rs` | `rust\tools\build.ps1 -SkipAssets` |
| `tauri.conf.json`, icons, Cargo deps | `rust\tools\build.ps1 -SkipAssets` |
| `rust/src/renderer-shim.js` | `rust\tools\build.ps1` (import copies the shim) |
| `import-assets.mjs`, OP.GG updated | `rust\tools\build.ps1 -Reextract` |
| Iterating locally | `cd rust; npm run dev` |

`import-assets.mjs` wipes and rebuilds `assets/renderer`, so anything that
depends on the shim being copied in (the two HTML entries) is rebuilt by the
default build. `-SkipAssets` skips that and is unsafe after shim changes.

## 8. When it fails

| Symptom | Cause / fix |
|---------|-------------|
| `Blocking waiting for file lock on build directory` | another `cargo`/`tauri` is running. Close it (or wait), then retry. |
| `WebView2 runtime not detected` | install the Evergreen runtime, or `-AllowMissingWebView2` to build anyway. |
| `Missing … app.asar` | OP.GG not installed, or pass `-AsarPath`. |
| `Extract dir already exists and does not look like an asar extraction` | `-ExtractDir` points at real data. Pick an empty path, do not delete. |
| `assets\react\index.html is missing` after extraction | OP.GG layout changed; update `import-assets.mjs` / the extract step. |
| `check-assets.mjs` reports FAIL | renderer import incomplete; re-run without `-SkipAssets`. |
| `no NSIS installer under …` | `bundle.targets` must include `nsis`; read the bundling error above it. |
| Smoke test: `no window titled 'OP.GG'` | app crashed during startup (WebView2 / missing assets). Run the exe directly to see the console. |
| Smoke test: `process exited during startup` | same; check `-Configuration` matches the profile you built. |
| Screenshot is black / very small | `PrintWindow` cannot always read GPU-composited WebView2. The window is brought to front first; retry, or capture manually. |
| Smoke test leaves no log | the renderer calls the bridge log lazily; empty log is not a failure. |