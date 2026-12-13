# `helo-migrate` — Rust-to-Helonium Migration Engine

`helo-migrate` is the companion AST transpiler, Clean-Architecture re-architect, Strangler-Fig FFI bridge generator, and closed-loop compiler verifier for **Helonium (`helo`)**.

It lives as an isolated tool crate in `tools/helo-migrate` (excluded from the root workspace) so the core `helonium` compiler preserves its strict **zero external crates (`std`-only)** invariant while `helo-migrate` leverages `syn` 2.0 full Rust AST parsing and links `helonium` directly in-memory (`< 2 ms` Sema, NLL Borrow-Check, Oracle Audit, and W^X JIT test verification).

## 5-Stage Pipeline

1. **Stage 1 — `audit` (`src/audit/`)**: Parses Cargo manifests and full Rust `syn` ASTs, computes transitive I/O capability taint (`fs`, `net`, `db`, `ffi`, `ai`), maps external crates (`serde_json`, `rusqlite`, `reqwest`/`axum`, `tokio`, `clap`, `blake3`, `secrecy`) to built-in Helonium stdlib modules, and classifies every item into:
   - `tier_a_direct`: Pure domain types, traits, algorithms, loops, pattern matching.
   - `tier_b_auto_rewrite`: Lifetimes, generics, `Option`/`Result` + `?`, iterator chains, Cargo stdlib calls, `>200`/`>40` slicing, secret remediation.
   - `tier_c_ffi_bridge`: `unsafe` blocks, raw pointers, inline assembly, or C-FFI symbols bridged automatically via `extern "C"`.
2. **Stage 2 — `lower` (`src/lower/`)**:
   - Unified numeric types (`u8`/`u16`/`u32`/`u64`/`usize` -> `i64` with automatic `requires param >= 0` contracts; `Vec<u8>`/`&[u8]` -> owned `Bytes`).
   - Lifetimes stripped (`&'a T` -> `&T`, `&'a str` -> `str`, `Box<T>`/`Arc<T>`/`Rc<T>` -> `T`).
   - Generic structs & functions monomorphized from call-site & literal inference (`Pair<T>` -> `Pair_I64`, `pick<T>` -> `pick_i64`).
   - `Option<T>` / `Result<T, E>` synthesized as `#[derive(Copy)]` algebraic enums with statement-level `?` early-return desugaring.
   - Functional `.iter().filter(...).map(...).sum()/collect()/count()/any()/all()` chains lowered to zero-overhead loops.
   - **Clean-Architecture IoC**: Rust `trait Foo` -> `src/ports/foo.hl` (`pub port FooPort`); structs holding trait-bounded fields + `Foo::new(...)` -> `pub service` with `inject dep: &[mut] FooPort` and `Foo::wire(...)`; `Mock*`/`Fake*` structs -> `mocks/*.mock.hl` (`pub mock ... for FooPort`).
3. **Stage 3 — `architect` (`src/architect/`)**:
   - **Secret Guard (`O501`)**: Replaces hardcoded `"sk-..."` / `"AKIA..."` tokens with `argon::secret_env(...)` typed `Secret<str>`.
   - **Structural Function Slicer (`O002`, `<= 40` lines/fn)** & **Module Slicer (`O001`, `<= 200` lines/file)**: Automatically extracts cohesive helper functions with live-variable dataflow inference and shards oversized modules with re-linked `use` graphs.
4. **Stage 4 — `emit` (`src/emit/`)**: Emits canonical Clean-Architecture Helonium layout (`codernic-manifest.json`, `src/ports/`, `src/domain/`, `src/adapters/`, `mocks/`, `tests/unit/`, `tests/integ/`, `src/main.hl`) plus optional `rust_ffi_bridge/` and polyglot `sdk/` (`.h`, `_ffi.rs`, `.d.ts`).
5. **Stage 5 — `verify` & Closed-Loop Auto-Repair (`src/verify/`)**: Runs `helonium::check_project` + `helonium::audit_project` in-memory, auto-repairing `E0382` moved `Bytes` buffers (`.clone_buf()`), `O502` missing capability headers/manifest grants, `O304` impure `#[pure]`, and `O203` public library `#[export]` annotations before executing `helo test` (W^X JIT) and `helo build` (native host binary).

## CLI Usage (`--json` Supported)

```bash
# Build companion CLI
cd tools/helo-migrate && cargo build --release

# 1. Readiness & compatibility audit (via `helo migrate` or `helo-migrate`)
helo migrate audit examples/rust_checkout_crate --json

# 2. Full Clean-Architecture conversion + Sema/Oracle repair + W^X JIT tests + Native binary
helo migrate convert examples/rust_checkout_crate -o ./out_checkout --verify --run-tests --build-native --json

# 3. Strangler-Fig bidirectional C-ABI FFI bridge (`rust_ffi_bridge/` + `sdk/*.h`, `*_ffi.rs`, `*.d.ts`)
helo migrate bridge examples/rust_checkout_crate -o ./out_bridge --json

# 4. Standalone verification of an existing Helonium directory
helo migrate verify ./out_checkout --run-tests --build-native --json
```
