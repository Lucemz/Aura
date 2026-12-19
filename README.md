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
- **Apple Music (Native macOS `Music.app` Bridge):** Reads your local macOS `Music.app` library, Favorite Songs, and Playlists in `< 0.1s` via batch JXA (`osascript`) with zero paid developer tokens required.
- **Public Playlist URL Parser:** Paste any public Spotify playlist link to preview and transfer tracks.

### 4. Real-Time Web Audio Equalizer & Aura Accent Colors
- **3-Band Web Audio Equalizer:** Switch in real time between *Original (Flat)*, *Bass Boost*, *Vocal Clarity*, and *Warm Studio*.
- **Aura Accent Colors:** Choose between *Aura Violet*, *Emerald*, *Cyan*, *Coral*, and *YT Red* for Aura's interface.
- **Multi-Language (`i18n`):** Defaults to **English (`en`)** and automatically adapts to your macOS system language (**English** / **Spanish**), with a manual language switcher in Settings.

---

## Architecture

Aura follows **Clean Architecture** and modular separation of concerns across both the native macOS Swift layer and the React/TypeScript UI layer:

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
│       │   ├── GoogleAuthService.swift         # Cookie store sync & SAPISIDHASH authentication
│       │   ├── SpotifyService.swift            # Spotify OAuth 2.0 PKCE & Pathfinder GraphQL client
│       │   ├── AppleMusicService.swift         # Native macOS Music.app JXA batch reader
│       │   ├── YouTubeMusicService.swift       # InnerTube track matcher and direct playback navigation
│       │   └── AISearchService.swift           # Semantic AI curator (Keyless default + multi-provider APIs)
│       └── UI/
│           └── MainWindowController.swift      # Dual WKWebView compositor & Mini-Player
├── src/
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
│   │   └── ytmBridgeService.ts                 # 3-band BiquadFilter EQ & InnerTube mutations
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
│           ├── services/                       # Google CDP Auth, Spotify PKCE, InnerTube, AI Search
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

All user credentials, session cookies, and API keys are stored **strictly on your local machine** inside:
- **macOS:** `~/Library/Application Support/Aura/`
- **Windows:** `%APPDATA%\Aura\`

```text
├── google-cookies.json       # Local YouTube Music session cookies
├── spotify-oauth-token.json  # Local Spotify OAuth PKCE token
└── aura-settings.json        # AI config, API key & 7-day rolling telemetry
```
None of these files are ever bundled into releases or committed to Git.

---

## Disclaimer

Aura is an independent open-source desktop application created for educational and personal use. It is not affiliated with, endorsed by, or sponsored by Google LLC, YouTube, Spotify AB, or Apple Inc. All trademarks and service marks belong to their respective owners.

---

## License

Released under the [MIT License](LICENSE).
