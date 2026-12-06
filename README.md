# droid-forge

`droid-forge` pairs a Windows stdio MCP bridge (`forge-bridge`) with an `aarch64` musl daemon (`forge-daemon`) on a rooted OnePlus 6 running Kali NetHunter. It exposes copy-on-write OverlayFS sandboxes and Android host controls over WebSocket JSON-RPC 2.0 while monitoring hardware safety signals.

<p align="center">
  <a href="https://github.com/fawk-qp/droid-forge/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/fawk-qp/droid-forge/build.yml?branch=main&style=flat-square&color=0D1117&labelColor=0B0E14&logo=githubactions&logoColor=E6EDF3" alt="Build Status" /></a>
  <img src="https://img.shields.io/badge/Rust-Edition%202021-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=rust&logoColor=E6EDF3" alt="Rust Edition 2021" />
  <img src="https://img.shields.io/badge/Target-aarch64--musl-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=linux&logoColor=E6EDF3" alt="Target aarch64-unknown-linux-musl" />
  <img src="https://img.shields.io/badge/Host-Windows%20x64-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3" alt="Host Windows x64" />
  <img src="https://img.shields.io/badge/License-Unspecified-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3" alt="License Unspecified" />
</p>

## Hardware Safety & Isolation

- **Alert Slider Kill-Switch:** Moving the OnePlus 6 tri-state slider to the top position sends `SIGSTOP` to tracked sandbox PIDs and rejects `tools/call` requests with JSON-RPC `-32001`; releasing it sends `SIGCONT`. Falls back from `evdev` to `sysfs` polling (`250 ms`) if the input stream is unavailable.
- **OverlayFS Isolation:** Each `thread_id` mounts isolated `upper`/`work`/`merged` layers over the read-only Kali NetHunter base rootfs (`/data/local/nhsystem/kali-arm64`) with bind-mounted `/dev`, `/proc`, and `/sys`. `sandbox_destroy` lazily unmounts those paths and removes the thread directory without touching the base rootfs.
- **Battery Guard:** Polls `/sys/class/power_supply/battery` every `10 s` and toggles `input_suspend` (falling back to `charging_enabled`) with hysteresis: suspends charging at `>= 52%` or `>= 42.0 °C`, and resumes only at `<= 48%` and `< 39.0 °C`.

## Architecture

```mermaid
flowchart TD
  subgraph Host["Windows Host"]
    T3["T3 Code / MCP Client"]
    Bridge["forge-bridge (stdio MCP)"]
    Ctx[".forge-context/"]
    Diff["git diff --stat"]
  end

  subgraph Device["OnePlus 6 (Kali NetHunter)"]
    Daemon["forge-daemon"]
    Overlay["overlay.rs (OverlayFS + chroot)"]
    MCP["mcp.rs (/ws JSON-RPC 2.0)"]
    HW["hardware.rs (Slider + Battery)"]
    HUD["context_hud.rs (/ OLED HUD)"]
  end

  T3 <-->|stdio JSON-RPC| Bridge
  Bridge <-->|forge/screenshot| Ctx
  Bridge <-->|diff stat| Diff
  Bridge <-->|WebSocket over ADB :9090| Daemon
  Daemon --> Overlay
  Daemon --> MCP
  Daemon --> HW
  Daemon --> HUD
```

- **Host bridge (`forge-bridge`):** Forwards stdio JSON-RPC lines to `ws://127.0.0.1:9090/ws`, pushes `forge/hud_update` (`agent_status` + `git diff --stat`) on the configured interval, and writes `forge/screenshot` payloads under `.forge-context/`.
- **Device daemon (`forge-daemon`):** Serves the `#000000` OLED status HUD at `/`, handles MCP JSON-RPC 2.0 (`2025-06-18`) at `/ws`, and optionally watches a screenshot directory (`--screenshot-dir`) to emit JPEG thumbnails (`max 1280x2280`).

## Stack

