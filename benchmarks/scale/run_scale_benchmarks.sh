#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$ROOT/../.." && pwd)"
ITERS="${ITERS:-15}"
HELO_BIN="${HELO_BIN:-${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo}"
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$REPO/target/release/helo"; fi
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$(command -v helo || true)"; fi
if [[ ! -x "$HELO_BIN" ]]; then
  echo "error: build release helo first (cargo build --release --bin helo)" >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

CSV_OUT="$ROOT/results.csv"
JSON_OUT="$ROOT/results.json"
echo "benchmark,kind,iters,median_ms,p95_ms,peak_rss_kb,binary_bytes" > "$CSV_OUT"
JSON_ROWS=""

stats_ms() {
  local file="$1" count="$2" sorted med_idx p95_idx med_ns p95_ns med_ms p95_ms
  sorted=$(sort -n "$file")
  med_idx=$(( (count + 1) / 2 ))
  p95_idx=$(( (count * 95 + 99) / 100 ))
  [[ "$p95_idx" -gt "$count" ]] && p95_idx="$count"
  med_ns=$(echo "$sorted" | sed -n "${med_idx}p" | tr -dc '0-9')
  p95_ns=$(echo "$sorted" | sed -n "${p95_idx}p" | tr -dc '0-9')
  med_ms=$(awk -v n="$med_ns" 'BEGIN { printf "%.3f", n/1000000 }')
  p95_ms=$(awk -v n="$p95_ns" 'BEGIN { printf "%.3f", n/1000000 }')
  echo "$med_ms $p95_ms"
}

peak_rss_kb() {
  python3 -c 'import resource, subprocess, sys
subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)' "$@"
}

record_row() {
  local name="$1" kind="$2" iters="$3" med="$4" p95="$5" rss="$6" bytes="$7"
  printf "| %-24s | %-12s | %8s ms (p95 %8s) | %8s KB | %10s B |\n" \
    "$name" "$kind" "$med" "$p95" "$rss" "$bytes"
  echo "$name,$kind,$iters,$med,$p95,$rss,$bytes" >> "$CSV_OUT"
  [[ -n "$JSON_ROWS" ]] && JSON_ROWS="${JSON_ROWS},"
  JSON_ROWS="${JSON_ROWS}{\"benchmark\":\"$name\",\"kind\":\"$kind\",\"iters\":$iters,\"median_ms\":$med,\"p95_ms\":$p95,\"peak_rss_kb\":$rss,\"binary_bytes\":$bytes}"
}

bench_project() {
  local name="$1" proj_dir="$2" loc="$3"
  local out_bin="$TMP/${name}_bin"
  : > "$TMP/${name}_chk.ns"
  : > "$TMP/${name}_bld.ns"
  if ! "$HELO_BIN" check "$proj_dir" >/dev/null; then
    "$HELO_BIN" check "$proj_dir" >&2
    return 1
  fi
  for _ in $(seq 1 "$ITERS"); do
    local t0 t1
    t0=$(date +%s%N)
    "$HELO_BIN" check "$proj_dir" >/dev/null 2>&1
    t1=$(date +%s%N)
    echo $((t1 - t0)) >> "$TMP/${name}_chk.ns"
    t0=$(date +%s%N)
    "$HELO_BIN" build "$proj_dir" --release -o "$out_bin" >/dev/null 2>&1
    t1=$(date +%s%N)
    echo $((t1 - t0)) >> "$TMP/${name}_bld.ns"
  done
  local rss_chk rss_bld bytes chk_st bld_st
  rss_chk=$(peak_rss_kb "$HELO_BIN" check "$proj_dir")
  rss_bld=$(peak_rss_kb "$HELO_BIN" build "$proj_dir" --release -o "$out_bin")
  bytes=$(stat -c%s "$out_bin")
  chk_st=($(stats_ms "$TMP/${name}_chk.ns" "$ITERS"))
  bld_st=($(stats_ms "$TMP/${name}_bld.ns" "$ITERS"))
  record_row "${name}_${loc}loc" "cli_check" "$ITERS" "${chk_st[0]}" "${chk_st[1]}" "${rss_chk:-0}" 0
  record_row "${name}_${loc}loc" "cli_build" "$ITERS" "${bld_st[0]}" "${bld_st[1]}" "${rss_bld:-0}" "$bytes"
}

bench_workload() {
  local name="$1"
  local rel="benchmarks/scale/${name}.hl" bin="$TMP/${name}_bin"
  : > "$TMP/${name}_bld.ns"
  : > "$TMP/${name}_run.ns"
  for _ in $(seq 1 "$ITERS"); do
    local t0 t1
    t0=$(date +%s%N)
    (cd "$REPO" && "$HELO_BIN" build "$rel" --release -o "$bin" >/dev/null 2>&1)
    t1=$(date +%s%N)
    echo $((t1 - t0)) >> "$TMP/${name}_bld.ns"
  done
  "$bin" >/dev/null # 1 warmup run
  for _ in $(seq 1 "$ITERS"); do
    "$bin" | head -n1 | tr -dc '0-9\n' >> "$TMP/${name}_run.ns"
    echo "" >> "$TMP/${name}_run.ns"
  done
  sed -i '/^$/d' "$TMP/${name}_run.ns"
  local rss_run bytes bld_st run_st
  rss_run=$(peak_rss_kb "$bin")
  bytes=$(stat -c%s "$bin")
  bld_st=($(stats_ms "$TMP/${name}_bld.ns" "$ITERS"))
  run_st=($(stats_ms "$TMP/${name}_run.ns" "$ITERS"))
  record_row "$name" "cli_build" "$ITERS" "${bld_st[0]}" "${bld_st[1]}" 0 "$bytes"
  record_row "$name" "runtime_exec" "$ITERS" "${run_st[0]}" "${run_st[1]}" "${rss_run:-0}" "$bytes"
}

