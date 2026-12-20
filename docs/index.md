---
layout: home

hero:
  name: Helonium v2.3
  text: AI-Native & Capability-Safe Systems Language
  tagline: Zero-LLVM native compiler with sub-millisecond JIT, static capability safety, built-in architecture checks, and SIMD/GPU acceleration
  actions:
    - theme: brand
      text: Getting Started (5 Min)
      link: /guide/getting-started
    - theme: alt
      text: Download v2.3.1
      link: /guide/download
    - theme: alt
      text: Helonium UI Tutorial
      link: /tooling/helonium-ui
    - theme: alt
      text: Why Helonium?
      link: /why-helonium

features:
  - title: Simple Mental Model First
    details: Familiar Rust-like syntax with deterministic memory safety, zero GC, and sub-millisecond JIT execution via helo run.
  - title: Built-In Architecture & Security Rules
    details: The compiler enforces clean file/function sizes, blocks empty stubs, and checks every side effect via #[capabilities(...)].
  - title: AI-Friendly Diagnostics & Typed Holes
    details: Incomplete code uses ?? typed holes while machine-readable JSON diagnostics and ASTs guide human and AI iteration cleanly.
  - title: Zero-LLVM Backend & Fullstack Stdlib
    details: Compile directly to small native executables, WebAssembly modules, or GPU kernels without LLVM or external crates.
---

## Start Simple: What Is Helonium?

Helonium (`.hl`) is a statically typed, compiled systems language with **zero external runtime dependencies** and **zero LLVM dependency**.

If you know Rust, TypeScript, or Go, you can write your first program in two minutes:

```hl
#[capabilities(stdio)]
fn main() -> i64 {
    log::info("Hello from Helonium");
    0
}
```

Run it immediately using the built-in JIT (`helo run hello.hl`) or compile it to a standalone binary (`helo build hello.hl --release -o hello`).

## Why Teams Adopt Helonium

As you go deeper into a codebase—especially one maintained with AI coding agents—Helonium replaces brittle linters and manual code review checklists with hard compiler guarantees:

1. **Structural Quality Limits**: Keeps every file `<= 200` lines (`O001`) and every function `<= 40` lines (`O002`), rejects empty stubs (`O201`–`O203`), and encourages explicit typed holes (`??`) while code is still a work in progress.
2. **Explicit Side Effects (11 Capabilities)**: Pure functions declare `#[capabilities(pure)]` and cannot silently open files, sockets, or databases (`O502`). Secrets wrapped in `Secret<str>` cannot be accidentally logged or serialized (`O503`).
3. **Built-In Clean Architecture**: `port`, `service`, `inject`, and `mock` are first-class keywords, backed by `requires` / `ensures` contracts checked statically where possible (`O403`).
4. **Fullstack Standard Library & Helonium UI**: Includes HTTP/1.1, TLS, WebSockets, PostgreSQL, Redis, cryptography, ternary SIMD / Metal 3 / WASM codegen, and [`helo ui`](/tooling/helonium-ui) for building oracle-verified UI components.

## The 11 Core Capabilities

| Capability | Bitmask | Scope & Guarded APIs | Unit-Test Rule |
| :--- | :--- | :--- | :--- |
| `"fs"` | `1 << 0` | `fs::*`, `sys::mmap_open` (`MmapRegion`) | Blocked in `*.unit.hl` (`O307`) |
| `"net"` | `1 << 1` | `http::{get, post_json, request}`, `Server::bind`, `ws::*` | Blocked in `*.unit.hl` (`O307`) |
| `"db"` | `1 << 2` | `Db::open`, `db.*`, `pg::connect`, `redis::connect` | Blocked in `*.unit.hl` (`O307`) |
| `"ffi"` | `1 << 3` | `extern "C"`, `.hplug` signed plugin host loading | Blocked in `*.unit.hl` (`O307`) |
| `"ai"` | `1 << 4` | `AiModel::*`, `ai::*`, `deming::*` | Blocked in `*.unit.hl` (`O307`) |
| `"ui"` | `1 << 5` | `ui::{mount, el, set_text, render_html, canvas_*}` | Blocked in `*.unit.hl` (`O307`) |
| `"gpu"` | `1 << 6` | `#[kernel]` GPU compute shaders (Metal MSL / SPIR-V / PTX / WGSL) | Gated by `O601` kernel purity |
| `"sys"` | `1 << 7` | `sys::{region_alloc, atomic_cas, shm_region_*}` | Confined by `O504` to adapters/main |
| `"time"` | `1 << 8` | `time::{now_unix_sec, now_unix_ms, monotonic_ns}` | Pure date/time codecs need 0 caps |
| `"rng"` | `1 << 9` | CSPRNG (`crypto::random_bytes`, `uuid::{v4, v7}`) | Nondeterministic source |
| `"stdio"` | `1 << 10` | Structured telemetry (`log::{info, warn, error}`) | Pure counters need 0 caps |

## Where to Go Next

- **New to Helonium?** Start with [Getting Started (5-Min Tour)](/guide/getting-started) or [Download v2.3.1](/guide/download).
- **Building a Frontend?** Follow the [Helonium UI Step-by-Step Tutorial](/tooling/helonium-ui).
- **Going Deeper**: Read [Multi-Project Case Studies](/guide/production-case-studies), [Reproducible Benchmarks](/guide/benchmarks), [AI Agent Benchmark](/guide/ai-agent-benchmark), [Security, Proofs & Test Matrix](/guide/security-and-proofs-matrix), [Capabilities & Clean Architecture](/guide/capabilities-and-architecture), [Oracles Reference](/guide/oracles-reference), or [`/llms.txt`](/llms.txt).