| Category | Components |
| :--- | :--- |
| **Runtime & HTTP** | ![rust](https://img.shields.io/badge/rust-edition--2021-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=rust&logoColor=E6EDF3) ![tokio](https://img.shields.io/badge/tokio-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![axum](https://img.shields.io/badge/axum-0.8-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![tower-http](https://img.shields.io/badge/tower--http-0.6-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![clap](https://img.shields.io/badge/clap-4-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![serde](https://img.shields.io/badge/serde-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![serde_json](https://img.shields.io/badge/serde__json-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![anyhow](https://img.shields.io/badge/anyhow-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![tracing](https://img.shields.io/badge/tracing-0.1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![tracing-subscriber](https://img.shields.io/badge/tracing--subscriber-0.3-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |
| **Linux & Hardware** | ![evdev](https://img.shields.io/badge/evdev-0.12-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![nix](https://img.shields.io/badge/nix-0.29-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![overlayfs](https://img.shields.io/badge/overlayfs-cow-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![sysfs](https://img.shields.io/badge/sysfs-battery%2Fslider-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![chroot](https://img.shields.io/badge/chroot-exec-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![signals](https://img.shields.io/badge/signals-sigstop%2Fsigcont-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![nethunter](https://img.shields.io/badge/nethunter-kali--arm64-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=kalilinux&logoColor=E6EDF3) |
| **Android Host** | ![screencap](https://img.shields.io/badge/screencap-android-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=android&logoColor=E6EDF3) ![input](https://img.shields.io/badge/input-android-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=android&logoColor=E6EDF3) ![logcat](https://img.shields.io/badge/logcat-android-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=android&logoColor=E6EDF3) ![adb](https://img.shields.io/badge/adb-usb--forward-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=android&logoColor=E6EDF3) |
| **Media & FS** | ![image](https://img.shields.io/badge/image-0.25-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![notify](https://img.shields.io/badge/notify-6.1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |
| **Bridge & Protocol** | ![tokio-tungstenite](https://img.shields.io/badge/tokio--tungstenite-0.24-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![futures-util](https://img.shields.io/badge/futures--util-0.3-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![base64](https://img.shields.io/badge/base64-0.22-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![chrono](https://img.shields.io/badge/chrono-0.4-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![websocket](https://img.shields.io/badge/websocket-ws-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![json-rpc](https://img.shields.io/badge/json--rpc-2.0-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |
| **Build, CI & Test** | ![cargo](https://img.shields.io/badge/cargo-workspace-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=rust&logoColor=E6EDF3) ![github-actions](https://img.shields.io/badge/github--actions-ci-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=githubactions&logoColor=E6EDF3) ![musl-tools](https://img.shields.io/badge/musl--tools-aarch64-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logo=linux&logoColor=E6EDF3) ![tempfile](https://img.shields.io/badge/tempfile-3-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |

## MCP Tools

JSON-RPC 2.0 over WebSocket (`initialize`, `ping`, `tools/list`, `tools/call`). While the kill-switch is engaged, `tools/call` returns `-32001`.

| Tool | Parameters | Exact Behavior |
| :--- | :--- | :--- |
| `sandbox_create` | `thread_id` | Validates `thread_id` (`[A-Za-z0-9_-]`, `1..=64`), creates `upper`/`work`/`merged`, mounts OverlayFS over the base rootfs, bind-mounts `/dev`, `/proc`, `/sys`, and returns `thread_id`. |
| `sandbox_destroy` | `thread_id` | Removes the sandbox handle, lazy-unmounts `dev`/`sys`/`proc`/`merged`, deletes the thread directory, and returns `thread_id`. |
| `sandbox_exec` | `thread_id`, `command`, `timeout_ms?` | Runs `/bin/bash -c` via `chroot` in `merged` and tracks the PID (`30000 ms` default timeout); returns `exit_code`, `stdout`, `stderr`, `timed_out`. |
| `device_screenshot` | `none` | Runs `screencap -p`, compresses to JPEG (`max 1080x2280`), and returns MCP `image` content (`mimeType: image/jpeg`). |
| `device_input` | `action`, coords / `text` | Maps to Android `input`: `tap` (`x`, `y`), `swipe` (`x`, `y`, `x2`, `y2`), `text` (`text`), `key` (`text` key name/code); returns `exit_code`, `stdout`, `stderr`. |
| `device_logcat` | `filter?`, `lines?` | Runs `logcat -d -t <lines> <filter>` (defaults `*:W`, `100`, clamped `1..=1000`); returns `exit_code`, `stdout`, `stderr`. |

## Deep-Dives

<details>
<summary><strong>Configuration Parameters (CLI Flags &amp; <code>FORGE_*</code> Env)</strong></summary>

Clap `env` support maps every flag to its `FORGE_*` environment variable.

### `forge-daemon`

| Flag / Env | Default | Description |
| :--- | :--- | :--- |
| `--bind` / `FORGE_BIND` | `0.0.0.0:9090` | HTTP and WebSocket listen address |
| `--base-rootfs` / `FORGE_BASE_ROOTFS` | `/data/local/nhsystem/kali-arm64` | Read-only OverlayFS lowerdir |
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
<summary><strong>MCP Client Setup (<code>mcp.json</code> for T3 Code / Claude Code)</strong></summary>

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

Place `forge-bridge.exe` on `PATH` or set `command` to its absolute path. Set `FORGE_WORKSPACE` to the target repository root if the client launches outside it.

</details>

<details>
<summary><strong>CI Artifacts &amp; Cross-Compilation Details</strong></summary>

`.github/workflows/build.yml` gates both release binaries behind `check` (`rustfmt`, `clippy -D warnings -W clippy::unwrap_used -W clippy::expect_used`, `cargo test --workspace`) and uploads `forge-daemon-arm64` (`ubuntu-latest`) and `forge-bridge-windows` (`windows-latest`).

```powershell
gh run list --workflow build.yml --branch main --limit 1 `
  --json databaseId,conclusion,headSha
gh run download <run-id> --name forge-daemon-arm64 `
  --dir artifacts/forge-daemon
gh run download <run-id> --name forge-bridge-windows `
  --dir artifacts/forge-bridge
```

To cross-compile `forge-daemon` locally on Linux:

```bash
sudo apt-get update && sudo apt-get install -y gcc-aarch64-linux-gnu musl-tools
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-gnu-gcc
cargo build --release -p forge-daemon --target aarch64-unknown-linux-musl
```

</details>

## Quick Start (Build & Deploy)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings `
  -W clippy::unwrap_used -W clippy::expect_used
cargo test --workspace
cargo build --release -p forge-bridge
```

Deploy `forge-daemon` to the device as `root` (required for OverlayFS mounts, `chroot`, and `sysfs` writes) and forward port `9090`:

```powershell
adb shell mkdir -p /data/local/tmp/droid-forge
adb push artifacts/forge-daemon/forge-daemon `
  /data/local/tmp/droid-forge/forge-daemon
adb shell chmod 755 /data/local/tmp/droid-forge/forge-daemon
adb forward tcp:9090 tcp:9090
adb shell "su -c '/data/local/tmp/droid-forge/forge-daemon'"
Start-Process "http://127.0.0.1:9090"
```

`adb forward tcp:9090 tcp:9090` exposes the OLED HUD at `http://127.0.0.1:9090` and the MCP WebSocket endpoint at `ws://127.0.0.1:9090/ws`. Author: **Radim** ([`@fawk-qp`](https://github.com/fawk-qp)).
