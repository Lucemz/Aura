use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Manager, Runtime, Url};
use tokio::sync::oneshot;

use crate::core::config::YOUTUBE_MUSIC_HOME_URL;
use crate::core::crypto;
use crate::ui::window::AppState;

/// Evaluates JavaScript (supporting Promises) inside the live `ytm` webview and returns its JSON result.
pub async fn eval_in_ytm<R: Runtime>(app: &AppHandle<R>, js: &str) -> Value {
    let Some(ytm) = app.get_webview("ytm") else {
        return Value::Null;
    };

    let req_id = crypto::random_hex(16);
    let (tx, rx) = oneshot::channel::<Value>();
    {
        let state = app.state::<AppState>();
        let Ok(mut pending) = state.pending_evals.lock() else {
            return Value::Null;
        };
        pending.insert(req_id.clone(), tx);
    }

    let mut expr = js.trim().to_string();
    while expr.ends_with(';') {
        expr.pop();
        expr = expr.trim().to_string();
    }

    let req_id_json = serde_json::to_string(&req_id).unwrap_or_else(|_| "\"\"".to_string());
    let wrapper = format!(
        r#"(async function() {{
  let __auraVal = null;
  try {{
    __auraVal = await ({expr});
  }} catch (e) {{
    __auraVal = null;
  }}
  try {{
    if (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function') {{
      await window.__TAURI_INTERNALS__.invoke('ytm_eval_callback', {{
        reqId: {req_id_json},
        result: __auraVal === undefined ? null : __auraVal
      }});
    }}
  }} catch (e) {{}}
}})();"#
    );

    if ytm.eval(&wrapper).is_err() {
        let state = app.state::<AppState>();
        if let Ok(mut pending) = state.pending_evals.lock() {
            pending.remove(&req_id);
        }
        return Value::Null;
    }

    match tokio::time::timeout(Duration::from_secs(15), rx).await {
        Ok(Ok(val)) => val,
        _ => {
            let state = app.state::<AppState>();
            if let Ok(mut pending) = state.pending_evals.lock() {
                pending.remove(&req_id);
            }
            Value::Null
        }
    }
}

pub fn resolve_eval_callback<R: Runtime>(app: &AppHandle<R>, req_id: &str, result: Value) {
    let state = app.state::<AppState>();
    let tx = state
        .pending_evals
        .lock()
        .ok()
        .and_then(|mut map| map.remove(req_id));
    if let Some(sender) = tx {
        let _ = sender.send(result);
    }
}

/// Searches YouTube Music's InnerTube API inside the live `ytm` webview for a matching track.
pub async fn search_track<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    artist: &str,
) -> Option<Value> {
    let query = format!("{} {}", artist.trim(), title.trim())
        .trim()
        .to_string();
    let params_json = serde_json::to_string(&json!([query, title, artist])).ok()?;

    let search_js = format!(
        r#"(async function() {{
  try {{
    const [q, reqTitle, reqArtist] = ({params_json});
    const ytcfg = window.ytcfg;
    const context = ytcfg ? ytcfg.get('INNERTUBE_CONTEXT') : {{
      client: {{ clientName: 'WEB_REMIX', clientVersion: '1.20241020.01.00', hl: (navigator.language || 'en').toLowerCase().startsWith('es') ? 'es-419' : 'en', gl: 'US' }}
    }};
    const apiKey = ytcfg ? ytcfg.get('INNERTUBE_API_KEY') : '';
    const url = 'https://music.youtube.com/youtubei/v1/search?alt=json' + (apiKey ? '&key=' + apiKey : '');
    const res = await fetch(url, {{
      method: 'POST',
      credentials: 'include',
      headers: {{ 'Content-Type': 'application/json' }},
      body: JSON.stringify({{
        context,
        query: q,
        params: 'EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D'
      }})
    }});
    const data = await res.json();
    const sections = data?.contents?.tabbedSearchResultsRenderer?.tabs?.[0]?.tabRenderer?.content?.sectionListRenderer?.contents || [];
    for (const sec of sections) {{
      const items = sec.musicShelfRenderer?.contents || [];
      for (const it of items) {{
        const item = it.musicResponsiveListItemRenderer;
        if (!item) continue;
        const videoId =
          item.overlay?.musicItemThumbnailOverlayRenderer?.content?.musicPlayButtonRenderer?.playNavigationEndpoint?.watchEndpoint?.videoId ||
          item.playlistItemData?.videoId ||
          item.navigationEndpoint?.watchEndpoint?.videoId;
        if (videoId) {{
          const matchedTitle = item.flexColumns?.[0]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs?.[0]?.text || reqTitle;
          const matchedArtist = item.flexColumns?.[1]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs?.map(r => r.text).join('') || reqArtist;
          const thumb = item.thumbnail?.musicThumbnailRenderer?.thumbnail?.thumbnails?.slice(-1)?.[0]?.url;
          return JSON.stringify({{
            videoId,
            title: matchedTitle,
            artist: matchedArtist,
            thumbnail: thumb || ('https://i.ytimg.com/vi/' + videoId + '/hqdefault.jpg')
          }});
        }}
      }}
    }}
    const raw = JSON.stringify(data);
    const match = raw.match(/"videoId"\s*:\s*"([a-zA-Z0-9_-]{{11}})"/);
    if (match && match[1]) {{
      return JSON.stringify({{
        videoId: match[1],
        title: reqTitle,
        artist: reqArtist,
        thumbnail: 'https://i.ytimg.com/vi/' + match[1] + '/hqdefault.jpg'
      }});
    }}
    return null;
  }} catch (e) {{
    return null;
  }}
}})()"#
    );

    let val = eval_in_ytm(app, &search_js).await;
    let json_str = val.as_str()?;
    serde_json::from_str::<Value>(json_str).ok()
}

