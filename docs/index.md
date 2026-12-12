---
layout: home

hero:
  name: Helonium v2.0
  text: AI-Native & Capability-Safe Systems Language
  tagline: Zero-LLVM native compiler with sub-millisecond JIT, BitNet b1.58 SIMD/GPU, signed .hplug sandboxes, and Pirsig/Argon static proofs
  actions:
    - theme: brand
      text: Download (Linux / macOS / PC)
      link: /guide/download
    - theme: alt
      text: Why Helonium?
      link: /why-helonium
    - theme: alt
      text: Getting Started
      link: /guide/getting-started
    - theme: alt
      text: AI / DNA & RLVR
      link: /guide/ai-dna-and-rlvr

features:
  - title: Built for AI Synthesis & RLVR
    details: Lock-free in-memory parallel verification, structured JSON diagnostics, canonical AST round-trips, and Sema-guided ?? typed holes.
  - title: Static Capability & Ed25519 Security
    details: 11 fine-grained capabilities, RFC 8032 Ed25519 signed .hplug v2 capsules, fuel/memory traps, W^X guard pages, and OS sandbox isolation.
  - title: BitNet SIMD, Metal 3 GPU & Fullstack Stdlib
    details: Direct ARM64 NEON / x86_64 AVX2 / Apple AMX & Metal 3 BitNet kernels, TLS/SSE/WS/epoll HTTP, PG RLS pools, AES-256-GCM, and ZIP/DOCX/PDF.
  - title: Native Hexagonal & Contract Proofs
    details: First-class port, service, inject, mock, user generics, requires/ensures Design-by-Contract, and static interval bounds elimination (O403).
---

## What is Helonium v2.0?

Helonium is a compiled, zero-dependency systems and AI-native programming language engineered from first principles for **fast, provably safe autonomous and human software engineering**. By combining deterministic RAII ownership, NLL borrows, static 11-bit capabilities, Pirsig structural quality invariants (`<= 200` lines/file, `<= 40` lines/function), direct native codegen, Helonium UI (`helo ui`), and an in-memory verification engine, Helonium enables both sovereign production binaries (`<35 KB`) and high-speed AI synthesis loops.

## The Five Pillars of Helonium v2.0

1. **AI-First Synthesis, TAR & RLVR Verification**: Zero-disk in-memory batch verification (`verify_batch_parallel`), `ai::rlvr_score`, deterministic `--json` diagnostics, lossless `helo ast --json` round-trips, Sema typed holes (`??`), BLAKE3 Trace Audit & Replay (`ai::tar_*`), and `#[budget]` governance.
2. **Static Capability, Crypto & Compliance**: Every side effect is checked statically against an 11-bit bitmask (`O502`). Dynamic `.hplug` v2/v3 capsules verify Ed25519 signatures under deterministic fuel/memory traps; `crypto::*` provides AES-256-GCM, Argon2id, ChaCha20-Poly1305, BLAKE3, and `zeroize_bytes`, paired with `helo oracle --compliance` (EU AI Act, ISO 42001, NIST AI RMF).
3. **Pirsig Structural Invariants & Mutation Testing**: Hard compiler limits keep modules modular (`<= 200` LOC/file `O001`, `<= 40` LOC/fn `O002`), ban stubs/suppressions (`O101`, `O201`–`O203`), prove numeric and collection bounds statically (`O403` + `QF_UFLIA` SMT), and score test strength via `helo test --mutate`.
4. **Sovereign Zero-LLVM Backends, Metal 3 & BitNet**: Full IR optimizer (`mem2reg`, `devirt`, `licm`, `const_cse`, `bce`, `unroll`, `inline`, `regalloc`) targeting ARM64, x86_64, WASM32, Metal 3, CUDA PTX, WGSL, and SPIR-V—plus Accelerate/AMX NN/MHA kernels, Q4/Q6 quantization, GRPO/PPPO, and multi-arch `selfhost/` triple-bootstrapping.
5. **First-Class Hexagonal, Fullstack & Brick-First UI**: Native `port`, `service`, `inject`, and `mock` with `Send` `DynPort` boxing, pooled TLS/HTTP/1.1/SSE/WebSocket (`epoll` reactor), PostgreSQL RLS transactions, `zip::`/`doc::`, and `helo ui` (`react-ts`, `synetics`, `wasm32-web`, `.hplug`).

