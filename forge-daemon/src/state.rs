use crate::overlay::{MountBackend, SandboxHandle};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

pub const EVENT_BUFFER: usize = 64;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatteryMetrics {
    pub level_pct: Option<u8>,
    pub temp_c: Option<f32>,
    pub charging: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostHudUpdate {
    pub agent_status: Option<String>,
    pub git_diff_stat: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct HudSnapshot {
    pub kill_switch: bool,
    pub agent_status: Option<String>,
    pub git_diff_stat: Option<String>,
    pub battery: BatteryMetrics,
    pub active_sandboxes: Vec<String>,
    pub active_pids: Vec<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DaemonEvent {
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(flatten)]
    pub snapshot: HudSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
}

impl DaemonEvent {
    pub fn hud_state(snapshot: HudSnapshot) -> Self {
        Self {
            kind: "forge/hud_state",
            snapshot,
            data: None,
            filename: None,
        }
    }

    pub fn screenshot(data: String, filename: String, snapshot: HudSnapshot) -> Self {
        Self {
            kind: "forge/screenshot",
            snapshot,
            data: Some(data),
            filename: Some(filename),
        }
    }
}

pub struct AppState {
    pub kill_switch: AtomicBool,
    pub active_pids: RwLock<HashSet<i32>>,
    pub sandboxes: RwLock<HashMap<String, SandboxHandle>>,
    pub base_rootfs: PathBuf,
    pub sandbox_root: PathBuf,
    pub backend: Arc<dyn MountBackend>,
    pub battery: RwLock<BatteryMetrics>,
    pub host_hud: RwLock<HostHudUpdate>,
    pub events_tx: broadcast::Sender<DaemonEvent>,
}

impl AppState {
    pub fn new(
        base_rootfs: PathBuf,
        sandbox_root: PathBuf,
        backend: Arc<dyn MountBackend>,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(EVENT_BUFFER);
        Self {
            kill_switch: AtomicBool::new(false),
            active_pids: RwLock::new(HashSet::new()),
            sandboxes: RwLock::new(HashMap::new()),
            base_rootfs,
            sandbox_root,
            backend,
            battery: RwLock::new(BatteryMetrics::default()),
            host_hud: RwLock::new(HostHudUpdate::default()),
            events_tx,
        }
    }

    pub fn is_killed(&self) -> bool {
        self.kill_switch.load(Ordering::Relaxed)
    }

    pub async fn hud_snapshot(&self) -> HudSnapshot {
        let host_hud = self.host_hud.read().await;
        let battery = self.battery.read().await;
        let sandboxes = self.sandboxes.read().await;
        let mut sandbox_ids: Vec<String> = sandboxes.keys().cloned().collect();
        sandbox_ids.sort_unstable();
        let mut pids: Vec<i32> = self.active_pids.read().await.iter().copied().collect();
        pids.sort_unstable();
        HudSnapshot {
            kill_switch: self.kill_switch.load(Ordering::Relaxed),
            agent_status: host_hud.agent_status.clone(),
            git_diff_stat: host_hud.git_diff_stat.clone(),
            battery: battery.clone(),
            active_sandboxes: sandbox_ids,
            active_pids: pids,
        }
    }

    pub async fn broadcast_hud(&self) {
        let snapshot = self.hud_snapshot().await;
        let _ = self.events_tx.send(DaemonEvent::hud_state(snapshot));
    }
}
