/// Static branding and tactile player enhancements injected into the YouTube Music webview.
pub const YOUTUBE_MUSIC_ENHANCER_JS: &str = r###"
(function() {
  if (window !== window.top || location.origin !== "https://music.youtube.com" || window.__auraWindowsEnhancer) return;
  window.__auraWindowsEnhancer = true;

  try {
    const auraLogoSvg = encodeURIComponent(`
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none">
        <defs>
          <linearGradient id="ring" x1="8" y1="12" x2="56" y2="54" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="#06b6d4"/>
            <stop offset="50%" stop-color="#8b5cf6"/>
            <stop offset="100%" stop-color="#f43f5e"/>
          </linearGradient>
        </defs>
        <circle cx="32" cy="34" r="22" stroke="url(#ring)" stroke-width="2.4" opacity="0.92"/>
        <rect x="17" y="28" width="3.2" height="12" rx="1.6" fill="#06b6d4"/>
        <rect x="22" y="23" width="3.2" height="22" rx="1.6" fill="#38bdf8"/>
        <rect x="27" y="18" width="3.2" height="32" rx="1.6" fill="#6366f1"/>
        <rect x="32" y="14" width="3.4" height="40" rx="1.7" fill="#a855f7"/>
        <rect x="37" y="19" width="3.2" height="30" rx="1.6" fill="#c084fc"/>
        <rect x="42" y="24" width="3.2" height="20" rx="1.6" fill="#f43f5e"/>
        <rect x="47" y="29" width="3.2" height="10" rx="1.6" fill="#fb7185"/>
        <path d="M32 3 L33.8 9.2 L40 11 L33.8 12.8 L32 19 L30.2 12.8 L24 11 L30.2 9.2 Z" fill="#ffffff"/>
      </svg>
    `.trim());

    const injectStyle = () => {
      if (document.getElementById('__aura-ytm-enhancer-style')) return;
      const target = document.head || document.documentElement;
      if (!target) return;

      const style = document.createElement('style');
      style.id = '__aura-ytm-enhancer-style';
      style.textContent = `
        ytmusic-player-bar .next-button,
        ytmusic-player-bar .previous-button,
        ytmusic-player-bar #play-pause-button {
          transition: transform 70ms cubic-bezier(0.2, 0, 0, 1), opacity 70ms ease !important;
          will-change: transform;
        }
        ytmusic-player-bar .next-button:active,
        ytmusic-player-bar .previous-button:active,
        ytmusic-player-bar #play-pause-button:active {
          transform: scale(0.86) !important;
          opacity: 0.85 !important;
        }

        ytmusic-nav-bar ytmusic-logo a.yt-simple-endpoint picture,
        ytmusic-nav-bar ytmusic-logo a.yt-simple-endpoint yt-icon,
        ytmusic-nav-bar ytmusic-logo a.yt-simple-endpoint svg,
        ytmusic-nav-bar ytmusic-logo a.yt-simple-endpoint img:not(.__aura-logo-img) {
          display: none !important;
        }

        ytmusic-nav-bar ytmusic-logo a.yt-simple-endpoint {
          display: inline-flex !important;
          align-items: center !important;
          gap: 8px !important;
          text-decoration: none !important;
        }

        ytmusic-nav-bar ytmusic-logo a.yt-simple-endpoint::before {
          content: '';
          display: inline-block;
          width: 30px;
          height: 30px;
          background-image: url("data:image/svg+xml;utf8,${auraLogoSvg}");
          background-size: contain;
          background-repeat: no-repeat;
          background-position: center;
          flex-shrink: 0;
        }

        ytmusic-nav-bar ytmusic-logo a.yt-simple-endpoint::after {
          content: 'Aura';
          font-family: 'Segoe UI Variable', 'Segoe UI', 'YouTube Sans', Roboto, sans-serif;
          font-size: 21px;
          font-weight: 700;
          letter-spacing: -0.4px;
          color: #ffffff;
        }
      `;
      target.appendChild(style);
    };

    if (document.head) {
      injectStyle();
    } else {
      document.addEventListener('DOMContentLoaded', injectStyle, { once: true });
    }
  } catch (e) {}
})();
"###;

