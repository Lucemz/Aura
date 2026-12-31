<div align="center">
  <img src="build/icon.png" alt="Aura Logo" width="128" height="128" />
  <h1>Aura</h1>
  <p><strong>Ultra-Lightweight Native macOS &amp; Windows Music Experience with Spatial Audio, Semantic AI Search &amp; Cross-Platform Library Importer</strong></p>

  <p>
    <img src="https://img.shields.io/badge/macOS-13.0%2B%20(Apple%20Silicon)-000000?style=flat-square&logo=apple&logoColor=white" alt="macOS" />
    <img src="https://img.shields.io/badge/Windows-10%2F11%20(x64%20WebView2)-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows" />
    <img src="https://img.shields.io/badge/Engine-WebKit%20%2F%20WebView2-006CFF?style=flat-square" alt="WebKit & WebView2" />
    <img src="https://img.shields.io/badge/Spatial%20Audio-Dynamic%20Head%20Tracking-8b5cf6?style=flat-square" alt="Spatial Audio" />
    <img src="https://img.shields.io/badge/License-MIT-blue?style=flat-square" alt="License" />
  </p>

  <br />
  <img src="docs/assets/aura-player-juno.png" alt="Aura macOS Player Interface" width="900" />
</div>

---

## Overview

**Aura** is an ultra-lightweight native desktop application built for **macOS** (**Swift + Safari `WKWebView`**, ~2.0 MB) and **Windows** (**Rust + Tauri v2 + Edge `WebView2`**), sharing a single **React + TypeScript** UI layer.

Unlike Electron wrappers that bundle an entire copy of Chromium and consume hundreds of megabytes of RAM, Aura uses each operating system's built-in web engine—unlocking **Apple Spatial Audio (*Spatialize Stereo* + Dynamic Head Tracking with AirPods Pro/Max)** on macOS and shared, low-RAM **Edge WebView2** playback on Windows 10/11 while keeping 100% original audio and video quality.

---

## Key Features

### 1. Native Apple Spatial Audio (`WKWebView` + `AVFoundation`)
- Full support for **Spatialize Stereo** (*Fixed* and *Head Tracked*) in macOS Control Center with AirPods Pro, AirPods Max, and AirPods (3rd/4th Gen).
- YouTube Music controls media preloading and playback quality.
- **Instant-Click WebKit View:** Uses `acceptsFirstMouse` so controls respond on the first click even when the window is inactive.

### 2. Multi-Model Semantic AI Music Search (`Aura AI`)
- Describe what you are doing, your mood, or your atmosphere (e.g., *"I'm coding late at night and need motivating music"*).
- Aura's AI engine recommends tracks that fit your prompt, resolves their YouTube Music IDs and artwork, and opens the selected track directly in the player.
- **Dynamic `/models` Discovery + Live Quota & Token Telemetry (7-Day Rolling Window):**
  - **Pollinations (Free Keyless Default)** — Works out-of-the-box with zero API key required and dynamically discovers available free models.
  - **Google Gemini (2.5 & 3.x)** (`AIza...`) — Dynamically lists your key's available Gemini models via `/models`.
  - **OpenAI** (`sk-...`) — Dynamic `/models` discovery across your account's OpenAI models.
  - **Groq** (`gsk_...`) — Dynamic `/models` discovery for ultra-fast Groq inference models.
  - **Anthropic Claude** (`sk-ant-...`) — Dynamic `/models` discovery for Claude models.
  - **OpenRouter** (`sk-or-...`) — Dynamic `/models` discovery plus live credit/usage balance tracking.
  - Built-in quota bar and token usage tracker in Settings (automatically pruned to a maximum 7-day rolling window so local storage stays tiny).

<div align="center">
  <img src="docs/assets/ai-search-preview.png" alt="Aura AI Search Modal" width="680" />
</div>

### 3. Spotify & Apple Music Library Importer
- **Spotify (OAuth 2.0 PKCE + GraphQL Pagination):** Connect your Spotify account to import all your **Liked Songs** (full pagination across 1,000+ tracks) and **User-Created / Saved Playlists** directly into your YouTube Music Likes or Playlists.
- **Apple Music (Native macOS `Music.app` Bridge):** Reads your local macOS `Music.app` library, Favorite Songs, and Playlists via batch JXA (`osascript`) with zero paid developer tokens required.
- **Public Playlist URL Parser:** Paste any public Spotify playlist link to preview and transfer tracks.

