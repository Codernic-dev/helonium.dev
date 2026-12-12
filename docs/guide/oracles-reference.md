# Compiler Oracles Reference (v2.0)

Helonium embeds the **Pirsig & Argon Oracle Engine** directly into core compilation passes (`verify_source_in_memory`, `helo check`, `helo oracle`, and `helo lsp`). Oracles execute in sub-millisecond time, emit deterministic machine-readable `--json` diagnostics, and cannot be silenced by comments or annotations.

## Oracle Summary Matrix

| Oracle | Invariant Name | Compiler Phase | Enforced Policy |
| :--- | :--- | :--- | :--- |
| `O001` | Anti-Monolith File Bound | AST Parsing | Source file `<= 200` lines |
| `O002` | Function Length Bound | AST Parsing | Function body `<= 40` lines |
| `O003` | Complexity & Nesting Bound | AST Complexity Pass | Enforce max control-flow nesting depth & cyclomatic complexity |
| `O004` | Signature Complexity Bound | AST Signature Pass | Enforce max function parameter count (`<= max_params`) |
| `O101` | Anti-Cheat Guard | Lexing & Attributes | Ban `nolint`, `#[allow]`, `#[ignore]`, suppression pragmas |
| `O102` | Dead / Unreachable Code | Control-Flow Check | Reject unused/unreachable blocks |
| `O103` | Tautology Anti-Cheat | Semantic Visitor | Reject `assert_eq(x, x)`, constant-literal `assert_eq`, and `x == x` / `x != x` |
| `O201` | Anti-Stub Guard | Semantic Analysis | Ban `todo!()` and `unimplemented!()` |
| `O202` | Anti-Vaporware Invariant | Semantic Analysis | Ban dummy constant adapter returns ignoring params |
| `O203` | Empty Stub Guard | Semantic Analysis | Ban empty production function bodies and unreachable dead production code |
| `O301` | Mock Isolation | Semantic Analysis | Ban mocks in `src/domain/` & `src/adapters/` |
| `O302` / `O303` | Production Mock Ban | Loader / Builder | Exclude `*.mock.hl` from non-test production builds |
| `O304` | Port Decoupling | Semantic Analysis | Ban direct I/O in `src/domain/`; require `port` |
| `O305` | Direct Adapter Coupling | Semantic Analysis | Ban concrete adapter fields inside domain `service`s; require `::wire(...)` |
| `O306` | Mock Contract Binding | Semantic Analysis | `*.mock.hl` types must implement a `port` |
| `O307` | Hermetic Unit Test | Borrow & Caps Pass | Ban real I/O (`fs`, `net`, `db`, `ai`, `ffi`, `ui`, `sys`) in `*.unit.hl` |
| `O308` | E2E Anti-Mock Guard | Test Runner Phase | Ban mocks in `*.e2e.hl` tests |
| `O401` | Pure Function Mutation | Borrow Checker | Ban `&mut` or stateful effects in `#[pure]` / `#[capabilities(pure)]` |
| `O402` | Contract Verification | Contract Pass | Enforce & weave `requires` / `ensures` at port boundaries |
| `O403` | Static Interval & SMT Proofs | Sema Range & SMT | Statically verify/eliminate bounds & collection contracts (`QF_UFLIA`) |
| `O501` | Argon Hardcoded Secret | Semantic Analysis | Ban plaintext credential literals (`sk-`, `ghp_`, `AKIA`, etc.) |
| `O502` | Capability Bitmask Gate | Borrow & Caps Pass | Block calls to undeclared capabilities |
| `O503` | Secret Exfiltration Guard | Type & Privacy Pass | Ban printing, stringifying, or serializing `Secret<str>` |
| `O504` | System Confinement | AST Module Pass | Confine `sys::*` (`CAP_SYS`) to `adapters/`, `main`, `integ`, `e2e` |
| `O601` | GPU Purity / Agentic Budget | Kernel & Budget Pass | Ban host I/O/recursion in `#[kernel]`; require `#[budget(...)]` on recursive `spawn`/`ai` |
| `O602` | Kernel Portability / Budget Attr | Portability & Parser | Enforce SIMT-portable `#[kernel]` params & valid `#[budget]` limits (`> 0`) |
| `O603` | Target-Capability Matrix | Portability Pass | Block `wasm32-web` manifests declaring host-only `sys`/`ffi` capabilities |
| `O701`–`O708` | Helonium UI Oracles | UI Oracle Pass | Enforce FSD layers (`O701`), brick reuse (`O702`), tokens (`O703`), pure views (`O704`), exhaustive state matches (`O705`), `A11yProps` (`O706`), Protocol C-02 (`O707`), BLAKE3 anti-drift (`O708`) |

## Recent Additions (`O403` SMT, `#[budget]` & `--compliance`)

### `O403` — Compile-Time Interval & Collection SMT Proofs
Using intervals refined by `requires` preconditions and branch predicates (`if idx < buf.len()`), Sema proves slice accesses and arithmetic bounds statically, emitting `O403` diagnostics if provably out of bounds and eliding redundant runtime traps on proven-safe paths. `smt_collections` extends this with `QF_UFLIA` reasoning over `.len()`, `.is_empty()`, `.contains()`, and `.contains_key()`.

### Compliance Attestation (`helo oracle --compliance`)

Emit a BLAKE3-sealed regulatory attestation JSON covering **EU AI Act**, **ISO/IEC 42001**, and **NIST AI RMF** controls alongside `tar_trace_hash`:

```bash
helo oracle src/ --compliance=eu-ai-act,iso42001,nist --json
helo check src/ --json
helo test --unit --json
helo test --mutate --min-score 0.80 --json
```

JSON entries include `code`, `severity`, `span` (`byte_start`, `byte_end`, `line`, `col`), `expected_type` / `found_type`, and optional `suggested_fix`.
