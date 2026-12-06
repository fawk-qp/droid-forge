# droid-forge

Rust workspace pairing a Windows stdio MCP bridge with an aarch64 musl daemon on a rooted OnePlus 6 running Kali NetHunter.

[![build](https://img.shields.io/github/actions/workflow/status/fawk-qp/droid-forge/build.yml?branch=main&style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3)](https://github.com/fawk-qp/droid-forge/actions/workflows/build.yml)
![target](https://img.shields.io/badge/target-aarch64--unknown--linux--musl-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3)
![host](https://img.shields.io/badge/host-Windows_x64-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3)
![license](https://img.shields.io/badge/license-unspecified-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3)
![rust](https://img.shields.io/badge/rust-edition--2021-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3)

## Hardware Safety & Isolation

- Alert Slider Kill-Switch: OnePlus 6 tri-state slider top position sends `SIGSTOP` to tracked sandbox PIDs and rejects `tools/call` with JSON-RPC `-32001`; release sends `SIGCONT`.
- OverlayFS Isolation: per-thread `upper`/`work`/`merged` layers over the read-only Kali NetHunter rootfs; `sandbox_destroy` lazily unmounts `dev`/`proc`/`sys`/`merged` and wipes the thread directory without touching the base rootfs.
- Battery Guard: hysteresis charge bypass through `input_suspend` with `charging_enabled` fallback; suspend at `>=52%` or `>=42.0°C`, resume only at `<=48%` and `<39.0°C`.

## Architecture

```mermaid
flowchart LR
  subgraph Host["Windows Host"]
    T3["T3 Code"]
    Bridge["forge-bridge"]
    Ctx[".forge-context/"]
    Diff["git diff --stat"]
  end

  subgraph Device["OnePlus 6"]
    Daemon["forge-daemon"]
    Overlay["overlay.rs"]
    MCP["mcp.rs /ws"]
    HW["hardware.rs"]
    HUD["context_hud.rs /"]
  end

  T3 <-->|stdio MCP| Bridge
  Bridge <-->|forge/screenshot| Ctx
  Bridge <-->|diff stat| Diff
  Bridge <-->|WebSocket over ADB USB :9090| Daemon
  Daemon --> Overlay
  Daemon --> MCP
  Daemon --> HW
  Daemon --> HUD
```

`forge-bridge` forwards stdio JSON-RPC lines to `ws://127.0.0.1:9090/ws`, emits `forge/hud_update` on the configured interval, and writes `forge/screenshot` payloads under `.forge-context/`. The daemon serves the pure-black OLED HUD at `/` and MCP JSON-RPC 2.0 at `/ws`.

## Stack

| Category | Components |
|---|---|
| Runtime & HTTP | ![rust](https://img.shields.io/badge/rust-edition--2021-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![tokio](https://img.shields.io/badge/tokio-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![axum](https://img.shields.io/badge/axum-0.8-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![tower-http](https://img.shields.io/badge/tower--http-0.6-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![clap](https://img.shields.io/badge/clap-4-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![serde](https://img.shields.io/badge/serde-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![serde_json](https://img.shields.io/badge/serde__json-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![anyhow](https://img.shields.io/badge/anyhow-1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![tracing](https://img.shields.io/badge/tracing-0.1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![tracing-subscriber](https://img.shields.io/badge/tracing--subscriber-0.3-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |
| Linux / Hardware | ![evdev](https://img.shields.io/badge/evdev-0.12-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![nix](https://img.shields.io/badge/nix-0.29-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![overlayfs](https://img.shields.io/badge/overlayfs-cow-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![sysfs](https://img.shields.io/badge/sysfs-battery/slider-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![chroot](https://img.shields.io/badge/chroot-exec-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![signals](https://img.shields.io/badge/signals-sigstop/sigcont-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![nethunter](https://img.shields.io/badge/nethunter-kali--arm64-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![screencap](https://img.shields.io/badge/screencap-android-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![input](https://img.shields.io/badge/input-android-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![logcat](https://img.shields.io/badge/logcat-android-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |
| Media & FS | ![image](https://img.shields.io/badge/image-0.25-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![notify](https://img.shields.io/badge/notify-6.1-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |
| Bridge & CI | ![tokio-tungstenite](https://img.shields.io/badge/tokio--tungstenite-0.24-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![futures-util](https://img.shields.io/badge/futures--util-0.3-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![base64](https://img.shields.io/badge/base64-0.22-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![chrono](https://img.shields.io/badge/chrono-0.4-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![websocket](https://img.shields.io/badge/websocket-ws-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![json-rpc](https://img.shields.io/badge/json--rpc-2.0-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![github-actions](https://img.shields.io/badge/github--actions-ci-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![cargo](https://img.shields.io/badge/cargo-build-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![adb](https://img.shields.io/badge/adb-usb--forward-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) ![musl-tools](https://img.shields.io/badge/musl--tools-aarch64-0D1117?style=flat-square&color=0D1117&labelColor=0B0E14&logoColor=E6EDF3) |

## MCP Tools

JSON-RPC 2.0 over WebSocket. Methods: `initialize`, `ping`, `tools/list`, `tools/call`. `sandbox_*` tools operate on OverlayFS sandboxes; `device_*` tools call Android host commands. When the kill switch is engaged, `tools/call` returns `-32001`.

| Tool | Parameters | Behavior |
|---|---|---|
| `sandbox_create` | `thread_id` | Validates `[A-Za-z0-9_-]{1,64}`, creates `upper`/`work`/`merged`, mounts OverlayFS over the base rootfs, bind-mounts `/dev` `/proc` `/sys`, returns `thread_id`. |
| `sandbox_destroy` | `thread_id` | Removes the sandbox handle, lazy-unmounts `dev`/`sys`/`proc`/`merged`, deletes the thread directory (`upper`/`work`/`merged`), returns `thread_id`. |
| `sandbox_exec` | `thread_id`, `command`, `timeout_ms?` | Runs `/bin/bash -c command` through `chroot` into `merged`; tracks the PID for the kill switch; default timeout `30000` ms; returns `exit_code`, `stdout`, `stderr`, `timed_out`. |
| `device_screenshot` | none | Runs `screencap -p`, compresses to JPEG, returns MCP `image` content with `mimeType: image/jpeg`. |
| `device_input` | `action`, conditional params | Maps to Android `input`: `tap` needs `x`,`y`; `swipe` needs `x`,`y`,`x2`,`y2`; `text` needs `text`; `key` needs `text` as key name/code. Returns `exit_code`, `stdout`, `stderr`. |
| `device_logcat` | `filter?`, `lines?` | Runs `logcat -d -t <lines> <filter>`; defaults `filter=*:W`, `lines=100`, clamp `1..=1000`; returns `exit_code`, `stdout`, `stderr`. |

## Build & Deploy

Artifacts are produced by `.github/workflows/build.yml`: `forge-daemon-arm64` on `ubuntu-latest` and `forge-bridge-windows` on `windows-latest` after the `check` job.

```powershell
gh run list --workflow build.yml --branch main --limit 1 --json databaseId,conclusion,headSha
gh run download <run-id> --name forge-daemon-arm64 --dir artifacts/forge-daemon
gh run download <run-id> --name forge-bridge-windows --dir artifacts/forge-bridge
```

Local builds:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings -W clippy::unwrap_used -W clippy::expect_used
cargo test --workspace
cargo build --release -p forge-bridge
cargo build --release -p forge-daemon --target aarch64-unknown-linux-musl
```

For the daemon target on Linux, install `gcc-aarch64-linux-gnu` and `musl-tools`, then set `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-gnu-gcc` before the daemon build.

Deploy to the device and open the HUD:

```powershell
adb shell mkdir -p /data/local/tmp/droid-forge
adb push artifacts/forge-daemon/forge-daemon /data/local/tmp/droid-forge/forge-daemon
adb shell chmod 755 /data/local/tmp/droid-forge/forge-daemon
adb forward tcp:9090 tcp:9090
adb shell "su -c '/data/local/tmp/droid-forge/forge-daemon'"
Start-Process "http://127.0.0.1:9090"
```

`forge-daemon` must run as root for OverlayFS mounts, `chroot`, and sysfs writes. `adb forward tcp:9090 tcp:9090` exposes the HUD at `http://127.0.0.1:9090` and the MCP endpoint at `ws://127.0.0.1:9090/ws`.

`mcp.json` for T3 Code / Claude Code:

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

Put `forge-bridge.exe` on `PATH` or replace `command` with its absolute path. Set `FORGE_WORKSPACE` to the repository root if the client does not launch from it.

## Configuration

Clap `env` support maps each flag to the listed `FORGE_*` variable.

| Binary | Flag | Env | Default | Description |
|---|---|---|---|---|
| `forge-daemon` | `--bind` | `FORGE_BIND` | `0.0.0.0:9090` | HTTP/WebSocket listen address |
| `forge-daemon` | `--base-rootfs` | `FORGE_BASE_ROOTFS` | `/data/local/nhsystem/kali-arm64` | Read-only OverlayFS lowerdir |
| `forge-daemon` | `--sandbox-root` | `FORGE_SANDBOX_ROOT` | `/data/local/tmp/droid-forge/sandboxes` | Parent directory for per-thread `upper`/`work`/`merged` |
| `forge-daemon` | `--screenshot-dir` | `FORGE_SCREENSHOT_DIR` | disabled | Watch directory for screenshot files; emits `forge/screenshot` |
| `forge-daemon` | `--slider-dev` | `FORGE_SLIDER_DEV` | auto-detect | evdev path override for the tri-state slider |
| `forge-bridge` | `--daemon-url` | `FORGE_DAEMON_URL` | `ws://127.0.0.1:9090/ws` | Daemon WebSocket endpoint |
| `forge-bridge` | `--workspace` | `FORGE_WORKSPACE` | `.` | Workspace root for `.forge-context/` and `git diff --stat` |
| `forge-bridge` | `--hud-interval-secs` | `FORGE_HUD_INTERVAL_SECS` | `5` | Seconds between `forge/hud_update` pushes; minimum `1` |
