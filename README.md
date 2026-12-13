# Helonium (`helonium.dev`) — v2.0.0

[![Verify & Build CI](https://github.com/Codernic-dev/helonium.dev/actions/workflows/pages.yml/badge.svg)](https://github.com/Codernic-dev/helonium.dev/actions/workflows/pages.yml)
[![Website](https://img.shields.io/badge/Website-helonium.dev-06B6D4.svg)](https://helonium.dev)
[![License](https://img.shields.io/badge/License-Apache--2.0%20%2B%20Open%20Core-blue.svg)](LICENSE)
[![Trademark](https://img.shields.io/badge/Trademark-Protected-slate.svg)](TRADEMARK.md)

**Helonium** (`.hl`) is a statically typed, zero-LLVM systems and AI-native programming language built for **verifiable software** and **autonomous coding agents**.

This public repository hosts the **complete Apache-2.0 source code of Helonium v2.0.0**: the zero-LLVM compiler (`Cargo.toml`, `src/`), companion migration tool (`tools/helo-migrate/`), self-hosting bootstrap (`selfhost/`), test suite (`tests/`), seven official `packages/helo-*` libraries, editor/Tree-sitter/LSP integrations (`editors/`), release scripts (`scripts/`), and the [helonium.dev](https://helonium.dev) website & technical wiki (`site/`, `docs/`).

---

## Build & Verify from Source

```bash
# Requires only Rust (cargo) — zero external crate dependencies, zero LLVM
git clone https://github.com/Codernic-dev/helonium.dev
cd helonium.dev

cargo build --release --bin helo --bin helo-host
cargo test --no-fail-fast
cargo test --manifest-path tools/helo-migrate/Cargo.toml --no-fail-fast
```

Or build the redistributable bundle directly:

```bash
./scripts/package-release.sh --version 2.0.0
```

## Install Prebuilt Binary (Linux x86_64)

```bash
# Linux x86_64 (prebuilt v2.0.0 release binary):
curl -fsSL https://helonium.dev/install.sh | sh -s -- --modify-path
# Or directly from GitHub Releases:
curl -fsSL https://github.com/Codernic-dev/helonium.dev/releases/download/v2.0.0/install.sh | sh -s -- --modify-path
```

```bash
# macOS & Linux ARM64 (zero-LLVM Cargo build from source):
git clone https://github.com/Codernic-dev/helonium.dev && cd helonium.dev && ./scripts/install.sh --from-source --modify-path
```

```powershell
# Windows (PowerShell build from source):
git clone https://github.com/Codernic-dev/helonium.dev; cd helonium.dev; .\scripts\package-release.ps1
```

---

## Core Guarantees (v2.0.0)

- **Hard Compiler Oracles (`O001`–`O708`, configurable in `helo.toml`)**: Enforces `<= 200` lines/file (`1..=400` configurable) and `<= 40` lines/fn (`1..=90` configurable), zero suppressions (`O101`), zero stubs (`O201`–`O203`), static 11-bit capabilities (`O502`), unprintable `Secret<str>` (`O503`), recursive `#[budget]` governance (`O601`–`O602`), and Helonium UI rules (`O701`–`O708`).
- **Deterministic RAII & IR Optimizer**: Zero-LLVM native ARM64, x86_64, WASM32, Metal 3, CUDA PTX, WGSL, and SPIR-V codegen (`345,271 lines/s` in `helo bench loc`; `4,643 bytes` release binary on `examples/showcase.hl`).
- **Hexagonal IoC, Contracts & SMT**: First-class `port`, `service`, `inject`, `mock`, `requires`/`ensures`, `O403` interval & `QF_UFLIA` collection SMT proofs, `Send` `DynPort` boxing, and isolated `helo test --mutate`.
- **Fullstack & AI Runtime**: Built-in TLS/HTTP/1.1/SSE/WebSocket (`epoll` reactor), PostgreSQL pools & RLS transactions, `AES-256-GCM` & `Argon2id`, `zip::`/`doc::` PDF/DOCX, Apple AMX & Metal 3 ternary kernels (`12.13x` vs scalar reference on `256x1024`), and BLAKE3 execution traces.
- **Compliance Attestations**: `helo oracle --compliance=eu-ai-act,iso42001,nist --json` with BLAKE3 compliance seals.

---

## Language Preview

```hl
pub port LedgerPort {
    fn record_entry(&mut self, account_id: i64, amount_cents: i64) -> Result<i64, str>
        requires account_id > 0 && amount_cents > 0
        ensures result >= 0;
}

pub service TransferService {
    inject ledger: &mut LedgerPort,
}

#[capabilities(pure)]
pub fn bounded_fee(amount_cents: i64) -> i64
    requires amount_cents >= 0 && amount_cents <= 1_000_000
    ensures result >= 0 && result <= 50_000
{
    amount_cents / 20
}
```

---

## Open Core Licensing Model

Helonium follows an **Open Core** distribution model:

| Component | Availability | License |
| :--- | :--- | :--- |
| Compiler, stdlib, migrator, packages, editors & docs (`Codernic-dev/helonium.dev`) | Public (Open Source) | [Apache-2.0](LICENSE) |
| Managed enterprise infrastructure, SLAs/LTS & custom accelerators | Commercial | [Commercial License](COMMERCIAL.md) |

The **Helonium** name, `helonium.dev` domain, and official logos remain protected trademarks. See [TRADEMARK.md](TRADEMARK.md) for usage guidelines.

---

## Repository Layout & Direct Audit Links

| Directory | Contents | Direct Link |
| :--- | :--- | :--- |
| **`src/`** | Lexer, parser, sema, NLL borrow checker, oracles, IR optimizer, native/WASM/GPU backends, runtime | [`src/`](https://github.com/Codernic-dev/helonium.dev/tree/main/src) (`src/borrow/`, `src/oracle/`, `src/ir/opt/`, `src/rt/`) |
| **`tests/`** | Negative ownership/capability/security tests, SMT proofs, `.hplug` sandbox, UI checks | [`tests/`](https://github.com/Codernic-dev/helonium.dev/tree/main/tests) ([Security & Proofs Matrix](https://helonium.dev/wiki/guide/security-and-proofs-matrix)) |
| **`benchmarks/`** | Fair comparative AOT benchmarks (Helonium vs Rust `-O3` / C / Go) & AI-agent evaluation suite | [`benchmarks/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks) ([Benchmarks](https://helonium.dev/wiki/guide/benchmarks) · [AI Eval](https://helonium.dev/wiki/guide/ai-agent-benchmark)) |
| **`tools/helo-migrate/`** | Companion Rust/Go/TS-to-Helonium migration engine | [`tools/helo-migrate/`](https://github.com/Codernic-dev/helonium.dev/tree/main/tools/helo-migrate) |
| **`selfhost/`** | Self-hosted Helonium compiler & E2E bootstrap | [`selfhost/`](https://github.com/Codernic-dev/helonium.dev/tree/main/selfhost) |
| **`packages/`** | Official Helonium packages (`helo-math`, `helo-kernels`, `helo-patterns`, `helo-physics`, `helo-compute`, `helo-agent`, `helo-ui`) | [`packages/`](https://github.com/Codernic-dev/helonium.dev/tree/main/packages) |
| **`editors/`** | Tree-sitter C11 grammar, TextMate, VS Code LSP, Zed, Neovim, AI skills | [`editors/`](https://github.com/Codernic-dev/helonium.dev/tree/main/editors) |
| **`examples/`** | End-to-end sample programs (`showcase.hl`, `fullstack_demo.hl`, etc.) | [`examples/`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples) |
| **`docs/` & `site/`** | Full VitePress Wiki source, `llms.txt`, and `helonium.dev` site | [`docs/`](https://github.com/Codernic-dev/helonium.dev/tree/main/docs) / [`site/`](https://github.com/Codernic-dev/helonium.dev/tree/main/site) |
| **`scripts/`** | Cross-platform install & release packaging scripts | [`scripts/`](https://github.com/Codernic-dev/helonium.dev/tree/main/scripts) |
