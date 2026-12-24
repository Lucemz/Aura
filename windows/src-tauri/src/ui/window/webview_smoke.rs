use super::*;

// Run only on a Windows desktop. Both documents are blank and use a disposable profile.
#[test]
#[ignore = "requires a WebView2 runtime and a Windows desktop"]
fn webview2_session_and_overlay() {
    let dir = std::env::temp_dir().join(crate::core::crypto::random_hex(16));
    std::fs::create_dir(&dir).unwrap();
    let profile = dir.clone();
    let app = tauri::Builder::default()
        .any_thread()
        .manage(AppState::new())
        .setup(move |app| {
            for (window, view) in [("main", "ytm"), ("ui-window", "ui")] {
                let host = WindowBuilder::new(app, window)
                    .inner_size(800., 600.)
                    .visible(false)
                    .decorations(false)
                    .build()?;
                let blank = WebviewUrl::External(Url::parse("about:blank")?);
                let mut builder = WebviewBuilder::new(view, blank).data_directory(profile.clone());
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
    let value = rx.recv().await?;
    serde_json::from_str(&value).ok()
}

async fn check(app: &AppHandle) -> Option<()> {
    let player = app.get_webview("ytm")?;
    let ui = app.get_webview("ui")?;
    while evaluate(&ui, "typeof window.auraAPI?.getYouTubeSession")
        .await
        .as_deref()
        != Some("function")
    {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    layout_webviews(app);
    let collapsed = ui.size().ok()?;
    set_overlay_expanded(app, true);
    let expanded = ui.size().ok()?;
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
