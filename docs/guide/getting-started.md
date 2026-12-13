# Getting Started (5-Minute Tour)

Start with a single file, then add structure, compiler checks, tests, and native release builds step by step.

## 1. Verify Your Installation

```bash
helo --version
# Expected: Helonium (helo) v2.1.0 (rev.<N> · <sha>)
```

## 2. Step 1 — Run Your First File (`helo run`)

Create `calc.hl`:

```hl
/// Pure summation helper (0 side effects)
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

Execute immediately with the built-in JIT:

```bash
helo run calc.hl
```

Two concepts show up immediately:
- **Explicit capabilities**: `sum_up_to` is marked `#[capabilities(pure)]`, so the compiler guarantees it cannot read files, access sockets, or allocate system resources. `main` declares `stdio` to log output.
- **Inline contracts**: `requires n >= 0` and `ensures result >= 0` sit directly between the return type and `{`.

## 3. Step 2 — Check Rules & Clean Structure (`helo check`, `helo oracle`)

Once your project grows beyond a single file, scaffold a structured Clean Architecture workspace:

```bash
helo init my-service --app
cd my-service
```

Helonium maps folders to clear architectural rules:
- `src/domain/`: Pure business logic (`#[capabilities(pure)]`). Direct I/O is blocked (`O304`).
- `src/ports/`: Abstract `port` interfaces with `requires` / `ensures` contracts.
- `src/adapters/`: Concrete implementations talking to SQL databases, HTTP, files, or sockets (`O504`).
- `mocks/*.mock.hl`: Deterministic test doubles (`mock Name for Port`), excluded from production builds (`O302`/`O303`).
- `src/main.hl`: Composition root wiring dependencies with `inject`.

Run compiler validation anytime:

```bash
# Typecheck + borrow check + static checks
helo check src/

# Architectural & security audit
helo oracle src/

# Machine-readable JSON output for editors and automation
helo check src/ --json
helo oracle src/ --json
```

Tip: Need a placeholder while drafting a function? Write `??` instead of a dummy return. `helo check --json` reports `E0901` with the expected type and variables in scope.

## 4. Step 3 — Run Tests (`helo test`)

Helonium separates fast isolated tests from adapter and full end-to-end runs:

```bash
# 1. Fast unit tests (real I/O blocked)
helo test --unit --json

# 2. Adapter integration tests
helo test --integ

# 3. End-to-end tests (mocks blocked)
helo test --e2e

# 4. Run all tests, contract fuzzing, or mutation score checks
helo test --all
helo test --fuzz
helo test --mutate --min-score 0.80 --json
```

## 5. Step 4 — Compile a Standalone Native Binary (`helo build`)

Compile ahead-of-time to a tiny native binary (or signed `.hplug` plugin):

```bash
# Standalone native executable
helo build src/main.hl --release -o bin/my-service

# Signed plugin capsule
helo build plugins/tool.hl --plugin -o dist/tool.hplug

# Optional signed execution receipt
helo run src/main.hl --receipt receipt.json
```

Next: Learn [Language Syntax](/guide/language-syntax) or jump to [Helonium UI](/tooling/helonium-ui).

## 7. IDE & AI Editor Recognition

Install syntax highlighting, Tree-sitter grammar, and live `helo lsp` diagnostics across your tools from [Syntax Highlighting & IDE/AI Tooling](/tooling/syntax-highlighting).
