# Helonium Core Evolutions — 2026-12-14 (`explore` + `converge`)

## 1. Summary & Empirical Deltas

Merged and converged the three parallel `explore` tracks (`exp/jit-provenance-wx`, `exp/seccomp-env-isolation`, `exp/multi-os-mem-parity`) alongside `converge` parity and Pirsig AST hardening:

| Metric | Explore Baseline | Post-Explore | Post-Converge | Total Delta |
| --- | --- | --- | --- | --- |
| `cargo test` passed (`HELO_PACKAGES_DIR="$PWD/packages"`) | 272 | 272 | 274 | +2 (`isolated_worker_clears_parent_env_vars`, `trap_jmp_unwinds_guest_exit_and_returns_sentinel`) |
| `cargo clippy --all-targets -- -D warnings` | 0 warnings | 0 warnings | 0 warnings | Maintained |
| `cargo check --target x86_64-pc-windows-gnu --lib --bins` (`RUSTFLAGS="-D warnings"`) | 2 warnings | 2 warnings | 0 warnings | -2 (`JmpGuard`, `MappedRegion::shm_name`) |
| `cargo check --target x86_64-pc-windows-msvc --lib --bins` (`RUSTFLAGS="-D warnings"`) | N/A | N/A | 0 warnings | Verified |
| `codernic-pirsig-audit` (`src/` passed / total) | 533 / 569 | 536 / 571 | 541 / 571 | +8 passing files (30 remaining) |
| `src/codegen/jit/ffi.rs` LOC | 213 | 103 | 105 | -108 (Pirsig compliant) |
| `src/lib_project.rs` LOC | 206 | 99 | 99 | -107 (Pirsig compliant) |

## 2. Verified Improvements

1. **JIT Provenance & W^X Guard-Page Hardening (`exp/jit-provenance-wx`)**
   - Removed dead `pub unsafe fn execute_hosted_raw` from `src/codegen/jit/ffi.rs`, which bypassed leading/trailing `JIT_GUARD_PAGE` `NOACCESS` guards and bounds checks.
   - Extracted OS page allocation and protection helpers into `src/codegen/jit/pages.rs` (`123` LOC), bringing `src/codegen/jit/ffi.rs` down to `105` LOC.
   - Added `FlushInstructionCache(GetCurrentProcess(), addr, size)` in Windows `protect_rx_pages` for multi-OS instruction-cache parity.

2. **Seccomp & Isolated Worker Environment Hardening (`exp/seccomp-env-isolation`)**
   - Updated `src/rt/plugin_os_worker.rs` (`spawn_isolated_worker`) to call `Command::env_clear()` before setting `HELO_SANDBOX_WORKER=1` (forwarding only `SystemRoot` and `WINDIR` on Windows), preventing parent secrets or dynamic-linker injection variables from leaking into untrusted plugin workers.
   - Extended `RLIMIT_FSIZE = 0` (`setrlimit(1, &zero)`) enforcement in `src/rt/plugin_os_sandbox.rs` to Linux alongside macOS.
   - Added `isolated_worker_clears_parent_env_vars` in `tests/v29_plugin_hostile_sandbox_tests.rs`.

3. **Multi-OS Memory Watchdog, Windows `trap_jmp` Parity & Pirsig Convergence (`exp/multi-os-mem-parity` + `converge`)**
   - Implemented `#[cfg(target_os = "windows")]` `detect_total_memory_bytes()` via `GlobalMemoryStatusEx` and `read_process_rss_bytes()` via `K32GetProcessMemoryInfo` in `src/sys_limits.rs` (`192` LOC), eliminating the Windows `0`-RSS watchdog blindspot.
   - Split AOT/JIT build, test, and capsule helpers from `src/lib_project.rs` (`99` LOC) into `src/lib_project_build.rs` (`122` LOC) and re-exported them in `src/lib.rs`.
   - Implemented Windows x64 `_setjmp(buf, null)` + `longjmp` non-local trap unwinding in `src/rt/trap_jmp.rs` (`77` LOC) using 16-byte aligned `JmpBuf([u64; 32])` and `EntryThunk` union (eliminating `std::mem::transmute` and passing null frame to skip `RtlUnwindEx` over JIT frames without `.pdata`).
   - Gated `MappedRegion::shm_name` with `#[cfg(unix)]` in `src/rt/sys_mmap.rs` (`170` LOC), achieving `0` compiler warnings on both `x86_64-pc-windows-gnu` and `x86_64-pc-windows-msvc` (`--lib --bins`).
   - Added `trap_jmp_unwinds_guest_exit_and_returns_sentinel` in `tests/v29_plugin_hostile_sandbox_tests.rs` (verified in debug and `--release` profiles).
   - Eliminated non-unsafe Pirsig violations across `src/verify/unit_runner.rs` (`render_test_report_json`, preserving `test_report_to_json` re-export), `src/ir/opt/bce.rs`, `src/sema/ast_monomorph_scan.rs`, `src/rt/crypto/ed25519.rs`, `src/rt/plugin_capsule.rs`, `src/codegen/jit/ffi.rs`, and `src/rt/deming/par_pool.rs`.

