use std::fs;
use std::path::{Path, PathBuf};

pub const YOUTUBE_MUSIC_HOME_URL: &str = "https://music.youtube.com";
pub const TOP_BAR_HEIGHT: f64 = 40.0;

pub const WINDOWS_EDGE_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";

/// Low-RAM WebView2 browser flags shared identically across both child webviews
/// so Edge WebView2 uses a single shared browser and GPU process.
#[cfg(target_os = "windows")]
pub const WEBVIEW2_LOW_RAM_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,MediaRouter,OptimizationHints,InterestFeedContentSuggestions --disk-cache-size=52428800 --media-cache-size=52428800 --disable-background-networking --disable-sync --autoplay-policy=no-user-gesture-required";

pub mod spotify {
    pub const CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
    pub const CALLBACK_PORT: u16 = 8898;
    pub const REDIRECT_URI: &str = "http://127.0.0.1:8898/login";
    pub const SCOPES: &str = "user-library-read playlist-read-private playlist-read-collaborative user-read-private user-read-email streaming";

    pub mod graphql_hashes {
        pub const PROFILE_ATTRIBUTES: &str =
            "53bcb064f6cd18c23f752bc324a791194d20df612d8e1239c735144ab0399ced";
        pub const FETCH_LIBRARY_TRACKS: &str =
            "087278b20b743578a6262c2b0b4bcd20d879c503cc359a2285baf083ef944240";
        pub const FETCH_PLAYLIST: &str =
            "bb67e0af06e8d6f52b531f97468ee4acd44cd0f82b988e15c2ea47b1148efc77";
    }
}

/// Returns `%APPDATA%\Aura` on Windows (or platform config dir + `Aura` elsewhere), ensuring `0o700` on Unix.
pub fn app_support_directory() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Aura");
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    dir
}

pub fn spotify_token_file() -> PathBuf {
    app_support_directory().join("spotify-oauth-token.json")
}

pub fn google_cookies_cache_file() -> PathBuf {
    app_support_directory().join("google-cookies.json")
}

pub fn chrome_auth_profile_dir() -> PathBuf {
    let dir = app_support_directory().join("chrome-auth-profile");
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }
    dir
}

pub fn webview2_data_dir() -> PathBuf {
    let dir = app_support_directory().join("webview2");
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }
    dir
}

pub fn settings_file() -> PathBuf {
    app_support_directory().join("aura-settings.json")
}

/// Writes sensitive local state atomically with restricted permissions where supported.
pub fn write_secure_file(path: &Path, data: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, data).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::write(path, data);
            let _ = fs::remove_file(&tmp);
        }
    }
}

pub fn is_spanish_system() -> bool {
    sys_locale::get_locale()
        .map(|l| l.to_lowercase().starts_with("es"))
        .unwrap_or(false)
}
