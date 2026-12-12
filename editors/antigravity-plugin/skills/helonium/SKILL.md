---
name: helonium
description: Author, audit, test, optimize, and compile Helonium v2.0 (.hl) codebases, .hplug plugins, BitNet SIMD/GPU kernels, and DNA/RLVR pipelines. Use when working with any .hl file or Helonium project.
---

# Helonium v2.0 Development & Authoring Guide

Helonium (`.hl`) is a sovereign systems and AI-native programming language combining Rust-like linear ownership, non-lexical lifetimes (NLL), native hexagonal IoC (`port`, `service`, `inject`, `mock`), Design-by-Contract (`requires`, `ensures`), static interval bounds proofs (`O403`), compact SIMD/BitNet scalars (`i8`, `u8`, `i32`, `u32`, `f32`), zero-copy `MmapRegion` / `ShmRegion`, and sub-millisecond native ARM64/x86_64/WASM32 compilation with **zero external runtime dependencies**.

## Syntax & Semantics Essentials

### 1. Types & Linear Ownership
- **Compact & Standard Scalars**: `i8`, `u8`, `i32`, `u32`, `i64` (default), `f32`, `f64`, `bool`, `str`.
- **Buffers & Linear OS Regions**: `Bytes` (`.as_slice()`, `.as_i8_slice()`, `.as_mut_i32_slice()`), `MmapRegion` (`sys::mmap_open`), `ShmRegion` (`sys::shm_region_open`).
- **Containers**: `Vec<T>`, `Map<K, V>`, `Set<T>`, `Option<T>`, `Result<T, E>`, `Json`, `Db`, `QueryRows`, `Channel<T>`, `Task<T>`, `Secret<str>`, `Plugin`.
- **User Generics**: `struct Pair<A, B> { first: A, second: B }`, `fn id<T>(x: T) -> T { x }`, `Pair::<i32, i32> { ... }`.
- **Slices & Reborrow**: `&[T]` and `&mut [T]` support automatic reborrowing when passed to helpers in loops.
- **Typed Holes (`??`)**: Write `??` anywhere an expression is expected; Sema emits `E0901` with exact `expected_type` and `in_scope` candidates.

### 2. Functions, Contracts & Capabilities
Always place `requires` and `ensures` **after** `-> ReturnType` and **before** `{` (or `;` in a `port`):

```hl
#[capabilities(pure)]
#[pure]
pub fn bounded_add(a: i32, b: i32) -> i32
    requires a >= 0 && b >= 0 && a <= 1000 && b <= 1000
    ensures result >= 0 && result <= 2000
{
    a + b
}
```

### 3. Hexagonal Architecture (`port`, `service`, `inject`, `mock`)
```hl
pub port StorePort {
    fn put(&mut self, key: str, val: i64) -> Result<i64, str>
        requires key.len() > 0
        ensures result >= 0;
}

pub service OrderService {
    inject store: &mut StorePort,
}
```
- Keep domain logic in `src/domain/` free of direct I/O (`fs`, `http`, `db`, `ai`, `stdio`) (`O304`).
- Put mocks (`pub mock FakeStore for StorePort { ... }`) in `mocks/*.mock.hl`; they are automatically blocked from production builds (`O302`/`O303`).

### 4. BitNet b1.58 SIMD & Signed `.hplug` v2 Capsules
- Annotate compute kernels with `#[kernel]` and invoke `simd::ternary_matvec(w, x, out, rows, cols)` or `simd::ternary_matvec_par(..., threads)`.
- Build Ed25519-signed `.hplug` v2 hot-plugins executed with fuel (`max_ticks`), memory caps (`max_bytes`), and OS sandbox isolation.

## Verification Workflow

- `helo check [path] --json` — structured JSON diagnostics (`E*`, `O*`, `holes`).
- `helo oracle [path] --json` — Pirsig (`<= 200` LOC/file, `<= 40` LOC/fn) & Argon audit.
- `helo test [path] --all --json` — hermetic `--unit`, `--integ`, `--e2e` test pyramid.
- `helo fmt [path] [--check]` — canonical deterministic formatting.
- `helo ast <file.hl> --json` / `--from-json` — lossless AST round-trip.
- `helo lsp` — JSON-RPC 2.0 server with live Oracles, typed-hole hints, hover, definition, completions, and formatting.
