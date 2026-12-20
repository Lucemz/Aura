use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::utils::config::Color;
use tauri::webview::WebviewBuilder;
use tauri::window::WindowBuilder;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Runtime,
    Url, WebviewUrl, WindowEvent,
};
use tokio::sync::oneshot;

use crate::core::config::{self, TOP_BAR_HEIGHT, WINDOWS_EDGE_USER_AGENT, YOUTUBE_MUSIC_HOME_URL};
use crate::services::ai_search::AISearchState;
use crate::services::google_auth;
use crate::services::spotify::SpotifyServiceState;
use crate::web_engine::scripts::{UI_BRIDGE_INJECTION_JS, YOUTUBE_MUSIC_ENHANCER_JS};

#[derive(Clone, Copy, Debug)]
pub struct SavedBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

pub struct AppState {
    pub overlay_expanded: Mutex<bool>,
    pub is_mini_player: Mutex<bool>,
    pub previous_bounds: Mutex<Option<SavedBounds>>,
    pub pending_evals: Mutex<HashMap<String, oneshot::Sender<serde_json::Value>>>,
    pub is_authenticating_google: AtomicBool,
    pub spotify_state: Arc<SpotifyServiceState>,
    pub ai_state: Arc<AISearchState>,
    pub http_client: reqwest::Client,
}

impl AppState {
    pub fn new() -> Self {
        let http_client = reqwest::Client::builder()
            .user_agent(WINDOWS_EDGE_USER_AGENT)
            .timeout(Duration::from_secs(25))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            overlay_expanded: Mutex::new(false),
            is_mini_player: Mutex::new(false),
            previous_bounds: Mutex::new(None),
            pending_evals: Mutex::new(HashMap::new()),
            is_authenticating_google: AtomicBool::new(false),
            spotify_state: Arc::new(SpotifyServiceState::default()),
            ai_state: Arc::new(AISearchState::default()),
            http_client,
        }
    }
}

pub fn ensure_ui_webview<R: Runtime>(webview: &tauri::Webview<R>) -> Result<(), String> {
    if webview.label() != "ui" {
        return Err("Unauthorized webview context".to_string());
    }
    Ok(())
}

