# AI-Native Architecture: DNA & RLVR Integration

Helonium v2.0 is designed from the ground up as a first-class compilation target for autonomous code synthesis, **DNA (BitNet b1.58 neuromorphic architecture)**, non-autoregressive structural synthesis, and high-throughput **RLVR (`CompileGate`)** reinforcement loops.

## 1. Lock-Free In-Memory Batch Verification (`src/lib.rs`)

Spawning a CLI subprocess for every RLVR candidate `.hl` sample introduces milliseconds of OS fork/exec overhead. Helonium exposes a pure in-memory, thread-safe Rust API in `src/lib.rs` and `src/verify/`:

- `verify_source_in_memory(source: &str, opts: &VerifyOptions) -> VerifyReport`
- `verify_files_in_memory(files: &[(&str, &str)], opts: &VerifyOptions) -> VerifyReport`
- `verify_batch_parallel(sources: &[&str], opts: &VerifyOptions, threads: usize) -> Vec<VerifyReport>`

Each verification runs lexing, parsing, generic monomorphization, Sema, NLL borrow checking, Pirsig/Argon Oracles, and optionally IR lowering + hermetic in-memory JIT unit test execution (`run_unit_tests: true`) with zero disk I/O and no global `Mutex` blocking the hot path.

## 2. Deterministic Machine-Readable Diagnostics (`--json`)

Every verifier pass (`helo check --json`, `helo oracle --json`, `helo test --unit --json`) emits structured JSON containing:

- Error/oracle `code` (e.g., `E0382`, `E0901`, `O001`, `O403`, `O503`)
- `severity` and exact `span` (byte offset + 1-based `line` / `col`)
- Structured `expected_type` / `found_type` pairs and `suggested_fix` metadata
- In-scope `holes` report whenever `??` typed holes are present

## 3. Canonical AST JSON Round-Trip (`helo ast --json`)

Rather than generating fragile character-by-character tokens, structural synthesis engines can emit or inspect canonical AST JSON aligned with `helo fmt`:

```bash
# Export source AST as canonical deterministic JSON
helo ast src/main.hl --json > ast.json

# Import AST JSON and render formatted Helonium source
helo ast ast.json --from-json
```

In Rust library callers, `export_source_ast_json` and `import_ast_json` enable direct non-autoregressive AST construction and lossless round-tripping.

## 4. Typed Holes (`??`) for Guided Synthesis

Writing `??` anywhere in expression position allows partial programs to typecheck up to the hole and return exact compiler guidance (`E0901`) in both `VerifyReport::holes_json` and `helo lsp`:

```hl
#[capabilities(pure)]
pub fn apply_discount(price_cents: i32, pct: i32) -> i32 {
    let scaled: i32 = price_cents * (100 - pct);
    ??
}
```

Sema records `expected_type: "i32"` together with all `in_scope` bindings (`price_cents: i32`, `pct: i32`, `scaled: i32`) so synthesis models or IDE users can complete the expression deterministically.

## 5. Static Interval & Collection SMT Proofs (`O403`)

Sema performs interval arithmetic over `requires` preconditions and control-flow branch refinements, proving array/slice index and arithmetic ranges statically at compile time without sacrificing runtime safety. `smt_collections` extends verification with `QF_UFLIA` SMT-LIB export and proving over `.len()`, `.is_empty()`, `.contains()`, and `.contains_key()`.

## 6. Runtime RLVR Scoring, TAR Replay & `#[budget]` Governance

- **Native RLVR Scorer (`ai::rlvr_score`)**: Evaluates candidate `.hl` source in memory and returns `Json` `{ compiles, oracle_clean, error_count, warning_count, score }`.
- **Trace Audit & Replay (`ai::tar_*`)**: `ai::tar_start_record(path)`, `ai::tar_start_replay(path)`, `ai::tar_record(kind, input, output)`, `ai::tar_replay(kind, input)`, and `ai::tar_hash()` maintain a BLAKE3-chained execution trace (`HELO_TAR_RECORD` / `HELO_TAR_REPLAY`).
- **Budget Enforcement (`#[budget]` & `ai::budget_*`)**: Recursive agentic/spawn functions must carry `#[budget(tokens = ..., fuel = ..., max_depth = ...)]` (`O601`/`O602`), backed at runtime by `ai::budget_enter(tokens, fuel, max_depth)`, `ai::budget_consume(tokens, fuel)`, and `ai::budget_remaining()`.
- **Deming Quantization, KV Prefix & GRPO**: `deming::quant_q4_pack`/`dot`, `quant_q6_pack`/`dequant`, `kv_prefix_{new,put,get,stats}`, `grpo_advantages`, `pppo_prefix_weights`, and `grpo_step`.
- **Isolated Mutation & Compliance**: `helo test --mutate --min-score 0.80 --json` scores unit test effectiveness in isolated child workers, and `helo oracle --compliance=eu-ai-act,iso42001,nist --json` emits BLAKE3-sealed compliance attestations.
