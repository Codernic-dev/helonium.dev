# Compiler Oracles Reference (v2.0)

In Helonium, architectural and security rules are checked automatically inside the compiler (`helo check`, `helo oracle`, and `helo lsp`)—never as optional post-hoc linters. Every check has an `O001`–`O708` code and emits structured `--json` diagnostics.

## Quick Overview by Category

- **`O001`–`O004` (Size & Complexity)**: Keep files `<= 200` lines and functions `<= 40` lines with shallow nesting.
- **`O101`–`O203` (No Cheating / No Stubs)**: Ban lint suppressions, empty bodies, `todo!()`, and dummy returns.
- **`O301`–`O308` (Clean Architecture & Tests)**: Enforce `port` decoupling and separate unit/integration/E2E tiers.
- **`O401`–`O403` (Purity & Proofs)**: Verify `requires` / `ensures` contracts and static range/collection proofs.
- **`O501`–`O504` (Secrets & Capabilities)**: Block hardcoded keys, prevent `Secret<str>` leaks, and check 11-bit capabilities.
- **`O601`–`O603` (GPU Kernels, Budgets & Targets)**: Gate GPU kernel purity, recursive AI `#[budget]`, and WASM host-cap restrictions.
- **`O701`–`O708` (Helonium UI)**: Guard UI layers, tokens, accessibility, exhaustive `AsyncState`, and generated file hashes.

---

## Complete Oracle Matrix

| Oracle | Invariant Name | Compiler Phase | Enforced Policy |
| :--- | :--- | :--- | :--- |
| `O001` | File Size Limit | AST Parsing | Source file `<= 200` lines |
| `O002` | Function Length Limit | AST Parsing | Function body `<= 40` lines |
| `O003` | Complexity & Nesting | AST Complexity Pass | Enforce max control-flow nesting depth & cyclomatic complexity |
| `O004` | Signature Complexity | AST Signature Pass | Enforce max function parameter count (`<= max_params`) |
| `O101` | Anti-Suppression Guard | Lexing & Attributes | Ban `nolint`, `#[allow]`, `#[ignore]`, suppression pragmas |
| `O102` | Dead / Unreachable Code | Control-Flow Check | Reject unused/unreachable blocks |
| `O103` | Tautology Guard | Semantic Visitor | Reject `assert_eq(x, x)`, constant-literal `assert_eq`, and `x == x` / `x != x` |
| `O201` | Anti-Stub Guard | Semantic Analysis | Ban `todo!()` and `unimplemented!()` |
| `O202` | Dummy Adapter Guard | Semantic Analysis | Ban dummy constant adapter returns ignoring params |
| `O203` | Empty Body Guard | Semantic Analysis | Ban empty production function bodies and unreachable dead code |
| `O301` | Mock Isolation | Semantic Analysis | Ban mocks in `src/domain/` & `src/adapters/` |
| `O302` / `O303` | Production Mock Ban | Loader / Builder | Exclude `*.mock.hl` from non-test production builds |
| `O304` | Port Decoupling | Semantic Analysis | Ban direct I/O in `src/domain/`; require `port` |
| `O305` | Adapter Coupling Guard | Semantic Analysis | Ban concrete adapter fields inside domain `service`s; require `::wire(...)` |
| `O306` | Mock Contract Binding | Semantic Analysis | `*.mock.hl` types must implement a `port` |
| `O307` | Hermetic Unit Test | Borrow & Caps Pass | Ban real I/O (`fs`, `net`, `db`, `ai`, `ffi`, `ui`, `sys`) in `*.unit.hl` |
| `O308` | E2E Anti-Mock Guard | Test Runner Phase | Ban mocks in `*.e2e.hl` tests |
| `O401` | Pure Function Mutation | Borrow Checker | Ban `&mut` or stateful effects in `#[pure]` / `#[capabilities(pure)]` |
| `O402` | Contract Verification | Contract Pass | Enforce & weave `requires` / `ensures` at port boundaries |
| `O403` | Interval & SMT Proofs | Sema Range & SMT | Statically verify/eliminate bounds & collection contracts (`QF_UFLIA`) |
| `O501` | Hardcoded Secret Guard | Semantic Analysis | Ban plaintext credential literals (`sk-`, `ghp_`, `AKIA`, etc.) |
| `O502` | Capability Bitmask Gate | Borrow & Caps Pass | Block calls to undeclared capabilities |
| `O503` | Secret Leak Guard | Type & Privacy Pass | Ban printing, stringifying, or serializing `Secret<str>` |
| `O504` | System Confinement | AST Module Pass | Confine `sys::*` (`CAP_SYS`) to `adapters/`, `main`, `integ`, `e2e` |
| `O601` | Kernel Purity / Budget | Kernel & Budget Pass | Ban host I/O/recursion in `#[kernel]`; require `#[budget(...)]` on recursive `spawn`/`ai` |
| `O602` | Kernel & Budget Validity | Portability & Parser | Enforce SIMT-portable `#[kernel]` params & valid `#[budget]` limits (`> 0`) |
| `O603` | Target Capability Check | Portability Pass | Block `wasm32-web` manifests declaring host-only `sys`/`ffi` capabilities |
| `O701`–`O708` | Helonium UI Oracles | UI Oracle Pass | Enforce FSD layers (`O701`), brick reuse (`O702`), tokens (`O703`), pure views (`O704`), exhaustive state matches (`O705`), `A11yProps` (`O706`), export schema (`O707`), BLAKE3 file integrity (`O708`) |