### 4. Real-Time Web Audio Equalizer & Aura Accent Colors
- **3-Band Web Audio Equalizer:** Switch in real time between *Original (Flat)*, *Bass Boost*, *Vocal Clarity*, and *Warm Studio*.
- **Aura Accent Colors:** Choose between *Aura Violet*, *Emerald*, *Cyan*, *Coral*, and *YT Red* for Aura's interface.
- **Multi-Language (`i18n`):** Defaults to **English (`en`)** and automatically adapts to your macOS system language (**English** / **Spanish**), with a manual language switcher in Settings.

---

## Architecture

React manages session state, imports and search results. The native hosts own window management, credential storage and platform access. Both use the same player scripts.

```text
Aura/
├── macos/
│   ├── Info.plist                              # Bundle metadata, Bluetooth & AppleEvents permissions
│   ├── build-safari-release.sh                 # Native arm64 compiler & DMG packager
│   └── Sources/
│       ├── App/
│       │   ├── main.swift                      # Native AppKit entry point
│       │   └── AppDelegate.swift               # App lifecycle & localized native menu bar
│       ├── Core/
│       │   ├── AppConfig.swift                 # Constants, paths & system locale detection
│       │   └── CryptoUtils.swift               # SHA-1 (SAPISIDHASH) & OAuth 2.0 PKCE S256
│       ├── WebEngine/
│       │   ├── AuraSchemeHandler.swift         # Zero-port custom scheme handler (aura://app)
│       │   └── YouTubeEnhancerScripts.swift    # Static Aura branding and JS bridge
│       ├── Services/
│       │   ├── GoogleAuthService.swift         # WebKit session state and explicit sign-out
│       │   ├── SpotifyService.swift            # Spotify OAuth 2.0 PKCE & Pathfinder GraphQL client
│       │   ├── AppleMusicService.swift         # Native macOS Music.app JXA batch reader
│       │   ├── YouTubeMusicService.swift       # InnerTube track matcher and direct playback navigation
│       │   └── AISearchService.swift           # Semantic AI curator (Keyless default + multi-provider APIs)
│       └── UI/
│           └── MainWindowController.swift      # Dual WKWebView compositor & Mini-Player
├── shared/                                    # Player session checks and write operations
├── tests/                                     # Offline JS, React and macOS checks
├── src/
│   ├── core/session/                           # Account state and lifecycle events
│   ├── features/                               # Import queue and progressive AI matches
│   ├── i18n/
│   │   └── index.tsx                           # System-aware i18n provider (EN default / ES auto)
│   ├── components/
│   │   ├── TopBar/
│   │   │   ├── TopNavigationBar.tsx            # Window-draggable navigation bar
│   │   │   └── SettingsPopover.tsx             # Theme, EQ, multi-provider AI telemetry, language & importer
│   │   ├── AISearch/
│   │   │   ├── AISearchIcon.tsx                # Custom AI magnifying glass vector SVG
│   │   │   └── AISearchModal.tsx               # Native YouTube Music-styled AI search modal
│   │   └── Importer/
│   │       ├── MusicImporterModal.tsx          # Multi-source importer orchestrator
│   │       ├── SpotifyLibraryView.tsx          # Spotify Liked Songs & Playlists view
│   │       ├── AppleMusicLibraryView.tsx       # macOS Music.app library & Playlists view
│   │       ├── SpotifyUrlImporterView.tsx      # Public playlist link extractor
│   │       └── TransferProgressView.tsx        # Real-time track matching & transfer log
│   ├── services/
│   │   └── ytmBridgeService.ts                 # Typed player actions
│   ├── types/
│   │   └── index.ts                            # TypeScript domain contracts
│   ├── App.tsx                                 # Root application state & platform bridge coordination
│   └── main.tsx                                # React root with I18nProvider
├── windows/
│   └── src-tauri/                            # Native Windows Tauri v2 (Rust + Edge WebView2)
│       ├── Cargo.toml                          # LTO / size-optimized Rust crate configuration
│       ├── tauri.conf.json                     # NSIS (.exe) & MSI bundle config
│       ├── capabilities/                       # Per-webview ACL (ui local vs ytm remote)
│       └── src/
│           ├── core/                           # AppData paths, Spotify constants, PKCE/SHA-1 crypto
│           ├── web_engine/                     # YTM enhancer & window.auraAPI Tauri IPC bridge
│           ├── services/                       # WebView2 session, Spotify PKCE, InnerTube, AI search
│           └── ui/                             # Dual child WebView2 compositor & Mini-Player
└── build/
    ├── icon.icns                               # macOS AppBundle icon
    └── icon.png                                # High-resolution Aura emblem
```

---

## Getting Started

### macOS (Apple Silicon `arm64`)
- **macOS 13.0+**
- **Node.js 18+** & **Xcode Command Line Tools (`swiftc`)**

