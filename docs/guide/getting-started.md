# Getting Started

This guide covers using the Helonium (`helo`) toolchain: running scripts via W^X JIT, scaffolding a Clean Architecture project, running Pirsig/Argon Oracles (`--json` supported), executing the 3-tier test pyramid, inspecting ASTs / typed holes `??`, and emitting native standalone release binaries.

## 1. Toolchain Overview

Helonium ships as a self-contained Rust `std` binary (`helo`) with zero external runtime, crate, or LLVM dependencies:

```bash
# Build/run from source repository
cargo run --bin helo -- --help

# Or if installed on PATH
helo --version
```

## 2. Single-File JIT Execution

For rapid iteration, testing, and AI-assisted synthesis, Helonium compiles and executes source files in sub-millisecond time through a W^X-protected JIT engine:

Create `calc.hl`:

```hl
/// Pure modular factorial helper
#[capabilities(pure)]
fn sum_up_to(n: i64) -> i64
    requires n >= 0
    ensures result >= 0
{
    let mut acc = 0;
    let mut i = 1;
    while i <= n {
        acc += i;
        i += 1;
    }
    acc
}

#[capabilities(stdio)]
fn main() -> i64 {
    let total = sum_up_to(10);
    log::info("Computed sum");
    total
}
```

Execute immediately with `helo run`:

```bash
helo run calc.hl
```

## 3. Scaffolding a Clean Architecture Project

Initialize a clean hexagonal project with `helo init`:

```bash
helo init my-service --app
cd my-service
```

### Architectural Layering

Helonium maps directories to structural compiler enforcement:
- `src/domain/`: Pure business logic and value objects (`#[capabilities(pure)]`). Direct I/O is blocked (`O304`).
- `src/ports/`: Native `port` interfaces with `requires` / `ensures` contracts.
- `src/adapters/`: Concrete implementations (`impl Port for Adapter`) interacting with SQL `Db`, HTTP, files, or `sys::*` linear memory (`O504`).
- `mocks/*.mock.hl`: Deterministic test doubles (`mock Name for Port`), banned in production builds (`O302`/`O303`).
- `src/main.hl`: Composition root wiring dependencies with `inject`.

## 4. Compiler Checks, Oracles & JSON Diagnostics

Run typechecking, NLL borrow checking, static interval proofs (`O403`), and Pirsig/Argon Oracles (`O001`–`O601`):

```bash
# Human-readable audit
helo check src/
helo oracle src/

# Deterministic machine-readable JSON (for CI & RLVR loops)
helo check src/ --json
helo oracle src/ --json
helo oracle src/ --compliance=eu-ai-act,iso42001,nist --json
helo fix src/ --dry-run
```

If an expression is incomplete during development, insert a typed hole `??` and run `helo check --json` (or open in your LSP-enabled editor) to inspect expected types and in-scope bindings (`E0901`).

## 5. Three-Tier Hermetic Test Pyramid (`helo test`)

```bash
# 1. Hermetic unit tests (O307: zero real fs/net/db/ai/ffi)
helo test --unit --json

# 2. Adapter integration tests
helo test --integ

# 3. Real production end-to-end tests (O308: zero mocks permitted)
helo test --e2e

# 4. Run all tiers, contract fuzzing, or isolated AST mutation testing
helo test --all
helo test --fuzz
helo test --mutate --min-score 0.80 --json
```

## 6. Release AOT Compilation & Execution Receipts

Generate standalone native binaries (`<35 KB` zero-runtime Mach-O / ELF / PE with DWARF v4 debug info) or deterministic execution receipts:

```bash
# Release native executable
helo build src/main.hl --release -o bin/my-service

# Subprocess cross-target or signed plugin capsule
helo build plugins/tool.hl --plugin -o dist/tool.hplug

# Execute with BLAKE3 cryptographic receipt
helo run src/main.hl --receipt receipt.json
```

## 7. IDE & AI Editor Recognition

Install syntax highlighting, Tree-sitter grammar, and live `helo lsp` diagnostics across your tools from [Syntax Highlighting & IDE/AI Tooling](/tooling/syntax-highlighting).