/// Injected into the `ui` webview at document start to expose `window.auraAPI` over Tauri IPC.
pub const UI_BRIDGE_INJECTION_JS: &str = r###"
(function() {
  if (window !== window.top || window.__auraBridgeInstalled) return;
  window.__auraBridgeInstalled = true;

  const authListeners = new Set();

  window.__auraEmitAuthChanged = function() {
    authListeners.forEach((cb) => {
      try { cb(); } catch (e) {}
    });
  };

  function invoke(cmd, args = {}) {
    return window.__TAURI_INTERNALS__.invoke(cmd, args);
  }

  window.auraAPI = {
    platform: 'windows',
    isNativeDualWebView: true,
    capabilities: {
      appleMusicLocal: false,
      spatialAudio: false,
      windowControlsSide: 'right'
    },

    windowMinimize: () => {
      invoke('window_minimize').catch(() => {});
    },
    windowToggleMaximize: () => invoke('window_toggle_maximize'),
    windowClose: () => {
      invoke('window_close').catch(() => {});
    },

    setOverlayExpanded: (expanded) => {
      invoke('set_overlay_expanded', { expanded: Boolean(expanded) }).catch(() => {});
    },
    webviewGoBack: () => {
      invoke('webview_go_back').catch(() => {});
    },
    webviewGoForward: () => {
      invoke('webview_go_forward').catch(() => {});
    },
    webviewReload: () => {
      invoke('webview_reload').catch(() => {});
    },
    webviewLoadURL: (url) => {
      invoke('webview_load_url', { url }).catch(() => {});
    },
    playerAction: (action) => invoke('player_action', { action }),

    getYouTubeSession: () => invoke('get_youtube_session'),
    openMusicBrowser: () => invoke('open_music_browser'),
    getUserProfile: () => invoke('get_user_profile'),
      openGoogleLogin: (resetCookies = false) => invoke('open_google_login', { resetCookies }),
    logout: () => invoke('logout'),
    onAuthChanged: (cb) => {
      authListeners.add(cb);
      return () => authListeners.delete(cb);
    },

    connectSpotify: (forceReauth = false) =>
      invoke('connect_spotify', { forceReauth: Boolean(forceReauth) }),
    getCachedSpotify: () => invoke('get_cached_spotify'),
    getSpotifyPlaylistTracks: (playlistId) =>
      invoke('get_spotify_playlist_tracks', { playlistId }),
    connectAppleMusic: () =>
      Promise.resolve({ ok: false, likedSongs: [], playlists: [], albums: [] }),
    getApplePlaylistTracks: () => Promise.resolve([]),
    parseExternalMusicUrl: (url) => invoke('parse_external_music_url', { url }),

    searchYouTubeMusicTrack: (title, artist) =>
      invoke('search_youtube_music_track', { title, artist }),
    playYouTubeMusicVideo: (videoId) =>
      invoke('play_youtube_music_video', { videoId }),
    aiRecommendSongs: (prompt) => invoke('ai_recommend_songs', { prompt }),
    getAiStatus: () => invoke('get_ai_status'),
    saveAiConfig: (model, apiKey) => invoke('save_ai_config', { model, apiKey }),

    toggleMiniPlayer: () => invoke('toggle_mini_player'),
    isMiniPlayer: () => invoke('is_mini_player')
  };

  window.addEventListener('mousedown', (e) => {
    if (e.button !== 0) return;
    const target = e.target;
    if (!target || !target.closest) return;
    if (target.closest('[data-aura-no-drag], button, input, select, option, textarea, a, label, [role="button"]')) return;
    if (target.closest('[data-aura-drag-region]') || target.closest('header')) {
      invoke('start_window_drag').catch(() => {});
    }
  });

  window.addEventListener('dblclick', (e) => {
    const target = e.target;
    if (!target || !target.closest) return;
    if (target.closest('[data-aura-no-drag], button, input, select, option, textarea, a, label, [role="button"]')) return;
    if (target.closest('[data-aura-drag-region]') || target.closest('header')) {
      invoke('window_toggle_maximize').catch(() => {});
    }
  });
})();
"###;