```bash
# 1. Install frontend dependencies
npm install

# 2. Compile React bundle + Native Swift binary & package DMG
npm run dist:safari

# 3. Install to /Applications and launch
cp -R release/Aura.app /Applications/Aura.app
open -a /Applications/Aura.app
```

The installer image is generated at:
- `release/Aura-Safari-arm64.dmg` (~2.0 MB)
- `release/Aura.app` (~2.0 MB)

### Windows 10 / 11 (`x64`)
- **Windows 10 / 11** with Microsoft Edge WebView2 Runtime (preinstalled on Windows 11, auto-bootstrapped otherwise)
- **Node.js 18+**, **Rust (`cargo`)**, and **MSVC Build Tools**

```powershell
# 1. Install frontend dependencies
npm install

# 2. Run Rust unit tests
npm run test:windows

# 3. Compile React bundle + Tauri v2 installers (.exe + .msi)
npm run dist:windows
```

The Windows installers are generated under `windows/src-tauri/target/release/bundle/`:
- `nsis/Aura_<version>_x64-setup.exe`
- `msi/Aura_<version>_x64_en-US.msi`

---

## Privacy & Local Storage

### YouTube Music sign-in

Aura uses the player's existing WebView2 profile on Windows and the persistent WebKit store on macOS. It no longer reads or restores exported Chrome cookies. You may need to sign in once after upgrading. If [Google declines sign-in in an embedded browser](https://support.google.com/accounts/answer/7675428), **Open in browser** opens a separate YouTube Music session. That session cannot enable the built-in importer, equalizer or mini-player.

Signing out explicitly clears player cookies and attempts to remove the legacy `google-cookies.json` and `chrome-auth-profile` from Aura's support directory. Until then those legacy files may contain sensitive information. Never share your profile folder. Use the existing installation and avoid clearing data when diagnosing a lost session.

### Other local data

Aura migrates Spotify tokens and AI keys on access. Windows protects the token and settings files with user-scoped DPAPI in `%APPDATA%\Aura`. macOS uses Keychain for secrets and keeps preferences and usage history in `~/Library/Application Support/Aura/`. Older versions may need credentials re-entered after migration.

### Windows sign-in recovery

If Google reports a cookie mismatch, click **Reset cookies** in Aura's title bar to clear Google and YouTube sign-in cookies in the player and retry. This keeps your settings, local storage and external browser profile intact. On older installations, signing in while disconnected also removes paired host-only cookie copies left by Aura 2.2.2. Aura checks only for the presence of the old export file and never loads its contents.

### Windows session diagnostics

Fully quit Aura. From PowerShell in the folder containing the new Windows executable, run

```powershell
$env:AURA_SESSION_DIAGNOSTICS = '1'
Start-Process .\Aura.exe
Remove-Item Env:AURA_SESSION_DIAGNOSTICS
```

Check `%APPDATA%\Aura\session.log` after the problem occurs. Each diagnostic launch replaces that file and records up to 1,024 events, including elapsed time, versions, navigation, focus and session states. Only share this log after reviewing it. Normal launches leave diagnostics disabled.

1. Check the existing login, theme and language on startup and after relaunch. On a clean installation, also test signing in.
2. With Aura open, disconnect and restore the network, then sleep and resume Windows. Compare the player with the account indicator after each transition. Record which one asked for access and the approximate time.
3. Move and resize the window across different display scales, maximize and toggle the mini-player. Check the top bar and modal alignment.
4. Test explicit sign-out and sign-in last, using a test account. Confirm that relaunching after sign-out does not restore the previous account.

### Offline checks

Run `npm test` with Node 22.12+ and `npm run test:windows` for Rust tests. On a Windows desktop with WebView2, run `npm run test:windows -- --lib webview2_session_and_overlay -- --ignored` to test two offline windows with disposable profiles and simulated account states. On macOS, run `bash tests/macos.sh` after building the frontend, or pass the path to a debug build's assets directory. It checks a 1 MiB synthetic script response, simulated session transitions and virtual scrolling in a nonpersistent WebKit view.

The importer confirms up to 50 playlist items per write. Cancellation waits for the current write to settle. Reopen the importer in the same app process to resume pending items. If a write has an unknown outcome, inspect the destination before importing again. The job is held in memory and is lost on app exit.

---

## Disclaimer

Aura is an independent open-source desktop application created for educational and personal use. It is not affiliated with, endorsed by, or sponsored by Google LLC, YouTube, Spotify AB, or Apple Inc. All trademarks and service marks belong to their respective owners.

---

## License

Released under the [MIT License](LICENSE).
