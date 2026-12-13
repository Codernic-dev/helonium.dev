# Syntax Highlighting, Tree-sitter, LSP & AI Agent Recognition

Helonium v2.0 ships complete language recognition across **IDEs**, **Tree-sitter parsers**, **GitHub**, and **autonomous coding agents** so every tool recognizes `.hl` natively from scratch.

## 1. Components Included

| Tooling Layer | Location | Capabilities |
| :--- | :--- | :--- |
| **Tree-sitter Grammar + C Parser** | [`editors/tree-sitter/`](https://github.com/Codernic-dev/helonium.dev) | `grammar.js`, compiled C11 `src/parser.c`, Rust/C bindings, `highlights/locals/folds/indents/tags.scm`, corpus tests |
| **TextMate v2.0 Grammar** | `editors/textmate/helonium.tmLanguage.json` | Compact types (`i8`..`f32`), `MmapRegion`/`ShmRegion`/`SseSink`/`VNode`, `#[budget]`/`#[component]`, `??` holes, 30 stdlib modules, Shiki support |
| **VS Code / Cursor / Antigravity Extension** | `editors/vscode/` | Zero-dependency Node stdio client for `helo lsp` (diagnostics, hover, definitions, completions, formatting), snippets, commands |
| **Antigravity Plugin** | `editors/antigravity-plugin/` | `plugin.json`, `skills/helonium/SKILL.md`, always-on `rules/AGENTS.md`, `install.sh` |
| **Claude Code Skill & Repo Instructions** | `AGENTS.md`, `CLAUDE.md`, `editors/claude-code/` | Repo instructions + global Claude Code skill installer |
| **Zed & Neovim** | `editors/zed/`, `editors/neovim/helonium.lua` | Tree-sitter registration, filetype `.hl`, `helo lsp` integration |
| **GitHub Linguist** | `.gitattributes` | `*.hl linguist-language=Helonium` |
| **AI Specification** | [`/llms.txt`](/llms.txt) | Token-efficient Helonium v2.0 spec for AI context ingestion |

## 2. Tree-sitter Grammar & Queries (`editors/tree-sitter/`)

The Tree-sitter grammar generates a standalone C11 parser (`src/parser.c` + `src/tree_sitter/parser.h`) covering full Helonium v2.0 syntax (`port`, `service`, `inject`, `mock`, `requires`/`ensures`, `#[capabilities(...)]`, user generics, turbofish, `??` typed holes, slices `&mut [T]`, contextual keywords).

```bash
cd editors/tree-sitter
npx tree-sitter-cli generate
npx tree-sitter-cli test
cc -std=c11 -c -I src src/parser.c -o /tmp/ts_helo.o
```

Queries in `editors/tree-sitter/queries/`:
- `highlights.scm` (also mirrored at `editors/tree-sitter/highlights.scm`)
- `locals.scm`, `folds.scm`, `indents.scm`, `tags.scm`

```scm
; Example from editors/tree-sitter/queries/highlights.scm
(doc_comment) @comment.documentation
(attribute_item) @attribute
(primitive_type) @type.builtin
(typed_hole) @constant.builtin
(function_item name: (identifier) @function)
(contract_clause) @keyword.contract
```

## 3. Native LSP Server (`helo lsp`) & VS Code Extension v2.0

The built-in zero-dependency Language Server (`helo lsp`) runs in-memory typechecking, borrow checking, and static oracle checks on every open/edit/save:
- **Live Oracles & Errors**: Surfaces `E0382`, `O503`, `O403`, `O502`, and `E0901` (`??` typed-hole expected type + in-scope candidates) directly in your editor.
- **Navigation & Hover**: Jump to `fn`, `pub fn`, `struct`, `enum`, `port`, `service`, `mock`, and inspect hover docs on v2.0 types (`MmapRegion`, `ShmRegion`, `i8`, `simd`).
- **Formatting & Completions**: AST-backed formatting (`helo fmt`) and v2.0 completions.

Install the IDE extension for VS Code, Cursor, or Antigravity IDE:

```bash
./editors/vscode/install.sh
```

## 4. Installing Antigravity & Claude Code Skills Globally

```bash
# Recognize Helonium in Antigravity from scratch across any workspace
./editors/antigravity-plugin/install.sh

# Recognize Helonium in Claude Code globally
./editors/claude-code/install.sh
```
