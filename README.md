> **Active app: `rust/`** — Tauri 2 + WebView2 + Rust, serving the official OP.GG 3.4.4 renderer.
> `rust/README.md` for the build, `docs/rust-overlay.md` for the official in-game HUD,
> `AGENTS.md` for the workspace rules. The Electron code at the repository root is the
> legacy implementation and is no longer the shipped app.

<div align="center">

# ⚡ Open OP.GG Desktop

### A High-Performance, Open-Source & Telemetry-Free Desktop Companion for League of Legends

[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB.svg?style=for-the-badge&logo=tauri&logoColor=white)](https://tauri.app/)
[![Electron](https://img.shields.io/badge/Electron-legacy-47848F.svg?style=for-the-badge&logo=electron&logoColor=white)](https://www.electronjs.org/)
[![Node.js](https://img.shields.io/badge/Node.js-%3E%3D18.0.0-339933.svg?style=for-the-badge&logo=node.js&logoColor=white)](https://nodejs.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg?style=for-the-badge)](LICENSE)
[![League of Legends](https://img.shields.io/badge/League_of_Legends-Live_Companion-C89B3C.svg?style=for-the-badge&logo=league-of-legends&logoColor=white)](https://www.leagueoflegends.com/)
[![Ads: 0%](https://img.shields.io/badge/Ads-0%25-brightgreen.svg?style=for-the-badge)](#)
[![Telemetry: 0%](https://img.shields.io/badge/Telemetry-0%25-brightgreen.svg?style=for-the-badge)](#)

<p align="center">
  <b>A pixel-perfect, clean-room reconstruction of OP.GG for Desktop.</b><br/>
  Engineered from measured evidence to deliver instant stats, automatic rune exports, live in-game HUD overlay, and LCU automations — completely free of ads, tracking, and bloatware.
</p>

</div>

---

## 📖 Overview

**Open OP.GG** is an independent, lightweight desktop companion for League of Legends. While the official desktop client is bundled with Overwolf dependencies, promotional ads, and intrusive telemetry (Google Analytics, Sentry, Rybbit, GTM), **Open OP.GG** delivers a 1:1 responsive interface focused exclusively on competitive gameplay.

Rebuilt from evidence recovered through clean-room reverse engineering, every design token, IPC contract, and API shape is faithfully matched to the original experience while cutting out more than 1.4 MB of non-League dead code.

---

## ⚡ Core Features

### 🎮 In-Game HUD & Overlay
* **Frameless & Transparent:** A separate always-on-top WebView2 layer that floats above the game client — no process injection, no DirectX hooking.
* **Live Match Insights:** Real-time champion cards, current rune trees, recommended build paths, and skill leveling orders.
* **Objective Timers & Bench Advisor:** Automatic jungle/dragon timers and optimal ARAM bench swap suggestions.

### 🔌 League Client (LCU) Native Automations
Direct local IPC connection to the League Client API (`127.0.0.1:<port>`) with zero ban risk (local client memory is untouched):
* **Auto-Accept Queue:** Automatically accepts matchmaking ready-checks.
* **One-Click / Auto Runes:** Automatically imports the highest win-rate rune page directly into your client upon locking your champion.
* **Auto Item Sets:** Pushes recommended starter, core, and situational builds directly into the in-game shop.
* **Auto Summoner Spells:** Sets optimal spell combinations based on role and matchup.

### 📊 Comprehensive Game Analytics
* **Champion Tier Lists:** 7-column sortable grid categorized by role, tier, region, queue, and patch.
* **Deep Matchup Analyzer:** 1v1 counter analysis, damage profile distributions, lane tips, and combo sequences.
* **Multi-Search:** Scan all 5 teammates simultaneously in champion select to detect autofills, win-streaks, and champion pools.
* **ARAM & Game Mode Analytics:** Dedicated ARAM tier tables, ARAM balance tags, and special mode guides (Arena, Nexus Blitz).
* **Leaderboards & Profiles:** Detailed summoner stats, KDA breakdown, most-played champions, and match history.

---

## 🛡️ Open OP.GG vs Official OP.GG Desktop

| Feature | Official OP.GG Desktop | Open OP.GG |
| :--- | :---: | :---: |
| **Advertisements** | ❌ Multiple banner & video iframes | ✅ **0% Ads** |
| **Telemetry & Tracking** | ❌ Google Analytics, GTM, Sentry, Rybbit | ✅ **0% Telemetry** |
| **Bloatware & Extra Games** | ❌ Bundled TFT, Valorant, Palworld (1.4MB+ dead code) | ✅ **100% Focused on League** |
| **Platform Architecture** | ❌ Heavy Overwolf / background wrappers | ✅ **Pure Standalone Electron** |
| **Client Resource Usage** | ⚠️ High RAM / background CPU usage | ✅ **Lightweight & Fast** |
| **Open Source** | ❌ Proprietary closed-source | ✅ **MIT Open Source** |

---

## 🏗️ Architecture

```
open-opgg/
├── main/                  # Electron Main Process (CommonJS)
│   ├── index.js           # App bootstrap, lifecycle & protocol handler
│   ├── windows.js         # Main window + frameless transparent overlay
│   ├── tray.js            # System tray integration
│   ├── settings-store.js  # Atomic local JSON settings storage
│   ├── ipc/               # Modular IPC channels (176 literal channels)
│   └── services/          # LCU client poller, WebSocket connector, and API clients
├── preload/               # Context bridge scripts & secure API exposure
├── shared/                # Shared utilities, constants, and IPC channel contracts
├── src/                   # High-fidelity renderer UI components
├── overlay/               # In-game HUD overlay application
├── tools/                 # Test suites, syntax validators & LCU probes
└── assets/                # App icons and visual assets
```

### 🔍 Clean-Room Measurements
Every component was built against verifiable evidence extracted from the shipped application bundle:
* **176 literal IPC channels** and 171 main handlers documented in `docs/rea/`.
* **5 contextBridge APIs** exposing 77 secure member functions.
* **4,094 exact UI localization strings** across 12 supported client languages.
* **108 application routes** catalogued and mirrored.

---

## 🚀 Getting Started

### Prerequisites
* [Node.js](https://nodejs.org/) (version 18.x or higher)
* [npm](https://www.npmjs.com/) or [pnpm](https://pnpm.io/)
* Windows 10/11 (with League of Legends installed for LCU automations)

### Installation

1. **Clone the repository:**
   ```bash
   git clone https://github.com/1khvled/open-opgg.git
   cd open-opgg
   ```

2. **Install dependencies:**
   ```bash
   npm install
   ```
   > *Note:* If running npm 11 and Electron's postinstall binary download is deferred, run:
   > ```bash
   > node node_modules/electron/install.js
   > ```

3. **Start the application in development mode:**
   ```bash
   npm start
   ```

---

## 📦 Building Standalone Executables

To package the application into a portable `.exe` or an installer for distribution:

```bash
# Build standalone Windows installer (NSIS)
npm run dist

# Build portable single-file executable (no installation required)
npm run dist:portable

# Build unpacked directory for rapid testing
npm run dist:dir
```

All compiled binaries will be output to the `dist/` folder:
* `OP.GG-Desktop-Setup-2.0.0.exe` (NSIS Installer)
* `OP.GG Desktop OpenSource 2.0.0.exe` (Standalone Portable Binary)

---

## 🧪 Testing & Verification

The repository includes a comprehensive verification suite to ensure code health, contract integrity, and zero undefined calls:

```bash
# Syntax and undefined-identifier check across all 146+ files
npm run check

# Execute contract tests for core modules
npm test

# Full automated page verification (asserts clean console and valid UI renders)
npm run verify
```

---

## ⚖️ Legal Disclaimer

This project is an independent open-source clean-room reconstruction developed for educational and research purposes. 
* This project is **not affiliated with, endorsed by, or connected to OP.GG or Riot Games**.
* League of Legends and Riot Games are trademarks or registered trademarks of Riot Games, Inc.
* All game assets, champion names, and icons are the property of Riot Games.

---

## 📄 License

Distributed under the **MIT License**. See [`LICENSE`](LICENSE) for more information.