import { flushSync } from 'react-dom';
import type { Root } from 'react-dom/client';
import { usePlayerSession } from '../src/core/session/usePlayerSession';
import type { SessionStatus } from '../src/types';

export async function testSession(root: Root) {
  let current: ReturnType<typeof usePlayerSession>;
  let notify: () => void;
  let resolve: (value: SessionStatus) => void;
  let pending = false;
  window.auraAPI = {
    getYouTubeSession: () => new Promise<SessionStatus>(finish => {
      pending = true;
      resolve = status => { pending = false; finish(status); };
    }),
    onAuthChanged: callback => {
      notify = callback;
      return () => {};
    },
    logout: async () => true,
  } as Window['auraAPI'];

  function Probe() {
    current = usePlayerSession();
    return null;
  }
  async function waitFor(condition: () => boolean) {
    const deadline = performance.now() + 7000;
    while (!condition()) {
      if (performance.now() > deadline) throw new Error('Session transition timed out');
      await new Promise(done => setTimeout(done, 20));
    }
  }

  flushSync(() => root.render(<Probe />));
  await waitFor(() => pending);
  resolve!('checking');
  await waitFor(() => pending);
  resolve!('active');
  await waitFor(() => current.profile.loggedIn);
  notify!();
  await waitFor(() => pending);
  resolve!('offline');
  await waitFor(() => current.profile.status === 'offline');
  if (!current!.profile.loggedIn) throw new Error('Offline state dropped the account');
  notify!();
  await waitFor(() => pending);
  await current!.logout();
  resolve!('active');
  await waitFor(() => current.profile.status === 'signedOut');
  if (current!.profile.loggedIn) throw new Error('Stale response restored the account');
  flushSync(() => root.unmount());
}
