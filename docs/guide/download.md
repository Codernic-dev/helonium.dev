# Download & Install Helonium v2.0 (Linux / macOS / Windows)

Helonium distributes **self-contained, zero-dependency release bundles** for **macOS** (Apple Silicon & Intel), **Linux** (x86_64 & ARM64), and **Windows** (PC x86_64 & ARM64). Each bundle contains native `helo` + `helo-host` binaries alongside every IDE, Tree-sitter, and AI-agent integration.

---

## 1. One-Command Install

### macOS & Linux

```bash
curl -fsSL https://github.com/Codernic-dev/helonium.dev/releases/latest/download/install.sh | sh
```

*(When deployed on `https://helonium.dev` / GitHub Pages, `/install.sh` is also served directly from the site root: `curl -fsSL https://helonium.dev/install.sh | sh`.)*

To automatically append `~/.helonium/bin` to your shell `PATH`:

```bash
curl -fsSL https://github.com/Codernic-dev/helonium.dev/releases/latest/download/install.sh | sh -s -- --modify-path
```

### Windows (PowerShell)

```powershell
irm https://github.com/Codernic-dev/helonium.dev/releases/latest/download/install.ps1 | iex
```

The PowerShell installer verifies the SHA-256 digest, installs binaries into `%USERPROFILE%\.helonium\bin`, updates your User `PATH`, and configures VS Code / Cursor / Antigravity / Claude Code automatically.

---

## 2. Installing from a Private Repository (`GITHUB_TOKEN`)

While your repository is private, pass a `GITHUB_TOKEN` (or `GH_TOKEN`) with `repo` / `contents:read` scope so the installer fetches release assets via the GitHub Releases API:

::: code-group
```bash [macOS / Linux]
export GITHUB_TOKEN="ghp_..."
curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" \
  https://api.github.com/repos/Codernic-dev/helonium.dev/releases/latest | head -n 5
# Or run directly from a cloned repo / downloaded install.sh:
GITHUB_TOKEN="ghp_..." ./scripts/install.sh --modify-path
```

```powershell [Windows (PowerShell)]
$env:GITHUB_TOKEN = "ghp_..."
.\scripts\install.ps1
```
:::

---

## 3. Offline & Source Installation

### Install from a Local Bundle (Air-Gapped / CI)

::: code-group
```bash [macOS / Linux]
./scripts/install.sh --from-local dist/helonium-2.0.0-aarch64-apple-darwin.tar.gz --modify-path
```

```powershell [Windows (PowerShell)]
.\scripts\install.ps1 -FromLocal .\dist\helonium-2.0.0-x86_64-pc-windows-msvc.zip
```
:::

Pass `--no-editors` (`-NoEditors` on Windows) if you only want the compiler binaries without IDE/AI integrations.

### Build & Package Locally from Source

::: code-group
```bash [macOS / Linux]
# Install directly from a cloned repo
./scripts/install.sh --from-source --modify-path

# Or build a redistributable .tar.gz + SHA256SUMS.txt in dist/
./scripts/package-release.sh --version 2.0.0
```

```powershell [Windows (PowerShell)]
# Build a redistributable .zip + SHA256SUMS.txt in dist\
.\scripts\package-release.ps1 -Version 2.0.0
```
:::

---

## 4. What Is Inside Each Release Archive?

| Bundle Path | Contents |
| :--- | :--- |
| `bin/helo`, `bin/helo-host`, `bin/helo-migrate` | Sovereign native compiler (symbol-stripped), W^X JIT, Oracle auditor, Helonium UI, 3-tier/mutation test runner, LSP & Rust-to-Helonium migrator |
| `packages/helo-*` | Seven official std packages (`helo-math`, `helo-kernels`, `helo-patterns`, `helo-physics`, `helo-compute`, `helo-agent`, `helo-ui`) |
| `editors/vscode/` | Extension `2.0.0` (TextMate grammar + zero-dep `helo lsp` stdio client + snippets + commands) |
| `editors/antigravity-plugin/` | Global Antigravity plugin (`plugin.json`, `SKILL.md`, always-on `rules/AGENTS.md`) |
| `editors/claude-code/` | Global Claude Code skill (`skills/helonium/SKILL.md`) |
| `editors/tree-sitter/` | Complete `grammar.js`, compiled C11 `src/parser.c`, Rust/C bindings & `.scm` queries |
| `editors/zed/`, `editors/neovim/` | Native Zed extension manifest & Neovim Lua configuration |
| `docs/llms.txt` | Token-efficient Helonium v2.0 AI specification |
| `LICENSE` | Apache-2.0 Open-Core License |

Every GitHub Release (`v*` tag via `.github/workflows/release.yml`) builds and attaches all 5 platform targets (`aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`) plus `SHA256SUMS.txt`.

## 5. Open-Core & Closed Binary SDK Distribution

Helonium's compiler, standard library, official packages, and editor integrations are distributed under **Apache-2.0**. When shipping proprietary Helonium libraries or SaaS engines without disclosing `.hl` source code, compile native shared libraries (`helo build --emit cdylib`) alongside generated polyglot ABI headers (`helo sdk bindings`), or package signed native `.hplug` v3 capsules (`helo build --plugin --sign-key <seed>`). Release compiler builds enable `strip = "symbols"` in `Cargo.toml`.
