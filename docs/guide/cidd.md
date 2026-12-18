# CIDD — Contract- & Invariant-Driven Development

**CIDD (Contract- & Invariant-Driven Development)** is a deterministic engineering methodology for AI-assisted software systems. Rather than relying on conversational prompts or optional markdown checklists, CIDD shifts enforcement into **machine-checkable contracts**, **AST structural invariants**, **capability confinement**, and **empirical compiler verification gates**.

## Why CIDD Exists

| Methodology | Primary Control Surface | Strength | Failure Mode Under Scale |
| :--- | :--- | :--- | :--- |
| **Vibe Coding** | Ad-hoc natural language prompts | Fast initial prototyping | Monoliths, silent shortcuts, context rot |
| **AIDD** | `vision.md` + TDD loops | Disciplined human review + tests | Architecture & secret rules remain advisory |
| **BMAD** | Agile persona agents + sharded stories | Strong upstream PRD/epic clarity | Compliance relies on LLM prompt adherence |
| **SDD** | Spec files (`requirements` / `design`) | Traceable intent before code | Specs and code can diverge without static gates |
| **CIDD** | **Contracts + AST/Compiler Oracles** | **Binary pass/fail enforcement** | Requires explicit boundary & contract modeling |

---

## The 6 Pillars of CIDD

### 1. Tiered Supervision & Execution Routing
Separate **architectural supervision** from **code execution**:
- **Supervisors / Architects** define contracts, invariants, capability boundaries, and review acceptance criteria.
- **Execution Agents** implement small, bounded units and iterate directly against structured `--json` compiler diagnostics (`helo check --json`, `helo oracle --json`).

### 2. Contract-First Specification
Define verifiable behavioral and access contracts before writing implementation logic:
- Explicit domain interfaces (`port`, `service`, `inject`) and access/display/interaction rights.
- Pre- and post-conditions (`requires` / `ensures`) verified across port boundaries (`O402`) and proven via interval & `QF_UFLIA` SMT analysis (`O403`).

### 3. Mechanical AST Bounds (Pirsig & Ockham)
Maintainability is enforced by the parser and semantic pass rather than code-review willpower:
- **Size & Complexity (`O001`–`O004`)**: Default `<= 200` lines/file, `<= 40` lines/function, bounded nesting depth, and bounded cyclomatic complexity (configurable only within strict ceilings in `helo.toml`).
- **Zero Suppressions (`O101`)**: Pragmas that silence diagnostics or skip tests are rejected.
- **No Hollow Code (`O201`–`O203`)**: Empty bodies, dummy constant returns, and placeholder panics fail compilation; incomplete paths must use explicit typed holes (`??`, reporting `E0901`).

### 4. Hexagonal & Capability Isolation
Prevent ambient authority and architectural erosion:
- **Domain Purity (`O304`, `O305`)**: `src/domain/` stays pure (`#[capabilities(pure)]`); all I/O lives behind `port` contracts and `adapters/`.
- **11-Bit Capability Gate (`O502`)**: Functions must declare `#[capabilities(...)]` (`fs`, `net`, `db`, `ai`, `ffi`, `sys`, etc.) and cannot invoke undeclared effects.
- **Secret Confinement (`O501`, `O503`)**: Plaintext credential literals are blocked, and `Secret<str>` cannot be printed or serialized.
- **Execution Budgets (`O601`, `O602`)**: Recursive AI or spawned workloads require explicit `#[budget(tokens = ..., fuel = ..., max_depth = ...)]` limits.

### 5. Externalized State & Clean Context Rotation
Long-running agent sessions degrade when context fills up. CIDD treats context as ephemeral and state as externalized:
- Persist architectural decisions, contracts, and verified engineering learnings in repository-native artifacts.
- When rotating or delegating sessions, emit a compact handoff (< 25 lines) naming the exact state file, active worktree/branch, and next contract target.

### 6. Empirical Verification & Physical Step Sealing
No change is complete on assertion alone. Every step must pass physical verification after the final edit:
- **Zero-Warning Compile Gate**: `helo check --json` (and `cargo clippy -- -D warnings` on host Rust crates) with zero warnings.
- **Tiered Test Separation**: Hermetic unit suites (`*.unit.hl`, banning real I/O via `O307`) separated from live end-to-end suites (`*.e2e.hl`, banning test doubles via `O308`).
- **Mutation & Compliance Proof**: `helo test --mutate --min-score 0.80 --json` and `helo oracle --compliance=eu-ai-act,iso42001,nist --json` with deterministic `BLAKE3` integrity seals (`O708`).

---

## Standard CIDD Execution Loop

```text
1. Specify   -> Write port contracts, requires/ensures invariants, and capability masks
2. Delegate  -> Route bounded implementation slice to execution agent
3. Check     -> Run `helo check src/ --json` (AST bounds + types + capabilities + contracts)
4. Verify    -> Run `helo test --unit` + `helo test --e2e` + `helo test --mutate`
5. Seal      -> Run `helo oracle --json` & `helo ui verify --json`; record empirical output
```

Next: Explore the complete [Oracles Reference (O001–O708)](/guide/oracles-reference) or [AI Agents, Typed Holes & RLVR](/guide/ai-dna-and-rlvr).
