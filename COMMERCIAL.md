# Open Core & Commercial Licensing (`COMMERCIAL.md`)

Helonium is built on a transparent **Open Core** model: **everything in this public repository (`Codernic-dev/helonium.dev`) is 100% open source under Apache License 2.0**, auditable, and buildable from source.

## 1. Open Source Scope (Apache License 2.0 — Included Here)

Everything present in [`Codernic-dev/helonium.dev`](https://github.com/Codernic-dev/helonium.dev) is licensed under [Apache License 2.0](LICENSE):

- **Full Compiler & Runtime (`Cargo.toml`, `src/`, `selfhost/`)**: Lexer, parser, ownership/NLL borrow checker, static capabilities, Design-by-Contract (`requires` / `ensures`), typed holes (`??`), structural/architectural oracles (`O001`–`O708`), native codegen (`x86_64`, `ARM64`, `WASM32`, GPU IR), W^X JIT, CLI (`helo`), LSP (`helo lsp`), formatter (`helo fmt`), test runner (`helo test`), benchmarks (`helo bench`), and SDK generator (`helo sdk`).
- **Companion Migration Tool (`tools/helo-migrate/`)**: Rust/Go/TS-to-Helonium analyzer, slicer, and FFI bridge generator.
- **Official Packages (`packages/helo-*`)**: `helo-math`, `helo-kernels`, `helo-patterns`, `helo-physics`, `helo-compute`, `helo-agent`, and `helo-ui`.
- **Editor & Language Integrations (`editors/`)**: Tree-sitter grammar & C11 parser, TextMate grammar, VS Code LSP extension, Zed, Neovim, and AI assistant definitions.
- **Website, Technical Wiki & Release Scripts (`site/`, `docs/`, `scripts/`)**.

## 2. Commercial / Enterprise Offerings (Separate Services & Add-Ons)

Commercial agreements cover external enterprise infrastructure, support, and private add-ons that sit **outside** the Apache-2.0 open-source repository:

- **Dedicated Support & SLAs**: Long-Term Support (LTS) branches, priority bug fixes, private security advisories, and onboarding engineering.
- **Managed Enterprise Infrastructure**: Private package/component registry hosting, centralized fleet audit dashboards, organization-wide attestation/signing PKI, and air-gapped appliance images.
- **Custom Enterprise Integrations & Accelerators**: Bespoke proprietary runtime sandboxes, custom hardware backend tuning, or OEM licensing.

## 3. Licensing Inquiries

To request Enterprise support, LTS, or OEM agreements, contact `enterprise@helonium.dev`.
