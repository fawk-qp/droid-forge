mod context_hud;
mod hardware;
mod mcp;
mod overlay;
mod state;

use anyhow::Result;
use axum::{routing::get, Router};
use clap::Parser;
use state::AppState;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;
use tower_http::{cors::CorsLayer, trace::TraceLayer};

#[derive(Parser, Debug)]
#[command(name = "forge-daemon", version, about = "droid-forge daemon")]
struct Args {
    /// Address for the HTTP/WebSocket server
    #[arg(long, env = "FORGE_BIND", default_value = "0.0.0.0:9090")]
    bind: SocketAddr,

    /// Base Android rootfs image for sandboxes
    #[arg(
        long,
        env = "FORGE_BASE_ROOTFS",
        default_value = "/data/local/nhsystem/kali-arm64"
    )]
    base_rootfs: PathBuf,

    /// Directory holding per-sandbox root filesystems
    #[arg(
        long,
        env = "FORGE_SANDBOX_ROOT",
        default_value = "/data/local/tmp/droid-forge/sandboxes"
    )]
    sandbox_root: PathBuf,

    /// Directory for captured screenshots
    #[arg(long, env = "FORGE_SCREENSHOT_DIR")]
    screenshot_dir: Option<PathBuf>,

    /// Slider device path for host input injection
    #[arg(long, env = "FORGE_SLIDER_DEV")]
    slider_dev: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    tracing::info!(?args, "forge-daemon starting");

    #[cfg(unix)]
    let backend: Arc<dyn overlay::MountBackend> = Arc::new(overlay::NixMountBackend);
    #[cfg(not(unix))]
    let backend: Arc<dyn overlay::MountBackend> = Arc::new(overlay::UnsupportedMountBackend);

    let state = Arc::new(AppState::new(
        args.base_rootfs.clone(),
        args.sandbox_root.clone(),
        backend,
    ));

    if let Some(dir) = args.screenshot_dir.clone() {
        context_hud::spawn_screenshot_watcher(state.clone(), dir);
    }

    hardware::spawn_alert_slider_watcher(
        state.clone(),
        args.slider_dev
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
    );
    hardware::spawn_battery_guard(state.clone());

    let app = Router::new()
        .route("/", get(context_hud::oled_hud_page))
        .route("/ws", get(mcp::ws_handler))
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive())
        .with_state(state);

    let listener = TcpListener::bind(args.bind).await?;
    tracing::info!(addr = %args.bind, "listening");
    axum::serve(listener, app).await?;
    Ok(())
}
