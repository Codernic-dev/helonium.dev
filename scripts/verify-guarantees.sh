#!/usr/bin/env bash
set -euo pipefail

# Self-contained reproducible verification gate for Helonium guarantees (clean clone reproducible).
# Runs Clippy zero-warnings check, borrow soundness/differential suites,
# IR soundness + JIT/capsule fuzzing, hostile sandbox isolation, and JIT concurrency.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

export HELO_PACKAGES_DIR="${HELO_PACKAGES_DIR:-$ROOT_DIR/packages}"

echo "[1/5] Clippy zero-warnings audit"
cargo clippy --all-targets -- -D warnings

echo "[2/5] Borrow soundness & differential matrix"
cargo test --test v29_borrow_soundness_tests --test v30_borrow_differential_tests --no-fail-fast

echo "[3/5] Compiler fuzz, IR soundness, opt equivalence, JIT/capsule fuzz & cache integrity"
cargo test --test v57_ir_soundness_and_jit_fuzz_tests --test v58_compiler_fuzz_and_ir_equiv_tests --no-fail-fast

echo "[4/5] Ed25519, provenance HMAC, capability attenuation & hostile OS sandbox"
cargo test --test v16_p1_plugin_hardening_tests --test v17_s4_security_ed25519_sandbox_tests --test v29_plugin_hostile_sandbox_tests --test v29_worker_ipc_tests --test v33_sandbox_provenance_tests --test v53_jit_sandbox_parity_tests --no-fail-fast

echo "[5/5] Concurrent JIT epoch reclamation & chaos reentrancy"
cargo test --test v28_jit_concurrency_tests --test v29_jit_chaos_reentrancy_tests --no-fail-fast

echo "ALL HELONIUM SELF-CONTAINED VERIFICATION GATES PASSED."
