use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[derive(Parser, Debug)]
#[command(name = "forge-bridge", version, about = "stdio to WebSocket MCP proxy")]
struct Args {
    /// Daemon WebSocket endpoint
    #[arg(
        long,
        env = "FORGE_DAEMON_URL",
        default_value = "ws://127.0.0.1:9090/ws"
    )]
    daemon_url: String,

    /// Workspace root for .forge-context artifacts and git diff
    #[arg(long, env = "FORGE_WORKSPACE", default_value = ".")]
    workspace: PathBuf,

    /// Seconds between hud_update pushes
    #[arg(long, env = "FORGE_HUD_INTERVAL_SECS", default_value_t = 5)]
    hud_interval_secs: u64,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let (ws, _) = connect_async(&args.daemon_url)
        .await
        .with_context(|| format!("failed to connect to {}", args.daemon_url))?;
    let (mut sink, mut stream) = ws.split();

    let (line_tx, mut line_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(line) if !line.trim().is_empty() => {
                    if line_tx.send(line).is_err() {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });

    let mut interval = tokio::time::interval(Duration::from_secs(args.hud_interval_secs.max(1)));
    let workspace = args.workspace.clone();

    loop {
        tokio::select! {
            line = line_rx.recv() => {
                match line {
                    Some(line) => sink.send(Message::Text(line)).await?,
                    None => break,
                }
            }
            msg = stream.next() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        handle_daemon_text(text.as_str(), &workspace).await?;
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(e.into()),
                }
            }
            _ = interval.tick() => {
                let diff_stat = git_diff_stat(&workspace).await;
                let payload = json!({
                    "type": "forge/hud_update",
                    "agent_status": "CONNECTED",
                    "git_diff_stat": diff_stat,
                });
                sink.send(Message::Text(payload.to_string())).await?;
            }
        }
    }
    Ok(())
}

async fn handle_daemon_text(text: &str, workspace: &Path) -> Result<()> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        print_stdout(text)?;
        return Ok(());
    };

    if let Some(kind) = value.get("type").and_then(Value::as_str) {
        if kind.starts_with("forge/") {
            if kind == "forge/screenshot" {
                save_screenshot(&value, workspace).await?;
            }
            return Ok(());
        }
    }

    print_stdout(text)
}

fn print_stdout(line: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()?;
    Ok(())
}

async fn git_diff_stat(workspace: &Path) -> String {
    let output = tokio::process::Command::new("git")
        .arg("-C")
        .arg(workspace)
        .args(["diff", "--stat"])
        .output()
        .await;
    match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => String::new(),
    }
}

async fn save_screenshot(value: &Value, workspace: &Path) -> Result<()> {
    let Some(data) = value.get("data").and_then(Value::as_str) else {
        return Ok(());
    };
    let bytes = B64
        .decode(data)
        .context("invalid base64 screenshot payload")?;

    let dir = workspace.join(".forge-context");
    tokio::fs::create_dir_all(&dir).await?;

    let path = dir.join(screenshot_filename(value, &bytes));
    tokio::fs::write(&path, &bytes).await?;
    tracing::info!(path = %path.display(), "saved screenshot");
    Ok(())
}

fn screenshot_filename(value: &Value, bytes: &[u8]) -> String {
    let ext = if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "jpg"
    } else {
        "bin"
    };
    let stamp = chrono::Utc::now().timestamp_millis();

    let stem = value
        .get("filename")
        .and_then(Value::as_str)
        .and_then(|n| Path::new(n).file_name())
        .and_then(|n| n.to_str())
        .and_then(|n| Path::new(n).file_stem())
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty());

    match stem {
        Some(stem) => format!("{stem}-{stamp}.{ext}"),
        None => format!("screenshot-{stamp}.{ext}"),
    }
}
