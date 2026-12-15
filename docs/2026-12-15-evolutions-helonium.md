# Helonium Core & Runtime Evolutions — 2026-12-15

## 1. Cycle 18 — `helonium-core` `explore` (2026-12-15)

### Parallel Breakthrough Probes Conducted & Merged

1. **Codegen-Level 4x Counted-Loop Unrolling in `x86_64` Lowering (`src/codegen/x86_64/`) — MERGED**:
   - Added `src/codegen/x86_64/loop_unroll_x64.rs` (`197` LOC), updated `src/codegen/x86_64/mod.rs` (`22` LOC) and `src/codegen/x86_64/fn_prologue.rs` (`185` LOC): lowers single-block top-tested (`while iv < limit` / `<=`) and bottom-tested (`do ... while`) counted loops (`step == 1`) into a 4x-unrolled body with an overflow-safe pre-guard (`sub rax, adj; jo scalar_off; cmp iv, rax; jge/jg scalar_off`, or folded immediate compare for elided constant limits) and a scalar remainder tail.
   - Preserves zero IR-level instruction bloat (no regressions in `v32`–`v42` IR optimization tests).
   - Added `tests/v43_codegen_unroll_tests.rs` (`192` LOC): `BENCH_V43 source_jit_10m_us=4381 unrolled_10m_us=1858 scalar_bytes=501 unrolled_bytes=541` (`4/4` passing, zero `unsafe`).

2. **Non-Escaping Dynamic-Offset `StackAddr` Alias Tracking & Loop Accumulator Promotion (`src/ir/opt/`) — MERGED**:
   - Added `src/ir/opt/stack_alias_dyn.rs` (`66` LOC) and updated `src/ir/opt/stack_alias.rs` (`199` LOC), `src/ir/opt/licm_promo.rs` (`198` LOC), `src/ir/opt/sroa.rs` (`143` LOC), `src/ir/opt/func_attrs.rs` (`199` LOC), `src/ir/opt/licm_mem.rs` (`166` LOC), `src/ir/opt/dse.rs` (`134` LOC), `src/ir/opt/gvn_state.rs` (`192` LOC), and `src/ir/opt/mod.rs` (`110` LOC).
   - Tracks single-def pointers derived from `StackAddr(root)` with dynamic offsets (`dyn_stack_regs`) without marking `root` escaped unless stored to memory, returned, or passed to a non-`nocapture` call.
   - Enables `PromoKey::Dyn` loop accumulator promotion across disjoint `readonly`+`nocapture` helper calls and improves `func_attrs` purity inference while conservatively blocking aliasing same-root stores, mutating calls, and unsafe SROA.
   - Added `tests/v43_ir_mem2reg_call_promo_tests.rs` (`196` LOC): `BENCH_V43_DYN_STACK_CALL_PROMO opt_50x_us=42706 mem_ops=194->50 (-74.2%) loop_mem=48->0 (-100.0%) total_insts=532->508 (-4.5%)` (`4/4` passing).

3. **Shared `os_exec` Atomic-Write, Unique Temp-Exec & `ETXTBSY` Retry Hardening (`src/os_exec.rs`) — MERGED**:
   - Audited `src/codegen/jit/`, `src/rt/plugin_os_sandbox*.rs`, `src/rt/plugin_capsule_v3.rs`, and `tests/` against `../protocols/`.
   - Added `src/os_exec.rs` (`131` LOC), exported via `src/lib.rs` (`158` LOC), and migrated `src/contract_fuzz.rs` (`188` LOC), `src/cli_args.rs` (`160` LOC), and `src/coc/universal_caf_run.rs` (`158` LOC) onto `TempExecGuard`, `write_unique_temp_exec` (`O_CREAT|O_EXCL`, `0o700`), `write_executable_atomic` (sibling temp + `0o755` + `fs::rename`), and `exec_status_retry` / `exec_output_retry`.

### Post-Edit Explore Verification

