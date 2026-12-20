# Security, Memory Safety & Proofs Matrix

This page maps Helonium's compiler and runtime guarantees directly to the **executable test suites in [`tests/`](https://github.com/Codernic-dev/helonium.dev/tree/main/tests)**, and documents the exact scope—and limits—of each mechanism.

Helonium's design goal is **native performance + static verification + execution control + integrated system tooling** rather than raw microbenchmark claims against established LLVM toolchains. Any reviewer can verify every guarantee below from a clean clone via the single self-contained gate:

```bash
./scripts/verify-guarantees.sh
```

---

## 1. Verified Test Matrix (Negative & Positive Guarantees)

Every row below can be reproduced locally from a clean clone:

| Guarantee | Enforced Mechanism | Verified Tests (`tests/`) | Command to Reproduce |
| :--- | :--- | :--- | :--- |
| **Linear ownership, borrow soundness & escapes (`E0382`, `E0502`, `E0503`, `E0515`)** | NLL borrow checker enforces move safety, rejects through-ref alias/write/field conflicts, prevents stack-reference escapes, merges branch loans, extends loans across reference-capturing closures, and runs a 16-case generated borrow-graph property matrix | `v05_step1_bytes_tests.rs`, `v06_polymorphic_containers_tests.rs`, `v29_borrow_soundness_tests.rs`, `v30_borrow_differential_tests.rs` | `cargo test --test v29_borrow_soundness_tests --test v30_borrow_differential_tests` |
| **JIT provenance, universal IR verifier, mutation/differential suites, fuzz harness & authenticated cache** | `verify_ir_module` (`src/ir/verify.rs`) runs on 100% of JIT and AOT codegen paths (`emit_verified_hosted_blob`, `emit_verified_hosted_blob_from_ir`, `emit_hosted_blob`, and `emit_executable_with_mode`), rejecting dangling labels, OOB `FuncId` calls, and OOB `ConstStrPtr` references; `v58` adds deterministic 256-iteration frontend mutation tests and unoptimized-vs-optimized differential equivalence checks across WASM32 + native JIT, complemented by the standalone `libFuzzer` coverage-guided harness (`fuzz/fuzz_targets/compiler_pipeline.rs`); JIT and project disk caches (`jit_disk_cache.rs`, `project_disk_cache.rs`) authenticate every entry with HMAC-SHA256 (`0o600` CSPRNG key in `~/.helonium/keys/cache_hmac.key` or `HELO_CACHE_KEY_FILE`, separated from cache artifacts; opt-out via `HELO_JIT_CACHE_DISABLE=1`), bind keys to compiler version/revision + host CPU ISA fingerprint (`avx2`/`fma`/`neon`), and re-validate JIT blob headers (`VerifiedJitBlob::is_from_authenticated_cache`); `HostExecGuard` reclaims epoch arenas under reentrancy & panics | `v28_jit_concurrency_tests.rs`, `v29_jit_chaos_reentrancy_tests.rs`, `v32_jit_disk_cache_tests.rs`, `v33_project_disk_cache_tests.rs`, `v57_ir_soundness_and_jit_fuzz_tests.rs`, `v58_compiler_fuzz_and_ir_equiv_tests.rs`, `codegen::jit::tests` | `cargo test --lib && cargo test --test v28_jit_concurrency_tests --test v29_jit_chaos_reentrancy_tests --test v32_jit_disk_cache_tests --test v33_project_disk_cache_tests --test v57_ir_soundness_and_jit_fuzz_tests --test v58_compiler_fuzz_and_ir_equiv_tests` |
| **Deterministic RAII drops** | Scope-exit, loop reassignment, and RValue drops without GC | `v22_struct_field_raii_loop_and_field_move_safety`, `v22_loop_reassignment_drops_previous_handles`, `v24_copy_field_read_and_rvalue_temp_drops_prevent_leaks` | `cargo test --test v22_raii_struct_assign_drop_tests` |
| **Thread-boundary `Send` safety (`E0597`)** | Rejects non-`Send` stack references and `!Send` `DynPort` across `spawn` | `test_send_safety_rejects_non_send_captures` (`v25_concurrency_parity_tests.rs`), `v25_service_port_http_tests.rs` | `cargo test --test v25_concurrency_parity_tests` |
| **Static 11-bit capabilities (`O502`)** | Blocks undeclared `fs`, `net`, `db`, `ffi`, `ai`, `ui`, `gpu`, `sys`, `time`, `rng`, `stdio` calls | `v04_sovereign_tests.rs`, `v08_wasm32_ui_tests.rs`, `gpu_dispatch_tests.rs`, `v21_subprocess_stdin_tests.rs`, `test_v27_o502_capability_parity_check_oracle_test_and_build` | `cargo test --test v04_sovereign_tests --test v27_sovereign_saas_parity_tests` |
| **Secret protection (`O501`, `O503`)** | Blocks hardcoded keys & rejects printing/serializing `Secret<str>` | `v04_sovereign_tests.rs`, `v19_lsp_linter_tests.rs` | `cargo test --test v04_sovereign_tests --test v19_lsp_linter_tests` |
| **`sys::*` & C FFI confinement (`O504`)** | Forbids `sys::*` / raw OS calls inside `domain/`, `port`, `*.unit.hl`, mocks, and `.hplug` | `v095_o504_sys_confinement_oracles` (`tests/v095_cap_sys_tests.rs`) | `cargo test --test v095_cap_sys_tests` |
| **Contracts, intervals & DBM / `QF_UFLIA` (`O402`, `O403`)** | Rejects provable out-of-bounds / violated contracts at compile time; elides proven checks | `s3_4_static_interval_proofs_elision_and_o403`, `v20_relational_dbm_proves_max_and_elides_ensures_in_ir`, `v20_interprocedural_callsite_o403_and_smt_export`, `extended_collection_smt_proves_vec_len_invariants` | `cargo test --test v20_relational_proofs_tests --test v26_mutation_smt_tests` |
| **Ed25519 capsule signing (RFC 8032)** | Verifies Ed25519 signatures and rejects non-canonical / tampered capsules | `s4_ed25519_rfc8032_official_vectors_and_noncanonical_rejection`, `s4_hplug_v2_signed_capsule_and_trusted_key_verification` | `cargo test --test v17_s4_security_ed25519_sandbox_tests` |
| **Optional Audited System / OpenSSL Crypto Backend (`HELO_CRYPTO_BACKEND=system`)** | Dispatches `SHA-256`, `HMAC-SHA256`, and `AES-256-GCM` through the host OS `libcrypto` (`dlopen` without Cargo deps) with optional fail-closed strictness (`HELO_CRYPTO_FIPS_STRICT=1`), verified byte-for-byte against built-in primitives | `sha256_and_hmac_match_builtin_when_system_backend_enabled`, `aes256_gcm_cross_verifies_between_builtin_and_system_openssl` (`tests/v59_system_crypto_backend_tests.rs`) | `cargo test --test v59_system_crypto_backend_tests` |
| **Plugin fuel/OOM traps & hardened OS worker isolation** | Unwinds runaway loops (`max_ticks`), enforces heap caps (`max_bytes`), default-deny runtime opcode cap mask (`CAP_FFI` required for `ExternCCall`), Linux seccomp `AUDIT_ARCH` + `PROT_EXEC` block + fail-closed `setrlimit`, bounded 64 MiB worker stdin framing & deadline kill | `v16_p1_plugin_hardening_tests.rs`, `v17_s4_security_ed25519_sandbox_tests.rs`, `v29_plugin_hostile_sandbox_tests.rs` | `cargo test --test v16_p1_plugin_hardening_tests --test v17_s4_security_ed25519_sandbox_tests --test v29_plugin_hostile_sandbox_tests` |
| **UI layers, tokens, A11y & hash integrity (`O701`–`O708`)** | Negative compiler & CLI checks across all 8 UI rules | `o701_blocks_upward_fsd_and_cross_slice_imports` through `o708_detects_tampered_generated_output` (`tests/ui_oracles_test.rs`) | `cargo test --test ui_oracles_test --test ui_e2e_comprehensive_test` |
| **Build validation certificates (`helonium-build-cert-v2`)** | `--cert <out.json> [--strict-cert]` reads exact `CompileArtifact.ir` for files and project directories, records 3-state `verified` / `failed` / `not_checked`, hashes full canonical IR + sorted `.hl` sources + binary, and fails `--strict-cert` on non-`verified` status | `v64_trans_val_and_cert_tests.rs` | `cargo test --test v64_trans_val_and_cert_tests` |

