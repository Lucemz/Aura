use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager, Runtime, Url};
#[cfg(windows)]
use tokio::sync::oneshot;

use crate::core::config::{self, YOUTUBE_MUSIC_HOME_URL};
use crate::core::crypto;
use crate::ui::window::AppState;

pub const LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Fnext%3Dhttps%253A%252F%252Fmusic.youtube.com%252F";
const SESSION_SCRIPT: &str = include_str!("../../../../shared/session.js");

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

pub async fn sign_in_to_youtube_music<R: Runtime>(app: &AppHandle<R>) -> bool {
    let state = app.state::<AppState>();
    let _guard = state.session_action.lock().await;
    let Some(player) = app.get_webview("ytm") else {
        return false;
    };
    // Keep the entire sign-in flow in the existing WebView2 profile.
    player.navigate(Url::parse(LOGIN_URL).unwrap()).is_ok()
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
