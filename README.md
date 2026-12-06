<p align="center">
  <img src="./assets/banner.svg" alt="droid-forge — aarch64 NetHunter OverlayFS Daemon &amp; Windows MCP Bridge" width="100%" />
</p>

# droid-forge

`droid-forge` pairs a Windows x64 stdio MCP bridge (`forge-bridge`) with an `aarch64` musl daemon (`forge-daemon`) on a rooted OnePlus 6 running Kali NetHunter. It mounts per-thread OverlayFS sandboxes over the NetHunter rootfs, exposes Android host tools over WebSocket JSON-RPC 2.0, and enforces hardware safety limits.

<p align="center">
  <a href="https://github.com/fawk-qp/droid-forge/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/fawk-qp/droid-forge/build.yml?branch=main&style=flat-square&color=141A24&labelColor=0B0E14&logo=githubactions&logoColor=F2F4F8" alt="Build Status" /></a>
  <img src="https://img.shields.io/badge/Rust-Edition%202021-141A24?style=flat-square&labelColor=0B0E14&logo=rust&logoColor=F2F4F8" alt="Rust Edition 2021" />
  <img src="https://img.shields.io/badge/Target-aarch64--musl-141A24?style=flat-square&labelColor=0B0E14&logo=linux&logoColor=F2F4F8" alt="Target aarch64-unknown-linux-musl" />
  <img src="https://img.shields.io/badge/Host-Windows%20x64-141A24?style=flat-square&labelColor=0B0E14" alt="Host Windows x64" />
  <img src="https://img.shields.io/badge/MCP-JSON--RPC%202.0-141A24?style=flat-square&labelColor=0B0E14" alt="MCP JSON-RPC 2.0" />
</p>

> **Target note:** `forge-daemon` runs as `root` on the OnePlus 6 for OverlayFS mounts, `chroot`, and `sysfs` writes, while `forge-bridge` runs on Windows x64 over `adb forward`.

<p align="center">
  <img src="./assets/divider.svg" alt="" width="100%" />
</p>

## Hardware Safety & Isolation

- **Alert Slider Kill-Switch:** Moving the OnePlus 6 tri-state slider to the top position (`1` via `evdev` or `250 ms` `sysfs` polling fallback) sends `SIGSTOP` to tracked sandbox PIDs and rejects `tools/call` with JSON-RPC `-32001`; releasing it sends `SIGCONT`.
- **OverlayFS Isolation:** Each `thread_id` mounts separate `upper`/`work`/`merged` layers over the read-only Kali NetHunter base rootfs (`/data/local/nhsystem/kali-arm64`) with recursive bind mounts for `/dev`, `/proc`, and `/sys`. `sandbox_destroy` lazily unmounts those targets (`MNT_DETACH`) and wipes the thread directory without modifying the base rootfs.
- **Battery Guard:** Polls `/sys/class/power_supply/battery` every `10 s` and drives `input_suspend` (falling back to inverted `charging_enabled`) with hysteresis: suspends charging at `>= 52%` or `>= 42.0 °C`, and resumes only at `<= 48%` and `< 39.0 °C`.

<p align="center">
  <img src="./assets/divider.svg" alt="" width="100%" />
</p>

## Runtime Workflow

```mermaid
flowchart TD
    HOST["Windows Host (T3 Code · forge-bridge stdio MCP)"] -->|"ws://127.0.0.1:9090/ws (ADB Forward)"| DAEMON["forge-daemon (axum · aarch64-musl)"]
    DAEMON -->|"OverlayFS + chroot"| SANDBOX["Per-Thread Kali NetHunter Sandbox"]
    DAEMON -->|"evdev / sysfs · 10 s Battery Guard"| HW["Alert Slider Kill-Switch & Charge Bypass"]
    DAEMON -->|"screencap / input / logcat + / OLED HUD"| DEVICE["OnePlus 6 Host & #000000 Status HUD"]
```