## The 11 Core Capabilities

| Capability | Bitmask | Scope & Guarded APIs | Hermetic Boundary |
| :--- | :--- | :--- | :--- |
| `"fs"` | `1 << 0` | `fs::*`, `sys::mmap_open` (`MmapRegion`) | Blocked in `*.unit.hl` (`O307`) |
| `"net"` | `1 << 1` | `http::{get, post_json, request}`, `Server::bind`, `ws::*` | Blocked in `*.unit.hl` (`O307`) |
| `"db"` | `1 << 2` | `Db::open`, `db.*`, `pg::connect`, `redis::connect` | Blocked in `*.unit.hl` (`O307`) |
| `"ffi"` | `1 << 3` | `extern "C"`, `.hplug` v2 signed plugin host loading | Blocked in `*.unit.hl` (`O307`) |
| `"ai"` | `1 << 4` | `AiModel::*`, `ai::*`, `deming::*` | Blocked in `*.unit.hl` (`O307`) |
| `"ui"` | `1 << 5` | `ui::{mount, el, set_text, render_html, canvas_*}` | Blocked in `*.unit.hl` (`O307`) |
| `"gpu"` | `1 << 6` | `#[kernel]` GPU compute shaders (Metal MSL / SPIR-V) | Gated by `O601` kernel purity |
| `"sys"` | `1 << 7` | `sys::{region_alloc, atomic_cas, shm_region_*}` | Confined by `O504` to adapters/main |
| `"time"` | `1 << 8` | `time::{now_unix_sec, now_unix_ms, monotonic_ns}` | Pure codecs require 0 caps |
| `"rng"` | `1 << 9` | CSPRNG (`crypto::random_bytes`, `uuid::{v4, v7}`) | Nondeterministic source |
| `"stdio"` | `1 << 10` | Structured side-effect telemetry (`log::{info, warn, error}`) | Pure counters require 0 caps |

## Language at a Glance

```hl
#[capabilities(net, stdio)]
pub port PaymentPort {
    fn charge(&self, amount: i64, token: str) -> Result<str, str>
        requires amount > 0;
}

#[capabilities(net, stdio)]
pub service OrderService {
    inject payment_gateway: &PaymentPort,
}

impl OrderService {
    pub fn process_order(&self, amount: i64) -> Result<str, str>
        requires amount > 0
        ensures result.is_ok()
    {
        log::info("Initiating payment transaction");
        let tx_id = self.payment_gateway.charge(amount, "tok_verified")?;
        Ok(tx_id)
    }
}
```

## Quick Links

- [Why Helonium?](/why-helonium) — Design principles against AI code rot, supply-chain exploits, and compiler lag.
- [Getting Started](/guide/getting-started) — CLI setup, clean-architecture layout, testing pyramid, and release builds.
- [AI / DNA & RLVR](/guide/ai-dna-and-rlvr) — In-memory `VerifyReport`, AST JSON, and `??` typed holes.
- [Security & Sandboxing](/guide/security-and-sandboxing) — Ed25519 `.hplug` v2 capsules, fuel/memory traps, `MmapRegion` / `ShmRegion`.
- [BitNet SIMD & GPU](/tooling/bitnet-simd-and-gpu) — Native NEON/AVX2 ternary kernels, Metal/SPIR-V, and `helo bench kernels`.
- [Syntax Highlighting & IDE/AI Tooling](/tooling/syntax-highlighting) — Tree-sitter grammar, VS Code/LSP v2.0, Antigravity plugin, Claude Code skill, Zed, Neovim, and [`/llms.txt`](/llms.txt).