---

## 2. Exact Scope of `O403` Interval & `QF_UFLIA` SMT Proofs

Helonium does **not** claim general-purpose full-program verification (such as arbitrary nonlinear arithmetic or full functional equivalence proofs). Instead, `O403` targets high-value, decidable static checks:

- **What it proves statically**:
  - Integer interval bounds propagated through `requires`, branch guards (`if i < len`), and arithmetic operations.
  - Difference-Bound Matrix (DBM) relational invariants (e.g., `i < buf.len()`, `end >= start`).
  - `QF_UFLIA` collection constraints on `.len()`, `.is_empty()`, `.contains()`, and `.contains_key()`.
- **What happens when a property cannot be decided statically**:
  - If an access is provably out of bounds on all reachable paths, Sema rejects compilation (`O403`).
  - If bounds are proven safe, runtime bounds checks are elided.
  - If bounds remain undecidable statically, Helonium keeps runtime checks active rather than assuming safety.

---

## 3. Ed25519 Signatures vs. Runtime Isolation (`.hplug` & FFI)

Cryptographic signing and runtime sandboxing solve two distinct problems:

1. **Authenticity & Integrity (`Ed25519` + per-slice `BLAKE3`)**: Proves who built a `.hplug` capsule and that its native/WASM/GPU slices were not modified in transit. A valid signature alone does **not** make arbitrary code benign.
2. **Compile-Time Confinement (`O502`, `O504`)**: Plugin sources compiled through `helo` are statically denied `sys::*` (`O504`) and restricted to the host capability mask declared for the plugin slot.
3. **Runtime Quotas, Default-Deny Capability Mask & OS Isolation**:
   - `call_bounded` meters instruction ticks (`max_ticks`) and heap allocation (`max_bytes`) via `setjmp`/`longjmp` traps (returning `i32::MIN`), validates every `RtOp` against an exhaustive default-deny capability bitmask (`ops_caps.rs`, gating `ExternCCall` behind `CAP_FFI`), and isolates `#[capabilities(pure)]` guests across invocations.
   - `HELO_SANDBOX_WORKER` executes plugins inside a separate OS worker subprocess with single-buffer 64 MiB bounded stdin framing (the plugin blob is sliced directly without duplication; the input payload is copied into the runtime bytes store), fail-closed OS limits (`seccomp` + `setrlimit` on Linux, optional strict Landlock via `HELO_SANDBOX_REQUIRE_LANDLOCK=1`; Seatbelt + `RLIMIT_FSIZE=0` + `alloc_jit_guarded_rwx_pages` (`mmap(PROT_NONE)` + `MAP_FIXED | MAP_JIT` guard pages with `brk`/`int3` trap-guard fallback, avoiding invalid `mprotect(PROT_NONE)` sub-page calls) + 5 ms sampled fail-closed `proc_pid_rusage` watchdog on macOS; Win32 Job Object limits + `BCryptGenRandom` CSPRNG provenance keys + `SetProcessMitigationPolicy`, with strict mode `HELO_SANDBOX_STRICT_MITIGATIONS=1`, on Windows), and wall-clock deadline termination (`tests/v29_plugin_hostile_sandbox_tests.rs`). Note that `MemoryWatchdog::start_for_host()` is a process-wide RSS last-resort guardrail rather than per-worker OS isolation. Cross-OS runtime, provenance, mutation/differential, and sandbox conformance suites (`v01`, `v16`, `v17`, `v28`, `v29_*`, `v30`, `v33`, `v53`, `v57`, `v58`) run continuously in GitHub Actions across `ubuntu-latest`, `macos-latest`, and `windows-latest` (`.github/workflows/pages.yml`), alongside the full 500+ test gate on Linux.

