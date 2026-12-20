#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$ROOT/../.." && pwd)"
COMPILE_ITERS="${COMPILE_ITERS:-15}"
EXEC_ITERS="${EXEC_ITERS:-15}"

HELO_BIN="${HELO_BIN:-${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo}"
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$REPO/target/release/helo"; fi
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$(command -v helo || true)"; fi
if [[ ! -x "$HELO_BIN" ]]; then
  echo "error: build release helo first (cargo build --release --bin helo)" >&2
  exit 1
fi

TMP="$(mktemp -d /tmp/helo_bench_comp.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

CSV_OUT="$ROOT/results.csv"
JSON_OUT="$ROOT/results.json"
echo "benchmark,toolchain,compile_iters,compile_cold_median_ms,compile_cold_p95_ms,compile_warm_ms,binary_bytes,exec_iters,exec_median_ms,exec_p95_ms" > "$CSV_OUT"

stats_from_ns() {
  tr ' ' '\n' | grep -E '^[0-9]+$' | sort -n | awk '
    { a[++n] = $1 }
    END {
      if (n == 0) { printf "0.000,0.000"; exit }
      mid = int((n + 1) / 2)
      p95i = int((n * 95 + 99) / 100); if (p95i > n) p95i = n
      printf "%.3f,%.3f", a[mid] / 1000000.0, a[p95i] / 1000000.0
    }'
}

JSON_ROWS=""

measure_target() {
  local name="$1" lang="$2" out_bin="$3"
  shift 3
  local comp_ns=""
  for _ in $(seq 1 "$COMPILE_ITERS"); do
    local t0 t1
    t0=$(date +%s%N); "$@" >/dev/null; t1=$(date +%s%N)
    comp_ns="${comp_ns} $((t1 - t0))"
  done
  local c_stats c_med c_p95 warm_ms="null"
  c_stats=$(echo "$comp_ns" | stats_from_ns)
  c_med="${c_stats%%,*}"; c_p95="${c_stats##*,}"
  if [[ "$lang" == "Helonium AOT" ]]; then
    local prof
    prof=$("$HELO_BIN" bench "$ROOT/${name}.hl" --iters 3 --json --profile 2>/dev/null || echo "{}")
    warm_ms=$(echo "$prof" | sed -n 's/.*"compile_ms":\([0-9.]*\).*/\1/p' | head -n1)
    warm_ms="${warm_ms:-null}"
  fi
  # `helo-host` is pre-stripped via Cargo.toml; GNU `strip` drops EOF trailer blobs.
  if [[ "$lang" != "Helonium AOT" ]]; then strip "$out_bin" 2>/dev/null || true; fi
  local bytes
  bytes=$(stat -c%s "$out_bin")
  "$out_bin" >/dev/null # 1 warmup run (excluded from stats)
  local tmp_dir num_lines=0
  tmp_dir=$(mktemp -d)
  for _ in $(seq 1 "$EXEC_ITERS"); do
    local out idx=0 line
    out=$("$out_bin")
    while IFS= read -r line; do
      [[ -z "$line" ]] && continue
      idx=$((idx + 1))
      echo "$line" >> "$tmp_dir/l_${idx}"
    done <<< "$out"
    num_lines="$idx"
  done
  local med_idx p95_idx k sub_name
  med_idx=$(( (EXEC_ITERS + 1) / 2 ))
  p95_idx=$(( (EXEC_ITERS * 95 + 99) / 100 ))
  [[ "$p95_idx" -gt "$EXEC_ITERS" ]] && p95_idx="$EXEC_ITERS"
  for k in $(seq 1 "$num_lines"); do
    local sorted med_ns p95_ns med_ms p95_ms
    sorted=$(sort -n "$tmp_dir/l_${k}")
    med_ns=$(echo "$sorted" | sed -n "${med_idx}p" | tr -dc '0-9')
    p95_ns=$(echo "$sorted" | sed -n "${p95_idx}p" | tr -dc '0-9')
    med_ms=$(awk -v n="$med_ns" 'BEGIN { printf "%.3f", n/1000000 }')
    p95_ms=$(awk -v n="$p95_ns" 'BEGIN { printf "%.3f", n/1000000 }')
    sub_name="$name"
    if [[ "$num_lines" -eq 3 ]]; then
      case "$k" in
        1) sub_name="${name}_256x1024" ;;
        2) sub_name="${name}_1024x2048" ;;
        3) sub_name="${name}_2048x4096" ;;
      esac
    fi
    printf "| %-18s | %-12s | %7s ms (p95 %6s) | %7s ms | %10s B | %7s ms (p95 %7s) |\n" \
      "$sub_name" "$lang" "$c_med" "$c_p95" "$warm_ms" "$bytes" "$med_ms" "$p95_ms"
    echo "$sub_name,$lang,$COMPILE_ITERS,$c_med,$c_p95,$warm_ms,$bytes,$EXEC_ITERS,$med_ms,$p95_ms" >> "$CSV_OUT"
    [[ -n "$JSON_ROWS" ]] && JSON_ROWS="${JSON_ROWS},"
    JSON_ROWS="${JSON_ROWS}{\"benchmark\":\"$sub_name\",\"toolchain\":\"$lang\",\"compile_iters\":$COMPILE_ITERS,\"compile_cold_median_ms\":$c_med,\"compile_cold_p95_ms\":$c_p95,\"compile_warm_ms\":$warm_ms,\"binary_bytes\":$bytes,\"exec_iters\":$EXEC_ITERS,\"exec_median_ms\":$med_ms,\"exec_p95_ms\":$p95_ms}"
  done
  rm -rf "$tmp_dir"
}

echo "| Benchmark | Toolchain | Cold CLI Compile (${COMPILE_ITERS}x) | Warm In-Proc | Binary Size | Exec Median (${EXEC_ITERS}x + 1 warmup) |"
echo "| :--- | :--- | ---: | ---: | ---: | ---: |"

for case_name in fib42 loop200m matvec; do
  measure_target "$case_name" "Helonium AOT" "$TMP/${case_name}_hl" "$HELO_BIN" build "$ROOT/${case_name}.hl" --release -o "$TMP/${case_name}_hl"
  measure_target "$case_name" "Rust -O3" "$TMP/${case_name}_rs" rustc -C opt-level=3 -C target-cpu=native "$ROOT/${case_name}.rs" -o "$TMP/${case_name}_rs"
  measure_target "$case_name" "C gcc -O3" "$TMP/${case_name}_c" gcc -O3 -march=native "$ROOT/${case_name}.c" -o "$TMP/${case_name}_c"
  if [[ "$case_name" != "matvec" ]] && command -v go >/dev/null 2>&1; then
    measure_target "$case_name" "Go" "$TMP/${case_name}_go" go build -ldflags="-s -w" -o "$TMP/${case_name}_go" "$ROOT/${case_name}.go"
  fi
done

CPU_MODEL=$(grep -m1 "model name" /proc/cpuinfo | cut -d: -f2- | xargs || uname -m)
cat > "$JSON_OUT" <<EOF
{
  "cpu": "$CPU_MODEL",
  "kernel": "$(uname -sr)",
  "helo_version": "$("$HELO_BIN" version 2>/dev/null || echo 'helo 2.0.0')",
  "rustc_version": "$(rustc --version)",
  "gcc_version": "$(gcc --version | head -n1)",
  "go_version": "$(go version)",
  "compile_iters": $COMPILE_ITERS,
  "exec_iters": $EXEC_ITERS,
  "warmup_execs": 1,
  "results": [$JSON_ROWS]
}
EOF
