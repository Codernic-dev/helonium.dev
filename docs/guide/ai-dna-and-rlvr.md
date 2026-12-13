# AI Agents, Typed Holes & RLVR Verification

Helonium provides structured JSON compiler feedback, typed holes (`??`), lossless AST exchange, and high-throughput in-memory verification so coding agents and reinforcement-learning loops can write, check, and repair code deterministically.

## 1. Everyday Agent Workflow: Typed Holes (`??`) + JSON Errors

When generating a function incrementally, AI agents can place `??` wherever an implementation is not finished yet instead of writing bogus stubs:

```hl
#[capabilities(pure)]
pub fn apply_discount(price_cents: i32, pct: i32) -> i32 {
    let scaled: i32 = price_cents * (100 - pct);
    ??
}
```

Running `helo check file.hl --json` (or opening the file via `helo lsp`) returns error code `E0901` with `expected_type: "i32"` and every binding in scope (`price_cents`, `pct`, `scaled`), plus exact spans (`line`, `col`, `byte_start`, `byte_end`) and `suggested_fix` metadata.

---

## 2. Canonical AST JSON Round-Trip (`helo ast --json`)

Tooling that operates on syntax trees instead of raw tokens can export or import Helonium ASTs cleanly:

```bash
# Export source AST as deterministic JSON
helo ast src/main.hl --json > ast.json

# Render formatted .hl source back from AST JSON
helo ast ast.json --from-json
```

In Rust host programs, `export_source_ast_json` and `import_ast_json` provide zero-shell-overhead round-tripping.

## 3. Fast In-Memory Batch Verification (`src/lib.rs`)

For reinforcement-learning or evaluation harnesses testing thousands of generated `.hl` snippets per second, spawning CLI processes adds OS fork overhead. Helonium exposes a lock-free Rust library API:

- `verify_source_in_memory(source: &str, opts: &VerifyOptions) -> VerifyReport`
- `verify_files_in_memory(files: &[(&str, &str)], opts: &VerifyOptions) -> VerifyReport`
- `verify_batch_parallel(sources: &[&str], opts: &VerifyOptions, threads: usize) -> Vec<VerifyReport>`

Each call runs parsing, monomorphization, typechecking, NLL borrow checking, static oracle rules (`O001`–`O708`), and optionally in-memory unit tests (`run_unit_tests: true`) without touching disk.

## 4. Bounds Proofs, Budgets, Replay & Mutation Scoring

- **Static Range & Collection Proofs (`O403`)**: `requires` preconditions and `if` checks let Sema verify slice bounds and collection properties statically.
- **Recursion & Cost Budgets (`#[budget]`)**: Recursive functions using `spawn` or `ai::*` must bound cost via `#[budget(tokens = ..., fuel = ..., max_depth = ...)]` (`O601`/`O602`), enforced at runtime by `ai::budget_enter`, `ai::budget_consume`, and `ai::budget_remaining`.
- **Native Verification Scoring & Replay**: `ai::rlvr_score` evaluates candidate `.hl` code directly in memory, while `ai::tar_start_record` / `ai::tar_start_replay` / `ai::tar_hash` provide BLAKE3-hashed execution trace recording for reproducible agent runs.
- **Test Strength & Compliance**: `helo test --mutate --min-score 0.80 --json` evaluates unit test coverage against code mutations, and `helo oracle --compliance=eu-ai-act,iso42001,nist --json` outputs signed audit metadata.
