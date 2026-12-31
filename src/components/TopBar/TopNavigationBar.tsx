import React from 'react';
import {
  ArrowLeft,
  ArrowRight,
  RotateCw,
  Settings,
  Minimize2,
  Maximize2,
  LogIn,
  Minus,
  Square,
  X,
} from 'lucide-react';
import { AudioPreset, UserProfile } from '../../types';
import { SettingsPopover } from './SettingsPopover';
import { AuraTheme } from '../../theme';
import { AISearchIcon } from '../AISearch/AISearchIcon';
import { useI18n } from '../../i18n';

interface TopNavigationBarProps {
  ytmProfile: UserProfile;
  isMiniPlayer: boolean;
  isSettingsOpen: boolean;
  audioPreset: AudioPreset;
  themeMode: AuraTheme;
  onSelectThemeMode: (mode: AuraTheme) => void;
  onGoBack: () => void;
  onGoForward: () => void;
  onReload: () => void;
  onLoadProfile: () => Promise<void>;
  onOpenGoogleLogin: () => void;
  onLogout: () => void;
  onOpenAISearch: () => void;
  onOpenImporter: () => void;
  onToggleMini: () => void;
  onToggleSettings: () => void;
  onSelectPreset: (preset: AudioPreset) => void;
}

export const TopNavigationBar: React.FC<TopNavigationBarProps> = ({
  ytmProfile,
  isMiniPlayer,
  isSettingsOpen,
  audioPreset,
  themeMode,
  onSelectThemeMode,
  onGoBack,
  onGoForward,
  onReload,
  onLoadProfile,
  onOpenGoogleLogin,
  onLogout,
  onOpenAISearch,
  onOpenImporter,
  onToggleMini,
  onToggleSettings,
  onSelectPreset,
}) => {
  const { t } = useI18n();
  const isRightWindowControls = window.auraAPI?.capabilities?.windowControlsSide === 'right';
  const repair = ytmProfile.status === 'cookieMismatch';
  const signingIn = ytmProfile.status === 'signingIn';

  return (
    <header
      data-aura-drag-region="true"
      className={`h-10 bg-[#0a0a0a] border-b border-[color:var(--aura-accent)] flex items-center justify-between flex-shrink-0 relative z-50 ${
        isRightWindowControls ? 'pl-3 pr-1.5' : 'pl-20 pr-3'
      }`}
    >
      {/* Left Navigation Controls for YouTube Music */}
      <div
        data-aura-no-drag="true"
        className="flex items-center gap-1"
      >
        <button
          onClick={onGoBack}
          className="p-1.5 rounded-lg text-neutral-400 hover:text-white hover:bg-white/10 transition cursor-pointer"
          title={t.topBar.back}
        >
          <ArrowLeft className="w-4 h-4" />
        </button>
        <button
          onClick={onGoForward}
          className="p-1.5 rounded-lg text-neutral-400 hover:text-white hover:bg-white/10 transition cursor-pointer"
          title={t.topBar.forward}
        >
          <ArrowRight className="w-4 h-4" />
        </button>
        <button
          onClick={onReload}
          className="p-1.5 rounded-lg text-neutral-400 hover:text-white hover:bg-white/10 transition cursor-pointer"
          title={t.topBar.reload}
        >
          <RotateCw className="w-3.5 h-3.5" />
        </button>
      </div>

      {/* Right Value-Added Controls: AI Search, MiniPlayer & Settings */}
      <div
        data-aura-no-drag="true"
        className="flex items-center gap-2 relative"
      >
        {!ytmProfile.loggedIn && (
          <button
            onClick={onOpenGoogleLogin}
            className="px-3 py-1 rounded-lg bg-white text-black hover:bg-neutral-200 text-xs font-bold flex items-center gap-1.5 shadow-sm transition cursor-pointer"
            title={repair ? t.topBar.resetCookiesHint : signingIn ? t.topBar.browserHint : t.topBar.signInTooltip}
          >
            <LogIn className="w-3.5 h-3.5" />
            <span>{repair ? t.topBar.resetCookies : signingIn ? t.topBar.browser : t.topBar.signIn}</span>
          </button>
        )}

        <button
          onClick={onOpenAISearch}
          className="px-3 py-1 rounded-lg bg-white/[0.08] hover:bg-white/[0.14] border border-white/15 text-white text-xs font-medium flex items-center gap-1.5 transition cursor-pointer"
          title={t.topBar.aiSearchTooltip}
        >
          <AISearchIcon className="w-4 h-4 text-violet-400" />
          <span>Aura AI</span>
        </button>

        <button
          onClick={onToggleMini}
          className="p-1.5 rounded-lg text-neutral-400 hover:text-white hover:bg-white/10 transition cursor-pointer"
          title={isMiniPlayer ? t.topBar.miniPlayerExpand : t.topBar.miniPlayerCollapse}
        >
          {isMiniPlayer ? (
            <Maximize2 className="w-3.5 h-3.5" />
          ) : (
            <Minimize2 className="w-3.5 h-3.5" />
          )}
        </button>

        <button
          onClick={onToggleSettings}
          className={`px-2.5 py-1 rounded-lg text-xs font-medium flex items-center gap-1.5 border transition cursor-pointer ${
            isSettingsOpen
              ? 'bg-white/15 border-white/30 text-white'
              : 'bg-white/5 border-white/10 text-neutral-300 hover:text-white hover:bg-white/10'
          }`}
        >
          {ytmProfile.loggedIn && ytmProfile.avatar ? (
            <img src={ytmProfile.avatar} alt="" className="w-4 h-4 rounded-full" />
          ) : (
            <Settings className="w-3.5 h-3.5" />
          )}
          <span className="hidden sm:inline">{t.topBar.settings}</span>
        </button>

        {isSettingsOpen && (
          <SettingsPopover
            ytmProfile={ytmProfile}
            audioPreset={audioPreset}
            themeMode={themeMode}
            onSelectThemeMode={onSelectThemeMode}
            onLoadProfile={onLoadProfile}
            onOpenGoogleLogin={() => {
              onToggleSettings();
              onOpenGoogleLogin();
            }}
            onLogout={onLogout}
            onOpenImporter={() => {
              onToggleSettings();
              onOpenImporter();
            }}
            onSelectPreset={onSelectPreset}
          />
        )}

        {isRightWindowControls && (
          <div className="flex items-center gap-0.5 ml-1 pl-1.5 border-l border-white/10">
            <button
              onClick={() => window.auraAPI?.windowMinimize?.()}
              className="p-1.5 rounded-md text-neutral-400 hover:text-white hover:bg-white/10 transition cursor-pointer"
              title={t.topBar.minimize}
              aria-label={t.topBar.minimize}
            >
              <Minus className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={() => window.auraAPI?.windowToggleMaximize?.()}
              className="p-1.5 rounded-md text-neutral-400 hover:text-white hover:bg-white/10 transition cursor-pointer"
              title={t.topBar.maximize}
              aria-label={t.topBar.maximize}
            >
              <Square className="w-3 h-3" />
            </button>
            <button
              onClick={() => window.auraAPI?.windowClose?.()}
              className="p-1.5 rounded-md text-neutral-400 hover:text-white hover:bg-red-500/80 transition cursor-pointer"
              title={t.topBar.close}
              aria-label={t.topBar.close}
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}
      </div>
    </header>
  );
};
