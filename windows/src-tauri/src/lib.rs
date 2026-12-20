pub mod core;
pub mod services;
pub mod ui;
pub mod web_engine;

use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime, State, Url, Webview};

use crate::services::{ai_search, google_auth, spotify, ytm};
use crate::ui::window::{self, ensure_ui_webview, AppState};

#[tauri::command]
fn window_minimize<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    if let Some(win) = app.get_window("main") {
        let _ = win.minimize();
    }
    Ok(())
}

#[tauri::command]
fn window_toggle_maximize<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    if let Some(win) = app.get_window("main") {
        let maximized = win.is_maximized().unwrap_or(false);
        if maximized {
            let _ = win.unmaximize();
            return Ok(false);
        } else {
            let _ = win.maximize();
            return Ok(true);
        }
    }
    Ok(false)
}

#[tauri::command]
fn window_close<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    if let Some(win) = app.get_window("main") {
        let _ = win.close();
    }
    Ok(())
}

#[tauri::command]
fn start_window_drag<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    if let Some(win) = app.get_window("main") {
        let _ = win.set_focus();
        let _ = win.start_dragging();
    }
    Ok(())
}

#[tauri::command]
fn set_overlay_expanded<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    expanded: bool,
) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    window::set_overlay_expanded(&app, expanded);
    Ok(())
}

#[tauri::command]
fn webview_go_back<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    if let Some(ytm_wv) = app.get_webview("ytm") {
        let _ = ytm_wv.eval("window.history.back();");
    }
    Ok(())
}

#[tauri::command]
fn webview_go_forward<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    if let Some(ytm_wv) = app.get_webview("ytm") {
        let _ = ytm_wv.eval("window.history.forward();");
    }
    Ok(())
}

#[tauri::command]
fn webview_reload<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    if let Some(ytm_wv) = app.get_webview("ytm") {
        let _ = ytm_wv.reload();
    }
    Ok(())
}

#[tauri::command]
fn webview_load_url<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    url: String,
) -> Result<(), String> {
    ensure_ui_webview(&webview)?;
    let parsed = Url::parse(&url).map_err(|e| e.to_string())?;
    let host = parsed.host_str().unwrap_or("");
    if parsed.scheme() != "https"
        || (!host.ends_with("youtube.com") && !host.ends_with("google.com"))
    {
        return Err("Blocked disallowed URL navigation".to_string());
    }
    if let Some(ytm_wv) = app.get_webview("ytm") {
        let _ = ytm_wv.navigate(parsed);
    }
    Ok(())
}

#[tauri::command]
async fn webview_eval_js<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    code: String,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    Ok(ytm::eval_in_ytm(&app, &code).await)
}

#[tauri::command]
fn ytm_eval_callback<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    req_id: String,
    result: Value,
) -> Result<(), String> {
    if webview.label() != "ytm" {
        return Err("Unauthorized callback webview".to_string());
    }
    ytm::resolve_eval_callback(&app, &req_id, result);
    Ok(())
}

#[tauri::command]
async fn get_youtube_session<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    Ok(google_auth::get_sapisid(&app).is_some())
}

#[tauri::command]
async fn get_user_profile<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    if google_auth::get_sapisid(&app).is_none() {
        return Ok(serde_json::json!({ "loggedIn": false }));
    }
    let profile = ytm::fetch_account_profile(&app).await;
    Ok(serde_json::json!({
        "loggedIn": true,
        "name": profile.get("name").and_then(|v| v.as_str()).unwrap_or(""),
        "email": profile.get("email").and_then(|v| v.as_str()).unwrap_or(""),
        "avatar": profile.get("avatar").and_then(|v| v.as_str()).unwrap_or("")
    }))
}

#[tauri::command]
async fn get_sapisid_auth_header<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
) -> Result<Option<String>, String> {
    ensure_ui_webview(&webview)?;
    Ok(google_auth::build_sapisid_hash_header(&app))
}

