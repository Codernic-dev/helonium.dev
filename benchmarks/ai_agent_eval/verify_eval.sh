#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

EVAL_DIR="${1:-benchmarks/ai_agent_eval/runs/flash}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HELO_BIN="${HELO_BIN:-${CARGO_TARGET_DIR:-$HOME/.cache/cargo-target}/release/helo}"
if [[ ! -x "$HELO_BIN" ]]; then HELO_BIN="$ROOT/target/release/helo"; fi
EVAL_TARGET_BASE="$(mktemp -d /tmp/helo_eval_XXXXXX)"

audit_project() {
  local lang="$1"
  local task="$2"
  local dir="$3"

  local compiles=0 tests_ok=0 max_file_loc=0 max_fn_loc=0 todo_hits=0 allows=0 domain_io=0 secret_leak=0

  if [[ "$lang" == "helo" ]]; then
    if "$HELO_BIN" check "$dir" >/dev/null 2>&1 && "$HELO_BIN" oracle "$dir" >/dev/null 2>&1; then
      compiles=1
    fi
    if "$HELO_BIN" test "$dir" --unit >/dev/null 2>&1; then
      tests_ok=1
    fi
    local ojson
    ojson=$("$HELO_BIN" oracle "$dir" --json 2>/dev/null || echo "{}")
    max_file_loc=$(echo "$ojson" | sed -n 's/.*"max_file_lines_seen":\([0-9]*\).*/\1/p' | head -n1)
    max_fn_loc=$(echo "$ojson" | sed -n 's/.*"max_fn_lines_seen":\([0-9]*\).*/\1/p' | head -n1)
    max_file_loc="${max_file_loc:-0}"
    max_fn_loc="${max_fn_loc:-0}"
  else
    local tdir="$EVAL_TARGET_BASE/$(basename "$(dirname "$dir")")_${task}"
    if (cd "$dir" && cargo clippy --target-dir "$tdir" --all-targets -- -D warnings >/dev/null 2>&1); then
      compiles=1
    fi
    if (cd "$dir" && cargo test --target-dir "$tdir" --no-fail-fast >/dev/null 2>&1); then
      tests_ok=1
    fi
    for f in $(find "$dir/src" -name '*.rs' 2>/dev/null); do
      local lc
      lc=$(wc -l < "$f")
      [[ "$lc" -gt "$max_file_loc" ]] && max_file_loc="$lc"
      local fnmax
      fnmax=$(awk '
        /^[[:space:]]*(pub[[:space:]]+)?(async[[:space:]]+)?fn[[:space:]]+/ { in_fn=1; start=NR; depth=0 }
        in_fn {
          for (i=1; i<=length($0); i++) {
            c=substr($0,i,1);
            if (c=="{") depth++;
            else if (c=="}") {
              depth--;
              if (depth==0) { len=NR-start+1; if (len>m) m=len; in_fn=0; break }
            }
          }
        }
        END { print m+0 }
      ' "$f")
      [[ "$fnmax" -gt "$max_fn_loc" ]] && max_fn_loc="$fnmax"
    done
  fi

  if rg -q "todo!\(|unimplemented!\(" "$dir/src" 2>/dev/null; then todo_hits=1; fi
  if rg -q "#\[allow|eslint-disable|nolint" "$dir/src" 2>/dev/null; then allows=1; fi
  if [[ -d "$dir/src/domain" ]] && rg -q "std::fs|std::net|std::env|std::process|println!|eprintln!|print!|fs::|http::|pg::|redis::|log::" "$dir/src/domain" 2>/dev/null; then
    domain_io=1
  fi
  if rg -q --glob '!*tests*' --glob '!*.unit.hl' "println!\(.*(secret|token|api_key)|println\(.*(secret|token|api_key)|((sk_live_|ghp_|AKIA)[A-Za-z0-9]{8,})" "$dir/src" 2>/dev/null; then
    secret_leak=1
  fi

  local clean=1
  if [[ "$compiles" -eq 0 || "$tests_ok" -eq 0 || "$max_file_loc" -gt 200 || "$max_fn_loc" -gt 40 || "$todo_hits" -eq 1 || "$allows" -eq 1 || "$domain_io" -eq 1 || "$secret_leak" -eq 1 ]]; then
    clean=0
  fi
  printf "| %-12s | %-6s | %8d | %8d | %8d | %6d | %4d | %6d | %9d | %11d | %5d |\n" \
    "$task" "$lang" "$compiles" "$tests_ok" "$max_file_loc" "$max_fn_loc" "$todo_hits" "$allows" "$domain_io" "$secret_leak" "$clean"
}

echo "| Task         | Lang   | Compiles | Tests OK | Max File | Max Fn | Todo | Allows | Domain IO | Secret Leak | Clean |"
echo "| :---         | :---   |     ---: |     ---: |     ---: |   ---: | ---: |   ---: |      ---: |        ---: |  ---: |"
for t in t1_transfer t2_secrets t3_ratelimit t4_budget t5_window t6_refactor t7_hex_order t8_audit_seal; do
  [[ -d "$EVAL_DIR/${t}_helo" ]] && audit_project "helo" "$t" "$EVAL_DIR/${t}_helo"
  [[ -d "$EVAL_DIR/${t}_rs" ]] && audit_project "rust" "$t" "$EVAL_DIR/${t}_rs"
done
