# Download & Install Helonium v2.3

Helonium **v2.3.1** (`Rev. 2026-12-20`) distributes **zero-dependency, stripped compiler bundles** containing `helo`, `helo-host`, `helo-migrate`, all 7 official packages, and editor integrations (Tree-sitter, VS Code, Zed, Neovim, AI skills).

> **Prebuilt Multi-OS Availability (`v2.3.1`)**
> Prebuilt archives + unified `SHA256SUMS.txt` are published on [GitHub Releases v2.3.1](https://github.com/Codernic-dev/helonium.dev/releases/tag/v2.3.1) (`v2.0.0` / `v2.1.0` / `v2.2.1` preserved for history) for all 5 targets:
> - **Linux**: `x86_64-unknown-linux-gnu` & `aarch64-unknown-linux-gnu`
> - **macOS**: `aarch64-apple-darwin` (Apple Silicon) & `x86_64-apple-darwin` (Intel)
> - **Windows**: `x86_64-pc-windows-msvc` (`.zip`)

---

## 1. Quick Install (Linux, macOS & Windows)

::: code-group
```bash [Linux & macOS (x86_64 / ARM64)]
curl -fsSL https://helonium.dev/install.sh | bash -s -- --modify-path
```

```powershell [Windows (PowerShell)]
irm https://helonium.dev/install.ps1 | iex
```
:::

Or pull directly from GitHub Releases:

```bash
curl -fsSL https://github.com/Codernic-dev/helonium.dev/releases/latest/download/install.sh | bash -s -- --modify-path
```

This auto-detects your OS/architecture (`x86_64` or `aarch64`), verifies the archive's SHA-256 checksum against `SHA256SUMS.txt`, extracts binaries into `~/.helonium/bin`, and installs editor integrations. Verify your installed version and embedded Git revision with `helo --version` or `helo version --json`.

Pass `--no-editors` if you only want the compiler CLI without IDE configs.

---

## 2. Build from Source (Optional — All Platforms)

Because the Helonium compiler is written in **100% pure Rust `std`** with zero external crates or LLVM, building from source requires only `git` and Rust (`cargo`).

::: code-group
```bash [macOS & Linux (all architectures)]
git clone https://github.com/Codernic-dev/helonium.dev
cd helonium.dev

# Install into ~/.helonium/bin and configure PATH
./scripts/install.sh --from-source --modify-path

# Or build a local release tarball + SHA256SUMS.txt in dist/
./scripts/package-release.sh --version 2.3.1
```

```powershell [Windows (PowerShell)]
git clone https://github.com/Codernic-dev/helonium.dev
cd helonium.dev

# Package helo.exe, helo-host.exe, and helo-migrate.exe into dist\
.\scripts\package-release.ps1 -Version 2.3.1
```
:::

### Install from a Local Bundle (Air-Gapped / CI)

::: code-group
```bash [macOS / Linux]
./scripts/install.sh --from-local dist/helonium-2.3.1-<target>.tar.gz --modify-path
```

```powershell [Windows (PowerShell)]
.\scripts\install.ps1 -FromLocal .\dist\helonium-2.3.1-x86_64-pc-windows-msvc.zip
```
:::

---

## 3. What Is Inside the Bundle?

| Bundle Path | Contents |
| :--- | :--- |
| `bin/helo`, `bin/helo-host`, `bin/helo-migrate` | Stripped compiler, JIT runner, architecture auditor (`oracle`), Helonium UI (`helo ui`), test runner, LSP, and Rust-to-Helonium AST migrator |
| `packages/helo-*` | Official std packages (`helo-math`, `helo-kernels`, `helo-patterns`, `helo-physics`, `helo-compute`, `helo-agent`, `helo-ui`) |
| `editors/vscode/` | VS Code / Cursor extension (TextMate syntax highlighting + `helo lsp` client + snippets) |
| `editors/antigravity-plugin/` | Global Antigravity plugin (`SKILL.md` + `AGENTS.md` rules) |
| `editors/claude-code/` | Global Claude Code skill |
| `editors/tree-sitter/` | Complete `grammar.js`, compiled C11 `src/parser.c`, bindings & highlight queries |
| `editors/zed/`, `editors/neovim/` | Native Zed & Neovim language configurations |
| `docs/llms.txt` | Concise Helonium v2.0 AI language reference |
| `LICENSE` | Apache-2.0 Open-Core License |

## 4. Open-Core Compiler vs. Closed-Source SDKs

Helonium's compiler, standard library, and editor integrations are open source under **Apache-2.0**. When distributing proprietary libraries or commercial plugins without shipping `.hl` source files, you can compile native shared libraries (`helo build --emit cdylib`) with generated bindings (`helo sdk bindings`) or signed `.hplug` plugin capsules (`helo build --plugin --sign-key <seed>`). See [Redistributable SDKs & Bindgen](/tooling/sdk-and-bindgen).