gen_100mod_project() {
  local pdir="$1"
  mkdir -p "$pdir/src/mods"
  cat > "$pdir/helo.toml" <<'EOF'
name = "scale_100mod"
max_file_lines = 200
max_fn_lines = 40
EOF
  local guses=("" "" "" "") gcalls=("" "" "" "")
  for idx in $(seq 0 99); do
    local pad grp
    pad=$(printf "%02d" "$idx")
    grp=$((idx / 25))
    guses[$grp]="${guses[$grp]}use mods::m${pad}::eval_m${pad};"$'\n'
    gcalls[$grp]="${gcalls[$grp]}    acc = acc + eval_m${pad}(i + ${idx});"$'\n'
    cat > "$pdir/src/mods/m${pad}.hl" <<EOF
// SPDX-License-Identifier: Apache-2.0
#[capabilities(pure)]
fn step_a_${pad}(x: i64) -> i64 {
    let a = x + ${idx};
    let b = a * 3;
    let c = b + 17;
    c + 1
}
#[capabilities(pure)]
fn step_b_${pad}(x: i64) -> i64 {
    let a = step_a_${pad}(x);
    let b = a + 7;
    b - (x / 2)
}
#[capabilities(pure)]
fn step_c_${pad}(x: i64) -> i64 {
    let v0 = step_b_${pad}(x);
    let v1 = step_b_${pad}(x + 1);
    let v2 = step_b_${pad}(x + 2);
    let v3 = step_b_${pad}(x + 3);
    v0 + v1 + v2 + v3
}
#[capabilities(pure)]
fn step_d_${pad}(x: i64) -> i64 {
    let mut s: i64 = 0;
    let mut k: i64 = 0;
    while k < 4 {
        s = s + step_c_${pad}(x + k);
        k = k + 1;
    }
    s
}
#[capabilities(pure)]
pub fn eval_m${pad}(x: i64) -> i64 {
    let r1 = step_d_${pad}(x);
    let r2 = step_c_${pad}(x + 5);
    let r3 = helper_9_${pad}(x + 9);
    r1 + r2 + r3
}
EOF
    for h in $(seq 1 9); do
      local prev="step_a_${pad}(x)"
      if [[ "$h" -gt 1 ]]; then prev="helper_$((h - 1))_${pad}(x + ${h})"; fi
      cat >> "$pdir/src/mods/m${pad}.hl" <<EOF
#[capabilities(pure)]
fn helper_${h}_${pad}(x: i64) -> i64 {
    let a = ${prev} + ${h};
    let b = a * 2 + ${idx};
    let c = b - 1;
    let d = c + ${h};
    let e = d + a;
    let f = e + b;
    let g = f - c;
    let r = g + d;
    r + 1
}
EOF
    done
  done
  for g in 0 1 2 3; do
    cat > "$pdir/src/mods/g${g}.hl" <<EOF
// SPDX-License-Identifier: Apache-2.0
${guses[$g]}
#[capabilities(pure)]
pub fn eval_g${g}(i: i64) -> i64 {
    let mut acc: i64 = 0;
${gcalls[$g]}    acc
}
EOF
  done
  cat > "$pdir/src/main.hl" <<EOF
// SPDX-License-Identifier: Apache-2.0
use mods::g0::eval_g0;
use mods::g1::eval_g1;
use mods::g2::eval_g2;
use mods::g3::eval_g3;

#[capabilities(pure)]
fn fold_all(n: i64) -> i64 {
    let mut i: i64 = 0;
    let mut acc: i64 = 0;
    while i < n {
        acc = acc + eval_g0(i) + eval_g1(i) + eval_g2(i) + eval_g3(i);
        i = i + 1;
    }
    acc
}

#[capabilities(stdio)]
fn main() -> i64 {
    let res = fold_all(10);
    assert_eq(res != 0, true);
    0
}
EOF
}

gen_100mod_project "$TMP/scale_100mod"
SAAS_LOC=$(cat "$REPO"/examples/saas_platform/backend/src/*.hl "$REPO"/examples/saas_platform/backend/src/*/*.hl | wc -l)
MOD100_LOC=$(cat "$TMP/scale_100mod/src/main.hl" "$TMP"/scale_100mod/src/mods/*.hl | wc -l)

echo "| Benchmark | Phase | Median (p95) | Peak RSS | Binary Size |"
echo "| :--- | :--- | ---: | ---: | ---: |"
bench_project "saas_backend" "$REPO/examples/saas_platform/backend" "$SAAS_LOC"
bench_project "project_100mod" "$TMP/scale_100mod" "$MOD100_LOC"
for wl in alloc_arena db_kv_10k http_loopback; do
  bench_workload "$wl"
done

CPU_MODEL=$(LC_ALL=C lscpu 2>/dev/null | awk -F: '/Model name/ { gsub(/^[ \t]+/, "", $2); print $2; exit }')
cat > "$JSON_OUT" <<EOF
{
  "generated_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "cpu": "$CPU_MODEL",
  "kernel": "$(uname -sr)",
  "helo_version": "$("$HELO_BIN" version 2>/dev/null || echo 'helo 2.1.0')",
  "iters": $ITERS,
  "saas_backend_loc": $SAAS_LOC,
  "project_100mod_loc": $MOD100_LOC,
  "results": [$JSON_ROWS]
}
EOF
jq -e '.results | length == 10 and all((.median_ms | type == "number") and (.p95_ms | type == "number") and (.peak_rss_kb | type == "number"))' "$JSON_OUT"
