// Bundled by both native hosts. Only these operations can be requested by the local UI.
(async (action, authorization) => {
  if (location.origin !== 'https://music.youtube.com') return { error: 'unavailable' };
  if (action.kind === 'equalizer') {
    const preset = action.preset;
    const presets = {
      flat: { bass: 0, mid: 0, treble: 0 },
      bass: { bass: 7, mid: -1, treble: 2 },
      vocal: { bass: -2, mid: 5, treble: 3 },
      warm: { bass: 4, mid: 2, treble: -2 },
    };
    const gains = presets[preset];
    if (!gains) return;
    try {
      const video = document.querySelector('video');
      if (!video) return;

      if (preset === 'flat' && !window.__auraAudioCtx) {
        return;
      }

      if (!window.__auraAudioCtx) {
        const AudioCtx = window.AudioContext || window.webkitAudioContext;
        const ctx = new AudioCtx();
        const source = ctx.createMediaElementSource(video);

        const bass = ctx.createBiquadFilter();
        bass.type = 'lowshelf';
        bass.frequency.value = 120;

        const mid = ctx.createBiquadFilter();
        mid.type = 'peaking';
        mid.frequency.value = 1200;

        const treble = ctx.createBiquadFilter();
        treble.type = 'highshelf';
        treble.frequency.value = 8000;

        source.connect(bass);
        bass.connect(mid);
        mid.connect(treble);
        treble.connect(ctx.destination);

        window.__auraAudioCtx = ctx;
        window.__auraVideoEl = video;
        window.__auraFilters = { bass, mid, treble };
      } else {
        if (window.__auraVideoEl !== video && window.__auraFilters && window.__auraFilters.bass) {
          const source = window.__auraAudioCtx.createMediaElementSource(video);
          source.connect(window.__auraFilters.bass);
          window.__auraVideoEl = video;
        }
      }

      if (window.__auraAudioCtx && window.__auraAudioCtx.state === 'suspended') {
        window.__auraAudioCtx.resume().catch(() => {});
      }

      if (window.__auraFilters) {
        window.__auraFilters.bass.gain.value = gains.bass;
        window.__auraFilters.mid.gain.value = gains.mid;
        window.__auraFilters.treble.gain.value = gains.treble;
      }
    } catch (e) {
      console.warn('EQ init error:', e);
    }
    return { ok: true };
  }

  const ytcfg = window.ytcfg;
  if (!authorization || ytcfg?.get('LOGGED_IN') === false) return { error: 'auth' };
  const context = ytcfg?.get('INNERTUBE_CONTEXT');
  if (!context) return { error: 'unavailable' };
  const headers = {
    'Content-Type': 'application/json',
    'X-Origin': 'https://music.youtube.com',
    'X-Goog-AuthUser': ytcfg ? String(ytcfg.get('SESSION_INDEX') || 0) : '0',
    'Authorization': authorization
  };
  if (ytcfg && ytcfg.get('DELEGATED_SESSION_ID')) {
    headers['X-Goog-PageId'] = ytcfg.get('DELEGATED_SESSION_ID');
  }
  if (ytcfg && ytcfg.get('VISITOR_DATA')) {
    headers['X-Goog-Visitor-Id'] = ytcfg.get('VISITOR_DATA');
  }

  let endpoint, payload;
  if (action.kind === 'like') {
    endpoint = 'like/like';
    payload = { target: { videoId: action.videoId } };
  } else {
    const { videoIds, playlistId } = action;
    if (!Array.isArray(videoIds) || !videoIds.length || videoIds.length > 50) return { error: 'invalid' };
    if (action.kind === 'create') {
      endpoint = 'playlist/create';
      payload = { title: action.title, description: action.description, privacyStatus: 'PRIVATE', videoIds };
    } else if (action.kind === 'append' && playlistId) {
      endpoint = 'browse/edit_playlist';
      payload = {
        playlistId,
        actions: videoIds.map(addedVideoId => ({
          action: 'ACTION_ADD_VIDEO', addedVideoId, dedupeOption: 'DEDUPE_OPTION_SKIP'
        })),
      };
    } else return { error: 'invalid' };
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 12000);
  try {
    const url = new URL('/youtubei/v1/' + endpoint, location.origin);
    url.searchParams.set('alt', 'json');
    const key = ytcfg.get('INNERTUBE_API_KEY');
    if (key) url.searchParams.set('key', key);
    const response = await fetch(url, {
      method: 'POST', credentials: 'include', headers, signal: controller.signal,
      body: JSON.stringify({ context, ...payload }),
    });
    if (response.status === 401) return { error: 'auth' };
    if (response.status === 429) return { error: 'rateLimit' };
    if (!response.ok) return { error: response.status >= 500 ? 'unknown' : 'rejected' };
    const result = await response.json();
    if (!result || result.error || result.status === 'STATUS_FAILED') return { error: 'rejected' };
    if (action.kind === 'create' && !result.playlistId) return { error: 'unknown' };
    if (action.kind === 'append' && result.status !== 'STATUS_SUCCEEDED') return { error: 'unknown' };
    return { ok: true, playlistId: result.playlistId };
  } catch {
    return { error: 'unknown' };
  } finally {
    clearTimeout(timer);
  }
})
