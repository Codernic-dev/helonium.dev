# What Anthropic's Rattle Gets Right — and How Helonium Tackles the Daily Gap

On December 17, 2026, Anthropic released [`anthropics/rattle`](https://github.com/anthropics/rattle): an experimental, Rust-inspired, dependently typed systems language with a cubical proof assistant (`antt/`) and an x86-64 Linux processor model (`x86-model/`).

The thesis behind Rattle matches the thesis behind **Helonium**: when AI coding agents write most of the code, line-by-line human review does not scale — correctness rules must move into the compiler.

Where the two projects diverge is **what they try to enforce**.

## Rattle vs. Helonium

| Dimension | Rattle (`anthropics/rattle`) | Helonium (`v2.2.1`) |
| :--- | :--- | :--- |
| **Primary Goal** | End-to-end formal machine-byte correctness (x86-64 ELF) | Practical agentic governance, security boundaries & deployable apps |
| **Proof Mechanism** | Dependent types + `antt/` cubical proofs supplied by AI | `requires`/`ensures` + `O403` static interval proofs + declarative `[[rules.custom]]` |
| **Architecture & Security** | Rust-like memory safety + proof obligations | 11-bit static capability mask (`O502`), `Secret<str>` taint (`O503`), hexagonal `port`/`service`/`inject` (`O304`) |
| **Tooling & Targets** | x86-64 Linux only, self-hosted O3 backend | Linux/macOS/Windows x86-64/ARM64 + WASM32 + JIT + BitNet SIMD + MCP (`helo mcp`) |
| **Maintenance Status** | Unmaintained research preview (explicitly not for production) | Actively maintained Apache-2.0 open-core toolchain |

## Why We Are Not Adding a Cubical Proof Assistant

Dependent types and manual proof tactics solve high-assurance kernels, compilers, and cryptographic primitives. They also multiply iteration cost on CRUD APIs, SaaS services, UI composition, and multi-target deployments.

Helonium focuses on the failure modes AI agents hit **every hour**:
- Silencing warnings/tests (`#[allow]`, `#[ignore]`) → blocked by `O101`.
- Ambient authority (unapproved `fs`, `net`, `db`, `sys`, `ffi` calls) → blocked by `O502`.
- Leaking secrets into logs or JSON → blocked by `O503` / `O501`.
- Unbounded monoliths, stubs, or violated layering → blocked by `O001`–`O308`.
- Policy drift across teams → blocked by declarative `[[rules.custom]]` in `helo.toml`.

## Borrowing What Matters From Rattle: Honest TCB Boundaries

The single strongest practice in Rattle is its blunt `THREAT_MODEL.md`. Helonium now publishes the same standard in [`THREAT_MODEL.md`](https://github.com/Codernic-dev/helonium.dev/blob/main/THREAT_MODEL.md), explicitly distinguishing:
- what the compiler **enforces** (`O101`, `O502`, `O503`, `O403`, opaque `VerifiedIr` → `VerifiedJitBlob`),
- what remains in the **Trusted Computing Base** (parser, codegen, pure-`std` crypto/TLS awaiting external audit, FFI), and
- exact **OS sandbox asymmetry** (Linux seccomp-BPF/Landlock vs. macOS Seatbelt/sampled `phys_footprint` vs. Windows Job Objects).

## Try It Live (Zero Client JS)

- **Live Native SSR App** (`91–273 µs` render header, `0` `<script>` tags): [helonium.dev/app/](https://helonium.dev/app/)
- **Sandboxed Live Compiler Check** (`helo check --json` + `helo.toml` custom rules): [helonium.dev/app/rules/compile](https://helonium.dev/app/rules/compile)
- **Source & Release**: [github.com/Codernic-dev/helonium.dev](https://github.com/Codernic-dev/helonium.dev)

```bash
curl -fsSL https://helonium.dev/install.sh | bash
helo check --json
helo oracle --json
helo test --all
```
