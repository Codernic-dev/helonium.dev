#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$ROOT/../.." && pwd)"

HELO_BIN="${HELO_BIN:-${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo}"
if [[ ! -x "$HELO_BIN" ]]; then
  HELO_BIN="$REPO/target/release/helo"
fi
if [[ ! -x "$HELO_BIN" ]]; then
  HELO_BIN="$(command -v helo || true)"
fi
if [[ ! -x "$HELO_BIN" ]]; then
  echo "error: build release helo first (cargo build --release --bin helo)" >&2
  exit 1
fi

TMP="$(mktemp -d /tmp/helo_bench_comp.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

measure_target() {
  local name="$1"
  local lang="$2"
  local out_bin="$3"
  shift 3

  local t0 t1 compile_ms
  t0=$(date +%s%N)
  "$@" >/dev/null
  t1=$(date +%s%N)
  compile_ms=$(awk "BEGIN { printf \"%.2f\", ($t1 - $t0) / 1000000 }")

  if [[ "$lang" != "Helonium AOT" ]]; then
    strip "$out_bin" 2>/dev/null || true
  fi
  local bytes
  bytes=$(stat -c%s "$out_bin")

  local times_ms=""
  for _ in 1 2 3 4 5; do
    local out
    out=$("$out_bin")
    local row
    row=$(echo "$out" | awk '{ printf "%s%.3f", (NR>1?",":""), $1/1000000 }')
    times_ms="${times_ms}${row}\n"
  done
  local best_ms
  best_ms=$(printf "$times_ms" | sort -t, -k1,1n | sed -n '3p')
  printf "| %-10s | %-13s | %9s ms | %10s B | %s ms |\n" "$name" "$lang" "$compile_ms" "$bytes" "$best_ms"
}

echo "| Benchmark  | Toolchain     | Compile Time | Binary Size  | Exec Median (ms) |"
echo "| :---       | :---          | ---:         | ---:         | ---:             |"

for case_name in fib42 loop200m matvec; do
  measure_target "$case_name" "Helonium AOT" "$TMP/${case_name}_hl" "$HELO_BIN" build "$ROOT/${case_name}.hl" --release -o "$TMP/${case_name}_hl"
  measure_target "$case_name" "Rust -O3" "$TMP/${case_name}_rs" rustc -C opt-level=3 -C target-cpu=native "$ROOT/${case_name}.rs" -o "$TMP/${case_name}_rs"
  measure_target "$case_name" "C gcc -O3" "$TMP/${case_name}_c" gcc -O3 -march=native "$ROOT/${case_name}.c" -o "$TMP/${case_name}_c"
  if [[ "$case_name" != "matvec" ]] && command -v go >/dev/null 2>&1; then
    measure_target "$case_name" "Go" "$TMP/${case_name}_go" go build -ldflags="-s -w" -o "$TMP/${case_name}_go" "$ROOT/${case_name}.go"
  fi
done
