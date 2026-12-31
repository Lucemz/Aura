import { useCallback, useEffect, useRef, useState } from 'react';
import type { SessionStatus, UserProfile } from '../../types';

export function usePlayerSession() {
  const [profile, setProfile] = useState<UserProfile>({ loggedIn: false, status: 'checking' });
  const generation = useRef(0);
  const busy = useRef(false);

  const refresh = useCallback(async () => {
    const api = window.auraAPI;
    if (!api || busy.current) return;
    const request = ++generation.current;
    let status: SessionStatus;
    try {
      status = navigator.onLine ? await api.getYouTubeSession() : 'offline';
    } catch {
      status = 'checking';
    }
    if (request !== generation.current) return;
    if (status === 'active') {
      setProfile(previous => ({ ...previous, loggedIn: true, status }));
    } else if (status === 'signedOut' || status === 'signingIn' || status === 'cookieMismatch') {
      setProfile({ loggedIn: false, status });
    } else {
      // A transient webview or network failure is not evidence of logout.
      setProfile(previous => ({ ...previous, status }));
    }
    return status;
  }, []);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    // The first page load can finish before the player's account controls mount.
    const check = async (remaining: number) => {
      const result = await refresh();
      if (result === 'checking' && remaining > 0) {
        timer = setTimeout(() => check(remaining - 1), 1000);
      }
    };
    const schedule = () => {
      generation.current++;
      clearTimeout(timer);
      timer = setTimeout(() => check(2), 150);
    };
    const unsubscribe = window.auraAPI?.onAuthChanged(schedule);
    const events = ['focus', 'online', 'offline', 'pageshow'];
    events.forEach(event => window.addEventListener(event, schedule));
    document.addEventListener('visibilitychange', schedule);
    void check(2);
    return () => {
      generation.current++;
      clearTimeout(timer);
      unsubscribe?.();
      events.forEach(event => window.removeEventListener(event, schedule));
      document.removeEventListener('visibilitychange', schedule);
    };
  }, [refresh]);

  const login = async (resetCookies = false) => {
    const api = window.auraAPI;
    if (!api || busy.current) return;
    if (profile.status === 'signingIn') {
      await api.openMusicBrowser().catch(() => {});
      return;
    }
    busy.current = true;
    generation.current++;
    try {
      if (await api.openGoogleLogin(resetCookies && profile.status === 'cookieMismatch')) {
        setProfile({ loggedIn: false, status: 'signingIn' });
      }
    } catch {
      setProfile(previous => ({ ...previous, status: 'checking' }));
    } finally {
      busy.current = false;
    }
  };

  const logout = async () => {
    if (busy.current) return;
    busy.current = true;
    generation.current++;
    try {
      if (await window.auraAPI?.logout()) setProfile({ loggedIn: false, status: 'signedOut' });
    } catch {
      setProfile(previous => ({ ...previous, status: 'checking' }));
    } finally {
      busy.current = false;
    }
  };

  const loadProfile = useCallback(async () => {
    const request = generation.current;
    const data = await window.auraAPI?.getUserProfile();
    if (request !== generation.current || busy.current) return;
    if (!data?.loggedIn) {
      await refresh();
      return;
    }
    setProfile(previous => previous.loggedIn ? { ...previous, ...data } : previous);
  }, [refresh]);

  return { profile, login, logout, loadProfile };
}
