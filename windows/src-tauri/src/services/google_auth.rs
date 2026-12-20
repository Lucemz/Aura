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
    #[serde(rename = "sameSite", default)]
    pub same_site: Option<String>,
}

fn default_path() -> String {
    "/".to_string()
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Expands a CDP cookie domain into the concrete host domains required by `wry`'s WebView2
/// `set_cookie` wrapper (`cookie::Cookie::domain()` strips leading `.`, so WebView2's
/// `CreateCookie` creates host-only cookies unless explicitly scoped to subdomains like
/// `music.youtube.com` and `accounts.google.com`).
pub fn target_domains_for_webview2(raw_domain: &str, cookie_name: &str) -> Vec<String> {
    let trimmed = raw_domain.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let bare = trimmed.trim_start_matches('.');
    if bare.is_empty() {
        return Vec::new();
    }
    if cookie_name.starts_with("__Host-") {
        return vec![bare.to_string()];
    }
    if trimmed.starts_with('.') {
        match bare.to_ascii_lowercase().as_str() {
            "youtube.com" => vec!["music.youtube.com".to_string(), "youtube.com".to_string()],
            "google.com" => vec!["accounts.google.com".to_string(), "google.com".to_string()],
            _ => vec![bare.to_string()],
        }
    } else {
        vec![bare.to_string()]
    }
}

/// Converts a `CachedCookie` into a `tauri::webview::Cookie<'static>` for a specific target domain,
/// preserving `Max-Age`, `SameSite`, `Secure`, `HttpOnly`, and `Path`.
pub fn build_webview_cookie_for_domain(c: &CachedCookie, domain: &str) -> Option<Cookie<'static>> {
    if c.name.is_empty() || domain.is_empty() {
        return None;
    }

    let path = if c.path.is_empty() { "/" } else { &c.path };
    let is_host_prefix = c.name.starts_with("__Host-");
    let is_secure = c.secure || is_host_prefix || c.name.starts_with("__Secure-");

    let value_safe_for_header = !c.name.contains([';', '=', '\r', '\n'])
        && !c.value.contains([';', '\r', '\n'])
        && !path.contains([';', '\r', '\n'])
        && !domain.contains([';', '\r', '\n']);

    if value_safe_for_header {
        let mut header = format!("{}={}; Path={}; Domain={}", c.name, c.value, path, domain);
        if c.expires > 0.0 {
            let remaining = (c.expires.floor() as i64) - now_unix_secs();
            if remaining > 0 {
                header.push_str(&format!("; Max-Age={remaining}"));
            }
        }
        if is_secure {
            header.push_str("; Secure");
        }
        if c.http_only {
            header.push_str("; HttpOnly");
        }
        if let Some(ref ss) = c.same_site {
            match ss.to_ascii_lowercase().as_str() {
                "none" if is_secure => header.push_str("; SameSite=None"),
                "lax" => header.push_str("; SameSite=Lax"),
                "strict" => header.push_str("; SameSite=Strict"),
                _ => {}
            }
        }
        if let Ok(parsed) = Cookie::parse(header) {
            return Some(parsed);
        }
    }

    let builder = Cookie::build((c.name.clone(), c.value.clone()))
        .domain(domain.to_string())
        .path(path.to_string())
        .secure(is_secure)
        .http_only(c.http_only);
    Some(builder.build())
}

pub fn build_webview_cookie(c: &CachedCookie) -> Option<Cookie<'static>> {
    let domains = target_domains_for_webview2(&c.domain, &c.name);
    let first = domains.first()?;
    build_webview_cookie_for_domain(c, first)
}

fn read_cached_cookies_file() -> Vec<CachedCookie> {
    let path = config::google_cookies_cache_file();
    let Ok(raw) = fs::read(&path) else {
        return Vec::new();
    };
    serde_json::from_slice::<Vec<CachedCookie>>(&raw).unwrap_or_default()
}

pub fn restore_cached_cookies<R: Runtime>(app: &AppHandle<R>) -> bool {
    let cookies = read_cached_cookies_file();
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
        for domain in target_domains_for_webview2(&c.domain, &c.name) {
            if let Some(cookie) = build_webview_cookie_for_domain(c, &domain) {
                if ytm.set_cookie(cookie).is_ok() {
                    injected = true;
                }
            }
        }
    }
    injected
}

