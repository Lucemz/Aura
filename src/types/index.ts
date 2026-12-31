export type AudioPreset = 'flat' | 'bass' | 'vocal' | 'warm';

export type PlayerAction =
  | { kind: 'equalizer'; preset: AudioPreset }
  | { kind: 'like'; videoId: string }
  | { kind: 'create'; title: string; description: string; videoIds: string[] }
  | { kind: 'append'; playlistId: string; videoIds: string[] };

export type PlayerResult =
  | { ok: true; playlistId?: string }
  | { error: 'auth' | 'rateLimit' | 'unavailable' | 'invalid' | 'unknown' | 'rejected' };

export type SessionStatus = 'checking' | 'active' | 'signingIn' | 'cookieMismatch' | 'signedOut' | 'offline';

export interface UserProfile {
  status?: SessionStatus;
  loggedIn: boolean;
  name?: string;
  email?: string;
  avatar?: string;
}

export interface ImportedTrack {
  id?: string;
  title: string;
  artist: string;
  album?: string;
  thumbnail?: string;
}

export interface ImportedPlaylist {
  id: string;
  provider: 'spotify' | 'apple';
  title: string;
  description?: string;
  isOwner?: boolean;
  trackCount: number;
  thumbnail?: string;
  tracks?: ImportedTrack[];
}

export interface ImportedAlbum {
  id: string;
  provider: 'spotify' | 'apple';
  title: string;
  artist: string;
  trackCount: number;
  thumbnail?: string;
  tracks?: ImportedTrack[];
}

export interface ProviderLibraryResult {
  ok: boolean;
  error?: string;
  profile?: {
    name: string;
    avatar: string;
  } | null;
  totalLiked?: number;
  likedSongs: ImportedTrack[];
  playlists: ImportedPlaylist[];
  albums: ImportedAlbum[];
}

export interface TransferLogItem {
  title: string;
  artist: string;
  status: 'pending' | 'searching' | 'synced' | 'failed';
  matchedTitle?: string;
  videoId?: string;
  error?: 'noMatch' | Extract<PlayerResult, { error: string }>['error'];
}

export interface SongSuggestion {
  title: string;
  artist: string;
  reason: string;
}

export interface AISongRecommendation extends SongSuggestion {
  videoId: string;
  thumbnail: string;
}

export interface AISearchResponse {
  ok: boolean;
  provider?: string;
  tokensUsed?: number;
  error?: string;
  songs: SongSuggestion[];
  status?: AIStatusInfo;
}

export type AIModelId = string;

export interface AIDynamicModelInfo {
  id: string;
  displayName: string;
  provider: string;
  inputTokenLimit: number;
  outputTokenLimit: number;
  supportsThinking: boolean;
}

export interface AILastCallTelemetry {
  modelId?: string;
  provider?: string;
  promptTokens?: number;
  completionTokens?: number;
  reasoningTokens?: number;
  totalTokens?: number;
  latencyMs?: number;
  serviceTier?: string;
  modelVersion?: string;
  rateLimitRemainingRequests?: number;
  rateLimitLimitRequests?: number;
  rateLimitRemainingTokens?: number;
  rateLimitLimitTokens?: number;
  rateLimitReset?: string;
  timestamp?: string;
}

export interface AIStatusInfo {
  selectedModel: AIModelId;
  activeModel: AIModelId;
  activeModelName: string;
  provider: string;
  hasApiKey: boolean;
  apiKey: string;
  usingApiKey: boolean;
  inputTokenLimit: number;
  outputTokenLimit: number;
  supportsThinking: boolean;
  availableModels: AIDynamicModelInfo[];
  requestsToday: number;
  tokensToday: number;
  promptTokensToday: number;
  completionTokensToday: number;
  reasoningTokensToday: number;
  tokensLast7Days: number;
  requestsLast7Days: number;
  trackedDaysCount: number;
  lastTelemetry?: AILastCallTelemetry;
  openRouterKeyInfo?: {
    usage?: number;
    limit?: number | null;
    is_free_tier?: boolean;
  };
}

export interface AuraCapabilities {
  appleMusicLocal: boolean;
  spatialAudio: boolean;
  windowControlsSide: 'left' | 'right';
}

declare global {
  interface Window {
    auraAPI?: {
      platform?: 'macos' | 'windows';
      isNativeDualWebView?: boolean;
      capabilities?: AuraCapabilities;
      windowMinimize?: () => void;
      windowToggleMaximize?: () => Promise<boolean>;
      windowClose?: () => void;

      getYouTubeSession: () => Promise<SessionStatus>;
      openMusicBrowser: () => Promise<void>;
      getUserProfile: () => Promise<UserProfile>;
      playerAction: (action: PlayerAction) => Promise<PlayerResult | null>;
      openGoogleLogin: (resetCookies?: boolean) => Promise<boolean>;
      logout: () => Promise<boolean>;
      onAuthChanged: (callback: () => void) => () => void;

      connectSpotify: (forceReauth?: boolean) => Promise<ProviderLibraryResult>;
      getCachedSpotify: () => Promise<ProviderLibraryResult>;
      getSpotifyPlaylistTracks: (playlistId: string) => Promise<ImportedTrack[]>;
      connectAppleMusic: () => Promise<ProviderLibraryResult>;
      getApplePlaylistTracks: (playlistId: string) => Promise<ImportedTrack[]>;
      parseExternalMusicUrl: (url: string) => Promise<{
        ok: boolean;
        provider?: 'spotify' | 'apple';
        title?: string;
        thumbnail?: string;
        tracks?: ImportedTrack[];
        error?: string;
      }>;

      searchYouTubeMusicTrack: (
        title: string,
        artist: string
      ) => Promise<{
        videoId: string;
        title: string;
        artist: string;
        thumbnail: string;
      } | null>;
      playYouTubeMusicVideo?: (videoId: string) => Promise<boolean>;
      aiRecommendSongs?: (prompt: string) => Promise<AISearchResponse>;
      getAiStatus?: () => Promise<AIStatusInfo>;
      saveAiConfig?: (model: AIModelId, apiKey: string) => Promise<AIStatusInfo>;

      toggleMiniPlayer: () => Promise<boolean>;
      isMiniPlayer: () => Promise<boolean>;

      // Native Safari WKWebView bridge methods
      isSafariEngine?: boolean;
      setOverlayExpanded?: (expanded: boolean) => void;
      webviewGoBack?: () => void;
      webviewGoForward?: () => void;
      webviewReload?: () => void;
      webviewLoadURL?: (url: string) => void;
    };
  }
}
