import { testSession } from './sessionHook';
import { createRoot } from 'react-dom/client';
import { flushSync } from 'react-dom';
import { TransferProgressView } from '../src/components/Importer/TransferProgressView';
import { createTransfer } from '../src/features/importer/transfer';

const root = createRoot(document.getElementById('root')!);
declare const webkit: { messageHandlers: { test: { postMessage: (message: string) => void } } };
const results: { count: number; mount: number; median: number; p95: number; visible: number; last: boolean }[] = [];
for (const count of [100, 1000, 5000]) {
  const tracks = Array.from({ length: count }, (_, index) => ({ title: String(index), artist: 'Test' }));
  const job = createTransfer(tracks, 'playlist', 'Demo', '');
  job.synced = count / 2;
  job.rows.slice(0, job.synced).forEach(row => { row.status = 'synced'; });
  function render() {
    flushSync(() => root.render(<TransferProgressView job={{ ...job }} transferDone={false}
      onClose={() => {}} onReset={() => {}} onNavigateIframe={() => {}} />));
    return document.body.offsetHeight;
  }
  const started = performance.now();
  render();
  const mount = performance.now() - started;
  const viewport = document.querySelector<HTMLElement>('[role="list"]')!;
  const samples = [];
  for (let i = 0; i < 24; i++) {
    const start = performance.now();
    job.rows[job.synced].status = i % 2 ? 'synced' : 'searching';
    if (i % 2) job.synced++;
    render();
    if (i >= 3) samples.push(performance.now() - start);
  }
  samples.sort((a,b) => a-b);
  const visible = viewport.querySelectorAll('[role="listitem"]').length;
  viewport.scrollTop = viewport.scrollHeight;
  flushSync(() => viewport.dispatchEvent(new Event('scroll')));
  render();
  const last = viewport.querySelector('[aria-posinset="' + count + '"]') !== null;
  results.push({ count, mount, median: samples[10], p95: samples[19], visible, last });
  flushSync(() => root.render(null));
}
testSession(root).then(
  () => webkit.messageHandlers.test.postMessage(JSON.stringify(results)),
  error => webkit.messageHandlers.test.postMessage(String(error)),
);
