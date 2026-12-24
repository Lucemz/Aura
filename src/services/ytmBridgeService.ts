import type { PlayerAction, PlayerResult } from '../types';

export async function playerAction(action: PlayerAction): Promise<PlayerResult> {
  try {
    const result = await window.auraAPI?.playerAction(action);
    return result ?? { error: 'unknown' };
  } catch {
    // A timed-out write may already have been accepted. Never retry it blindly.
    return { error: 'unknown' };
  }
}

export async function likeTrackInYouTubeMusic(videoId: string): Promise<boolean> {
  const result = await playerAction({ kind: 'like', videoId });
  return 'ok' in result && result.ok;
}
