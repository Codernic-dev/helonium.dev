---
name: helonium
description: Helonium v2.0 (.hl) systems & AI-native programming language reference, Pirsig/Argon Oracles, CLI JSON APIs, BitNet SIMD kernels, and Ed25519 .hplug capsules.
---

# Helonium (.hl) Skill for Claude Code

Use this skill whenever reading, writing, testing, or auditing `.hl` files or Helonium compiler projects.

## Language & Project Rules

1. **Syntax**: Rust-like syntax with `fn`, `struct`, `enum`, `impl`, `let`, `mut`, `pub`, `mod`, `use`, `port`, `service`, `inject`, `mock`, `extern`, `match`, `while`, `loop`, `return`.
2. **Design-by-Contract (`requires` / `ensures`)**: Placed AFTER `-> ReturnType` and BEFORE `{` (or `;` inside `port` blocks). Uses `result` to refer to return values (`O402`). Static interval proofs (`O403`) eliminate bounds checks automatically when provable.
3. **Types**:
   - Primitives: `i8`, `u8`, `i32`, `u32`, `i64` (default), `f32`, `f64`, `bool`, `str`.
   - Zero-Copy & Linear Handles: `Bytes`, `MmapRegion`, `ShmRegion`, `Secret<str>`, `Vec<T>`, `Map<K, V>`, `Set<T>`, `Option<T>`, `Result<T, E>`, `Channel<T>`, `Task<T>`, `Json`, `Db`, `Plugin`.
   - Generics & Typed Holes: `Pair<A, B>`, `Pair::<i32, i32>`, and `??` typed holes (`E0901`).
4. **Attributes**: `#[capabilities(pure | fs, net, db, ffi, ai, ui, gpu, sys, time, rng, stdio)]`, `#[pure]`, `#[test]`, `#[export]`, `#[kernel]`, `#[repr(C)]`, `#[derive(Copy, Json)]`.
5. **Pirsig & Clean-Architecture Oracles (`O001`–`O503`)**:
   - Files `<= 200` LOC; functions `<= 40` LOC.
   - No `#[allow]` or `#[ignore]` (`O101`).
   - `domain/` must not perform direct I/O (`O304`) — use `port` + `service` + `inject`.
   - Mocks live in `*.mock.hl` (`O302`/`O303`).
   - Never print or JSON-serialize `Secret<str>` (`O503`).

## CLI Commands

```bash
helo check [path] [--json]
helo oracle [path] [--json]
helo test [path] [--unit | --integ | --e2e | --all] [--json]
helo fmt [path] [--check]
helo ast <file.hl> [--json | --from-json]
helo build [path] [-o out] [--target <t>] [--plugin]
helo bench [loc | <file.hl> | kernels] [--json]
helo lsp
```

In the Helonium compiler repo itself, invoke with `cargo run --bin helo -- ...` and always verify `cargo test --no-fail-fast` and `cargo run --bin helo -- oracle selfhost`.
