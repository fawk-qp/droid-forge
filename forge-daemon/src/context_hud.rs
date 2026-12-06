use axum::response::Html;

pub async fn oled_hud_page() -> Html<&'static str> {
    Html(OLED_PAGE)
}

const OLED_PAGE: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>droid-forge HUD</title>
<style>
  html, body { background: #000; }
  body {
    color: #d8d8d8;
    font-family: ui-monospace, "Cascadia Mono", Menlo, Consolas, monospace;
    margin: 0;
    padding: 16px;
  }
  h1 {
    color: #fff;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: 0.25em;
    margin: 0 0 16px;
  }
  .grid {
    display: grid;
    gap: 10px;
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  }
  .card {
    border: 1px solid #1c1c1c;
    padding: 10px 12px;
  }
  .label {
    color: #5c5c5c;
    font-size: 10px;
    letter-spacing: 0.18em;
    text-transform: uppercase;
  }
  .value {
    font-size: 18px;
    margin-top: 4px;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .on { color: #ff453a; }
  .off { color: #30d158; }
  #diff {
    color: #9a9a9a;
    font-size: 12px;
    margin: 4px 0 0;
    white-space: pre-wrap;
    word-break: break-word;
  }
</style>
</head>
<body>
<h1>DROID-FORGE</h1>
<div class="grid">
  <div class="card"><div class="label">Kill Switch</div><div class="value off" id="kill">--</div></div>
  <div class="card"><div class="label">Agent</div><div class="value" id="agent">--</div></div>
  <div class="card"><div class="label">Battery</div><div class="value" id="battery">--</div></div>
  <div class="card"><div class="label">Thermal</div><div class="value" id="thermal">--</div></div>
  <div class="card"><div class="label">Sandboxes</div><div class="value" id="sandboxes">--</div></div>
  <div class="card"><div class="label">PIDs</div><div class="value" id="pids">--</div></div>
</div>
<div class="card" style="margin-top:10px">
  <div class="label">git diff --stat</div>
  <pre id="diff">--</pre>
</div>
<script>
(function () {
  "use strict";

  function text(id, value) {
    document.getElementById(id).textContent = value;
  }

  function render(d) {
    var kill = document.getElementById("kill");
    kill.textContent = d.kill_switch ? "ENGAGED" : "OFF";
    kill.className = "value " + (d.kill_switch ? "on" : "off");
    text("agent", d.agent_status || "IDLE");

    var b = d.battery || {};
    var batt = b.level_pct != null ? b.level_pct + "%" : "--";
    if (b.charging) batt += " (charging)";
    text("battery", batt);
    text("thermal", b.temp_c != null ? b.temp_c.toFixed(1) + " C" : "--");

    text("sandboxes", (d.active_sandboxes || []).join("\n") || "none");
    text("pids", (d.active_pids || []).join(", ") || "none");
    text("diff", d.git_diff_stat || "clean");
  }

  function connect() {
    var proto = location.protocol === "https:" ? "wss" : "ws";
    var ws = new WebSocket(proto + "://" + location.host + "/ws");
    ws.onmessage = function (ev) {
      try {
        var d = JSON.parse(ev.data);
        if (d && d.type === "forge/hud_state") render(d);
      } catch (e) { /* ignore malformed frames */ }
    };
    ws.onclose = function () { setTimeout(connect, 2000); };
    ws.onerror = function () { ws.close(); };
  }

  connect();
})();
</script>
</body>
</html>
"#;