4. **macOS Apple Silicon `MAP_JIT` Evaluation (`converge`)**
   - Evaluated `MAP_JIT` (`0x0800`) + `pthread_jit_write_protect_np` fallback in `src/codegen/jit/pages.rs`: XNU rejects `MAP_FIXED | MAP_JIT` and `mprotect(..., PROT_NONE)` on `MAP_JIT` sub-pages, so hardened-runtime fallback must allocate the code slab without interior `mprotect` guard transitions while toggling `pthread_jit_write_protect_np(0/1)` around `memcpy` + `sys_icache_invalidate`.
   - Deferred code landing until tested on an Apple Silicon macOS runner because `build.rs` compiles Metal Objective-C shims with `clang -arch` (`clang: error: unsupported option '-arch' for target 'x86_64-pc-linux-gnu'`).

## 3. Dead-Ends Recorded

- Direct `git worktree add -b exp/... scratch/wt/...` inside the sandbox failed on `.git/refs/heads/exp/...` directory creation (`cannot lock ref`); isolated `share` subagent workspaces were used instead for parallel probes.
- Wrapping `_setjmp` inside a non-inlined helper (`platform_setjmp`) caused `raw_trampoline` to observe the raw `longjmp` return value (`1`) instead of entering `else { i32::MIN }` because `_setjmp` captured the popped helper frame; `_setjmp` must be invoked directly inside `raw_trampoline`.
- Cross-checking `x86_64-apple-darwin` from Linux fails in `build.rs` on Metal shim compilation (`clang -arch`), and `cargo check --target x86_64-pc-windows-gnu --all-targets` fails on pre-existing Unix-only test imports in `tests/v10_selfhost_bootstrap_tests.rs` and `tests/v17_s5_selfhost_arm64_dwarf_tests.rs`.
- Running bare `cargo test` without `HELO_PACKAGES_DIR="$PWD/packages"` resolves `~/.helonium/packages/` ahead of `CARGO_MANIFEST_DIR/packages/` in `resolve_coc_package_dir`, causing `v20_agentic_harness_packages_cross_import_jit` to fail if an older `~/.helonium/packages/helo-agent` is installed locally; CI and local verification must export `HELO_PACKAGES_DIR="$PWD/packages"`.

## 4. Next-Cycle Recommendations & Targets

- **Apple Silicon `MAP_JIT` Verification**: Implement and test `MAP_JIT` + `pthread_jit_write_protect_np` fallback in `src/codegen/jit/pages.rs` and `src/codegen/jit/ffi.rs` on an Apple Silicon macOS runner, and gate Metal shim compilation in `build.rs` when cross-checking without macOS SDK.
- **Windows Test Suite Parity**: Gate Unix-only `PermissionsExt` / `mark_exec` helpers in `tests/v10_selfhost_bootstrap_tests.rs` and `tests/v17_s5_selfhost_arm64_dwarf_tests.rs` so `cargo check --target x86_64-pc-windows-gnu --all-targets` passes cleanly.
- **Pirsig Backlog**: Address remaining `codernic-pirsig-audit` violations in `src/` (`30` remaining non-passing files, `246` total violations, primarily raw FFI/SIMD/GPU `unsafe` blocks) by isolating minimal FFI/SIMD primitives into dedicated audited modules.
