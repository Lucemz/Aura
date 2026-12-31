use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager, Runtime, Url};
#[cfg(windows)]
use tokio::sync::oneshot;

use crate::core::config::{self, YOUTUBE_MUSIC_HOME_URL};
use crate::core::crypto;
use crate::ui::window::AppState;

// Use the same Music template and account handoff as YouTube Music's Sign in link.
pub const LOGIN_URL: &str = concat!(
    "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&uilel=3&passive=true",
    "&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue",
    "%26app%3Ddesktop%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F",
    "%26feature%3Dsign_in_button"
);
const SESSION_SCRIPT: &str = include_str!("../../../../shared/session.js");

fn is_cookie_mismatch(url: &Url) -> bool {
    url.origin().ascii_serialization() == "https://accounts.google.com"
        && url.path().trim_end_matches('/') == "/CookieMismatch"
}

pub fn is_music(url: &Url) -> bool {
    url.origin().ascii_serialization() == YOUTUBE_MUSIC_HOME_URL
}

pub fn is_login(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "accounts.google.com"
                    | "accounts.youtube.com"
                    | "consent.google.com"
                    | "consent.youtube.com"
                    | "www.youtube.com"
                    | "youtube.com"
            )
        )
}

pub async fn session<R: Runtime>(app: &AppHandle<R>) -> &'static str {
    let Some(player) = app.get_webview("ytm") else {
        return "checking";
    };
    if player.url().is_ok_and(|url| is_cookie_mismatch(&url)) {
        return "cookieMismatch";
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    if player
        .eval_with_callback(SESSION_SCRIPT, move |value| {
            let _ = tx.try_send(value);
        })
        .is_err()
    {
        return "checking";
    }
    let Ok(Some(raw)) = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await else {
        return "checking";
    };
    match serde_json::from_str::<String>(&raw).as_deref() {
        Ok("active") => "active",
        Ok("offline") => "offline",
        Ok("signedOut") => "signedOut",
        Ok("signingIn") => "signingIn",
        _ => "checking",
    }
}

pub fn build_sapisid_hash_header<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    let player = app.get_webview("ytm")?;
    if !is_music(&player.url().ok()?) {
        return None;
    }
    let cookies = player
        .cookies_for_url(Url::parse(YOUTUBE_MUSIC_HOME_URL).ok()?)
        .ok()?;
    let sapisid = cookies
        .iter()
        .find(|cookie| {
            matches!(cookie.name(), "SAPISID" | "__Secure-3PAPISID") && !cookie.value().is_empty()
        })?
        .value();
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let hash = crypto::sha1_hex(&format!("{ts} {sapisid} https://music.youtube.com"));
    Some(format!(
        "SAPISIDHASH {ts}_{hash} SAPISID1PHASH {ts}_{hash} SAPISID3PHASH {ts}_{hash}"
    ))
}

pub async fn sign_in_to_youtube_music<R: Runtime>(app: &AppHandle<R>, reset_cookies: bool) -> bool {
    let state = app.state::<AppState>();
    let _guard = state.session_action.lock().await;
    let Some(player) = app.get_webview("ytm") else {
        return false;
    };
    if reset_cookies {
        // A stale UI or a navigation alone must never sign the user out.
        if !player.url().is_ok_and(|url| is_cookie_mismatch(&url)) {
            return false;
        }
    }
    #[cfg(windows)]
    if reset_cookies
        || (config::google_cookies_cache_file().is_file() && session(app).await == "signedOut")
    {
        if repair_login_cookies(&player, reset_cookies).await.is_err() {
            return false;
        }
    }
    player.navigate(Url::parse(LOGIN_URL).unwrap()).is_ok()
}

#[cfg(windows)]
pub(crate) async fn repair_login_cookies<R: Runtime>(
    player: &tauri::Webview<R>,
    reset: bool,
) -> Result<(), String> {
    // WebView2 queues deletes. Wait for a fresh snapshot before starting ServiceLogin.
    tokio::time::timeout(Duration::from_secs(5), async {
        while remove_login_cookies(player, reset).await? {
            tokio::time::sleep(Duration::from_millis(75)).await;
        }
        Ok(())
    })
    .await
    .map_err(|err| err.to_string())?
}

#[cfg(windows)]
fn clean_snapshot(
    manager: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CookieManager,
    list: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CookieList,
    reset: bool,
) -> windows::core::Result<bool> {
    use webview2_com::take_pwstr;
    use windows::core::PWSTR;

    let mut count = 0;
    let mut removed = false;
    let mut hosts = std::collections::HashMap::new();
    // Keep the original COM objects. Converting to cookie::Cookie strips the leading dot.
    unsafe {
        list.Count(&mut count)?;
        for i in 0..count {
            let cookie = list.GetValueAtIndex(i)?;
            let mut domain = PWSTR::null();
            cookie.Domain(&mut domain)?;
            let domain = take_pwstr(domain);
            if reset {
                if matches!(
                    domain.trim_start_matches('.'),
                    "google.com" | "accounts.google.com" | "youtube.com"
                        | "accounts.youtube.com" | "www.youtube.com" | "music.youtube.com"
                ) {
                    manager.DeleteCookie(&cookie)?;
                    removed = true;
                }
                continue;
            }

            // Aura 2.2.2 duplicated domain cookies onto these pairs of bare hosts.
            // Leave genuine domain cookies, unpaired host cookies and __Host- cookies alone.
            let site = match domain.as_str() {
                "google.com" | "accounts.google.com" => "google.com",
                "youtube.com" | "music.youtube.com" => "youtube.com",
                _ => continue,
            };
            let mut name = PWSTR::null();
            cookie.Name(&mut name)?;
            let name = take_pwstr(name);
            if name.starts_with("__Host-") {
                continue;
            }
            let mut path = PWSTR::null();
            cookie.Path(&mut path)?;
            let key = (site, name, take_pwstr(path));
            if let Some((other_domain, other)) = hosts.remove(&key) {
                if other_domain != domain {
                    manager.DeleteCookie(&other)?;
                    manager.DeleteCookie(&cookie)?;
                    removed = true;
                }
            } else {
                hosts.insert(key, (domain, cookie));
            }
        }
    }
    Ok(removed)
}