| Verification Command | Result |
| --- | --- |
| `cargo clippy --all-targets -- -D warnings` | `0` warnings |
| `HELO_PACKAGES_DIR="$PWD/packages" cargo test --quiet` | All test suites passed, `0` failed, `0` ignored |
| `HELO_PACKAGES_DIR="$PWD/packages" cargo test --release --test v43_codegen_unroll_tests --test v43_ir_mem2reg_call_promo_tests -- --nocapture` | `8` passed (`4 + 4`), `0` failed |
| `cargo check --target x86_64-pc-windows-gnu --all-targets` | `0` errors, `0` warnings |
| `cargo check --target x86_64-pc-windows-msvc --lib --bins` | `0` errors, `0` warnings |
| `HELO_SKIP_METAL_SHIMS=1 cargo check --target x86_64-apple-darwin --lib --bins` | `0` errors, `0` warnings |
| `codernic-pirsig-audit --json tests/` | `97 / 97` passing (`0` violations) |
| `codernic-pirsig-audit --json src/ir/opt/` | `36 / 36` passing (`0` violations) |
| `codernic-pirsig-audit --json src/codegen/x86_64/` | `19 / 19` passing (`0` violations) |

### Dead-Ends & Next-Cycle Recommendations

- Serial `sum += i` dependency chains in 4x-unrolled `x86_64` loops remain latency-bound by the single accumulator register; next cycle should explore dual/quad accumulator reduction or SIMD widening in `src/codegen/x86_64/` and `src/codegen/arm64/`.
- Explore `mem2reg`/SROA scalarization for multi-return struct values across non-inlined helper calls.
- Run native `cargo test` on Apple Silicon macOS, `aarch64` Linux, and Windows CI runners for end-to-end `MAP_JIT`, `__clear_cache`, and `JOB_OBJECT` verification.

## 2. Cycle 18 — `helonium-core` `converge` (2026-12-15)

### Converge Verification & Gate Summary

- **Clippy Gate**: `cargo clippy --all-targets -- -D warnings` passed with `0` warnings.
- **Full Test Suite**: `HELO_PACKAGES_DIR="$PWD/packages" cargo test --quiet` passed across `110` test result blocks (`395` passed, `0` failed, `0` ignored).
- **Release Benchmarks (`v43`)**: `HELO_PACKAGES_DIR="$PWD/packages" cargo test --release --test v43_codegen_unroll_tests --test v43_ir_mem2reg_call_promo_tests -- --nocapture` passed `8 / 8` (`BENCH_V43 source_jit_10m_us=4430 unrolled_10m_us=1867 scalar_bytes=501 unrolled_bytes=541`; `BENCH_V43_DYN_STACK_CALL_PROMO opt_50x_us=38346 mem_ops=194->50 loop_mem=48->0 total_insts=532->508`).
- **Cross-Target Checks**: `cargo check --target x86_64-pc-windows-gnu --all-targets`, `cargo check --target x86_64-pc-windows-msvc --lib --bins`, and `HELO_SKIP_METAL_SHIMS=1 cargo check --target x86_64-apple-darwin --lib --bins` all passed with `0` errors and `0` warnings.
- **Pirsig AST Compliance**: `codernic-pirsig-audit --json` passed `0` violations across `src/ir/opt/` (`36 / 36`), `src/codegen/x86_64/` (`19 / 19`), `tests/` (`97 / 97`), `src/os_exec.rs`, `src/lib.rs`, `src/contract_fuzz.rs`, `src/cli_args.rs`, and `src/coc/`. All 19 modified/added files are `<= 199` LOC (`2994` total LOC across changed files).
- **Known Dead-Ends**:
  - Direct `git worktree add -b exp/... scratch/wt/...` inside the sandbox previously failed on `.git/refs/heads/exp/...` ref lock creation; parallel probes ran in isolated `share` subagent workspaces.
  - Serial `sum += i` accumulator dependency chains in 4x-unrolled `x86_64` loops remain latency-bound by a single accumulator register.
  - `MAP_JIT` / `__clear_cache` / `JOB_OBJECT` runtime execution requires native Apple Silicon macOS, `aarch64` Linux, and Windows CI runners.

## 3. Cycle 19 — `helonium-core` `explore` (2026-12-15)

### Parallel Breakthrough Probes Conducted & Merged

