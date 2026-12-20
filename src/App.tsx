import React, { useState, useEffect, useRef, useCallback } from 'react';
import { AudioPreset, UserProfile } from './types';
import {
  applyEqualizerPresetInYTM,
  likeTrackInYouTubeMusic,
  createPlaylistInYouTubeMusic,
} from './services/ytmBridgeService';
import { TopNavigationBar } from './components/TopBar/TopNavigationBar';
import { auraAccents, AuraTheme } from './theme';
import { MusicImporterModal } from './components/Importer/MusicImporterModal';
import { AISearchModal } from './components/AISearch/AISearchModal';

export const App: React.FC = () => {
  const webviewRef = useRef<any>(null);

  const [ytmProfile, setYtmProfile] = useState<UserProfile>({ loggedIn: false });
  const [isImporterOpen, setIsImporterOpen] = useState(false);
  const [isAISearchOpen, setIsAISearchOpen] = useState(false);
  const [isSettingsOpen, setIsSettingsOpen] = useState(false);
  const [isMiniPlayer, setIsMiniPlayer] = useState(false);
  const [audioPreset, setAudioPreset] = useState<AudioPreset>('flat');
  const [themeMode, setThemeMode] = useState<AuraTheme>(() => {
    try {
      const savedTheme = localStorage.getItem('__aura_ui_theme_mode');
      if (savedTheme && Object.prototype.hasOwnProperty.call(auraAccents, savedTheme)) {
        return savedTheme as AuraTheme;
      }
    } catch {}
    return 'violet';
  });

  const isNativeDualWebView = Boolean(
    window.auraAPI?.isNativeDualWebView || window.auraAPI?.isSafariEngine
  );
  const overlayExpanded = isImporterOpen || isSettingsOpen || isAISearchOpen;

  // Notify native host when a modal/popover is open so overlay expands/shrinks
  useEffect(() => {
    window.auraAPI?.setOverlayExpanded?.(overlayExpanded);
  }, [overlayExpanded]);

  // Close active popover/modal when pressing Escape
  useEffect(() => {
    if (!overlayExpanded) return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (isSettingsOpen) setIsSettingsOpen(false);
        else if (isAISearchOpen) setIsAISearchOpen(false);
        else if (isImporterOpen) setIsImporterOpen(false);
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [overlayExpanded, isSettingsOpen, isAISearchOpen, isImporterOpen]);

  useEffect(() => {
    const api = window.auraAPI;
    if (!api) return;

    let requestVersion = 0;
    const refreshSession = () => {
      const version = ++requestVersion;
      api.getYouTubeSession()
        .then((loggedIn) => {
          if (version === requestVersion) setYtmProfile({ loggedIn });
        })
        .catch(() => {});
    };
    const unsubscribe = api.onAuthChanged(refreshSession);
    refreshSession();
    return () => {
      requestVersion++;
      unsubscribe();
    };
  }, []);

  const handleSelectPreset = (preset: AudioPreset) => {
    setAudioPreset(preset);
    applyEqualizerPresetInYTM(preset, webviewRef.current);
  };

  const handleSelectThemeMode = (mode: AuraTheme) => {
    setThemeMode(mode);
    try {
      localStorage.setItem('__aura_ui_theme_mode', mode);
    } catch {}
  };

  const handleLikeTrack = useCallback(async (videoId: string): Promise<boolean> => {
    return await likeTrackInYouTubeMusic(videoId, webviewRef.current);
  }, []);

  const handlePlayTrack = useCallback(async (videoId: string): Promise<boolean> => {
    return (await window.auraAPI?.playYouTubeMusicVideo?.(videoId)) ?? false;
  }, []);

  const handleCreatePlaylist = useCallback(
    async (title: string, description: string, videoIds: string[]): Promise<string | null> => {
      return await createPlaylistInYouTubeMusic(title, description, videoIds, webviewRef.current);
    },
    []
  );

  const navigateIframe = (url: string) => {
    if (window.auraAPI?.webviewLoadURL) {
      window.auraAPI.webviewLoadURL(url);
      return;
    }
    if (!webviewRef.current) return;
    try {
      webviewRef.current.loadURL(url);
    } catch {
      webviewRef.current.src = url;
    }
  };

  const handleToggleMini = async () => {
    if (window.auraAPI?.toggleMiniPlayer) {
      const mini = await window.auraAPI.toggleMiniPlayer();
      setIsMiniPlayer(mini);
    }
  };

  const handleOpenGoogleLogin = async () => {
    try {
      const ok = await window.auraAPI?.openGoogleLogin();
      if (ok) {
        const loggedIn = await window.auraAPI?.getYouTubeSession();
        if (loggedIn) {
          setYtmProfile((prev) => ({ ...prev, loggedIn: true }));
        }
      }
    } catch {}
  };

  const handleLogout = async () => {
    try {
      await window.auraAPI?.logout();
      setYtmProfile({ loggedIn: false });
    } catch {}
  };

  return (
    <div
      style={{ '--aura-accent': auraAccents[themeMode] } as React.CSSProperties}
      className={`w-screen h-screen flex flex-col text-white overflow-hidden select-none ${
        isNativeDualWebView ? 'bg-transparent' : 'bg-[#030303]'
      }`}
    >
      <TopNavigationBar
        ytmProfile={ytmProfile}
        isMiniPlayer={isMiniPlayer}
        isSettingsOpen={isSettingsOpen}
        audioPreset={audioPreset}
        themeMode={themeMode}
        onSelectThemeMode={handleSelectThemeMode}
        onGoBack={() =>
          window.auraAPI?.webviewGoBack
            ? window.auraAPI.webviewGoBack()
            : webviewRef.current?.goBack()
        }
        onGoForward={() =>
          window.auraAPI?.webviewGoForward
            ? window.auraAPI.webviewGoForward()
            : webviewRef.current?.goForward()
        }
        onReload={() =>
          window.auraAPI?.webviewReload
            ? window.auraAPI.webviewReload()
            : webviewRef.current?.reload()
        }
        onProfileLoaded={setYtmProfile}
        onOpenGoogleLogin={handleOpenGoogleLogin}
        onLogout={handleLogout}
        onOpenAISearch={() => {
          setIsSettingsOpen(false);
          setIsAISearchOpen(true);
        }}
        onOpenImporter={() => {
          setIsSettingsOpen(false);
          setIsImporterOpen(true);
        }}
        onToggleMini={handleToggleMini}
        onToggleSettings={() => setIsSettingsOpen(!isSettingsOpen)}
        onSelectPreset={handleSelectPreset}
      />

      {isNativeDualWebView ? (
        <main
          onClick={() => {
            if (isSettingsOpen) setIsSettingsOpen(false);
          }}
          className="flex-1 w-full h-full relative bg-transparent"
        />
      ) : (
        <main className="flex-1 w-full h-full relative bg-[#030303] overflow-hidden">
          <webview
            ref={webviewRef}
            src="https://music.youtube.com"
            partition="persist:aura-user-session"
            // @ts-ignore
            allowpopups="true"
            style={{ display: 'inline-flex', width: '100%', height: '100%' }}
            className="absolute inset-0 w-full h-full border-0"
          />
        </main>
      )}

      <AISearchModal
        isOpen={isAISearchOpen}
        onClose={() => setIsAISearchOpen(false)}
        onPlayTrack={handlePlayTrack}
        onLikeTrack={handleLikeTrack}
      />

      <MusicImporterModal
        isOpen={isImporterOpen}
        onClose={() => setIsImporterOpen(false)}
        ytmLoggedIn={ytmProfile.loggedIn}
        onOpenGoogleLogin={handleOpenGoogleLogin}
        onNavigateIframe={navigateIframe}
        onLikeTrackInWebview={handleLikeTrack}
        onCreatePlaylistInWebview={handleCreatePlaylist}
      />
    </div>
  );
};
