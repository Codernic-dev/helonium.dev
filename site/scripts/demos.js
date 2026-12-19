// SPDX-License-Identifier: Apache-2.0
const LIVE_DEMOS = {
  gate: {
    title: "helo_gate — Zero-Trust AI Agent / MCP Firewall",
    desc: "Evaluates agent tool calls against allowlist, 500-token budget, and Secret<str> exfiltration rules, returning a BLAKE3 audit receipt.",
    endpoint: "/api/demos/gate",
    source: "https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_gate",
    presets: [
      { label: "Allow tool", body: { tool_name: "helo_oracle", payload: "src/", cost_tokens: 120 } },
      { label: "Secret leak", body: { tool_name: "helo_check", payload: "sk_live_example_token", cost_tokens: 10 } },
      { label: "Budget over", body: { tool_name: "helo_test", payload: "ok", cost_tokens: 900 } },
      { label: "Blocked tool", body: { tool_name: "raw_bash", payload: "id", cost_tokens: 10 } }
    ]
  },
  vault: {
    title: "helo_vault — AES-256-GCM Secret Vault",
    desc: "Derives a 256-bit key via SHA-256, seals your input with AES-256-GCM, and verifies the roundtrip (or rejects tampered AAD).",
    endpoint: "/api/demos/vault",
    source: "https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_vault",
    presets: [
      { label: "Seal & verify", body: { plaintext: "hello-helonium", nonce: "123456789012", tamper: false } },
      { label: "Simulate tamper", body: { plaintext: "hello-helonium", nonce: "123456789012", tamper: true } }
    ]
  },
  kv: {
    title: "helo_kv — Contract-Checked TTL Key-Value Store",
    desc: "Stateful in-memory key-value engine with real monotonic TTL expiration and capacity limit (64 entries).",
    endpoint: "/api/demos/kv",
    source: "https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_kv",
    presets: [
      { label: "Put (60s TTL)", body: { action: "put", key: "demo:hello", value: "world", ttl_sec: 60 } },
      { label: "Get", body: { action: "get", key: "demo:hello" } },
      { label: "Delete", body: { action: "del", key: "demo:hello" } },
      { label: "Stats", body: { action: "stats" } }
    ]
  },
  webhooks: {
    title: "helo_webhooks — HMAC-SHA256 Anti-Replay Verifier",
    desc: "Computes HMAC-SHA256, validates in constant time, enforces a 300s skew window, and blocks duplicate event_id replays.",
    endpoint: "/api/demos/webhooks",
    source: "https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_webhooks",
    presets: [
      { label: "Valid event", body: { event_id: "evt_web_101", payload: "{\"amount\":4200}" } },
      { label: "Bad signature", body: { event_id: "evt_web_bad", payload: "{\"amount\":4200}", sig_hex: "0000deadbeef" } },
      { label: "Stale timestamp", body: { event_id: "evt_web_old", payload: "ping", event_ts: 1 } }
    ]
  },
  embed: {
    title: "helo_embed — BitNet b1.58 Ternary SIMD Search",
    desc: "Executes the compiled #[kernel] simd::ternary_matvec dot product against 4 indexed ternary doc vectors.",
    endpoint: "/api/demos/embed",
    source: "https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_embed",
    presets: [
      { label: "Match security", body: { t0: 1, t1: 1, t2: 1, t3: 1 } },
      { label: "Match compiler", body: { t0: 1, t1: 0, t2: 1, t3: -1 } },
      { label: "Match runtime", body: { t0: 0, t1: 1, t2: 1, t3: 0 } },
      { label: "Match noise", body: { t0: -1, t1: -1, t2: 0, t3: 1 } }
    ]
  },
  saas: {
    title: "saas_platform — Hexagonal RBAC API",
    desc: "Enforces role-based authorization for project creation and billing checks behind clean hexagonal boundaries.",
    endpoint: "/api/demos/saas",
    source: "https://github.com/Codernic-dev/helonium.dev/tree/main/examples/saas_platform",
    presets: [
      { label: "Viewer create (deny)", body: { role: "viewer", action: "create_project", project_name: "acme" } },
      { label: "Admin create (allow)", body: { role: "admin", action: "create_project", project_name: "acme" } },
      { label: "Viewer billing (deny)", body: { role: "viewer", action: "allow_billing" } },
      { label: "Read workspace", body: { role: "viewer", action: "read_workspace" } }
    ]
  }
};

let activeDemoKey = "gate";

function updateCurlSnippet() {
  const demo = LIVE_DEMOS[activeDemoKey];
  const raw = document.getElementById("live-demo-payload").value.replace(/\s+/g, " ").trim();
  const escaped = raw.replace(/'/g, "'\\''");
  const cmd = "curl -sS -X POST -H 'Content-Type: application/json' -d '" + escaped + "' https://helonium.dev" + demo.endpoint;
  document.getElementById("live-demo-output").textContent = cmd;
}

function renderDemoPresets(demo) {
  const wrap = document.getElementById("live-demo-presets");
  const ta = document.getElementById("live-demo-payload");
  wrap.innerHTML = "";
  demo.presets.forEach((p, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "copy-btn";
    btn.textContent = p.label;
    btn.addEventListener("click", () => {
      ta.value = JSON.stringify(p.body, null, 2);
      updateCurlSnippet();
    });
    wrap.appendChild(btn);
    if (idx === 0) ta.value = JSON.stringify(p.body, null, 2);
  });
}

function selectLiveDemo(key) {
  const demo = LIVE_DEMOS[key];
  if (!demo) return;
  activeDemoKey = key;
  document.getElementById("live-demo-title").textContent = demo.title;
  document.getElementById("live-demo-desc").textContent = demo.desc;
  document.getElementById("live-demo-endpoint").textContent = "POST " + demo.endpoint;
  document.getElementById("live-demo-source").href = demo.source;
  document.getElementById("live-demo-badge").textContent = "Live K3s Endpoint · curl ready";
  document.querySelectorAll("[data-live-demo]").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.liveDemo === key);
  });
  renderDemoPresets(demo);
  updateCurlSnippet();
}

function copyCurlCommand() {
  const text = document.getElementById("live-demo-output").textContent.trim();
  const btn = document.getElementById("live-demo-send");
  if (navigator.clipboard && navigator.clipboard.writeText) {
    navigator.clipboard.writeText(text).then(() => {
      btn.textContent = "Copied curl Command";
      setTimeout(() => { btn.textContent = "Copy Live curl Command"; }, 1600);
    });
  }
}

document.addEventListener("DOMContentLoaded", () => {
  document.querySelectorAll("[data-live-demo]").forEach((btn) => {
    btn.addEventListener("click", () => selectLiveDemo(btn.dataset.liveDemo));
  });
  document.getElementById("live-demo-payload").addEventListener("input", updateCurlSnippet);
  document.getElementById("live-demo-send").addEventListener("click", copyCurlCommand);
  selectLiveDemo("gate");
});
