import Foundation

enum YouTubeEnhancerScripts {
    /// Static branding and button styles for the YouTube Music view.
    static let youtubeMusicEnhancerJS = """
    (function() {
      if (window.__auraSafariEnhancer) return;
      window.__auraSafariEnhancer = true;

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

        const style = document.createElement('style');
        style.textContent = `
          /* Instant tactile response on player controls */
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

          /* Hide original YouTube Music SVG inside ytmusic-logo and show Aura vector emblem */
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
            font-family: -apple-system, BlinkMacSystemFont, 'SF Pro Display', 'YouTube Sans', Roboto, sans-serif;
            font-size: 21px;
            font-weight: 700;
            letter-spacing: -0.4px;
            color: #ffffff;
          }
        `;
        document.head.appendChild(style);
      } catch (e) {}
    })();
    """

    /// Injected into `uiWebView` (`aura://app/index.html`) to expose `window.auraAPI`
    static let uiBridgeInjectionJS = """
    (function() {
      const pending = new Map();
      let seq = 1;
      const authListeners = new Set();

      window.__auraResolve = function(id, result) {
        const p = pending.get(id);
        if (p) {
          pending.delete(id);
          p.resolve(result);
        }
      };

      window.__auraEmitAuthChanged = function() {
        authListeners.forEach(cb => { try { cb(); } catch (e) {} });
      };

      function callNative(cmd, args = {}) {
        return new Promise((resolve) => {
          const id = seq++;
          pending.set(id, { resolve });
          window.webkit.messageHandlers.auraBridge.postMessage({ id, cmd, args });
        });
      }

      window.auraAPI = {
        isSafariEngine: true,
        setOverlayExpanded: (expanded) => {
          window.webkit.messageHandlers.auraBridge.postMessage({ id: 0, cmd: 'setOverlayExpanded', args: { expanded } });
        },
        webviewGoBack: () => {
          window.webkit.messageHandlers.auraBridge.postMessage({ id: 0, cmd: 'webviewGoBack', args: {} });
        },
        webviewGoForward: () => {
          window.webkit.messageHandlers.auraBridge.postMessage({ id: 0, cmd: 'webviewGoForward', args: {} });
        },
        webviewReload: () => {
          window.webkit.messageHandlers.auraBridge.postMessage({ id: 0, cmd: 'webviewReload', args: {} });
        },
        webviewLoadURL: (url) => {
          window.webkit.messageHandlers.auraBridge.postMessage({ id: 0, cmd: 'webviewLoadURL', args: { url } });
        },
        webviewEvalJS: (code) => callNative('webviewEvalJS', { code }),

        getYouTubeSession: () => callNative('getYouTubeSession'),
        getUserProfile: () => callNative('getUserProfile'),
        getSapisidAuthHeader: () => callNative('getSapisidAuthHeader'),
        openGoogleLogin: () => callNative('openGoogleLogin'),
        logout: () => callNative('logout'),
        onAuthChanged: (cb) => {
          authListeners.add(cb);
          return () => authListeners.delete(cb);
        },

        connectSpotify: (forceReauth = false) => callNative('connectSpotify', { forceReauth }),
        getCachedSpotify: () => callNative('getCachedSpotify'),
        getSpotifyPlaylistTracks: (playlistId) => callNative('getSpotifyPlaylistTracks', { playlistId }),
        connectAppleMusic: () => callNative('connectAppleMusic'),
        getApplePlaylistTracks: (playlistId) => callNative('getApplePlaylistTracks', { playlistId }),
        parseExternalMusicUrl: (url) => callNative('parseExternalMusicUrl', { url }),

        searchYouTubeMusicTrack: (title, artist) => callNative('searchYouTubeMusicTrack', { title, artist }),
        playYouTubeMusicVideo: (videoId) => callNative('playYouTubeMusicVideo', { videoId }),
        aiRecommendSongs: (prompt) => callNative('aiRecommendSongs', { prompt }),
        getAiApiKey: () => callNative('getAiApiKey'),
        setAiApiKey: (apiKey) => callNative('setAiApiKey', { apiKey }),
        getAiStatus: () => callNative('getAiStatus'),
        saveAiConfig: (model, apiKey) => callNative('saveAiConfig', { model, apiKey }),

        toggleMiniPlayer: () => callNative('toggleMiniPlayer'),
        isMiniPlayer: () => callNative('isMiniPlayer')
      };

      // Native macOS window dragging when dragging the top bar background
      window.addEventListener('mousedown', (e) => {
        const target = e.target;
        if (!target || !target.closest) return;
        if (target.closest('[data-aura-no-drag], button, input, select, option, textarea, a, label, [role="button"]')) return;
        if (target.closest('[data-aura-drag-region]') || target.closest('header')) {
          window.webkit.messageHandlers.auraBridge.postMessage({ id: 0, cmd: 'startWindowDrag', args: {} });
        }
      });
    })();
    """
}
