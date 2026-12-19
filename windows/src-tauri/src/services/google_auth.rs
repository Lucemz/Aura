use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::webview::Cookie;
use tauri::{AppHandle, Manager, Runtime, Url};
use tokio_tungstenite::tungstenite::Message;

use crate::core::config::{self, YOUTUBE_MUSIC_HOME_URL};
use crate::core::crypto;
use crate::ui::window::{emit_auth_changed, AppState};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CachedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default = "default_path")]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(rename = "httpOnly", default)]
    pub http_only: bool,
    #[serde(default)]
    pub expires: f64,
}

fn default_path() -> String {
    "/".to_string()
}

pub fn restore_cached_cookies<R: Runtime>(app: &AppHandle<R>) -> bool {
    let path = config::google_cookies_cache_file();
    let Ok(raw) = fs::read(&path) else {
        return false;
    };
    let Ok(cookies) = serde_json::from_slice::<Vec<CachedCookie>>(&raw) else {
        return false;
    };
    if cookies.is_empty() {
        return false;
    }
    inject_cookies_into_ytm(app, &cookies)
}

pub fn inject_cookies_into_ytm<R: Runtime>(
    app: &AppHandle<R>,
    cookies: &[CachedCookie],
) -> bool {
    let Some(ytm) = app.get_webview("ytm") else {
        return false;
    };
    let mut injected = false;
    for c in cookies {
        if c.name.is_empty() || c.domain.is_empty() {
            continue;
        }
        let mut builder = Cookie::build((c.name.clone(), c.value.clone()))
            .domain(c.domain.clone())
            .path(if c.path.is_empty() {
                "/".to_string()
            } else {
                c.path.clone()
            })
            .secure(c.secure)
            .http_only(c.http_only);

        let _ = &mut builder;
        if ytm.set_cookie(builder.build()).is_ok() {
            injected = true;
        }
    }
    injected
}

pub fn get_sapisid<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let ytm = app.get_webview("ytm")?;
    let url = Url::parse(YOUTUBE_MUSIC_HOME_URL).ok()?;
    let cookies = ytm.cookies_for_url(url).ok()?;
    for c in cookies {
        let name = c.name();
        if name == "SAPISID" || name == "__Secure-3PAPISID" {
            let val = c.value().to_string();
            if !val.is_empty() {
                return Some(val);
            }
        }
    }
    None
}

pub fn build_sapisid_hash_header<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let sapisid = get_sapisid(app)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let hash = crypto::sha1_hex(&format!("{ts} {sapisid} https://music.youtube.com"));
    Some(format!(
        "SAPISIDHASH {ts}_{hash} SAPISID1PHASH {ts}_{hash} SAPISID3PHASH {ts}_{hash}"
    ))
}

pub fn clear_youtube_session<R: Runtime>(app: &AppHandle<R>) {
    let _ = fs::remove_file(config::google_cookies_cache_file());
    let _ = fs::remove_dir_all(config::chrome_auth_profile_dir());
    if let Some(ytm) = app.get_webview("ytm") {
        let _ = ytm.clear_all_browsing_data();
        let _ = ytm.reload();
    }
    emit_auth_changed(app);
}

pub async fn sign_in_to_youtube_music<R: Runtime>(app: &AppHandle<R>) -> bool {
    let ok = authenticate_via_external_browser(app).await;
    if ok {
        if let Some(ytm) = app.get_webview("ytm") {
            if let Ok(url) = Url::parse(YOUTUBE_MUSIC_HOME_URL) {
                let _ = ytm.navigate(url);
            }
        }
        emit_auth_changed(app);
    }
    ok
}

