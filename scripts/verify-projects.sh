#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

HELO_BIN="${HELO_BIN:-${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo}"
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$ROOT_DIR/target/release/helo"; fi
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$(command -v helo || true)"; fi
if [[ ! -x "$HELO_BIN" ]]; then
  echo "Building release helo binary..."
  cargo build --release --bin helo
  HELO_BIN="${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo"
  if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$ROOT_DIR/target/release/helo"; fi
fi

export HELO_PACKAGES_DIR="${HELO_PACKAGES_DIR:-$ROOT_DIR/packages}"
TMP_OUT="$(mktemp -d)"
trap 'rm -rf "$TMP_OUT"' EXIT

echo "[1/11] Fullstack SaaS Backend (examples/saas_platform/backend)"
"$HELO_BIN" check examples/saas_platform/backend --json | grep -q '"ok":true'
"$HELO_BIN" oracle examples/saas_platform/backend --json >/dev/null
"$HELO_BIN" test examples/saas_platform/backend --all

echo "[2/11] Helonium UI SaaS Frontend (examples/saas_platform/frontend)"
(cd examples/saas_platform/frontend && "$HELO_BIN" ui verify . --json | grep -q '"ok":true')

echo "[3/11] AI Guard Checkout App with SQL, Plugins & Oracles (examples/ai_guard_app)"
"$HELO_BIN" check examples/ai_guard_app --json | grep -q '"ok":true'
"$HELO_BIN" oracle examples/ai_guard_app --json >/dev/null
"$HELO_BIN" test examples/ai_guard_app --all

echo "[4/11] Self-Hosted Helonium Compiler Bootstrap (selfhost)"
"$HELO_BIN" check selfhost
"$HELO_BIN" oracle selfhost --json >/dev/null
"$HELO_BIN" test selfhost --all

echo "[5/11] Official Agent Package (packages/helo-agent)"
"$HELO_BIN" test packages/helo-agent --unit

echo "[6/11] Standalone Sectionless ELF Build & Execution (examples/showcase.hl)"
"$HELO_BIN" build examples/showcase.hl --release -o "$TMP_OUT/showcase"
"$TMP_OUT/showcase" >/dev/null
ls -lh "$TMP_OUT/showcase"

for app_idx in \
  "7:helo_gate:Zero-Trust AI Agent MCP Firewall" \
  "8:helo_vault:AES-256-GCM Secret Vault" \
  "9:helo_kv:Contract-Checked TTL Key-Value Store" \
  "10:helo_webhooks:HMAC-SHA256 Anti-Replay Webhook Verifier" \
  "11:helo_embed:BitNet b1.58 Ternary SIMD Vector Search"; do
  IFS=':' read -r idx app_dir app_title <<< "$app_idx"
  echo "[$idx/11] $app_title (examples/$app_dir)"
  "$HELO_BIN" check "examples/$app_dir" --json | grep -q '"ok":true'
  "$HELO_BIN" oracle "examples/$app_dir" --json >/dev/null
  "$HELO_BIN" test "examples/$app_dir" --all
  "$HELO_BIN" build "examples/$app_dir" --release -o "$TMP_OUT/$app_dir"
  "$TMP_OUT/$app_dir"
done

echo "ALL 11 HELONIUM REAL-WORLD PROJECT PROOFS PASSED."
