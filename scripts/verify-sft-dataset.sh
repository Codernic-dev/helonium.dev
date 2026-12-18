#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATASET="$ROOT_DIR/benchmarks/ai_agent_eval/helonium_sft_micro_dataset.jsonl"

HELO_BIN="${HELO_BIN:-${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo}"
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$ROOT_DIR/target/release/helo"; fi
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$(command -v helo || true)"; fi
if [[ ! -x "$HELO_BIN" ]]; then
  echo "Building release helo binary..."
  cargo build --release --bin helo
  HELO_BIN="${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo"
  if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$ROOT_DIR/target/release/helo"; fi
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

total=0
ok_samples=0
hole_samples=0

while IFS= read -r line; do
  [[ -z "$line" ]] && continue
  total=$((total + 1))
  id="$(jq -r '.id' <<<"$line")"
  expect="$(jq -r '.expect' <<<"$line")"
  src_file="$TMP_DIR/${id}.hl"
  jq -r '.output' <<<"$line" > "$src_file"

  if [[ "$expect" == "ok" ]]; then
    set +e
    out="$("$HELO_BIN" check "$src_file" --json 2>&1)"
    set -e
    if ! grep -q '"ok":true' <<<"$out"; then
      echo "FAILED sample $id (expected ok): $out"
      exit 1
    fi
    ok_samples=$((ok_samples + 1))
    echo "PASS [ok]   $id"
  elif [[ "$expect" == "E0901" ]]; then
    set +e
    out="$("$HELO_BIN" check "$src_file" --json 2>&1)"
    set -e
    if ! grep -q 'E0901' <<<"$out"; then
      echo "FAILED sample $id (expected E0901): $out"
      exit 1
    fi
    hole_samples=$((hole_samples + 1))
    echo "PASS [hole] $id (E0901)"
  else
    echo "UNKNOWN expect mode '$expect' on $id"
    exit 1
  fi
done < "$DATASET"

echo "VERIFIED SFT DATASET: $total samples ($ok_samples ok, $hole_samples E0901 typed-hole)."
