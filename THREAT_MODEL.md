# Helonium Threat Model & Trusted Computing Base (TCB)

This document states **explicitly** what Helonium `v2.2.x` enforces statically, what it isolates at runtime, what remains in the **Trusted Computing Base (TCB)**, and what Helonium does **not** attempt to prove.

> Inspired by transparent research threat models (including Anthropic's `anthropics/rattle` December 2026 preview), this file favors blunt factual boundaries over marketing claims.

## 1. Security Goals vs. Non-Goals

| Goal | Status in `v2.2.x` |
| :--- | :--- |
| Prevent AI/human code from silencing compiler checks (`#[allow]`, `#[ignore]`) | **Enforced** (`O101`, non-negotiable) |
| Prevent ambient authority inside Helonium source (`fs`, `net`, `db`, `ffi`, `ai`, `ui`, `gpu`, `sys`, `time`, `rng`, `stdio`) | **Enforced** (11-bit static capability mask, `O502`) |
| Prevent `Secret<str>` printing, stringification, or JSON serialization | **Enforced** (`O503`) + literal scan (`O501`) |
| Eliminate provable bounds/contract checks on simple integer intervals | **Enforced** (`O403` interval proof pass) |
| Restrict safe hosted JIT APIs to compiler-verified IR (`VerifiedIr` → `VerifiedJitBlob`) | **Enforced by Rust type opacity** (`lib_jit`) |
| End-to-end machine-byte equivalence proofs (dependent types / cubical proof assistant) | **Non-goal** (unlike Rattle's `antt/` + `x86-model/`) |
| Full cryptographic side-channel certification (FINMA / FIPS / Common Criteria) | **Not achieved** — independent audit required before regulated use |
| Sandboxing arbitrary `extern "C"` FFI code | **Non-goal** — `#[capabilities(ffi)]` explicitly exits Helonium guarantees |

## 2. What Is Verified / Enforced

1. **Frontend & Sema**: Strict static typing, linear ownership / NLL borrow checking, exhaustive `match`, typed holes (`??` / `E0901` fail compilation).
2. **Non-Negotiable Oracles**: `O101` (anti-suppression), `O201`–`O203` (anti-vaporware / no silent panics/stubs), `O403` (interval proofs), `O501`–`O504` (secret scan, capability propagation, `Secret<str>` taint). Neither `helo.toml` nor declarative `[[rules.custom]]` entries can weaken or disable these checks.
3. **Hexagonal Boundaries (`O301`–`O308`)**: `domain/` cannot invoke direct `fs::`, `http::`, `db::`, `ai::`, or console I/O (`O304`). Test mocks (`*.mock.hl`) are excluded from production builds (`O302`/`O303`).
4. **JIT Provenance Boundary**: Safe execution accepts only `VerifiedJitBlob`, created solely from opaque `VerifiedIr` produced by the checked compiler pipeline. Raw byte execution APIs are `unsafe`.
5. **Hosted Cache & IPC Integrity**: HMAC-SHA256 authentication on disk caches (bound to compiler version, commit SHA, revision, and ISA fingerprint) and IPC requests; constant-time comparison helpers (`constant_time_eq`).

## 3. Trusted Computing Base (What You Must Trust)

Every component below is **trusted without formal machine-checked proof**:

- **Lexer & Parser** (`src/lexer/`, `src/parser/`): Syntactic bugs or ambiguity can affect downstream AST semantics. Mitigated by unit tests and deterministic mutation/differential suites (`v57`, `v58`), **not** coverage-guided multi-week fuzzing.
- **Sema, Borrow Checker & IR Optimizations** (`src/sema/`, `src/borrow/`, `src/ir/`, `src/dce/`): Bugs in lowering or optimization passes could break invariants despite opaque `VerifiedIr` boundaries.
- **Native Codegen Backends** (`src/codegen/`): `x86_64`, `ARM64`, and `WASM32` emitters are verified via tests and self-host reproducibility (`BLAKE3(Stage2) == BLAKE3(Stage3)`), not a formal ISA model.
- **Pure-`std` Cryptography & TLS Stack** (`src/rt/crypto*`, `src/rt/tls*`): Ed25519 (RFC 8032), AES-256-GCM, ChaCha20-Poly1305, HMAC-SHA256, SHA-256, BLAKE3, and TLS are implemented in pure Rust `std` with zero external crates. **Zero external crate dependencies reduces supply-chain risk but does NOT equal third-party cryptographic audit.** Do not deploy the pure-`std` crypto/TLS stack in regulated high-assurance environments without external audit or terminating TLS at a hardened proxy.
- **Host OS Kernel, Dynamic Loader & FFI**: Any `extern "C"` call runs with host process privileges outside Helonium ownership/capability enforcement.
- **Release Installer Trust**: `SHA256SUMS.txt` verification in `install.sh` / `install.ps1` is fail-closed (missing manifest, missing entry, or mismatch aborts installation), but protects integrity relative to the GitHub Releases origin rather than an independent offline transparency log.

## 4. Platform Sandbox Matrix (Subprocess / `.hplug` Worker Isolation)

| Platform | Mechanisms Implemented | Known Gaps & Caveats |
| :--- | :--- | :--- |
| **Linux** | Worker subprocess, clean env, `setrlimit` (`AS`, `CPU`, `FSIZE`, `NOFILE`), seccomp-BPF syscall filter, optional Landlock (`HELO_SANDBOX_REQUIRE_LANDLOCK`) | Landlock depends on host kernel support unless strict env flag is enabled. |
| **macOS** | Worker subprocess, Seatbelt default-deny profile, `RLIMIT_CPU` / `RLIMIT_FSIZE=0` / `RLIMIT_NOFILE`, parent `phys_footprint` watchdog, `MAP_JIT` trap guard zones (`INT3`/`BRK`) | No `RLIMIT_AS` equivalent; memory watchdog is sampled (transient spikes possible). Trap-filled guard zones catch stray execution, **not** arbitrary out-of-bounds writes like `PROT_NONE` pages. |
| **Windows** | Worker subprocess, Job Objects (memory/CPU/process limits), `BCryptGenRandom` IPC keys, optional `HELO_SANDBOX_STRICT_MITIGATIONS` | Not equivalent to Linux seccomp-BPF syscall filtering or full AppContainer confinement. |

## 5. Untrusted Input Guidance (`helo check --json` Web / API Runners)

When running `helo check --json` on untrusted `.hl` source (e.g., public web playgrounds or agent sandboxes):
- Always run **check-only** (never JIT, test, or build/execute).
- Enforce strict request body cap (recommended `<= 16 KB`), wall-clock timeout (`<= 250 ms`), clean environment, and Linux seccomp + `RLIMIT_AS` subprocess isolation.
- Never mount host credentials, SSH keys, or writable source directories into the checker worker.

## 6. Reporting Vulnerabilities

See [SECURITY.md](SECURITY.md) — report privately to `security@helonium.dev` (48h acknowledgment target).
