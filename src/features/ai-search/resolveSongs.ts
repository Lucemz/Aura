import type { AISongRecommendation, SongSuggestion } from '../../types';

type Search = NonNullable<Window['auraAPI']>['searchYouTubeMusicTrack'];

export async function resolveSongs(
  suggestions: SongSuggestion[],
  search: Search,
  signal: AbortSignal,
  publish: (songs: AISongRecommendation[]) => void,
) {
  const queue = suggestions.filter(song => song.title).slice(0, 8);
  const results = new Map<number, AISongRecommendation>();
  const positions = new Map<string, number>();
  let next = 0;
  async function worker() {
    while (!signal.aborted && next < queue.length) {
      const index = next++;
      const song = queue[index];
      const match = await search(song.title, song.artist).catch(() => null);
      if (signal.aborted || !match?.videoId) continue;
      const previous = positions.get(match.videoId);
      if (previous !== undefined) {
        if (previous < index) continue;
        results.delete(previous);
      }
      positions.set(match.videoId, index);
      results.set(index, { ...song, videoId: match.videoId, thumbnail: match.thumbnail });
      publish([...results.keys()].sort((a, b) => a - b).map(key => results.get(key)!));
    }
  }
  await Promise.all([worker(), worker(), worker()]);
  return results.size;
}
