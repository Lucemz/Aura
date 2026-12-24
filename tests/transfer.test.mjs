import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';
import { createTransfer, runTransfer } from '../src/features/importer/transfer.ts';

const actionCode = readFileSync(new URL('../shared/playerAction.js', import.meta.url), 'utf8');
const tracks = n => Array.from({ length: n }, (_, i) => ({ title: String(i), artist: 'test' }));
const search = async title => ({ title, videoId: title });
const job = n => createTransfer(tracks(n), 'playlist', 'test', '');
const run = (task, write, controller = new AbortController()) =>
  runTransfer(task, { search, write }, controller.signal, () => {});

for (const count of [0, 1, 50, 51, 101, 1000]) {
  test('Confirm playlist in order, up to 50 items per write, count ' + count, async () => {
    const task = job(count);
    const received = [];
    await run(task, async action => {
      assert.equal(task.synced, received.length);
      assert.equal(action.kind, received.length ? 'append' : 'create');
      assert.ok(action.videoIds.length <= 50);
      received.push(...action.videoIds);
      return { ok: true, playlistId: 'demo' };
    });
    assert.deepEqual(received, tracks(count).map(track => track.title));
    assert.equal(task.synced, count);
  });
}

for (const [status, error] of [[401, 'auth'], [429, 'rateLimit'], [500, 'unknown']]) {
  test('Stop on HTTP ' + status + ' without reporting a full playlist', async () => {
    let requests = 0;
    const action = runInNewContext(actionCode, {
      URL, AbortController, setTimeout, clearTimeout,
      location: { origin: 'https://music.youtube.com' },
      window: { ytcfg: { get: key => key === 'INNERTUBE_CONTEXT' ? {} : undefined } },
      fetch: async () => ++requests === 1
        ? { ok: true, status: 200, json: async () => ({ playlistId: 'demo' }) }
        : { ok: false, status },
    });
    const task = job(101);
    await run(task, request => action(request, 'fake'));
    assert.equal(requests, 2);
    assert.equal(task.synced, 50);
    assert.equal(task.failed, 50);
    assert.equal(task.rows[50].error, error);
    assert.equal(task.rows[100].status, 'pending');
  });
}

test('Cancellation during a write preserves its acknowledgement and resume appends only pending items', async () => {
  const task = job(101);
  const controller = new AbortController();
  await run(task, async () => {
    controller.abort();
    return { ok: true, playlistId: 'existing' };
  }, controller);
  assert.equal(task.synced, 50);
  const remaining = [];
  await run(task, async action => {
    assert.equal(action.playlistId, 'existing');
    remaining.push(...action.videoIds);
    return { ok: true };
  });
  assert.deepEqual(remaining, tracks(101).slice(50).map(track => track.title));
  assert.equal(task.synced, 101);
});

test('Closing during search prevents a later write', async () => {
  const controller = new AbortController();
  const task = job(4);
  let writes = 0;
  await runTransfer(task, {
    search: title => { controller.abort(); return search(title); },
    write: async () => { writes++; return { ok: true }; },
  }, controller.signal, () => {});
  assert.equal(writes, 0);
  assert.ok(task.rows.every(row => row.status === 'pending'));
});

test('A lost acknowledgement is never retried automatically', async () => {
  const task = job(51);
  let writes = 0;
  await run(task, async () => { writes++; throw new Error('timeout'); });
  assert.equal(writes, 1);
  assert.equal(task.rows[0].error, 'unknown');
  assert.equal(task.synced, 0);
});

test('Likes stop on a rate limit and leave subsequent items pending', async () => {
  const task = createTransfer(tracks(3), 'likes', '', '');
  await run(task, async ({ videoId }) => videoId === '0' ? { ok: true } : { error: 'rateLimit' });
  assert.deepEqual(task.rows.map(row => row.status), ['synced', 'failed', 'pending']);
  assert.equal(task.rows[1].error, 'rateLimit');
  assert.equal(task.synced, 1);
});
