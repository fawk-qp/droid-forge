use crate::state::{AppState, DaemonEvent};
use anyhow::{Context, Result};
use axum::response::Html;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tracing::warn;

pub async fn oled_hud_page() -> Html<&'static str> {
    Html(OLED_PAGE)
}

const SCREENSHOT_EXTENSIONS: [&str; 3] = ["png", "jpg", "jpeg"];
const SCREENSHOT_SETTLE_MS: u64 = 350;

pub fn compress_image_bytes(raw: &[u8], max_w: u32, max_h: u32) -> Result<String> {
    let img = image::load_from_memory(raw).context("failed to decode image")?;
    let thumb = img.thumbnail(max_w, max_h);
    let mut out = std::io::Cursor::new(Vec::new());
    thumb
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .context("failed to encode jpeg")?;
    Ok(B64.encode(out.into_inner()))
}

fn is_screenshot_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SCREENSHOT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

async fn handle_screenshot_file(state: Arc<AppState>, path: PathBuf) {
    // screencap writes are not atomic; give Android time to finish flushing
    tokio::time::sleep(Duration::from_millis(SCREENSHOT_SETTLE_MS)).await;
    let Ok(raw) = tokio::fs::read(&path).await else {
        return;
    };
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("screenshot")
        .to_string();
    let Ok(Ok(b64)) =
        tokio::task::spawn_blocking(move || compress_image_bytes(&raw, 1280, 2280)).await
    else {
        return;
    };
    let snapshot = state.hud_snapshot().await;
    let _ = state
        .events_tx
        .send(DaemonEvent::screenshot(b64, filename, snapshot));
}

pub fn spawn_screenshot_watcher(state: Arc<AppState>, watch_dir: PathBuf) {
    if !watch_dir.is_dir() {
        warn!(dir = %watch_dir.display(), "screenshot watch dir missing; watcher disabled");
        return;
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let mut watcher = match RecommendedWatcher::new(tx, notify::Config::default()) {
        Ok(watcher) => watcher,
        Err(e) => {
            warn!(error = %e, "failed to create screenshot watcher");
            return;
        }
    };
    if let Err(e) = watcher.watch(&watch_dir, RecursiveMode::NonRecursive) {
        warn!(error = %e, dir = %watch_dir.display(), "failed to watch screenshot dir");
        return;
    }

    let handle = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        let _watcher = watcher;
        while let Ok(Ok(event)) = rx.recv() {
            if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                continue;
            }
            for path in event.paths {
                if is_screenshot_file(&path) {
                    let state = state.clone();
                    handle.spawn(handle_screenshot_file(state, path));
                }
            }
        }
    });
}

const OLED_PAGE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>droid-forge HUD</title>
<style>
  :root { color-scheme: dark; }
  html, body { background: #000000; }
  body {
    color: #C9D1D9;
    font-family: ui-monospace, "Cascadia Mono", Menlo, Consolas, monospace;
    font-variant-numeric: tabular-nums;
    margin: 0;
    padding: 16px;
    -webkit-text-size-adjust: 100%;
    text-size-adjust: 100%;
  }
  h1 {
    color: #E6EDF3;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: 0.2em;
    margin: 0 0 16px;
  }
  .grid {
    display: grid;
    gap: 8px;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 160px), 1fr));
  }
  .card {
    background: #000000;
    border: 1px solid #30363D;
    min-width: 0;
    padding: 10px 12px;
  }
  .card:has(.on) {
    border-color: #E6EDF3;
  }
  .label {
    color: #8B949E;
    font-size: 12px;
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .value {
    color: #E6EDF3;
    font-size: 18px;
    font-variant-numeric: tabular-nums;
    margin-top: 4px;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .value.on {
    background: #E6EDF3;
    color: #000000;
    display: inline-block;
    font-weight: 700;
    padding: 1px 6px;
  }
  .value.off { color: #8B949E; }
  #diff {
    color: #C9D1D9;
    font-size: 13px;
    font-variant-numeric: tabular-nums;
    margin: 4px 0 0;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
</head>
<body>
<h1>DROID-FORGE</h1>
<div class="grid">
  <div class="card"><div class="label">Kill Switch</div><div class="value off" id="kill">--</div></div>
  <div class="card"><div class="label">Agent</div><div class="value" id="agent">--</div></div>
  <div class="card"><div class="label">Battery</div><div class="value" id="battery">--</div></div>
  <div class="card"><div class="label">Thermal</div><div class="value" id="thermal">--</div></div>
  <div class="card"><div class="label">Sandboxes</div><div class="value" id="sandboxes">--</div></div>
  <div class="card"><div class="label">PIDs</div><div class="value" id="pids">--</div></div>
</div>
<div class="card" style="margin-top:8px">
  <div class="label">git diff --stat</div>
  <pre id="diff">--</pre>
</div>
<script>
(function () {
  "use strict";

  function text(id, value) {
    document.getElementById(id).textContent = value;
  }

  function render(d) {
    var kill = document.getElementById("kill");
    kill.textContent = d.kill_switch ? "ENGAGED" : "OFF";
    kill.className = "value " + (d.kill_switch ? "on" : "off");
    text("agent", d.agent_status || "IDLE");

    var b = d.battery || {};
    var batt = b.level_pct != null ? b.level_pct + "%" : "--";
    if (b.charging) batt += " (charging)";
    text("battery", batt);
    text("thermal", b.temp_c != null ? b.temp_c.toFixed(1) + " \u00B0C" : "--");

    text("sandboxes", (d.active_sandboxes || []).join("\n") || "none");
    text("pids", (d.active_pids || []).join(", ") || "none");
    text("diff", d.git_diff_stat || "clean");
  }

  function connect() {
    var proto = location.protocol === "https:" ? "wss" : "ws";
    var ws = new WebSocket(proto + "://" + location.host + "/ws");
    ws.onmessage = function (ev) {
      try {
        var d = JSON.parse(ev.data);
        if (d && d.type === "forge/hud_state") render(d);
      } catch (e) { /* ignore malformed frames */ }
    };
    ws.onclose = function () { setTimeout(connect, 2000); };
    ws.onerror = function () { ws.close(); };
  }

  connect();
})();
</script>
</body>
</html>
"#;
