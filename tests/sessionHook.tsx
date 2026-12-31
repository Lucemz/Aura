import { flushSync } from 'react-dom';
import type { Root } from 'react-dom/client';
import { usePlayerSession } from '../src/core/session/usePlayerSession';
import type { SessionStatus } from '../src/types';

export async function testSession(root: Root) {
  let current: ReturnType<typeof usePlayerSession>;
  let notify: () => void;
  let resolve: (value: SessionStatus) => void;
  let pending = false;
  const loginRequests: boolean[] = [];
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
    openGoogleLogin: async reset => { loginRequests.push(!!reset); return true; },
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
  notify!();
  await waitFor(() => pending);
  resolve!('cookieMismatch');
  await waitFor(() => current.profile.status === 'cookieMismatch');
  if (loginRequests.length) throw new Error('Cookie recovery must wait for a click');
  await current!.login(true);
  await waitFor(() => current.profile.status === 'signingIn');
  if (loginRequests.join() !== 'true') throw new Error('Cookie recovery did not retry in Aura');
  flushSync(() => root.unmount());
}