pub fn setup_main_window<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let initial_width = 1240.0;
    let initial_height = 820.0;

    let main_window = WindowBuilder::new(app, "main")
        .title("Aura")
        .inner_size(initial_width, initial_height)
        .min_inner_size(420.0, 500.0)
        .decorations(false)
        .shadow(true)
        .center()
        .background_color(Color(3, 3, 3, 255))
        .build()?;

    let shared_data_dir = config::webview2_data_dir();
    let ytm_url = Url::parse(YOUTUBE_MUSIC_HOME_URL).expect("valid YTM URL");
    let app_for_nav = app.clone();
    let app_for_popup = app.clone();

    #[allow(unused_mut)]
    let mut ytm_builder = WebviewBuilder::new("ytm", WebviewUrl::External(ytm_url))
        .data_directory(shared_data_dir.clone())
        .user_agent(WINDOWS_EDGE_USER_AGENT)
        .initialization_script(YOUTUBE_MUSIC_ENHANCER_JS)
        .on_navigation(move |url| {
            let url_str = url.as_str();
            let is_explicit_login = (url_str.contains("accounts.google.com/v3/signin")
                || url_str.contains("accounts.google.com/ServiceLogin"))
                && !url_str.contains("RotateCookies")
                && (!url_str.contains("passive=true")
                    || url_str.contains("feature=sign_in_button")
                    || url_str.contains("ltmpl=music"));
            if is_explicit_login {
                let handle = app_for_nav.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = google_auth::sign_in_to_youtube_music(&handle).await;
                });
                return false;
            }
            true
        })
        .on_new_window(move |url, _features| {
            let url_str = url.as_str();
            if url_str.contains("accounts.google.com") || url_str.contains("youtube.com/signin") {
                let handle = app_for_popup.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = google_auth::sign_in_to_youtube_music(&handle).await;
                });
            }
            tauri::webview::NewWindowResponse::Deny
        });

    #[cfg(target_os = "windows")]
    {
        ytm_builder = ytm_builder.additional_browser_args(config::WEBVIEW2_LOW_RAM_ARGS);
    }

    // 1. Main window hosts the embedded YouTube Music webview
    main_window.add_child(
        ytm_builder,
        LogicalPosition::new(0.0, TOP_BAR_HEIGHT),
        LogicalSize::new(initial_width, (initial_height - TOP_BAR_HEIGHT).max(0.0)),
    )?;

    // 2. Owned transparent overlay window for the React TopBar, Settings popover, and Modals.
    // On Windows, sibling WS_CHILD WebView2 HWNDs cannot alpha-composite over one another;
    // hosting the UI webview inside a DWM-composited owned window guarantees true transparency
    // and strict top Z-order above YouTube Music at all times.
    #[allow(unused_mut)]
    let mut ui_win_builder = WindowBuilder::new(app, "ui-window")
        .title("Aura")
        .inner_size(initial_width, TOP_BAR_HEIGHT)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .resizable(false);

    #[cfg(target_os = "windows")]
    {
        ui_win_builder = ui_win_builder.parent(&main_window)?;
    }

    let ui_window = ui_win_builder.build()?;

    #[allow(unused_mut)]
    let mut ui_builder = WebviewBuilder::new("ui", WebviewUrl::App("index.html".into()))
        .data_directory(shared_data_dir)
        .user_agent(WINDOWS_EDGE_USER_AGENT)
        .transparent(true)
        .auto_resize()
        .initialization_script(UI_BRIDGE_INJECTION_JS);

    #[cfg(target_os = "windows")]
    {
        ui_builder = ui_builder.additional_browser_args(config::WEBVIEW2_LOW_RAM_ARGS);
    }

    ui_window.add_child(
        ui_builder,
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(initial_width, TOP_BAR_HEIGHT),
    )?;

    let app_for_ui_events = app.clone();
    ui_window.on_window_event(move |event| {
        if matches!(event, WindowEvent::CloseRequested { .. }) {
            if let Some(main_win) = app_for_ui_events.get_window("main") {
                let _ = main_win.close();
            }
        }
    });

    let app_for_events = app.clone();
    main_window.on_window_event(move |event| match event {
        WindowEvent::Resized(_)
        | WindowEvent::Moved(_)
        | WindowEvent::ScaleFactorChanged { .. } => {
            layout_webviews(&app_for_events);
        }
        WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
            if let Some(ui_win) = app_for_events.get_window("ui-window") {
                let _ = ui_win.close();
            }
        }
        _ => {}
    });

    layout_webviews(app);

    let app_for_cookies = app.clone();
    tauri::async_runtime::spawn(async move {
        if google_auth::restore_cached_cookies(&app_for_cookies) {
            if let Some(ytm) = app_for_cookies.get_webview("ytm") {
                if let Ok(url) = Url::parse(YOUTUBE_MUSIC_HOME_URL) {
                    let _ = ytm.navigate(url);
                }
            }
            emit_auth_changed(&app_for_cookies);
        }
    });

    Ok(())
}

pub fn emit_auth_changed<R: Runtime>(app: &AppHandle<R>) {
    if let Some(ui) = app.get_webview("ui") {
        let _ = ui.eval("window.__auraEmitAuthChanged?.();");
    }
}

pub fn layout_webviews<R: Runtime>(app: &AppHandle<R>) {
    let Some(main_window) = app.get_window("main") else {
        return;
    };
    if main_window.is_minimized().unwrap_or(false) {
        return;
    }
    let Ok(inner_size) = main_window.inner_size() else {
        return;
    };
    if inner_size.width == 0 || inner_size.height == 0 {
        return;
    }
    let scale = main_window.scale_factor().unwrap_or(1.0);
    let logical_w = inner_size.width as f64 / scale;
    let logical_h = inner_size.height as f64 / scale;

    let expanded = app
        .state::<AppState>()
        .overlay_expanded
        .lock()
        .map(|g| *g)
        .unwrap_or(false);

    if let Some(ytm) = app.get_webview("ytm") {
        let _ = ytm.set_position(LogicalPosition::new(0.0, TOP_BAR_HEIGHT));
        let _ = ytm.set_size(LogicalSize::new(
            logical_w,
            (logical_h - TOP_BAR_HEIGHT).max(0.0),
        ));
    }

    if let Some(ui_window) = app.get_window("ui-window") {
        let overlay_h_px = if expanded {
            inner_size.height
        } else {
            (TOP_BAR_HEIGHT * scale).round().max(1.0) as u32
        };
        if let Ok(inner_pos) = main_window.inner_position() {
            let _ = ui_window.set_position(inner_pos);
        }
        let _ = ui_window.set_size(PhysicalSize::new(inner_size.width, overlay_h_px));
    }

    if let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_position(LogicalPosition::new(0.0, 0.0));
        let overlay_h = if expanded { logical_h } else { TOP_BAR_HEIGHT };
        let _ = ui.set_size(LogicalSize::new(logical_w, overlay_h));
    }
}

