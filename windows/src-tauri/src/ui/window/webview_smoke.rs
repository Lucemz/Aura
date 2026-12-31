use super::*;

// Run only on a Windows desktop. Load an offline document with its own origin using disposable profiles.
#[test]
#[ignore = "requires a WebView2 runtime and a Windows desktop"]
fn webview2_session_and_overlay() {
    let dir = std::env::temp_dir().join(crate::core::crypto::random_hex(16));
    std::fs::create_dir(&dir).unwrap();
    let profile = dir.clone();
    let app = tauri::Builder::default()
        .any_thread()
        // about:blank can reuse the initial empty document without running startup scripts.
        .register_uri_scheme_protocol("auratest", |_, _| {
            tauri::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .body(
                    "<!doctype html><title>Aura offline test</title><body></body>"
                        .as_bytes()
                        .to_vec(),
                )
                .unwrap()
        })
        .manage(AppState::new())
        .setup(move |app| {
            for (window, view) in [("main", "ytm"), ("ui-window", "ui")] {
                let host = WindowBuilder::new(app, window)
                    .inner_size(800., 600.)
                    .visible(false)
                    .decorations(false)
                    .build()?;
                let url =
                    WebviewUrl::CustomProtocol(Url::parse("auratest://localhost/index.html")?);
                let mut builder = WebviewBuilder::new(view, url)
                    .data_directory(profile.clone())
                    .on_page_load(|view, page| eprintln!("{} {:?}", view.label(), page.event()));
                if view == "ui" {
                    builder = builder
                        .profile_identifier(*b"aura-ui-profile1")
                        .initialization_script(UI_BRIDGE_INJECTION_JS);
                }
                host.add_child(
                    builder,
                    LogicalPosition::new(0., 0.),
                    LogicalSize::new(800., 600.),
                )?;
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let passed = tokio::time::timeout(Duration::from_secs(20), check(&handle)).await;
                eprintln!("WebView2 check: {passed:?}");
                handle.exit(if matches!(passed, Ok(Some(()))) { 0 } else { 1 });
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap();
    let code = app.run_return(|_, _| {});
    let _ = std::fs::remove_dir_all(dir);
    assert_eq!(code, 0);
}

async fn evaluate(view: &tauri::Webview, script: &str) -> Option<String> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    view.eval_with_callback(script, move |value| {
        let _ = tx.try_send(value);
    })
    .ok()?;
    let value = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .ok()??;
    eprintln!("{} response: {value}", view.label());
    serde_json::from_str(&value).ok()
}

async fn check(app: &AppHandle) -> Option<()> {
    let player = app.get_webview("ytm")?;
    let ui = app.get_webview("ui")?;
    for view in [&ui, &player] {
        while evaluate(view, "document.title").await.as_deref() != Some("Aura offline test") {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    verify_cookie_recovery(&player).await?;
    if evaluate(&ui, "typeof window.auraAPI?.getYouTubeSession")
        .await
        .as_deref()
        != Some("function")
    {
        return None;
    }
    layout_webviews(app);
    let collapsed = ui.size().ok()?;
    set_overlay_expanded(app, true);
    let expanded = ui.size().ok()?;
    eprintln!("overlay sizes: {collapsed:?} -> {expanded:?}");
    if expanded.height <= collapsed.height || expanded.width != collapsed.width {
        return None;
    }
    set_overlay_expanded(app, false);
    let script = include_str!("../../../../../shared/session.js");
    for (online, active, expected) in [
        (true, true, "active"),
        (false, true, "offline"),
        (true, false, "signedOut"),
    ] {
        let probe = format!(
            "((window, location, navigator) => {script})({{ytcfg:{{get:()=>{active}}}}},{{origin:'https://music.youtube.com'}},{{onLine:{online}}})"
        );
        if evaluate(&player, &probe).await.as_deref() != Some(expected) {
            return None;
        }
    }
    (ui.size().ok()? == collapsed).then_some(())
}

// All cookies belong to this test's disposable profile. No requests leave the machine.
async fn verify_cookie_recovery(player: &tauri::Webview) -> Option<()> {
    for (name, domain) in [
        ("legacy", "google.com"),
        ("legacy", "accounts.google.com"),
        ("legacy", "youtube.com"),
        ("legacy", "music.youtube.com"),
        ("unpaired", "accounts.google.com"),
        ("unrelated", "example.org"),
    ] {
        let cookie = tauri::webview::Cookie::build((name, "test"))
            .domain(domain)
            .path("/")
            .secure(true)
            .build();
        player.set_cookie(cookie).ok()?;
    }
    let names = || -> Option<Vec<String>> {
        let mut names: Vec<_> = player.cookies().ok()?.iter().map(|c| c.name().to_owned()).collect();
        names.sort();
        Some(names)
    };
    while names()?.len() < 6 {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    google_auth::repair_login_cookies(player, false).await.ok()?;
    if names()? != ["unpaired", "unrelated"] {
        return None;
    }
    google_auth::repair_login_cookies(player, true).await.ok()?;
    (names()? == ["unrelated"]).then_some(())
}