pub fn is_valid_video_id(video_id: &str) -> bool {
    let trimmed = video_id.trim();
    trimmed.len() == 11
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Navigates the `ytm` webview directly to a validated YouTube Music video ID.
pub fn play_video<R: Runtime>(app: &AppHandle<R>, video_id: &str) -> bool {
    let trimmed = video_id.trim();
    if !is_valid_video_id(trimmed) {
        return false;
    }
    let Some(ytm) = app.get_webview("ytm") else {
        return false;
    };
    let Ok(url) = Url::parse(&format!("{YOUTUBE_MUSIC_HOME_URL}/watch?v={trimmed}")) else {
        return false;
    };
    ytm.navigate(url).is_ok()
}

/// Fetches the signed-in YouTube Music account profile from `account_menu`.
pub async fn fetch_account_profile<R: Runtime>(app: &AppHandle<R>) -> Value {
    let profile_js = r#"(async function() {
  try {
    const ytcfg = window.ytcfg;
    const context = ytcfg ? ytcfg.get('INNERTUBE_CONTEXT') : null;
    const apiKey = ytcfg ? ytcfg.get('INNERTUBE_API_KEY') : '';
    if (!context) {
      const imgAvatar = document.querySelector('ytmusic-settings-button img')?.src || '';
      return JSON.stringify({ name: '', email: '', avatar: imgAvatar });
    }
    const url = 'https://music.youtube.com/youtubei/v1/account/account_menu?alt=json' + (apiKey ? '&key=' + apiKey : '');
    const res = await fetch(url, {
      method: 'POST',
      credentials: 'include',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ context })
    });
    const data = await res.json();
    const header = data?.actions?.[0]?.openPopupAction?.popup?.multiPageMenuRenderer?.header?.activeAccountHeaderRenderer;
    const name = header?.accountName?.runs?.[0]?.text || '';
    const email = header?.email?.runs?.[0]?.text || header?.channelHandle?.runs?.[0]?.text || '';
    const avatar = header?.accountPhoto?.thumbnails?.slice(-1)?.[0]?.url || document.querySelector('ytmusic-settings-button img')?.src || '';
    return JSON.stringify({ name, email, avatar });
  } catch (e) {
    const fallbackAvatar = document.querySelector('ytmusic-settings-button img')?.src || '';
    return JSON.stringify({ name: '', email: '', avatar: fallbackAvatar });
  }
})()"#;

    let val = eval_in_ytm(app, profile_js).await;
    if let Some(json_str) = val.as_str() {
        if let Ok(parsed) = serde_json::from_str::<Value>(json_str) {
            return json!({
                "name": parsed.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                "email": parsed.get("email").and_then(|v| v.as_str()).unwrap_or(""),
                "avatar": parsed.get("avatar").and_then(|v| v.as_str()).unwrap_or("")
            });
        }
    }
    json!({ "name": "", "email": "", "avatar": "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_eleven_char_video_ids() {
        assert!(is_valid_video_id("dQw4w9WgXcQ"));
        assert!(is_valid_video_id("abc_DEF-123"));
        assert!(!is_valid_video_id("short"));
        assert!(!is_valid_video_id("toolongvideoid123"));
        assert!(!is_valid_video_id("bad!char?12"));
    }
}
