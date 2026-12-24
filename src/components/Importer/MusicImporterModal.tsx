import React, { useState, useEffect, useRef, useCallback } from 'react';
import { X, Music, Link2, AlertCircle, RefreshCw } from 'lucide-react';
import {
  ImportedTrack,
  ImportedPlaylist,
  ProviderLibraryResult,
} from '../../types';
import { createTransfer, runTransfer, Transfer } from '../../features/importer/transfer';
import { playerAction } from '../../services/ytmBridgeService';
import { TransferProgressView } from './TransferProgressView';
import { SpotifyLibraryView } from './SpotifyLibraryView';
import { AppleMusicLibraryView } from './AppleMusicLibraryView';
import { SpotifyUrlImporterView } from './SpotifyUrlImporterView';
import { useI18n } from '../../i18n';

interface MusicImporterModalProps {
  isOpen: boolean;
  onClose: () => void;
  ytmLoggedIn: boolean;
  onOpenGoogleLogin: () => void;
  onNavigateIframe: (url: string) => void;
}

export const MusicImporterModal: React.FC<MusicImporterModalProps> = ({
  isOpen,
  onClose,
  ytmLoggedIn,
  onOpenGoogleLogin,
  onNavigateIframe,
}) => {
  const { t } = useI18n();
  const supportsAppleMusic = window.auraAPI?.capabilities?.appleMusicLocal !== false;
  const [sourceTab, setSourceTab] = useState<'spotify' | 'apple' | 'url'>('spotify');

  // Spotify & Apple Music Library State
  const [spotifyData, setSpotifyData] = useState<ProviderLibraryResult | null>(null);
  const [appleData, setAppleData] = useState<ProviderLibraryResult | null>(null);
  const [isConnecting, setIsConnecting] = useState(false);
  const [statusError, setStatusError] = useState<string | null>(null);

  // URL Parser State
  const [urlInput, setUrlInput] = useState('');
  const [urlParsedData, setUrlParsedData] = useState<{
    title: string;
    tracks: ImportedTrack[];
  } | null>(null);
  const [isParsingUrl, setIsParsingUrl] = useState(false);

  // Per-tab Selection State
  const [selectionByTab, setSelectionByTab] = useState<
    Record<'spotify' | 'apple' | 'url', Set<number>>
  >({
    spotify: new Set(),
    apple: new Set(),
    url: new Set(),
  });
  const selectedTrackIndices = selectionByTab[sourceTab];

  // Transfer Progress State
  const [job, setJob] = useState<Transfer | null>(null);
  const [customPlaylistName, setCustomPlaylistName] = useState('');
  const [transferDone, setTransferDone] = useState(false);
  const [wasCancelled, setWasCancelled] = useState(false);
  const current = useRef<AbortController | null>(null);
  const requestId = useRef(0);
  const cachedLibrary = useRef<Promise<ProviderLibraryResult> | null>(null);

  const handleCloseModal = useCallback(() => {
    requestId.current++;
    current.current?.abort();
    onClose();
  }, [onClose]);

  useEffect(() => {
    if (!isOpen) return;
    const handleEscape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') handleCloseModal();
    };
    window.addEventListener('keydown', handleEscape);
    return () => window.removeEventListener('keydown', handleEscape);
  }, [isOpen, handleCloseModal]);

  useEffect(() => {
    setIsConnecting(false);
    setIsParsingUrl(false);
    return () => {
      requestId.current++;
      current.current?.abort();
    };
  }, [isOpen, sourceTab, ytmLoggedIn]);

  const setTabSelection = (tab: 'spotify' | 'apple' | 'url', next: Set<number>) => {
    setSelectionByTab((prev) => ({ ...prev, [tab]: next }));
  };

  // Automatically load cached Spotify library when modal opens
  useEffect(() => {
    if (!isOpen || spotifyData || sourceTab !== 'spotify' || job) return;
    let cancelled = false;
    (async () => {
      try {
        setIsConnecting(true);
        cachedLibrary.current ??= window.auraAPI?.getCachedSpotify().finally(() => {
          cachedLibrary.current = null;
        }) ?? null;
        const cached = await cachedLibrary.current;
        if (!cancelled && cached && cached.ok) {
          setSpotifyData(cached);
          setTabSelection('spotify', new Set((cached.likedSongs || []).map((_, idx) => idx)));
        }
      } catch {
        // Ignore if not yet connected
      } finally {
        if (!cancelled) setIsConnecting(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [isOpen, spotifyData, sourceTab, ytmLoggedIn, job]);

  if (!isOpen) return null;

  const handleConnectSpotify = async (forceReauth = false) => {
    const request = ++requestId.current;
    setStatusError(null);
    setIsConnecting(true);
    try {
      const res = await window.auraAPI?.connectSpotify(forceReauth);
      if (request !== requestId.current) return;
      if (res && res.ok) {
        setSpotifyData(res);
        setTabSelection('spotify', new Set((res.likedSongs || []).map((_, idx) => idx)));
      } else {
        setStatusError(res?.error || t.importer.errorSpotifyAuth);
      }
    } catch (err: any) {
      if (request !== requestId.current) return;
      setStatusError(err.message || t.importer.errorSpotifyAuth);
    } finally {
      if (request === requestId.current) setIsConnecting(false);
    }
  };

  const handleConnectAppleMusic = async () => {
    const request = ++requestId.current;
    setStatusError(null);
    setIsConnecting(true);
    try {
      const res = await window.auraAPI?.connectAppleMusic();
      if (request !== requestId.current) return;
      if (res && res.ok) {
        setAppleData(res);
        setTabSelection('apple', new Set((res.likedSongs || []).map((_, idx) => idx)));
      } else {
        setStatusError(res?.error || t.importer.errorAppleConnect);
      }
    } catch (err: any) {
      if (request !== requestId.current) return;
      setStatusError(err.message || t.importer.errorAppleConnect);
    } finally {
      if (request === requestId.current) setIsConnecting(false);
    }
  };

  const handleParseUrl = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!urlInput.trim()) return;
    const request = ++requestId.current;
    setStatusError(null);
    setIsParsingUrl(true);
    try {
      const res = await window.auraAPI?.parseExternalMusicUrl(urlInput.trim());
      if (request !== requestId.current) return;
      if (res && res.ok && res.tracks && res.tracks.length > 0) {
        setUrlParsedData({
          title: res.title || 'Spotify Playlist',
          tracks: res.tracks,
        });
        setCustomPlaylistName(res.title || 'Spotify Playlist');
        setTabSelection('url', new Set(res.tracks.map((_, idx) => idx)));
      } else {
        setStatusError(res?.error || t.importer.errorNoTracksUrl);
      }
    } catch (err: any) {
      if (request !== requestId.current) return;
      setStatusError(err.message || t.importer.errorParseUrl);
    } finally {
      if (request === requestId.current) setIsParsingUrl(false);
    }
  };

  const toggleTrackSelection = (idx: number) => {
    const next = new Set(selectedTrackIndices);
    if (next.has(idx)) {
      next.delete(idx);
    } else {
      next.add(idx);
    }
    setTabSelection(sourceTab, next);
  };

  const toggleSelectAllTracks = (tracks: ImportedTrack[]) => {
    if (selectedTrackIndices.size === tracks.length) {
      setTabSelection(sourceTab, new Set());
    } else {
      setTabSelection(sourceTab, new Set(tracks.map((_, i) => i)));
    }
  };

  const execute = async (transfer: Transfer) => {
    const api = window.auraAPI;
    if (!api || current.current) return;
    if (!ytmLoggedIn) {
      setStatusError(t.importer.errorSignInRequired);
      return;
    }
    const controller = new AbortController();
    current.current = controller;
    setWasCancelled(false);
    setTransferDone(false);
    setStatusError(null);
    setJob(transfer);
    let frame = 0;
    const publish = () => {
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        setJob({ ...transfer });
      });
    };
    try {
      await runTransfer(transfer, {
        search: api.searchYouTubeMusicTrack,
        write: playerAction,
      }, controller.signal, publish);
    } finally {
      cancelAnimationFrame(frame);
      current.current = null;
      setJob({ ...transfer });
      setWasCancelled(controller.signal.aborted);
      setTransferDone(true);
    }
  };

  const startTransfer = (
    tracks: ImportedTrack[],
    destination: 'likes' | 'playlist',
    title = t.importer.defaultPlaylistName
  ) => {
    if (!tracks.length) return;
    return execute(createTransfer(tracks, destination,
      title.trim() || t.importer.defaultPlaylistName, t.importer.defaultPlaylistDesc));
  };

  const handleTransferSelectedPlaylist = async (
    pl: ImportedPlaylist,
    destination: 'likes' | 'playlist'
  ) => {
    setStatusError(null);
    setIsConnecting(true);
    const request = ++requestId.current;
    try {
      const tracks =
        pl.provider === 'apple'
          ? await window.auraAPI?.getApplePlaylistTracks(pl.id)
          : await window.auraAPI?.getSpotifyPlaylistTracks(pl.id);
      if (request !== requestId.current) return;
      setIsConnecting(false);
      if (tracks && tracks.length > 0) {
        await startTransfer(tracks, destination, pl.title);
      } else {
        setStatusError(t.importer.errorNoTracksPlaylist);
      }
    } catch (err: any) {
      if (request !== requestId.current) return;
      setIsConnecting(false);
      setStatusError(err.message || t.importer.errorFetchPlaylist);
    }
  };

  return (
    <div
      onClick={() => {
        if (!job || transferDone) handleCloseModal();
      }}
      className="fixed inset-0 z-50 bg-black/20 flex items-center justify-center p-4"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="bg-[#181818]/95 backdrop-blur-md border border-white/15 rounded-2xl w-full max-w-4xl max-h-[88vh] flex flex-col shadow-2xl overflow-hidden text-white"
      >
        {/* Modal Header */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-white/10 bg-[#181818]">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-[#1DB954]/20 border border-[#1DB954]/40 flex items-center justify-center">
              <RefreshCw className="w-5 h-5 text-[#1DB954]" />
            </div>
            <div>
              <h2 className="text-base font-bold text-white">
                {supportsAppleMusic ? t.importer.modalTitle : t.importer.modalTitleSpotifyOnly}
              </h2>
              <p className="text-xs text-neutral-400">
                {supportsAppleMusic ? t.importer.modalSubtitle : t.importer.modalSubtitleSpotifyOnly}
              </p>
            </div>
          </div>

          <button
            onClick={handleCloseModal}
            className="p-2 rounded-lg text-neutral-400 hover:text-white hover:bg-white/10 transition cursor-pointer"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        {/* Warning if not logged into YouTube Music yet */}
        {!ytmLoggedIn && (
          <div className="mx-6 mt-4 p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 flex items-center justify-between">
            <div className="flex items-center gap-2.5 text-xs text-amber-200">
              <AlertCircle className="w-4 h-4 text-amber-400 flex-shrink-0" />
              <span>{t.importer.loginWarning}</span>
            </div>
            <button
              onClick={() => { current.current?.abort(); onOpenGoogleLogin(); }}
              className="px-3 py-1.5 rounded-lg bg-amber-500 hover:bg-amber-400 text-black font-semibold text-xs flex-shrink-0 cursor-pointer transition"
            >
              {t.importer.loginButton}
            </button>
          </div>
        )}

        {job ? (
          <TransferProgressView
            job={job}
            transferDone={transferDone}
            wasCancelled={wasCancelled}
            onCancel={() => {
              current.current?.abort();
              setWasCancelled(true);
            }}
            onResume={ytmLoggedIn ? () => void execute(job) : undefined}
            onReset={() => setJob(null)}
            onNavigateIframe={onNavigateIframe}
            onClose={handleCloseModal}
          />
        ) : (
          <div className="flex-1 flex flex-col overflow-hidden">
            {/* Source Tabs */}
            <div className="flex items-center gap-2 px-6 pt-4 border-b border-white/10 bg-[#151515]">
              <button
                onClick={() => {
                  setSourceTab('spotify');
                  setStatusError(null);
                }}
                className={`flex items-center gap-2 px-4 py-2.5 text-xs font-semibold border-b-2 transition cursor-pointer ${
                  sourceTab === 'spotify'
                    ? 'border-[#1DB954] text-[#1DB954] bg-[#1DB954]/10 rounded-t-lg'
                    : 'border-transparent text-neutral-400 hover:text-white'
                }`}
              >
                <Music className="w-4 h-4" />
                <span>{t.importer.tabSpotify}</span>
              </button>

              {supportsAppleMusic && (
                <button
                  onClick={() => {
                    setSourceTab('apple');
                    setStatusError(null);
                    if (!appleData) {
                      handleConnectAppleMusic();
                    }
                  }}
                  className={`flex items-center gap-2 px-4 py-2.5 text-xs font-semibold border-b-2 transition cursor-pointer ${
                    sourceTab === 'apple'
                      ? 'border-[#FA243C] text-[#FA243C] bg-[#FA243C]/10 rounded-t-lg'
                      : 'border-transparent text-neutral-400 hover:text-white'
                  }`}
                >
                  <Music className="w-4 h-4" />
                  <span>{t.importer.tabApple}</span>
                </button>
              )}

              <button
                onClick={() => {
                  setSourceTab('url');
                  setStatusError(null);
                }}
                className={`flex items-center gap-2 px-4 py-2.5 text-xs font-semibold border-b-2 transition cursor-pointer ${
                  sourceTab === 'url'
                    ? 'border-sky-400 text-sky-400 bg-sky-400/10 rounded-t-lg'
                    : 'border-transparent text-neutral-400 hover:text-white'
                }`}
              >
                <Link2 className="w-4 h-4" />
                <span>{t.importer.tabUrl}</span>
              </button>
            </div>

            {statusError && (
              <div className="mx-6 mt-3 p-3 rounded-xl bg-red-500/10 border border-red-500/30 text-xs text-red-300 flex items-center gap-2">
                <AlertCircle className="w-4 h-4 text-red-400 flex-shrink-0" />
                <span>{statusError}</span>
              </div>
            )}

            {sourceTab === 'spotify' ? (
              <div className="flex-1 flex flex-col overflow-hidden p-6">
                <SpotifyLibraryView
                  spotifyData={spotifyData}
                  isConnecting={isConnecting}
                  selectedTrackIndices={selectedTrackIndices}
                  onConnectSpotify={handleConnectSpotify}
                  onToggleTrackSelection={toggleTrackSelection}
                  onToggleSelectAllTracks={toggleSelectAllTracks}
                  onStartTransfer={startTransfer}
                  onTransferSelectedPlaylist={handleTransferSelectedPlaylist}
                />
              </div>
            ) : sourceTab === 'apple' ? (
              <div className="flex-1 flex flex-col overflow-hidden p-6">
                <AppleMusicLibraryView
                  appleData={appleData}
                  isConnecting={isConnecting}
                  selectedTrackIndices={selectedTrackIndices}
                  onConnectAppleMusic={handleConnectAppleMusic}
                  onToggleTrackSelection={toggleTrackSelection}
                  onToggleSelectAllTracks={toggleSelectAllTracks}
                  onStartTransfer={startTransfer}
                  onTransferSelectedPlaylist={handleTransferSelectedPlaylist}
                />
              </div>
            ) : (
              <SpotifyUrlImporterView
                urlInput={urlInput}
                isParsingUrl={isParsingUrl}
                urlParsedData={urlParsedData}
                customPlaylistName={customPlaylistName}
                selectedTrackIndices={selectedTrackIndices}
                onUrlInputChange={setUrlInput}
                onParseUrl={handleParseUrl}
                onCustomPlaylistNameChange={setCustomPlaylistName}
                onToggleTrackSelection={toggleTrackSelection}
                onToggleSelectAllTracks={toggleSelectAllTracks}
                onStartTransfer={startTransfer}
              />
            )}
          </div>
        )}
      </div>
    </div>
  );
};
