use crate::state::{AppState, BatteryMetrics};
use std::sync::Arc;
use std::time::Duration;

#[cfg(unix)]
const SLIDER_SYSFS_PATHS: [&str; 2] = [
    "/sys/devices/platform/soc/soc:tri_state_key/state",
    "/sys/devices/virtual/switch/tri-state-key/state",
];
const BATTERY_DIR: &str = "/sys/class/power_supply/battery";
const BATTERY_POLL: Duration = Duration::from_secs(10);

pub fn spawn_alert_slider_watcher(state: Arc<AppState>, device_override: Option<String>) {
    #[cfg(unix)]
    spawn_alert_slider_watcher_unix(state, device_override);
    #[cfg(not(unix))]
    {
        let _ = (state, device_override);
        tracing::info!("alert slider monitoring unavailable on non-unix platform");
    }
}

#[cfg(unix)]
fn spawn_alert_slider_watcher_unix(state: Arc<AppState>, device_override: Option<String>) {
    tokio::spawn(async move {
        let device_path = find_alert_slider_device(device_override.as_deref());
        if let Some(path) = device_path {
            match watch_evdev(&path, &state).await {
                Ok(()) => return,
                Err(err) => {
                    tracing::warn!(path = %path.display(), %err, "evdev alert slider stream failed, falling back to sysfs polling");
                }
            }
        } else {
            tracing::warn!("no alert slider input device found, using sysfs polling");
        }
        poll_slider_sysfs(&state).await;
    });
}

#[cfg(unix)]
fn find_alert_slider_device(device_override: Option<&str>) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    if let Some(path) = device_override {
        return Some(PathBuf::from(path));
    }
    for i in 0..=16 {
        let path = format!("/dev/input/event{i}");
        let Ok(dev) = evdev::Device::open(&path) else {
            continue;
        };
        let name = dev.name().unwrap_or_default().to_lowercase();
        if ["tri-state", "tristate", "alert", "slider"]
            .iter()
            .any(|key| name.contains(key))
        {
            return Some(PathBuf::from(path));
        }
    }
    None
}

// OnePlus 6 tri-state key: sysfs reports "1" when the slider is in the top
// (kill-switch) position. Returns None when no sysfs node exists.
#[cfg(unix)]
fn read_slider_sysfs() -> Option<bool> {
    for path in SLIDER_SYSFS_PATHS {
        if let Ok(value) = std::fs::read_to_string(path) {
            return Some(value.trim() == "1");
        }
    }
    None
}

#[cfg(unix)]
async fn watch_evdev(path: &std::path::Path, state: &Arc<AppState>) -> anyhow::Result<()> {
    let device = evdev::Device::open(path)?;
    let mut stream = device.into_event_stream()?;
    if let Some(engaged) = read_slider_sysfs() {
        apply_kill_switch(state, engaged).await;
    }
    loop {
        let event = stream.next_event().await?;
        if matches!(event.kind(), evdev::InputEventKind::Synchronization(_)) {
            continue;
        }
        // Prefer the sysfs tri-state node when present; otherwise a nonzero
        // switch/key value means the slider left the bottom position.
        let engaged = read_slider_sysfs().unwrap_or_else(|| event.value() >= 1);
        apply_kill_switch(state, engaged).await;
    }
}

#[cfg(unix)]
async fn poll_slider_sysfs(state: &Arc<AppState>) {
    let mut interval = tokio::time::interval(Duration::from_millis(250));
    let mut last: Option<bool> = None;
    loop {
        interval.tick().await;
        let Some(engaged) = read_slider_sysfs() else {
            continue;
        };
        if last != Some(engaged) {
            last = Some(engaged);
            apply_kill_switch(state, engaged).await;
        }
    }
}

#[cfg(unix)]
async fn apply_kill_switch(state: &Arc<AppState>, engaged: bool) {
    if state
        .kill_switch
        .swap(engaged, std::sync::atomic::Ordering::Relaxed)
        == engaged
    {
        return;
    }
    let signal = if engaged {
        nix::sys::signal::Signal::SIGSTOP
    } else {
        nix::sys::signal::Signal::SIGCONT
    };
    for pid in state.active_pids.read().await.iter() {
        if let Err(err) = nix::sys::signal::kill(nix::unistd::Pid::from_raw(*pid), signal) {
            tracing::debug!(pid, %err, "failed to signal sandbox process");
        }
    }
    state.broadcast_hud().await;
}