pub fn set_overlay_expanded<R: Runtime>(app: &AppHandle<R>, expanded: bool) {
    if let Ok(mut guard) = app.state::<AppState>().overlay_expanded.lock() {
        if *guard == expanded {
            return;
        }
        *guard = expanded;
    }
    layout_webviews(app);
    if expanded {
        if let Some(ui_window) = app.get_window("ui-window") {
            let _ = ui_window.set_focus();
        }
    }
}

pub fn toggle_mini_player<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(main_window) = app.get_window("main") else {
        return false;
    };
    let state = app.state::<AppState>();
    let mut is_mini = match state.is_mini_player.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };

    if !*is_mini {
        let pos = main_window
            .outer_position()
            .unwrap_or(PhysicalPosition::new(100, 100));
        let size = main_window
            .outer_size()
            .unwrap_or(PhysicalSize::new(1240, 820));
        if let Ok(mut prev) = state.previous_bounds.lock() {
            *prev = Some(SavedBounds {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
            });
        }

        let _ = main_window.unmaximize();
        let _ = main_window.set_always_on_top(true);
        if let Some(ui_window) = app.get_window("ui-window") {
            let _ = ui_window.set_always_on_top(true);
        }

        let scale = main_window.scale_factor().unwrap_or(1.0);
        let target_w = (420.0 * scale).round() as i32;
        let target_h = (580.0 * scale).round() as i32;
        let desired_x = pos.x + size.width as i32 - target_w;
        let desired_y = pos.y;

        let (clamped_x, clamped_y, clamped_w, clamped_h) =
            clamp_bounds_to_monitor(&main_window, desired_x, desired_y, target_w, target_h);

        let _ = main_window.set_size(PhysicalSize::new(clamped_w, clamped_h));
        let _ = main_window.set_position(PhysicalPosition::new(clamped_x, clamped_y));
        *is_mini = true;
    } else {
        let _ = main_window.set_always_on_top(false);
        if let Some(ui_window) = app.get_window("ui-window") {
            let _ = ui_window.set_always_on_top(false);
        }
        if let Ok(prev_guard) = state.previous_bounds.lock() {
            if let Some(prev) = *prev_guard {
                let (clamped_x, clamped_y, clamped_w, clamped_h) = clamp_bounds_to_monitor(
                    &main_window,
                    prev.x,
                    prev.y,
                    prev.width as i32,
                    prev.height as i32,
                );
                let _ = main_window.set_size(PhysicalSize::new(clamped_w, clamped_h));
                let _ = main_window.set_position(PhysicalPosition::new(clamped_x, clamped_y));
            }
        }
        *is_mini = false;
    }

    layout_webviews(app);
    *is_mini
}

fn clamp_bounds_to_monitor<R: Runtime>(
    window: &tauri::Window<R>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> (i32, i32, u32, u32) {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());

    let Some(m) = monitor else {
        return (x, y, width.max(420) as u32, height.max(500) as u32);
    };

    let area = m.work_area();
    let max_w = area.size.width as i32;
    let max_h = area.size.height as i32;
    let w = width.min(max_w).max(420);
    let h = height.min(max_h).max(500);

    let min_x = area.position.x;
    let min_y = area.position.y;
    let max_x = min_x + max_w - w;
    let max_y = min_y + max_h - h;

    let clamped_x = x.clamp(min_x, max_x.max(min_x));
    let clamped_y = y.clamp(min_y, max_y.max(min_y));
    (clamped_x, clamped_y, w as u32, h as u32)
}