- **Host bridge (`forge-bridge`):** Forwards stdio JSON-RPC lines to `ws://127.0.0.1:9090/ws`, pushes `forge/hud_update` (`agent_status` and `git diff --stat`) on `--hud-interval-secs`, and writes incoming `forge/screenshot` payloads into `.forge-context/`.
- **Device daemon (`forge-daemon`):** Serves the `#000000` OLED HUD at `/` and MCP JSON-RPC 2.0 (`2025-06-18`) at `/ws`; when `--screenshot-dir` is set, watches for new PNG/JPEG files and emits JPEG thumbnails (`max 1280x2280`).

<p align="center">
  <img src="./assets/divider.svg" alt="" width="100%" />
</p>

## MCP Tools Reference

All tool calls use JSON-RPC 2.0 over WebSocket (`initialize`, `ping`, `tools/list`, `tools/call`). While the kill-switch is engaged, `tools/call` returns `-32001`.

| Category | Tool | Parameters & Exact Behavior |
| :--- | :--- | :--- |
| **Sandbox** | `sandbox_create` | `thread_id` (`[A-Za-z0-9_-]`, `1..=64` chars): creates `upper`/`work`/`merged`, mounts OverlayFS over base rootfs, bind-mounts `/dev`, `/proc`, `/sys`, and returns `thread_id`. |
| **Sandbox** | `sandbox_destroy` | `thread_id`: removes sandbox handle, lazy-unmounts `dev`/`sys`/`proc`/`merged`, deletes thread directory, and returns `thread_id`. |
| **Sandbox** | `sandbox_exec` | `thread_id`, `command`, `timeout_ms?` (default `30000`): executes `/bin/bash -c` via `chroot` in `merged`, tracks PID for kill-switch; returns `exit_code`, `stdout`, `stderr`, `timed_out`. |
| **Device** | `device_screenshot` | No parameters: runs `screencap -p`, compresses to JPEG (`max 1080x2280`), and returns MCP `image` content (`mimeType: image/jpeg`). |
| **Device** | `device_input` | `action` (`tap`: `x`, `y`; `swipe`: `x`, `y`, `x2`, `y2`; `text`: `text`; `key`: `text` as key name/code): runs Android `input`; returns `exit_code`, `stdout`, `stderr`. |
| **Device** | `device_logcat` | `filter?` (default `*:W`), `lines?` (default `100`, clamped `1..=1000`): runs `logcat -d -t <lines> <filter>`; returns `exit_code`, `stdout`, `stderr`. |

<p align="center">
  <img src="./assets/divider.svg" alt="" width="100%" />
</p>

## Deep-Dives

<details>
<summary><strong>Hardware Guard, Isolation &amp; Protocol Mechanics</strong></summary>

- **Alert Slider detection (`hardware.rs`):** Scans `/dev/input/event0..16` for device names containing `tri-state`, `tristate`, `alert`, or `slider` (unless `--slider-dev` is given), reading `/sys/devices/platform/soc/soc:tri_state_key/state` or `/sys/devices/virtual/switch/tri-state-key/state` (`"1"` = engaged). Falls back to `250 ms` `sysfs` polling if `evdev` fails or is absent.
- **Process lifecycle (`overlay.rs`):** `sandbox_exec` tracks child PIDs in `active_pids`, forwards `SIGSTOP`/`SIGCONT` on slider transitions, and unregisters completed or timed-out PIDs automatically.
- **Screenshot sync (`context_hud.rs`):** File watcher waits `350 ms` after `Create`/`Modify` events so non-atomic Android `screencap` writes finish flushing before JPEG encoding and `forge/screenshot` broadcast.
- **Bridge diff stat (`forge-bridge`):** Periodically runs `git diff --stat` in `--workspace` and sends `forge/hud_update` frames without forwarding `forge/*` control events back to the MCP client's stdio stdout.

</details>

<details>
<summary><strong>Configuration Parameters (CLI Flags &amp; <code>FORGE_*</code> Env)</strong></summary>

Clap `env` support maps every binary flag to its `FORGE_*` environment variable.

### `forge-daemon`

