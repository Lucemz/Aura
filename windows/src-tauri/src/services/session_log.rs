// Restricted vocabulary by construction. Never pass page URLs, account data or error bodies.
use std::sync::mpsc::{sync_channel, SyncSender};
use std::{io::Write, sync::OnceLock, time::Instant};

static TRACE: OnceLock<Option<SyncSender<String>>> = OnceLock::new();

fn start() -> Option<SyncSender<String>> {
    if std::env::var("AURA_SESSION_DIAGNOSTICS").as_deref() != Ok("1") {
        return None;
    }
    let (tx, rx) = sync_channel::<String>(32);
    std::thread::spawn(move || {
        let path = crate::core::config::app_support_directory().join("session.log");
        let Ok(mut file) = std::fs::File::create(path) else {
            return;
        };
        let _ = writeln!(file, "Aura {}", env!("CARGO_PKG_VERSION"));
        let since = Instant::now();
        for event in rx.iter().take(1024) {
            let _ = writeln!(file, "{}ms {event}", since.elapsed().as_millis());
        }
    });
    Some(tx)
}

pub fn record(event: &'static str) {
    if let Some(tx) = TRACE.get_or_init(start) {
        let _ = tx.try_send(event.to_string());
    }
}

#[cfg(windows)]
pub fn runtime<R: tauri::Runtime>(player: &tauri::Webview<R>) {
    let Some(tx) = TRACE.get_or_init(start) else {
        return;
    };
    let _ = player.with_webview(move |view| unsafe {
        let mut version = windows::core::PWSTR::null();
        if view
            .environment()
            .BrowserVersionString(&mut version)
            .is_ok()
        {
            let value = webview2_com::take_pwstr(version);
            let _ = tx.try_send(format!(
                "WebView2 {}",
                value.split_whitespace().next().unwrap_or_default()
            ));
        }
    });
}
