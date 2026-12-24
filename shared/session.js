// Read only the current top-level page. Never infer a Google session from a cached cookie.
(() => {
  if (!navigator.onLine) return 'offline';
  if (location.origin === 'https://accounts.google.com') return 'signingIn';
  if (location.origin !== 'https://music.youtube.com') return 'checking';
  const signedIn = window.ytcfg?.get?.('LOGGED_IN');
  const login = document.querySelector('ytmusic-nav-bar a[href*="accounts.google.com/ServiceLogin"], ytmusic-nav-bar a[href*="/signin"]');
  if (login?.getClientRects().length) return 'signedOut';
  if (signedIn === false) return 'signedOut';
  if (signedIn === true || document.querySelector('ytmusic-settings-button img[src]')) return 'active';
  return 'checking';
})()
