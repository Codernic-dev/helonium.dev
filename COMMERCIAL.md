# Open Core & Commercial Licensing (`COMMERCIAL.md`)

Helonium is built on a transparent **Open Core** model: **everything in this public repository (`Codernic-dev/helonium.dev`) is 100% open source under Apache License 2.0**, auditable, and buildable from source.

## 1. Open Source Scope (Perpetual Apache License 2.0 — Core Guarantee)

Everything present in [`Codernic-dev/helonium.dev`](https://github.com/Codernic-dev/helonium.dev) is licensed permanently under [Apache License 2.0](LICENSE) with **zero proprietary runtime lock-in**:

- **Tier-1 Core Toolchain (`Cargo.toml`, `src/`, `selfhost/`)**: Lexer, parser, ownership/NLL borrow checker, static 11-bit capabilities, Design-by-Contract (`requires` / `ensures`), typed holes (`??`), structural/architectural oracles (`O001`–`O708`), native Tier-1 targets (`x86_64`, `ARM64`, `WASM32`), W^X JIT, CLI (`helo`), LSP (`helo lsp`), formatter (`helo fmt`), test/mutation runner (`helo test`), MCP agent gateway (`helo mcp`), benchmarks (`helo bench`), and SDK generator (`helo sdk`).
- **Closed-Source `.hplug` / Native SDK Output**: Users keep 100% commercial ownership of native libraries (`.so`/`.dylib`/`.dll`) and `.hplug` capsules compiled with Apache-2.0 `helo sdk` / `helo build`—no royalties or commercial license required to ship closed-source user binaries.
- **Companion Migration & Grammar Assets (`tools/helo-migrate/`, `editors/`)**: Rust/Go/TS-to-Helonium analyzer, Tree-sitter C11, GBNF (`helonium.gbnf`), Lark (`helonium.lark`), TextMate, VS Code, Zed, and Neovim integrations.
- **Tier-2 Modular Packages & Optional Backends (`packages/helo-*`, GPU IR, Helonium UI)**: `helo-math`, `helo-kernels`, `helo-patterns`, `helo-physics`, `helo-compute`, `helo-agent`, `helo-ui`, and optional GPU/UI backends (`rt-fs`, `rt-db`, `rt-http`, `rt-ai`, `rt-ockham`, `rt-plugin`).
- **Website, Technical Wiki & Verification Scripts (`site/`, `docs/`, `scripts/`)**.

## 2. Commercial / Enterprise Offerings (Separate Services & Add-Ons)

Commercial agreements cover external enterprise infrastructure, support, and private add-ons that sit **outside** the Apache-2.0 open-source repository:

- **Dedicated Support & SLAs**: Long-Term Support (LTS) branches, priority bug fixes, private security advisories, and onboarding engineering.
- **Managed Enterprise Infrastructure**: Private package/component registry hosting, centralized fleet audit dashboards, organization-wide attestation/signing PKI, and air-gapped appliance images.
- **Custom Enterprise Integrations & Accelerators**: Bespoke proprietary runtime sandboxes, custom hardware backend tuning, or OEM licensing.

## 3. Licensing Inquiries

To request Enterprise support, LTS, or OEM agreements, contact `enterprise@helonium.dev`.
