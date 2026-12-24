import type { ImportedTrack, PlayerAction, PlayerResult, TransferLogItem } from '../../types';

type Destination = 'likes' | 'playlist';
interface TransferServices {
  search: (title: string, artist: string) => Promise<{ title: string; videoId: string } | null>;
  write: (action: PlayerAction) => Promise<PlayerResult>;
}

export function createTransfer(tracks: ImportedTrack[], destination: Destination, title: string, description: string) {
  const rows: TransferLogItem[] = tracks.map(({ title, artist }) => ({ title, artist, status: 'pending' }));
  return { rows, destination, title, description, playlistId: null as string | null, synced: 0, failed: 0 };
}

export type Transfer = ReturnType<typeof createTransfer>;

// A job owns its rows. Only the changed rows and counters are updated between notifications.
export async function runTransfer(
  job: Transfer,
  services: TransferServices,
  signal: AbortSignal,
  notify: () => void,
) {
  const queue = job.rows.filter(row => row.status === 'pending');
  const batchSize = job.destination === 'likes' ? 1 : 50;
  const matched: TransferLogItem[] = [];

  const flush = async () => {
    if (signal.aborted || !matched.length) return false;
    const videoIds = matched.map(row => row.videoId!);
    const action: PlayerAction = job.destination === 'likes'
      ? { kind: 'like', videoId: videoIds[0] }
      : job.playlistId
        ? { kind: 'append', playlistId: job.playlistId, videoIds }
        : { kind: 'create', title: job.title, description: job.description, videoIds };
    let result: PlayerResult;
    try {
      result = await services.write(action);
    } catch {
      result = { error: 'unknown' };
    }
    if (action.kind === 'create' && 'ok' in result) {
      if (result.playlistId) job.playlistId = result.playlistId;
      else result = { error: 'unknown' };
    }
    // Even after cancel, record the acknowledgement of the one in-flight write.
    for (const row of matched) {
      if ('error' in result) {
        row.status = 'failed';
        row.error = result.error;
        job.failed++;
      } else {
        row.status = 'synced';
        job.synced++;
      }
    }
    matched.length = 0;
    notify();
    return 'ok' in result;
  };

  // Resolve a small window concurrently. Writes stay ordered and strictly sequential.
  for (let i = 0; i < queue.length && !signal.aborted; i += 3) {
    const group = queue.slice(i, i + 3);
    for (const row of group) row.status = 'searching';
    notify();
    const results = await Promise.allSettled(group.map(row => services.search(row.title, row.artist)));
    for (const row of group) row.status = 'pending';
    for (const [index, result] of results.entries()) {
      if (signal.aborted) break;
      const row = group[index];
      if (result.status === 'fulfilled' && result.value?.videoId) {
        row.matchedTitle = result.value.title;
        row.videoId = result.value.videoId;
        matched.push(row);
        if (matched.length === batchSize && !(await flush())) return;
      } else {
        row.status = 'failed';
        row.error = result.status === 'rejected' ? 'unavailable' : 'noMatch';
        job.failed++;
      }
    }
    notify();
  }
  if (!signal.aborted && matched.length) await flush();
}