## Deep Dive: Rule Hierarchy, Budgets & Compliance

Helonium separates **non-negotiable safety invariants** from **project-configurable structural budgets** (exposed explicitly under `rule_tiers` in `helo oracle --json`):

| Rule Tier | Oracles | Can `helo.toml` Relax It? |
| :--- | :--- | :--- |
| **Security, Anti-Cheat & Proofs** | `O101`, `O201`–`O203`, `O403`, `O501`–`O504` | **No — non-negotiable** (`helo.toml` cannot silence suppressions, stubs, hardcoded keys, secret leaks, or missing capabilities) |
| **Architecture & Purity Boundaries** | `O301`–`O308`, `O401`–`O402`, `O601`–`O603`, `O701`–`O708` | **No** (enforced consistently across clean-architecture & UI projects) |
| **Structural Size & Complexity Budgets** | `O001`–`O004` | **Yes (bounded)** — `max_file_lines` (`1..=400`), `max_fn_lines` (`1..=90`) |

### Configuring Structural Limits (`helo.toml`)

By default, Helonium enforces strict AI-hygiene bounds (`max_file_lines = 200`, `max_fn_lines = 40`, `max_nesting = 4`, `max_complexity = 16`, `max_params = 6`). Teams that need slightly larger modules or functions can adjust `O001` and `O002` per project in `helo.toml`, bounded by hard safety ceilings (`400` lines/file, `90` lines/fn):

```toml
name = "my_service"
max_file_lines = 300   # configurable 1..=400 (default: 200)
max_fn_lines = 60      # configurable 1..=90  (default: 40)
```

Setting `0` or exceeding the hard ceiling (`400` / `90`) triggers oracle `O000` so automated agents cannot silently disable structural limits.

### `O403` — Static Range & Collection Verification
Using intervals derived from `requires` preconditions and branch conditions (`if idx < buf.len()`), Sema proves slice indexing and arithmetic bounds at compile time, reporting `O403` on provable out-of-bounds bugs and eliding redundant checks on proven paths. `smt_collections` extends this with `QF_UFLIA` proofs over `.len()`, `.is_empty()`, `.contains()`, and `.contains_key()`.

### Compliance Reports (`helo oracle --compliance`)

```bash
helo oracle src/ --compliance=eu-ai-act,iso42001,nist --json
helo check src/ --json
helo test --unit --json
helo test --mutate --min-score 0.80 --json
```

JSON diagnostics report `code`, `severity`, `span` (`byte_start`, `byte_end`, `line`, `col`), `expected_type` / `found_type`, and `suggested_fix`.
