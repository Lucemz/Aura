import { test } from 'node:test';
import assert from 'node:assert/strict';
import { resolveSongs } from '../src/features/ai-search/resolveSongs.ts';

test('Publish matches progressively, with bounded concurrency, stable order and no duplicates', async () => {
  const updates = [];
  let current = 0;
  let peak = 0;
  const items = Array.from({ length: 10 }, (_, i) => ({ title: String(i), artist: 'test' }));
  await resolveSongs(items, async title => {
    peak = Math.max(++current, peak);
    await new Promise(resolve => setTimeout(resolve, title === '0' ? 10 : 1));
    current--;
    return { videoId: title === '7' ? '4' : title };
  }, new AbortController().signal, songs => updates.push(songs.map(song => song.videoId)));
  assert.equal(peak, 3);
  assert.equal(updates[0].length, 1);
  assert.deepEqual(updates.at(-1), ['0', '1', '2', '3', '4', '5', '6']);
});

test('Closing a search prevents late results', async () => {
  const controller = new AbortController();
  await resolveSongs([{ title: 'test', artist: 'test' }], async () => {
    controller.abort();
    return { videoId: 'a' };
  }, controller.signal, () => assert.fail('unexpected publication'));
});

test('Keep the first suggestion when a duplicate resolves earlier', async () => {
  let last;
  const songs = [{ title: 'first', artist: 'test' }, { title: 'later', artist: 'test' }];
  await resolveSongs(songs, async title => {
    if (title === 'first') await new Promise(done => setTimeout(done, 5));
    return { videoId: 'same' };
  }, new AbortController().signal, result => { last = result; });
  assert.deepEqual(last.map(song => song.title), ['first']);
});