pub fn spawn_battery_guard(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(BATTERY_POLL);
        let mut bypass_active = false;
        let mut warned = false;
        loop {
            interval.tick().await;
            let Some(metrics) = read_battery_metrics() else {
                if !warned {
                    tracing::warn!("battery sysfs nodes unavailable, battery guard idle");
                    warned = true;
                }
                continue;
            };
            warned = false;
            let (capacity, temp_c) = (metrics.level_pct, metrics.temp_c);
            *state.battery.write().await = metrics;
            if let (Some(capacity), Some(temp_c)) = (capacity, temp_c) {
                let next = next_bypass_state(bypass_active, capacity, temp_c);
                if next != bypass_active {
                    bypass_active = next;
                    #[cfg(unix)]
                    set_battery_suspend(next);
                }
            }
            state.broadcast_hud().await;
        }
    });
}

fn read_battery_metrics() -> Option<BatteryMetrics> {
    let capacity = read_sysfs_u8(&format!("{BATTERY_DIR}/capacity"))?;
    let temp_raw = read_sysfs_i32(&format!("{BATTERY_DIR}/temp"))?;
    let status = read_sysfs(&format!("{BATTERY_DIR}/status"))?;
    Some(BatteryMetrics {
        level_pct: Some(capacity),
        temp_c: Some(temp_raw as f32 / 10.0),
        charging: status.eq_ignore_ascii_case("charging"),
    })
}

fn read_sysfs(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_string())
}

fn read_sysfs_u8(path: &str) -> Option<u8> {
    read_sysfs(path)?.parse().ok()
}

fn read_sysfs_i32(path: &str) -> Option<i32> {
    read_sysfs(path)?.parse().ok()
}

// Charge bypass with hysteresis: suspend at >=52% or >=42C, resume only below
// 48% and <39C so the guard does not flap around a single threshold.
fn next_bypass_state(currently_active: bool, capacity_pct: u8, temp_c: f32) -> bool {
    if capacity_pct >= 52 || temp_c >= 42.0 {
        true
    } else if capacity_pct <= 48 && temp_c < 39.0 {
        false
    } else {
        currently_active
    }
}

#[cfg(unix)]
fn set_battery_suspend(suspend: bool) {
    let value = if suspend { "1" } else { "0" };
    let suspend_path = format!("{BATTERY_DIR}/input_suspend");
    if std::fs::write(&suspend_path, value).is_ok() {
        return;
    }
    // Some Android kernels expose charging_enabled instead of input_suspend,
    // with inverted polarity.
    let enabled_path = format!("{BATTERY_DIR}/charging_enabled");
    let enabled_value = if suspend { "0" } else { "1" };
    if let Err(err) = std::fs::write(&enabled_path, enabled_value) {
        tracing::warn!(%err, "failed to toggle battery charging sysfs node");
    }
}

#[cfg(test)]
mod tests {
    use super::next_bypass_state;

    #[test]
    fn normal_range_holds_state() {
        assert!(!next_bypass_state(false, 50, 35.0));
        assert!(next_bypass_state(true, 50, 35.0));
    }

    #[test]
    fn upper_limit_suspends() {
        assert!(next_bypass_state(false, 52, 35.0));
        assert!(next_bypass_state(false, 80, 35.0));
    }

    #[test]
    fn hysteresis_band_keeps_state() {
        for capacity in [49, 50, 51] {
            assert!(next_bypass_state(true, capacity, 35.0));
            assert!(!next_bypass_state(false, capacity, 35.0));
        }
    }

    #[test]
    fn lower_limit_resumes() {
        assert!(!next_bypass_state(true, 48, 35.0));
        assert!(!next_bypass_state(true, 20, 35.0));
    }

    #[test]
    fn thermal_throttle_suspends() {
        assert!(next_bypass_state(false, 30, 42.0));
        assert!(next_bypass_state(false, 30, 45.0));
    }

    #[test]
    fn thermal_cooldown_resumes() {
        assert!(!next_bypass_state(true, 30, 38.9));
        assert!(next_bypass_state(true, 30, 39.0));
        assert!(next_bypass_state(true, 30, 41.0));
    }
}