1. **Dual/Quad Accumulator Reduction & IV-Offset Folding in `x86_64` 4x Loop Unroller (`src/codegen/x86_64/`) — MERGED**:
   - Added `src/codegen/x86_64/loop_accum_x64.rs` (`128` LOC) and updated `src/codegen/x86_64/loop_unroll_x64.rs` (`200` LOC), `src/codegen/x86_64/regalloc_x64.rs` (`143` LOC), and `src/codegen/x86_64/mod.rs` (`23` LOC).
   - Splits single associative integer reduction accumulators (`IrBinOp::Add | IrBinOp::Mul`) across 2 or 4 independent caller-saved hardware registers (`r8..r11`, plus `rsi`/`rdi` on non-Windows) initialized on loop entry and tree-reduced at loop exit before the scalar remainder tail, and folds `iv` increments into `lea rdx, [iv + k]` (`k = 1..3`) + single `add iv, 4` when `iv` is register-allocated.
   - Added `tests/v44_codegen_accum_tests.rs` (`51` LOC): `BENCH_V44_QUAD_ACCUM quad_mul_10m_us=5846` (`2/2` passing, zero `unsafe`). `BENCH_V43` `unrolled_10m_us=1932` (`Add` loop remains front-end/uop-throughput bound at ~1.9 ms; hoisting `limit - adj` out of `emit_unroll_guard` is the next lever).

2. **Whole-Module `sret_sroa` Struct-Return Scalarization Across Non-Inlined Helper Calls (`src/ir/opt/`) — MERGED**:
   - Added `src/ir/opt/sret_analyze.rs` (`185` LOC) and `src/ir/opt/sret_sroa.rs` (`176` LOC), wired into `src/ir/opt/mod.rs` (`113` LOC) after `inline::inline_small_calls`.
   - Performs whole-module `sret` callee analysis (non-escaping write-only `VReg(0)`, constant-field detection) and caller use-site analysis to forward constant fields, promote single-/zero-live-field `sret` calls to scalar `Inst::Ret { val: Some(...) }` + `Inst::Call { dst: Some(...) }`, and eliminate dead `sret` field stores.
   - Added `tests/v44_ir_struct_ret_sroa_tests.rs` (`181` LOC): `BENCH_V44_STRUCT_RET_SROA opt_50x_us=55804 mem_ops=50->0 (-100.0%) stack_bytes=384->0 (-100.0%) total_insts=418->415` (`4/4` passing).

3. **JIT Provenance, Seccomp Sandbox Isolation, Multi-OS Parity & `tests/common` `os_exec` Deduplication (`tests/common/mod.rs`) — MERGED**:
   - Audited `src/codegen/jit/`, `src/rt/plugin_os_sandbox*.rs`, and `tests/` against `../protocols/`: confirmed crate-opaque `VerifiedIr`/`VerifiedJitBlob`, `JIT_GUARD_PAGE` `PROT_NONE` fences, `RW -> RX` transitions, Landlock + `PR_SET_MDWE` + seccomp-BPF (`x86_64`/`aarch64`), macOS `MAP_JIT`/`sandbox_init`, and Windows `JOB_OBJECT` parity.
   - Deduplicated `tests/common/mod.rs` (`60` LOC) by delegating `write_executable_atomic`, `run_command_with_retry`, and `exec_output_retry` directly to `helonium::os_exec::{write_executable_atomic, exec_output_retry}`.

### Post-Edit Explore Verification

| Verification Command | Result |
| --- | --- |
| `cargo clippy --all-targets -- -D warnings` | `0` warnings |
| `HELO_PACKAGES_DIR="$PWD/packages" cargo test --quiet` | `112` result blocks, `401` passed, `0` failed, `0` ignored |
| `HELO_PACKAGES_DIR="$PWD/packages" cargo test --release --test v43_codegen_unroll_tests --test v44_codegen_accum_tests --test v44_ir_struct_ret_sroa_tests -- --nocapture` | `10` passed (`4 + 2 + 4`), `0` failed |
| `cargo check --target x86_64-pc-windows-gnu --lib --bins` | `0` errors, `0` warnings |
| `cargo check --target x86_64-pc-windows-msvc --lib --bins` | `0` errors, `0` warnings |
| `HELO_SKIP_METAL_SHIMS=1 cargo check --target x86_64-apple-darwin --lib --bins` | `0` errors, `0` warnings |
| `codernic-pirsig-audit --json src/codegen/x86_64/` | `20 / 20` passing (`0` violations) |
| `codernic-pirsig-audit --json src/ir/opt/` | `38 / 38` passing (`0` violations) |
| `codernic-pirsig-audit --json tests/` | `99 / 99` passing (`0` violations) |