pub fn get_sapisid<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    if let Some(ytm) = app.get_webview("ytm") {
        if let Ok(url) = Url::parse(YOUTUBE_MUSIC_HOME_URL) {
            if let Ok(cookies) = ytm.cookies_for_url(url) {
                for c in cookies {
                    let name = c.name();
                    if name == "SAPISID" || name == "__Secure-3PAPISID" {
                        let val = c.value().to_string();
                        if !val.is_empty() {
                            return Some(val);
                        }
                    }
                }
            }
        }
    }

    // Fallback to persisted cookie cache in case WebView2 is still settling during startup.
    let now = now_unix_secs() as f64;
    for c in read_cached_cookies_file() {
        if (c.name == "SAPISID" || c.name == "__Secure-3PAPISID")
            && c.domain.contains("youtube.com")
            && !c.value.is_empty()
            && (c.expires <= 0.0 || c.expires > now)
        {
            return Some(c.value);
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

fn cleanup_old_auth_sessions(base_dir: &PathBuf) {
    if let Ok(entries) = fs::read_dir(base_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with("session-") {
                        let _ = fs::remove_dir_all(&path);
                    }
                }
            }
        }
    }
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

    // Use a fresh per-attempt user-data-dir so lingering Chrome/Edge background processes
    // never hijack the launch and ignore `--remote-debugging-port`.
    let base_profile_dir = config::chrome_auth_profile_dir();
    cleanup_old_auth_sessions(&base_profile_dir);
    let session_dir = base_profile_dir.join(format!("session-{}", crypto::random_hex(6)));
    let _ = fs::create_dir_all(&session_dir);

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
        .arg(format!("--user-data-dir={}", session_dir.display()))
        .arg(format!("--remote-debugging-port={debug_port}"))
        .arg("--remote-allow-origins=*")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-background-mode")
        .arg("--no-service-autorun")
        .arg("--disable-extensions")
        .arg("--window-size=560,740")
        .arg(format!("--app={login_url}"))
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            let _ = fs::remove_dir_all(&session_dir);
            return false;
        }
    };

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut authenticated = false;
    let mut cdp_seen = false;
    let mut consecutive_cdp_misses = 0u32;

    for tick in 0..240 {
        tokio::time::sleep(Duration::from_secs(1)).await;

        let list_url = format!("http://127.0.0.1:{debug_port}/json/list");
        let targets_res = client.get(&list_url).send().await;

        let targets = match targets_res {
            Ok(resp) => match resp.json::<Vec<Value>>().await {
                Ok(t) => {
                    cdp_seen = true;
                    consecutive_cdp_misses = 0;
                    t
                }
                Err(_) => {
                    consecutive_cdp_misses += 1;
                    Vec::new()
                }
            },
            Err(_) => {
                consecutive_cdp_misses += 1;
                // Only bail if the launcher exited AND CDP is unreachable (or never came up).
                if let Ok(Some(_)) = child.try_wait() {
                    if cdp_seen || tick >= 4 {
                        break;
                    }
                }
                if cdp_seen && consecutive_cdp_misses >= 3 {
                    break;
                }
                continue;
            }
        };

        let on_youtube_music = targets.iter().find_map(|t| {
            let is_page = t.get("type").and_then(|v| v.as_str()) == Some("page");
            let current_url = t.get("url").and_then(|v| v.as_str())?;
            let ws = t.get("webSocketDebuggerUrl").and_then(|v| v.as_str())?;
            if is_page && current_url.starts_with("https://music.youtube.com") {
                Some(ws.to_string())
            } else {
                None
            }
        });

        let Some(page_ws_url) = on_youtube_music else {
            continue;
        };

        // Prefer browser-level CDP endpoint for Storage.getCookies, with page target fallback.
        let browser_ws_url = fetch_browser_ws_url(&client, debug_port).await;
        let cookies = match browser_ws_url.as_deref() {
            Some(bws) => match fetch_cookies_via_cdp(bws).await {
                Some(c) if !c.is_empty() => Some(c),
                _ => fetch_cookies_via_cdp(&page_ws_url).await,
            },
            None => fetch_cookies_via_cdp(&page_ws_url).await,
        };

        if let Some(cookies) = cookies {
            let has_sapisid = cookies.iter().any(|c| {
                (c.name == "SAPISID" || c.name == "__Secure-3PAPISID")
                    && c.domain.contains("youtube.com")
                    && !c.value.is_empty()
            });
            if has_sapisid {
                if let Ok(serialized) = serde_json::to_vec_pretty(&cookies) {
                    config::write_secure_file(&config::google_cookies_cache_file(), &serialized);
                }
                inject_cookies_into_ytm(app, &cookies);
                if let Some(bws) = browser_ws_url.as_deref() {
                    close_browser_via_cdp(bws).await;
                } else {
                    close_browser_via_cdp(&page_ws_url).await;
                }
                authenticated = true;
                break;
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    tokio::time::sleep(Duration::from_millis(250)).await;
    let _ = fs::remove_dir_all(&session_dir);
    authenticated
}

async fn fetch_browser_ws_url(client: &reqwest::Client, debug_port: u16) -> Option<String> {
    let url = format!("http://127.0.0.1:{debug_port}/json/version");
    let resp = client.get(&url).send().await.ok()?;
    let json: Value = resp.json().await.ok()?;
    json.get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

async fn close_browser_via_cdp(ws_url: &str) {
    if let Ok((mut ws, _)) = tokio_tungstenite::connect_async(ws_url).await {
        let cmd = r#"{"id":99,"method":"Browser.close","params":{}}"#;
        let _ = ws.send(Message::Text(cmd.to_string())).await;
        let _ = tokio::time::timeout(Duration::from_secs(1), ws.next()).await;
    }
}

async fn send_cdp_cookie_command(ws_url: &str, method: &str) -> Option<Vec<Value>> {
    let (mut ws, _) = tokio_tungstenite::connect_async(ws_url).await.ok()?;
    let cmd = format!(r#"{{"id":1,"method":"{method}","params":{{}}}}"#);
    ws.send(Message::Text(cmd)).await.ok()?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let msg = tokio::time::timeout(remaining, ws.next())
            .await
            .ok()??
            .ok()?;
        let Message::Text(text) = msg else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if json.get("id").and_then(|v| v.as_u64()) != Some(1) {
            continue;
        }
        return json
            .get("result")?
            .get("cookies")?
            .as_array()
            .cloned();
    }
}

async fn fetch_cookies_via_cdp(ws_url: &str) -> Option<Vec<CachedCookie>> {
    let cookies = match send_cdp_cookie_command(ws_url, "Storage.getCookies").await {
        Some(list) if !list.is_empty() => list,
        _ => send_cdp_cookie_command(ws_url, "Network.getAllCookies").await?,
    };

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
            same_site: item
                .get("sameSite")
                .and_then(|v| v.as_str())
                .map(str::to_string),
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
                candidates.push(b.join("Vivaldi\\Application\\vivaldi.exe"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_wildcard_youtube_and_google_domains_for_webview2() {
        assert_eq!(
            target_domains_for_webview2(".youtube.com", "SAPISID"),
            vec!["music.youtube.com", "youtube.com"]
        );
        assert_eq!(
            target_domains_for_webview2(".google.com", "SID"),
            vec!["accounts.google.com", "google.com"]
        );
        assert_eq!(
            target_domains_for_webview2("music.youtube.com", "YSC"),
            vec!["music.youtube.com"]
        );
    }

    #[test]
    fn builds_persistent_google_cookie_with_attributes() {
        let future_ts = (now_unix_secs() + 86_400) as f64;
        let cached = CachedCookie {
            name: "__Secure-3PAPISID".to_string(),
            value: "abc123/XYZ".to_string(),
            domain: ".youtube.com".to_string(),
            path: "/".to_string(),
            secure: true,
            http_only: false,
            expires: future_ts,
            same_site: Some("None".to_string()),
        };

        let cookie = build_webview_cookie(&cached).expect("cookie builds");
        assert_eq!(cookie.name(), "__Secure-3PAPISID");
        assert_eq!(cookie.value(), "abc123/XYZ");
        assert_eq!(cookie.domain(), Some("music.youtube.com"));
        assert_eq!(cookie.secure(), Some(true));
        assert!(cookie.max_age().is_some());
    }

    #[test]
    fn host_prefix_cookie_keeps_exact_host_domain() {
        let cached = CachedCookie {
            name: "__Host-GAPS".to_string(),
            value: "token123".to_string(),
            domain: "accounts.google.com".to_string(),
            path: "/".to_string(),
            secure: true,
            http_only: true,
            expires: 0.0,
            same_site: Some("Lax".to_string()),
        };

        let cookie = build_webview_cookie(&cached).expect("host cookie builds");
        assert_eq!(cookie.domain(), Some("accounts.google.com"));
        assert_eq!(cookie.secure(), Some(true));
        assert_eq!(cookie.http_only(), Some(true));
    }
}