### Per-Platform Adversarial Guarantee Matrix

| Adversarial Threat / Control | Linux (`x86_64` / `aarch64`) | macOS (`aarch64` / `x86_64`) | Windows (`x86_64-pc-windows-msvc`) |
| :--- | :--- | :--- | :--- |
| **Filesystem read/write isolation** | **Blocked (kernel when Landlock enabled)**: Landlock V1–V6 deny-all ruleset + `RLIMIT_FSIZE = 0`; older kernels without Landlock run degraded unless `HELO_SANDBOX_REQUIRE_LANDLOCK=1` | **Blocked (kernel)**: Seatbelt deny-default profile + `RLIMIT_FSIZE = 0` | **Partial / Gap**: `JOB_UILIMIT_ALL` + `NoRemoteImages` / `NoLowMandatoryLabelImages`; full AppContainer FS/network isolation stays on roadmap |
| **Syscall & exec/fork escape** | **Blocked (kernel)**: `seccomp-BPF` allowlist (`AUDIT_ARCH`, `execve`/`fork`/`clone`/`socket` killed `SIGSYS`) | **Blocked (kernel)**: Seatbelt deny-default profile (only `process-info*`, `sysctl-read` allowed) | **Restricted (mitigations)**: Job `ACTIVE_PROCESS = 1` + `PROCESS_CHILD_PROCESS_POLICY` + `DISALLOW_WIN32K_SYSTEM_CALLS` + `DISABLE_EXTENSION_POINTS` (`HELO_SANDBOX_STRICT_MITIGATIONS=1` fails closed on any policy error) |
| **Dynamic code / W^X violation** | **Blocked (kernel)**: `mmap` `PROT_EXEC` & `mprotect` filtered by seccomp + `PR_SET_MDWE` (`RLIMIT_AS` bounded) | **Enforced before sandbox**: W^X `MAP_JIT` (`alloc_jit_guarded_rwx_pages`: `mmap(PROT_NONE)` + `MAP_FIXED \| MAP_JIT`, falling back to `brk`/`int3` trap guards) / `RX` pages mapped prior to `sandbox_init` | **Enforced pre-exec + best-effort runtime ACG**: pages switched to `RX` before worker execution; `PROCESS_DYNAMIC_CODE_POLICY` applied if accepted after startup |
| **Memory exhaustion / OOM** | **Hard OS cap**: `RLIMIT_AS` (`384 MiB + max_bytes`) + `SandboxGuard` | **Sampled watchdog (fail-closed)**: 5 ms `proc_pid_rusage` (`ri_phys_footprint`, fails closed on 3 consecutive probe errors) + `SandboxGuard` (XNU rejects user `RLIMIT_DATA`) | **Hard OS cap**: Job Object `PROCESS_MEMORY` (`384 MiB + max_bytes`) + `SandboxGuard` |
| **CPU / infinite loop DoS** | **Hard OS + fuel**: `RLIMIT_CPU`, wall-clock kill, `max_ticks` fuel trap | **Hard OS + fuel**: `RLIMIT_CPU`, wall-clock kill, `max_ticks` fuel trap | **Hard OS + fuel**: Job `PROCESS_TIME`, wall-clock kill, `max_ticks` fuel trap |
| **Parent secret env / FD leak** | **Cleared**: `.env_clear()` + per-run HMAC `HELO_SANDBOX_PROV_KEY` removed before guest + `close_range(3, MAX)` | **Cleared**: `.env_clear()` + per-run HMAC key removed + `close(3..4096)` | **Cleared (minimal OS loader)**: `.env_clear()` preserving only `SystemRoot`/`WINDIR` + explicit `BCryptGenRandom` CSPRNG HMAC provenance key |
| **Oversized IPC framing / cap escalation** | **Rejected pre-alloc**: `64 MiB` stdin/reply caps, `32 MiB` part caps, parent `cap_mask` intersection (`isolated_worker_attenuates_child_capabilities_to_parent_mask`) | **Rejected pre-alloc**: identical framing bounds + capability mask attenuation | **Rejected pre-alloc**: identical framing bounds + capability mask attenuation |

4. **C FFI Trust Boundary**: `extern "C"` functions wrapped inside `#[capabilities(sys)]` / `#[capabilities(ffi)]` host adapters execute native foreign machine code under host OS privileges. Helonium quarantines foreign calls out of `domain/` and `*.unit.hl` (`O304`, `O307`, `O504`), but foreign C libraries remain outside Rust/Helonium borrow-checking guarantees once invoked.