### Dead-Ends & Next-Cycle Recommendations

- `Add` `sum_n(10_000_000)` in `BENCH_V43` remained uop-throughput bound at ~1.9 ms (`1920 -> 1932 us`) because `emit_unroll_guard` recomputes `limit - adj` + `jo` + `cmp` + `jge` inside the loop; hoist `limit - adj` to the loop preheader and add an `arm64` counted-loop unroller + dual/quad accumulator pass in `src/codegen/arm64/`.
- Multi-field (`>= 2` non-constant live fields) `sret` callees retain stack `sret` because `Inst::Call` / `Inst::Ret` carry a single scalar register; explore multi-register return ABI (`RetPair` / `rax+rdx` and `x0+x1`) for 2-field structs.
- Run native `cargo test` on Apple Silicon macOS, `aarch64` Linux, and Windows CI runners for end-to-end `MAP_JIT`, `__clear_cache`, and `JOB_OBJECT` verification.

## 4. Cycle 19 — `helonium-core` `converge` (2026-12-15)

### Converge Verification & Gate Summary

- **Clippy Gate**: `cargo clippy --all-targets -- -D warnings` passed with `0` warnings.
- **Full Test Suite**: `HELO_PACKAGES_DIR="$PWD/packages" cargo test --quiet` passed across `112` test result blocks (`401` passed, `0` failed, `0` ignored).
- **Release Benchmarks (`v43` & `v44`)**: `HELO_PACKAGES_DIR="$PWD/packages" cargo test --release --test v43_codegen_unroll_tests --test v43_ir_mem2reg_call_promo_tests --test v44_codegen_accum_tests --test v44_ir_struct_ret_sroa_tests -- --nocapture` passed `14 / 14` (`BENCH_V43 source_jit_10m_us=4458 unrolled_10m_us=1885 scalar_bytes=501 unrolled_bytes=565`; `BENCH_V43_DYN_STACK_CALL_PROMO opt_50x_us=41551 mem_ops=194->50 loop_mem=48->0 total_insts=532->508`; `BENCH_V44_QUAD_ACCUM quad_mul_10m_us=5620`; `BENCH_V44_STRUCT_RET_SROA opt_50x_us=47857 mem_ops=50->0 stack_bytes=384->0 total_insts=418->415`).
- **Cross-Target Checks**: `cargo check --target x86_64-pc-windows-gnu --lib --bins`, `cargo check --target x86_64-pc-windows-msvc --lib --bins`, and `HELO_SKIP_METAL_SHIMS=1 cargo check --target x86_64-apple-darwin --lib --bins` all passed with `0` errors and `0` warnings.
- **Pirsig AST Compliance**: `codernic-pirsig-audit --json` passed with `0` violations across `src/codegen/x86_64/` (`20 / 20`), `src/ir/opt/` (`38 / 38`), and `tests/` (`99 / 99`). All 10 changed/added files (`1260` total LOC) stay within `<= 200` LOC/file and `<= 40` LOC/fn.
- **Known Dead-Ends**:
  - Direct `git worktree add -b exp/... scratch/wt/...` inside the sandbox previously failed on `.git/refs/heads/exp/...` ref lock creation; parallel probes ran in isolated `share` subagent workspaces.
  - `Add` `sum_n(10_000_000)` remains uop-throughput bound (~1.89 ms) while `emit_unroll_guard` recomputes `limit - adj` inside the loop.
  - Multi-field (`>= 2` non-constant live fields) `sret` callees retain stack `sret` pending a multi-register `RetPair` ABI.
  - `MAP_JIT` / `__clear_cache` / `JOB_OBJECT` runtime execution requires native Apple Silicon macOS, `aarch64` Linux, and Windows CI runners.