| Flag / Env | Default | Description |
| :--- | :--- | :--- |
| `--bind` / `FORGE_BIND` | `0.0.0.0:9090` | HTTP and WebSocket listen address |
| `--base-rootfs` / `FORGE_BASE_ROOTFS` | `/data/local/nhsystem/kali-arm64` | Read-only OverlayFS `lowerdir` |
| `--sandbox-root` / `FORGE_SANDBOX_ROOT` | `/data/local/tmp/droid-forge/sandboxes` | Parent directory for per-thread `upper`/`work`/`merged` |
| `--screenshot-dir` / `FORGE_SCREENSHOT_DIR` | `disabled` | Directory watched for new screenshots (`forge/screenshot`) |
| `--slider-dev` / `FORGE_SLIDER_DEV` | `auto-detect` | `evdev` path override for the tri-state slider |

### `forge-bridge`

| Flag / Env | Default | Description |
| :--- | :--- | :--- |
| `--daemon-url` / `FORGE_DAEMON_URL` | `ws://127.0.0.1:9090/ws` | Daemon WebSocket endpoint |
| `--workspace` / `FORGE_WORKSPACE` | `.` | Workspace root for `.forge-context/` and `git diff --stat` |
| `--hud-interval-secs` / `FORGE_HUD_INTERVAL_SECS` | `5` | Seconds between `forge/hud_update` pushes (minimum `1`) |

</details>

<details>
<summary><strong>MCP Client Setup (<code>mcp.json</code>) &amp; CI Artifacts</strong></summary>

Add `droid-forge` to `mcp.json` for T3 Code or Claude Code (place `forge-bridge.exe` on `PATH` or set `command` to its full path; set `FORGE_WORKSPACE` if launched outside the target repo):

```json
{
  "mcpServers": {
    "droid-forge": {
      "command": "forge-bridge.exe",
      "args": [],
      "env": {
        "FORGE_DAEMON_URL": "ws://127.0.0.1:9090/ws",
        "FORGE_WORKSPACE": ".",
        "FORGE_HUD_INTERVAL_SECS": "5"
      }
    }
  }
}
```

`.github/workflows/build.yml` gates both release binaries behind `check` (`rustfmt`, `clippy -D warnings -W clippy::unwrap_used -W clippy::expect_used`, `cargo test --workspace`) and uploads `forge-daemon-arm64` (`ubuntu-latest`) and `forge-bridge-windows` (`windows-latest`):

```powershell
gh run list --workflow build.yml --branch main --limit 1 `
  --json databaseId,conclusion,headSha
gh run download <run-id> --name forge-daemon-arm64 `
  --dir artifacts/forge-daemon
gh run download <run-id> --name forge-bridge-windows `
  --dir artifacts/forge-bridge
```

Cross-compiling `forge-daemon` locally on Linux:

```bash
sudo apt-get update && sudo apt-get install -y gcc-aarch64-linux-gnu musl-tools
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-gnu-gcc
cargo build --release -p forge-daemon --target aarch64-unknown-linux-musl
```

</details>

<p align="center">
  <img src="./assets/divider.svg" alt="" width="100%" />
</p>

## Quick Start (Build & Deploy)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings `
  -W clippy::unwrap_used -W clippy::expect_used
cargo test --workspace
cargo build --release -p forge-bridge
```

Push the `aarch64` daemon binary to the device, start it as `root`, forward port `9090`, and open the OLED HUD:

```powershell
adb shell mkdir -p /data/local/tmp/droid-forge
adb push artifacts/forge-daemon/forge-daemon `
  /data/local/tmp/droid-forge/forge-daemon
adb shell chmod 755 /data/local/tmp/droid-forge/forge-daemon
adb forward tcp:9090 tcp:9090
adb shell "su -c '/data/local/tmp/droid-forge/forge-daemon'"
Start-Process "http://127.0.0.1:9090"
```

`adb forward tcp:9090 tcp:9090` exposes the `#000000` OLED HUD at `http://127.0.0.1:9090` and MCP JSON-RPC 2.0 at `ws://127.0.0.1:9090/ws`. Author: **Radim** ([`@fawk-qp`](https://github.com/fawk-qp)).
