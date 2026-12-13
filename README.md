# Helonium (`helonium.dev`) — v2.0.0

[![Website](https://img.shields.io/badge/Website-helonium.dev-06B6D4.svg)](https://helonium.dev)
[![License](https://img.shields.io/badge/License-Apache--2.0%20%2B%20Open%20Core-blue.svg)](LICENSE)
[![Trademark](https://img.shields.io/badge/Trademark-Protected-slate.svg)](TRADEMARK.md)

**Helonium** (`.hl`) is a statically typed, zero-LLVM systems and AI-native programming language built for **verifiable software** and **autonomous coding agents**.

This public repository hosts the official website ([helonium.dev](https://helonium.dev)), full VitePress Wiki & AI specification ([`llms.txt`](docs/public/llms.txt)), release installers (`scripts/install.sh` / `scripts/install.ps1`), seven official `packages/helo-*` libraries, IDE/Tree-sitter/LSP integrations (`editors/`), and Open-Core governance policies.

---

## Install Helonium v2.0.0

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

- **Hard Compiler Oracles (`O001`–`O708`)**: Enforces `<= 200` lines/file, `<= 40` lines/fn, zero suppressions (`O101`), zero stubs (`O201`–`O203`), static 11-bit capabilities (`O502`), unprintable `Secret<str>` (`O503`), recursive `#[budget]` governance (`O601`–`O602`), and Helonium UI rules (`O701`–`O708`).
- **Deterministic RAII & IR Optimizer**: Zero-LLVM native ARM64, x86_64, WASM32, Metal 3, CUDA PTX, WGSL, and SPIR-V codegen with `mem2reg`, `devirt`, `licm`, `const_cse`, `bce`, `unroll`, and linear-scan regalloc.
- **Hexagonal IoC, Contracts & SMT**: First-class `port`, `service`, `inject`, `mock`, `requires`/`ensures`, `O403` interval & `QF_UFLIA` collection SMT proofs, `Send` `DynPort` boxing, and isolated `helo test --mutate`.
- **Fullstack & AI Runtime**: Built-in TLS/HTTP/1.1/SSE/WebSocket (`epoll` reactor), PostgreSQL pools & RLS transactions, `AES-256-GCM` & `Argon2id`, `zip::`/`doc::` PDF/DOCX, Apple AMX & Metal 3 ternary kernels, and BLAKE3 execution traces.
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
| Language specification, public docs & website (`helonium.dev`) | Public | [Apache-2.0](LICENSE) |
| Core language toolchain & public contracts | Open Core | [Apache-2.0](LICENSE) |
| Advanced compliance analyzers, sandboxed extensions & enterprise support | Commercial | [Commercial License](COMMERCIAL.md) |

The **Helonium** name, `helonium.dev` domain, and official logos remain protected trademarks. See [TRADEMARK.md](TRADEMARK.md) for usage guidelines.

---

## Repository Layout

```text
├── site/                  # Static website & Helonium UI showcase (helonium.dev)
├── docs/                  # Full VitePress Wiki source & AI spec (llms.txt)
├── packages/              # Official Helonium packages (math, kernels, patterns, physics, compute, agent, ui)
├── editors/               # Tree-sitter C11 grammar, TextMate, VS Code LSP, Zed, Neovim, AI skills
├── scripts/               # Cross-platform install.sh & install.ps1
├── LICENSE                # Apache License 2.0
├── COMMERCIAL.md          # Open Core & Enterprise Edition licensing boundary
├── TRADEMARK.md           # Trademark policy for Helonium & helonium.dev
├── CONTRIBUTING.md        # Contribution guidelines & CLA terms
└── SECURITY.md            # Responsible vulnerability disclosure policy
```
