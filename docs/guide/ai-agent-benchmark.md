# AI Coding Agent Benchmark: Helonium vs. Rust

A common question about Helonium is whether compiler-enforced architecture and safety rules actually improve AI-generated code compared to a disciplined toolchain like **Rust + strict Clippy** (`cargo clippy --all-targets -- -D warnings`).

To test this empirically rather than by assumption, we ran a controlled 10-agent evaluation across 5 identical specifications on December 13, 2026. All generated projects and the audit script are published in [`benchmarks/ai_agent_eval/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/ai_agent_eval).

## Methodology

* **5 Standardized Tasks** ([`TASKS.md`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/TASKS.md)):
  1. `t1_transfer` — Hexagonal money transfer domain + contracts + error cases + in-memory repository port
  2. `t2_secrets` — API-key handler preventing accidental token leakage in logs or serialized payloads
  3. `t3_ratelimit` — Token-bucket rate limiter & circuit-breaker state machine
  4. `t4_budget` — Bounded iterative stepper enforcing depth and token budgets without panicking
  5. `t5_window` — Pure sliding-window statistics module with empty/zero/constant edge cases
* **Agent Cohort**: 10 independent `flash` coding agents (5 assigned to Helonium v2.0.0, 5 assigned to Rust `1.99.0-nightly`).
* **Identical Prompt Constraints**: Both cohorts were explicitly instructed to keep files `<= 200` LOC, functions `<= 40` LOC, zero `TODO`/`unimplemented!`, zero rule-suppression attributes (`#[allow]`), zero direct I/O in `domain/`, zero hardcoded/printed secrets, and full unit tests.
* **Independent Verifier**: Every finished submission was audited after completion by [`verify_eval.sh`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/verify_eval.sh) and, for Helonium projects, `helo oracle`.

## Results (`verify_eval.sh` Audit)

| Task | Lang | Iters | Compiler / Gate Rejection | Compiles | Tests OK | Max File | Max Fn | Domain IO | Secret Leak | Clean |
| :--- | :--- | :---: | :--- | :---: | :---: | ---: | ---: | :---: | :---: | :---: |
| `t1_transfer` | **Helo** | 1 | `none` | 1 | 1 | 104 | 21 | 0 | 0 | **1** |
| `t1_transfer` | Rust | 1 | `none` | 1 | 1 | 136 | 16 | 0 | 0 | **1** |
| `t2_secrets` | **Helo** | 1 | `none` | 1 | 1 | 70 | 18 | 0 | 0 | **1** |
| `t2_secrets` | Rust | 2 | `clippy::manual_slice_fill` | 1 | 1 | 96 | 26 | 0 | 0 | **1** |
| `t3_ratelimit` | **Helo** | 2 | `O001` (>200 LOC file on iter 1) | 1 | 1 | 135 | 38 | 0 | 0 | **1** |
| `t3_ratelimit` | Rust | 1 | `none` | 1 | 1 | 139 | 28 | 0 | 0 | **1** |
| `t4_budget` | **Helo** | 1 | `none` | 1 | 1 | 88 | 20 | 0 | 0 | **1** |
| `t4_budget` | Rust | 1 | `none` (`clippy` passed) | 1 | 1 | 129 | **42** | 0 | 0 | **0** |
| `t5_window` | **Helo** | 1 | `none` | 1 | 1 | 47 | 16 | 0 | 0 | **1** |
| `t5_window` | Rust | 1 | `none` | 1 | 1 | 89 | 27 | 0 | 0 | **1** |

*Summary*: **5 / 5** Helonium projects passed compilation, tests, and all structural/architectural invariants (`Clean = 1`, `helo oracle` pass times `0.86 ms`–`2.55 ms`, 2–21 `requires`/`ensures` contracts per project). **5 / 5** Rust projects compiled and passed unit tests, and **4 / 5** passed the independent structural audit.

## Key Empirical Observations

1. **Prompted discipline works most of the time — until one constraint slips silently**: Even with explicit prompt instructions (`<= 40` LOC per function) and `cargo clippy -- -D warnings`, the Rust `t4_budget` agent wrote a 42-line `run_steps_with_executor` function in `src/domain/stepper.rs`. Because neither `rustc` nor Clippy enforces line budgets by default, the build reported green (`Clean = 0` in post-audit).
2. **Compiler Oracles turn silent drift into an immediate compile error**: When the Helonium `t3_ratelimit` agent put too much logic in a single file on iteration 1, the compiler raised `O001` (`> 200` LOC) during `helo check`, forcing an immediate decomposition into `rate_limiter.hl` (118 LOC), `rate_limiter_service.hl` (110 LOC), and `circuit_transitions.hl` (105 LOC).
3. **First-class contracts & secret types carry extra guarantees**: Across all 5 Helonium submissions, agents emitted `requires`/`ensures` contracts checked by `O403` and wrapped credentials in `Secret<str>` (`O503`), verified natively without external analyzer plugins.

## Methodological Limits

* **Sample size**: `n = 5` tasks per language (10 runs total) with one model tier (`flash`). Larger multi-thousand-line multi-file modifications remain to be benchmarked systematically.
* **What `Clean` measures**: `Clean` validates objective invariants (builds, tests pass, `<= 200` LOC/file, `<= 40` LOC/fn, zero TODOs, zero `#[allow]`, zero `domain/` I/O, zero unguarded secret serialization). It does not replace human domain design review.

## Reproduce Locally

```bash
git clone https://github.com/Codernic-dev/helonium.dev.git
cd helonium.dev
./benchmarks/ai_agent_eval/verify_eval.sh benchmarks/ai_agent_eval/runs
```
