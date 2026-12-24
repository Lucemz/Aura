import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const script = read('shared/session.js');
function session({ online = true, origin = 'https://music.youtube.com', active, loginLink = false, hidden = false }) {
  return runInNewContext(script, {
    navigator: { onLine: online }, location: { origin },
    window: { ytcfg: { get: key => key === 'LOGGED_IN' ? active : undefined } },
    document: { querySelector: selector => loginLink && selector.includes('signin')
      ? { getClientRects: () => hidden ? [] : [{}] } : null },
  });
}

test('Only the live music page can confirm a signed-in account', () => {
  assert.equal(session({ active: true }), 'active');
  assert.equal(session({ active: true, loginLink: true, hidden: true }), 'active');
  assert.equal(session({ active: false }), 'signedOut');
  assert.equal(session({ active: true, loginLink: true }), 'signedOut');
  assert.equal(session({ active: true, origin: 'https://accounts.google.com' }), 'signingIn');
  assert.equal(session({ active: true, origin: 'https://music.youtube.com.invalid' }), 'checking');
});

test('Network loss or a partially initialized page does not mean logout', () => {
  assert.equal(session({ online: false, active: false }), 'offline');
  assert.equal(session({}), 'checking');
});

test('Native bridges publish the same session and write operations with local UI permissions', () => {
  const win = read('windows/src-tauri/src/web_engine/scripts.rs');
  const mac = read('macos/Sources/WebEngine/YouTubeEnhancerScripts.swift');
  const permissions = JSON.parse(read('windows/src-tauri/capabilities/ui.json')).permissions;
  for (const method of ['getYouTubeSession', 'openGoogleLogin', 'logout', 'openMusicBrowser', 'playerAction']) {
    assert.ok(win.includes(method + ':') && mac.includes(method + ':'));
  }
  for (const [, command] of win.matchAll(/invoke\('([a-z_]+)'/g)) {
    assert.ok(permissions.includes('allow-' + command.replaceAll('_', '-')), command);
  }
  assert.deepEqual(JSON.parse(read('windows/src-tauri/capabilities/ytm.json')).permissions, ['allow-ytm-eval-callback']);
  assert.doesNotMatch(win + mac, /webviewEvalJS|getSapisidAuthHeader|getAiApiKey/);
  assert.doesNotMatch(read('windows/src-tauri/src/services/google_auth.rs') + read('macos/Sources/Services/GoogleAuthService.swift'), /remote-debugging-port|Storage.getCookies|Network.getAllCookies/);
});

test('The macOS player applies its Safari compatibility setting before the initial request', () => {
  const host = read('macos/Sources/UI/MainWindowController.swift');
  const userAgent = host.indexOf('ytmWebView.customUserAgent = AppConfig.safariUserAgent');
  assert.ok(userAgent >= 0 && userAgent < host.indexOf('ytmWebView.load('));
});
