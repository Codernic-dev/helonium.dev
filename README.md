# Helonium (`helonium.dev`)

[![Website](https://img.shields.io/badge/Website-helonium.dev-0ea5e9.svg)](https://helonium.dev)
[![License](https://img.shields.io/badge/License-Apache--2.0%20%2B%20Open%20Core-blue.svg)](LICENSE)
[![Trademark](https://img.shields.io/badge/Trademark-Protected-slate.svg)](TRADEMARK.md)

**Helonium** (`.hl`) is a statically typed, zero-dependency systems programming language built for **verifiable software** and **AI-assisted engineering**.

This repository hosts the official public website ([helonium.dev](https://helonium.dev)), language specification, public documentation, and Open Core governance policies.

---

## Core Guarantees

- **Correct by Construction**: Linear ownership and static borrow checking paired with native Design-by-Contract (`requires` / `ensures`).
- **Hexagonal Architecture as Language Primitives**: First-class `port`, `service`, `inject`, and `mock` declarations keep business logic decoupled from external I/O.
- **AI-Native Compiler Loop**: Deterministic `--json` diagnostics and typed holes (`??`) expose expected types and in-scope bindings for both humans and coding agents.
- **Zero-Dependency Native & WebAssembly Targets**: Fast compilation to standalone native executables and WebAssembly modules with zero external runtime dependencies.
- **Contract-Driven UI Backbone**: Declarative UI modules compiled with static design-token, accessibility, and layer-boundary verification.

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
├── site/                  # Static website deployed to https://helonium.dev
├── docs/                  # Sanitized public language guide & agent spec (llms.txt)
├── LICENSE                # Apache License 2.0
├── COMMERCIAL.md          # Open Core & Enterprise Edition licensing boundary
├── TRADEMARK.md           # Trademark policy for Helonium & helonium.dev
├── CONTRIBUTING.md        # Contribution guidelines & CLA terms
└── SECURITY.md            # Responsible vulnerability disclosure policy
```