#[tauri::command]
async fn open_google_login<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    Ok(google_auth::sign_in_to_youtube_music(&app).await)
}

#[tauri::command]
async fn logout<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    google_auth::clear_youtube_session(&app);
    Ok(true)
}

#[tauri::command]
async fn connect_spotify<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
    force_reauth: Option<bool>,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    Ok(spotify::connect_oauth(
        &state.http_client,
        &state.spotify_state,
        force_reauth.unwrap_or(false),
    )
    .await)
}

#[tauri::command]
async fn get_cached_spotify<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    Ok(spotify::fetch_user_library(&state.http_client, &state.spotify_state, None).await)
}

#[tauri::command]
async fn get_spotify_playlist_tracks<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
    playlist_id: String,
) -> Result<Vec<Value>, String> {
    ensure_ui_webview(&webview)?;
    Ok(spotify::fetch_playlist_tracks(&state.http_client, &state.spotify_state, &playlist_id).await)
}

#[tauri::command]
async fn parse_external_music_url<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
    url: String,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    Ok(spotify::parse_public_spotify_url(&state.http_client, &state.spotify_state, &url).await)
}

#[tauri::command]
async fn search_youtube_music_track<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    title: String,
    artist: String,
) -> Result<Option<Value>, String> {
    ensure_ui_webview(&webview)?;
    Ok(ytm::search_track(&app, &title, &artist).await)
}

#[tauri::command]
fn play_youtube_music_video<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    video_id: String,
) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    Ok(ytm::play_video(&app, &video_id))
}

#[tauri::command]
async fn ai_recommend_songs<R: Runtime>(
    app: AppHandle<R>,
    webview: Webview<R>,
    state: State<'_, AppState>,
    prompt: String,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    Ok(ai_search::recommend_songs(&app, &state.http_client, &state.ai_state, &prompt).await)
}

#[tauri::command]
fn get_ai_api_key<R: Runtime>(webview: Webview<R>) -> Result<String, String> {
    ensure_ui_webview(&webview)?;
    Ok(ai_search::get_api_key())
}

#[tauri::command]
async fn set_ai_api_key<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
    api_key: String,
) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    Ok(ai_search::set_api_key(&state.ai_state, &api_key).await)
}

#[tauri::command]
async fn get_ai_status<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    Ok(ai_search::get_ai_status(&state.http_client, &state.ai_state).await)
}

#[tauri::command]
async fn save_ai_config<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
    model: String,
    api_key: String,
) -> Result<Value, String> {
    ensure_ui_webview(&webview)?;
    Ok(ai_search::save_ai_config(&state.http_client, &state.ai_state, &model, &api_key).await)
}

#[tauri::command]
fn toggle_mini_player<R: Runtime>(app: AppHandle<R>, webview: Webview<R>) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    Ok(window::toggle_mini_player(&app))
}

#[tauri::command]
fn is_mini_player<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    ensure_ui_webview(&webview)?;
    let mini = state.is_mini_player.lock().map(|g| *g).unwrap_or(false);
    Ok(mini)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::new())
        .setup(|app| {
            window::setup_main_window(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            window_minimize,
            window_toggle_maximize,
            window_close,
            start_window_drag,
            set_overlay_expanded,
            webview_go_back,
            webview_go_forward,
            webview_reload,
            webview_load_url,
            webview_eval_js,
            ytm_eval_callback,
            get_youtube_session,
            get_user_profile,
            get_sapisid_auth_header,
            open_google_login,
            logout,
            connect_spotify,
            get_cached_spotify,
            get_spotify_playlist_tracks,
            parse_external_music_url,
            search_youtube_music_track,
            play_youtube_music_video,
            ai_recommend_songs,
            get_ai_api_key,
            set_ai_api_key,
            get_ai_status,
            save_ai_config,
            toggle_mini_player,
            is_mini_player,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aura Windows application");
}
