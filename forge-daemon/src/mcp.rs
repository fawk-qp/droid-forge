use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::broadcast;

use crate::state::{AppState, HostHudUpdate};

type WsSink = SplitSink<WebSocket, Message>;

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

    if let Some(response) = handle_jsonrpc(&value) {
        let text = serde_json::to_string(&response)?;
        sink.send(Message::Text(text.into())).await?;
    }
    Ok(())
}

fn handle_jsonrpc(request: &Value) -> Option<Value> {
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
        "tools/list" => json!({ "tools": [] }),
        _ => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found" },
            }));
        }
    };

    Some(json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
}
