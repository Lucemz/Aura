import React, { useState, useEffect, useRef, useCallback } from 'react';
import { usePlayerSession } from './core/session/usePlayerSession';
import { AudioPreset } from './types';
import { playerAction, likeTrackInYouTubeMusic } from './services/ytmBridgeService';
import { TopNavigationBar } from './components/TopBar/TopNavigationBar';
import { auraAccents, AuraTheme } from './theme';
import { MusicImporterModal } from './components/Importer/MusicImporterModal';
import { AISearchModal } from './components/AISearch/AISearchModal';

export const App: React.FC = () => {
  const webviewRef = useRef<any>(null);

  const { profile: ytmProfile, login, logout, loadProfile } = usePlayerSession();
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
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [overlayExpanded, isSettingsOpen, isAISearchOpen, isImporterOpen]);

  const handleSelectPreset = (preset: AudioPreset) => {
    setAudioPreset(preset);
    void playerAction({ kind: 'equalizer', preset });
  };

  const handleSelectThemeMode = (mode: AuraTheme) => {
    setThemeMode(mode);
    try {
      localStorage.setItem('__aura_ui_theme_mode', mode);
    } catch {}
  };

  const handlePlayTrack = useCallback(async (videoId: string): Promise<boolean> => {
    return (await window.auraAPI?.playYouTubeMusicVideo?.(videoId)) ?? false;
  }, []);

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
        onLoadProfile={loadProfile}
        onOpenGoogleLogin={() => void login(ytmProfile.status === 'cookieMismatch')}
        onLogout={logout}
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
        onLikeTrack={likeTrackInYouTubeMusic}
      />

      <MusicImporterModal
        isOpen={isImporterOpen}
        onClose={() => setIsImporterOpen(false)}
        ytmLoggedIn={ytmProfile.loggedIn}
        onOpenGoogleLogin={() => { setIsImporterOpen(false); void login(); }}
        onNavigateIframe={navigateIframe}
      />
    </div>
  );
};
