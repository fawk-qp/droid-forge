use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::broadcast;

use crate::overlay;
use crate::state::{AppState, HostHudUpdate};

type WsSink = SplitSink<WebSocket, Message>;

const DEFAULT_EXEC_TIMEOUT_MS: u64 = 30_000;

pub async fn ws_handler(ws: WebSocketUpgrade, State(state): State<Arc<AppState>>) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: Arc<AppState>) {
    let (mut sink, mut stream) = socket.split();
    let mut events = state.events_tx.subscribe();

    let snapshot = state.hud_snapshot().await;
    if let Ok(text) = serde_json::to_string(&crate::state::DaemonEvent::hud_state(snapshot)) {
        let _ = sink.send(Message::Text(text.into())).await;
    }

    loop {
        tokio::select! {
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if on_client_message(text.as_str(), &state, &mut sink).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
            event = events.recv() => {
                match event {
                    Ok(event) => {
                        if let Ok(text) = serde_json::to_string(&event) {
                            if sink.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

async fn on_client_message(text: &str, state: &AppState, sink: &mut WsSink) -> anyhow::Result<()> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Ok(());
    };

    if value.get("type").and_then(Value::as_str) == Some("forge/hud_update") {
        if let Ok(update) = serde_json::from_value::<HostHudUpdate>(value) {
            let mut hud = state.host_hud.write().await;
            if update.agent_status.is_some() {
                hud.agent_status = update.agent_status;
            }
            if update.git_diff_stat.is_some() {
                hud.git_diff_stat = update.git_diff_stat;
            }
            drop(hud);
            state.broadcast_hud().await;
        }
        return Ok(());
    }

    if let Some(response) = handle_jsonrpc(&value, state).await {
        let text = serde_json::to_string(&response)?;
        sink.send(Message::Text(text.into())).await?;
    }
    Ok(())
}

fn jsonrpc_response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn jsonrpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

fn tool_result(payload: Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": payload.to_string() }],
    })
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

async fn handle_tool_call(request: &Value, state: &AppState, id: &Value) -> Value {
    if state.is_killed() {
        return jsonrpc_error(id, -32001, "kill switch engaged");
    }

    let params = request.get("params").cloned().unwrap_or(json!({}));
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or(json!({}));

    match name {
        "sandbox_create" => {
            let Some(thread_id) = arg_str(&args, "thread_id") else {
                return jsonrpc_error(id, -32602, "missing required argument: thread_id");
            };
            match overlay::create_env(
                thread_id,
                &state.base_rootfs,
                &state.sandbox_root,
                state.backend.as_ref(),
            ) {
                Ok(handle) => {
                    state
                        .sandboxes
                        .write()
                        .await
                        .insert(thread_id.to_string(), handle);
                    state.broadcast_hud().await;
                    jsonrpc_response(id, tool_result(json!({ "thread_id": thread_id })))
                }
                Err(e) => jsonrpc_error(id, -32000, &e.to_string()),
            }
        }
        "sandbox_destroy" => {
            let Some(thread_id) = arg_str(&args, "thread_id") else {
                return jsonrpc_error(id, -32602, "missing required argument: thread_id");
            };
            let handle = state.sandboxes.write().await.remove(thread_id);
            let Some(handle) = handle else {
                return jsonrpc_error(id, -32000, "sandbox not found");
            };
            match overlay::destroy_env(&handle, state.backend.as_ref()) {
                Ok(()) => {
                    state.broadcast_hud().await;
                    jsonrpc_response(id, tool_result(json!({ "thread_id": thread_id })))
                }
                Err(e) => jsonrpc_error(id, -32000, &e.to_string()),
            }
        }
        "sandbox_exec" => {
            let Some(thread_id) = arg_str(&args, "thread_id") else {
                return jsonrpc_error(id, -32602, "missing required argument: thread_id");
            };
            let Some(command) = arg_str(&args, "command") else {
                return jsonrpc_error(id, -32602, "missing required argument: command");
            };
            let sandbox = state.sandboxes.read().await.get(thread_id).cloned();
            let Some(sandbox) = sandbox else {
                return jsonrpc_error(id, -32000, "sandbox not found");
            };
            let timeout_ms = args
                .get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_EXEC_TIMEOUT_MS);
            match overlay::exec_in_sandbox(&sandbox, command, timeout_ms, &state.active_pids).await
            {
                Ok(result) => {
                    let payload = serde_json::to_value(&result).unwrap_or_else(|_| json!({}));
                    jsonrpc_response(id, tool_result(payload))
                }
                Err(e) => jsonrpc_error(id, -32000, &e.to_string()),
            }
        }
        "device_screenshot" => {
            match tokio::process::Command::new("screencap")
                .arg("-p")
                .output()
                .await
            {
                Ok(out) if out.status.success() => {
                    let raw = out.stdout;
                    match tokio::task::spawn_blocking(move || {
                        crate::context_hud::compress_image_bytes(&raw, 1080, 2280)
                    })
                    .await
                    {
                        Ok(Ok(b64)) => jsonrpc_response(
                            id,
                            json!({
                                "content": [{
                                    "type": "image",
                                    "data": b64,
                                    "mimeType": "image/jpeg",
                                }]
                            }),
                        ),
                        Ok(Err(e)) => jsonrpc_error(id, -32000, &e.to_string()),
                        Err(e) => jsonrpc_error(id, -32000, &e.to_string()),
                    }
                }
                Ok(out) => jsonrpc_error(
                    id,
                    -32000,
                    &format!(
                        "screencap failed: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    ),
                ),
                Err(e) => jsonrpc_error(id, -32000, &e.to_string()),
            }
        }
        "device_input" => {
            let Some(action) = arg_str(&args, "action") else {
                return jsonrpc_error(id, -32602, "missing required argument: action");
            };
            match device_input_args(&args, action) {
                Ok(input_args) => run_android_command(id, "input", input_args).await,
                Err(e) => jsonrpc_error(id, -32602, &e.to_string()),
            }
        }
        "device_logcat" => {
            let filter = arg_str(&args, "filter").unwrap_or("*:W");
            let lines = args
                .get("lines")
                .and_then(Value::as_u64)
                .unwrap_or(100)
                .clamp(1, 1000);
            run_android_command(
                id,
                "logcat",
                vec![
                    "-d".into(),
                    "-t".into(),
                    lines.to_string(),
                    filter.to_string(),
                ],
            )
            .await
        }
        _ => jsonrpc_error(id, -32602, "unknown tool"),
    }
}

fn device_input_args(args: &Value, action: &str) -> anyhow::Result<Vec<String>> {
    let coord = |key: &str| -> anyhow::Result<String> {
        args.get(key)
            .and_then(Value::as_i64)
            .map(|v| v.to_string())
            .ok_or_else(|| anyhow::anyhow!("missing required argument: {key}"))
    };

    match action {
        "tap" => Ok(vec!["tap".into(), coord("x")?, coord("y")?]),
        "swipe" => Ok(vec![
            "swipe".into(),
            coord("x")?,
            coord("y")?,
            coord("x2")?,
            coord("y2")?,
        ]),
        "text" => {
            let text = arg_str(args, "text")
                .ok_or_else(|| anyhow::anyhow!("missing required argument: text"))?;
            Ok(vec!["text".into(), text.to_string()])
        }
        "key" => {
            let key = arg_str(args, "text")
                .ok_or_else(|| anyhow::anyhow!("missing required argument: text"))?;
            Ok(vec!["keyevent".into(), key.to_string()])
        }
        other => Err(anyhow::anyhow!("invalid action: {other}")),
    }
}

async fn run_android_command(id: &Value, program: &str, args: Vec<String>) -> Value {
    match tokio::process::Command::new(program)
        .args(&args)
        .output()
        .await
    {
        Ok(out) => {
            let payload = json!({
                "exit_code": out.status.code(),
                "stdout": String::from_utf8_lossy(&out.stdout),
                "stderr": String::from_utf8_lossy(&out.stderr),
            });
            jsonrpc_response(id, tool_result(payload))
        }
        Err(e) => jsonrpc_error(id, -32000, &e.to_string()),
    }
}

fn tools_list() -> Value {
    json!({
        "tools": [
            {
                "name": "sandbox_create",
                "description": "Create an OverlayFS copy-on-write sandbox for a thread",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string", "description": "Sandbox/thread identifier ([A-Za-z0-9_-], 1-64 chars)" }
                    },
                    "required": ["thread_id"]
                }
            },
            {
                "name": "sandbox_destroy",
                "description": "Destroy a sandbox and unmount its OverlayFS",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" }
                    },
                    "required": ["thread_id"]
                }
            },
            {
                "name": "sandbox_exec",
                "description": "Run a bash command inside a sandbox via chroot",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "thread_id": { "type": "string" },
                        "command": { "type": "string", "description": "Command passed to /bin/bash -c inside the sandbox" },
                        "timeout_ms": { "type": "integer", "minimum": 1, "default": DEFAULT_EXEC_TIMEOUT_MS }
                    },
                    "required": ["thread_id", "command"]
                }
            },
            {
                "name": "device_screenshot",
                "description": "Capture the device screen via screencap and return a compressed JPEG image",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                }
            },
            {
                "name": "device_input",
                "description": "Inject input into the Android device (tap, swipe, text, keyevent)",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["tap", "swipe", "text", "key"] },
                        "x": { "type": "integer" },
                        "y": { "type": "integer" },
                        "x2": { "type": "integer" },
                        "y2": { "type": "integer" },
                        "text": { "type": "string", "description": "Text to type, or key name/code for action=key" }
                    },
                    "required": ["action"]
                }
            },
            {
                "name": "device_logcat",
                "description": "Dump recent Android logcat output",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "filter": { "type": "string", "default": "*:W", "description": "logcat filter spec" },
                        "lines": { "type": "integer", "minimum": 1, "maximum": 1000, "default": 100 }
                    }
                }
            }
        ]
    })
}

async fn handle_jsonrpc(request: &Value, state: &AppState) -> Option<Value> {
    let method = request.get("method").and_then(Value::as_str)?;
    let id = request.get("id")?.clone();

    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "forge-daemon",
                "version": env!("CARGO_PKG_VERSION"),
            },
        }),
        "ping" => json!({}),
        "tools/list" => tools_list(),
        "tools/call" => return Some(handle_tool_call(request, state, &id).await),
        _ => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found" },
            }));
        }
    };

    Some(jsonrpc_response(&id, result))
}