pub async fn authenticate_via_external_browser<R: Runtime>(app: &AppHandle<R>) -> bool {
    let state = app.state::<AppState>();
    if state
        .is_authenticating_google
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return false;
    }

    struct ResetFlag<'a>(&'a AtomicBool);
    impl Drop for ResetFlag<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _reset = ResetFlag(&state.is_authenticating_google);

    let Some(browser_path) = find_compatible_browser() else {
        return false;
    };

    let profile_dir = config::chrome_auth_profile_dir();
    let _ = fs::create_dir_all(&profile_dir);

    let debug_port: u16 = 19300 + (rand::random::<u16>() % 600);
    let hl = if config::is_spanish_system() {
        "es"
    } else {
        "en"
    };
    let login_url = format!(
        "https://accounts.google.com/ServiceLogin?service=youtube&uilel=3&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26hl%3D{hl}%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F%26feature%3Dsign_in_button&hl={hl}"
    );

    let mut child = match Command::new(&browser_path)
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg(format!("--remote-debugging-port={debug_port}"))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--window-size=560,740")
        .arg(format!("--app={login_url}"))
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    for _ in 0..180 {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;

        let list_url = format!("http://127.0.0.1:{debug_port}/json");
        let Ok(resp) = client.get(&list_url).send().await else {
            continue;
        };
        let Ok(targets) = resp.json::<Vec<Value>>().await else {
            continue;
        };

        let Some(ws_url) = targets.iter().find_map(|t| {
            let is_page = t.get("type").and_then(|v| v.as_str()) == Some("page");
            let current_url = t.get("url").and_then(|v| v.as_str())?;
            let ws = t.get("webSocketDebuggerUrl").and_then(|v| v.as_str())?;
            if is_page && current_url.starts_with("https://music.youtube.com") {
                Some(ws.to_string())
            } else {
                None
            }
        }) else {
            continue;
        };

        if let Some(cookies) = fetch_cookies_via_cdp(&ws_url).await {
            let has_sapisid = cookies.iter().any(|c| {
                (c.name == "SAPISID" || c.name == "__Secure-3PAPISID")
                    && c.domain.contains("youtube.com")
            });
            if has_sapisid {
                if let Ok(serialized) = serde_json::to_vec_pretty(&cookies) {
                    config::write_secure_file(&config::google_cookies_cache_file(), &serialized);
                }
                inject_cookies_into_ytm(app, &cookies);
                let _ = child.kill();
                let _ = child.wait();
                return true;
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    false
}

async fn fetch_cookies_via_cdp(ws_url: &str) -> Option<Vec<CachedCookie>> {
    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url).await.ok()?;
    let cmd = r#"{"id":1,"method":"Network.getAllCookies","params":{}}"#;
    ws.send(Message::Text(cmd.to_string())).await.ok()?;

    let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .ok()??
        .ok()?;
    let Message::Text(text) = msg else {
        return None;
    };

    let json: Value = serde_json::from_str(&text).ok()?;
    let cookies = json
        .get("result")?
        .get("cookies")?
        .as_array()?;

    let mut out = Vec::new();
    for item in cookies {
        let domain = item.get("domain").and_then(|v| v.as_str()).unwrap_or("");
        if !domain.contains("youtube.com") && !domain.contains("google.com") {
            continue;
        }
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(value) = item.get("value").and_then(|v| v.as_str()) else {
            continue;
        };
        out.push(CachedCookie {
            name: name.to_string(),
            value: value.to_string(),
            domain: domain.to_string(),
            path: item
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("/")
                .to_string(),
            secure: item.get("secure").and_then(|v| v.as_bool()).unwrap_or(false),
            http_only: item
                .get("httpOnly")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            expires: item.get("expires").and_then(|v| v.as_f64()).unwrap_or(0.0),
        });
    }
    Some(out)
}

fn find_compatible_browser() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let mut candidates = Vec::new();
        for env_key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                let b = PathBuf::from(base);
                candidates.push(b.join("Google\\Chrome\\Application\\chrome.exe"));
                candidates.push(b.join("Microsoft\\Edge\\Application\\msedge.exe"));
                candidates.push(b.join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"));
            }
        }
        return candidates.into_iter().find(|p| p.is_file());
    }

    #[cfg(not(target_os = "windows"))]
    {
        let candidates = [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ];
        candidates
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }
}