#[cfg(windows)]
async fn remove_login_cookies<R: Runtime>(
    player: &tauri::Webview<R>,
    reset: bool,
) -> Result<bool, String> {
    use webview2_com::{GetCookiesCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2_2};
    use windows::core::{Interface, PCWSTR};

    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    player
        .with_webview(move |view| {
            let start = || unsafe {
                let webview: ICoreWebView2_2 = view.controller().CoreWebView2()?.cast()?;
                let manager = webview.CookieManager()?;
                let delete = manager.clone();
                let done = tx.clone();
                manager.GetCookies(
                    PCWSTR::null(),
                    &GetCookiesCompletedHandler::create(Box::new(move |status, list| {
                        let result = status.and_then(|_| {
                            let list = list.ok_or_else(windows::core::Error::empty)?;
                            clean_snapshot(&delete, &list, reset)
                        });
                        let _ = done.try_send(result);
                        Ok(())
                    })),
                )
            };
            if let Err(err) = start() {
                let _ = tx.try_send(Err(err));
            }
        })
        .map_err(|err| err.to_string())?;
    rx.recv()
        .await
        .ok_or("Cookie manager unavailable")?
        .map_err(|err| err.to_string())
}

#[cfg(windows)]
async fn clear_player_cookies<R: Runtime>(player: &tauri::Webview<R>) -> Result<(), String> {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_2;
    use windows::core::Interface;
    let (tx, rx) = oneshot::channel();
    player
        .with_webview(move |view| {
            // COM operations must stay on the WebView2 thread. Keep the UI's local storage intact.
            let clear = || unsafe {
                let webview: ICoreWebView2_2 = view.controller().CoreWebView2()?.cast()?;
                webview.CookieManager()?.DeleteAllCookies()
            };
            let _ = tx.send(clear().map_err(|err| err.to_string()));
        })
        .map_err(|err| err.to_string())?;
    rx.await.map_err(|err| err.to_string())?
}

pub async fn clear_youtube_session<R: Runtime>(app: &AppHandle<R>) -> Result<bool, String> {
    let state = app.state::<AppState>();
    let _guard = state.session_action.lock().await;
    let player = app.get_webview("ytm").ok_or("Player unavailable")?;
    #[cfg(windows)]
    clear_player_cookies(&player).await?;
    #[cfg(not(windows))]
    player
        .clear_all_browsing_data()
        .map_err(|err| err.to_string())?;
    // Legacy files are never read or replayed. Remove them on explicit logout.
    let _ = std::fs::remove_file(config::google_cookies_cache_file());
    let _ = std::fs::remove_dir_all(config::app_support_directory().join("chrome-auth-profile"));
    player
        .navigate(Url::parse(YOUTUBE_MUSIC_HOME_URL).unwrap())
        .map_err(|err| err.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_recovery_requires_the_google_error_page() {
        assert!(is_cookie_mismatch(&Url::parse("https://accounts.google.com/CookieMismatch?hl=es").unwrap()));
        for url in [
            LOGIN_URL,
            "https://accounts.google.com/v3/signin/identifier?next=/CookieMismatch",
            "https://accounts.google.com.invalid/CookieMismatch",
            "http://accounts.google.com/CookieMismatch",
            "https://accounts.google.com:8080/CookieMismatch",
        ] {
            assert!(!is_cookie_mismatch(&Url::parse(url).unwrap()));
        }
    }

    #[test]
    fn login_returns_through_youtube_to_music() {
        let login = Url::parse(LOGIN_URL).unwrap();
        let params: std::collections::HashMap<_, _> = login.query_pairs().collect();
        assert_eq!(params["ltmpl"], "music");
        let handoff = Url::parse(&params["continue"]).unwrap();
        assert!(is_login(&handoff));
        assert_eq!(handoff.path(), "/signin");
        let params: std::collections::HashMap<_, _> = handoff.query_pairs().collect();
        assert_eq!(params["action_handle_signin"], "true");
        assert_eq!(params["next"], "https://music.youtube.com/");
    }

    #[test]
    fn only_music_origin_can_run_player_actions() {
        assert!(is_music(
            &Url::parse("https://music.youtube.com/library").unwrap()
        ));
        for url in [
            "http://music.youtube.com",
            "https://music.youtube.com.example.org",
            "https://music.youtube.com:9000",
            LOGIN_URL,
        ] {
            assert!(!is_music(&Url::parse(url).unwrap()));
        }
    }

    #[test]
    fn login_requires_an_exact_https_host() {
        assert!(is_login(&Url::parse(LOGIN_URL).unwrap()));
        for url in [
            "https://example.org/?next=accounts.google.com",
            "https://examplegoogle.com",
            "http://accounts.google.com",
            "https://accounts.google.com:9000",
        ] {
            assert!(!is_login(&Url::parse(url).unwrap()));
        }
    }
}
