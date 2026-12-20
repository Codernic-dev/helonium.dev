#!/usr/bin/env bash
set -euo pipefail
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
HELO="${HELO:-$TARGET_DIR/release/helo}"
export HELO_HOST_BIN="${HELO_HOST_BIN:-$TARGET_DIR/release/helo-host}"
OUT_DIR="${TMPDIR:-/tmp}/helo_deflate_bench"
mkdir -p "$OUT_DIR"

"$HELO" build benchmarks/deflate/inflate.hl -o "$OUT_DIR/helo_inflate" --cert "$OUT_DIR/inflate_cert.json" --strict-cert
SIZE=$(wc -c < "$OUT_DIR/helo_inflate")
BYTES=$((100 * 1024 * 256))
echo "benchmark,toolchain,binary_bytes,exec_ms,throughput_mb_s" > benchmarks/deflate/results.csv
for _ in 1 2 3; do
    NS=$("$OUT_DIR/helo_inflate")
    MS=$(awk -v ns="$NS" 'BEGIN { printf "%.3f", ns / 1e6 }')
    MBS=$(awk -v b="$BYTES" -v ns="$NS" 'BEGIN { printf "%.1f", (b / 1048576.0) / (ns / 1e9) }')
    echo "deflate_256k_x100,Helonium_AOT,$SIZE,$MS,$MBS" >> benchmarks/deflate/results.csv
done
cat benchmarks/deflate/results.csv
cat "$OUT_DIR/inflate_cert.json"
echo ""
