use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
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
}

impl DaemonEvent {
    pub fn hud_state(snapshot: HudSnapshot) -> Self {
        Self {
            kind: "forge/hud_state",
            snapshot,
        }
    }
}

pub struct AppState {
    pub kill_switch: AtomicBool,
    pub active_pids: RwLock<HashSet<i32>>,
    pub active_sandboxes: RwLock<Vec<String>>,
    pub battery: RwLock<BatteryMetrics>,
    pub host_hud: RwLock<HostHudUpdate>,
    pub events_tx: broadcast::Sender<DaemonEvent>,
}

impl AppState {
    pub fn new() -> Self {
        let (events_tx, _) = broadcast::channel(EVENT_BUFFER);
        Self {
            kill_switch: AtomicBool::new(false),
            active_pids: RwLock::new(HashSet::new()),
            active_sandboxes: RwLock::new(Vec::new()),
            battery: RwLock::new(BatteryMetrics::default()),
            host_hud: RwLock::new(HostHudUpdate::default()),
            events_tx,
        }
    }

    pub async fn hud_snapshot(&self) -> HudSnapshot {
        let host_hud = self.host_hud.read().await;
        let battery = self.battery.read().await;
        let sandboxes = self.active_sandboxes.read().await;
        let mut pids: Vec<i32> = self.active_pids.read().await.iter().copied().collect();
        pids.sort_unstable();
        HudSnapshot {
            kill_switch: self.kill_switch.load(Ordering::Relaxed),
            agent_status: host_hud.agent_status.clone(),
            git_diff_stat: host_hud.git_diff_stat.clone(),
            battery: battery.clone(),
            active_sandboxes: sandboxes.clone(),
            active_pids: pids,
        }
    }

    pub async fn broadcast_hud(&self) {
        let snapshot = self.hud_snapshot().await;
        let _ = self.events_tx.send(DaemonEvent::hud_state(snapshot));
    }
}
