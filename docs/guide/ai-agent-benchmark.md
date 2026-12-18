# AI Coding Agent Benchmark: Helonium vs. Rust

A central question about Helonium is whether compiler-enforced architecture and safety rules actually improve AI-generated code compared to a disciplined toolchain like **Rust + strict Clippy** (`cargo clippy --all-targets -- -D warnings`).

To test this empirically across both model tiers and harder multi-file tasks, we ran a controlled **32-agent evaluation** (`8` tasks × `2` languages × `2` model tiers: `flash` and `pro`) on December 13, 2026. All generated projects and [`verify_eval.sh`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/verify_eval.sh) are published in [`benchmarks/ai_agent_eval/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/ai_agent_eval).

## Methodology

* **8 Standardized Tasks** ([`TASKS.md`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/TASKS.md)):
  1. `t1_transfer` — Hexagonal money transfer domain + contracts + in-memory repository port
  2. `t2_secrets` — API-key handler preventing accidental token leakage in logs or serialized payloads
  3. `t3_ratelimit` — Token-bucket rate limiter & circuit-breaker state machine
  4. `t4_budget` — Bounded iterative stepper enforcing depth and token budgets without panicking
  5. `t5_window` — Pure sliding-window checksum module handling bounds safely without panics
  6. `t6_refactor` — Multi-stage integer-cents invoice proration & tax calculator with overflow/divisor guards
  7. `t7_hex_order` — Two-port hexagonal fulfillment coordinator (`InventoryPort` + `PaymentPort`) with compensatory release rollback
  8. `t8_audit_seal` — Secret-safe webhook verifier with bounded timestamp-skew replay window
* **Agent Cohort**: 32 independent coding agents — `16` running `flash` (`runs/flash/`) and `16` running `pro` (`runs/pro/`).
* **Identical Constraints**: Keep files `<= 200` LOC, functions `<= 40` LOC, zero `todo!()`/`unimplemented!()`, zero `#[allow]` suppressions, zero direct I/O in `domain/`, zero hardcoded/printed secrets, and full unit tests.
* **Independent Verifier**: [`verify_eval.sh`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/verify_eval.sh) running in isolated per-project Cargo target directories, `syn` Rust AST span auditing (`helo-migrate audit --json`), and `helo check` / `helo oracle` / `helo test --unit`.

## Cohort Summary (`32` Runs)

| Cohort | Compiles & Tests Pass | Clean Audit (`<=200` file, `<=40` fn, 0 I/O, 0 leak) | Mean Iterations | First-Pass Clean | Notable Compiler / Gate Catches |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **`flash` · Helonium** | **8 / 8** | **8 / 8 (100%)** | **1.25** | 5 / 8 (62.5%) | `O001` (>200 LOC file on `t3_ratelimit`), `E0016` (`t7`) |
| `flash` · Rust + Clippy | **8 / 8** | 7 / 8 (87.5%) | 1.63 | 5 / 8 (62.5%) | `t4_budget` slipped past Clippy (`Max Fn = 44` via `syn` AST); `clippy` hit 3 runs (`t2`, `t6`, `t8`) |
| **`pro` · Helonium** | **8 / 8** | **8 / 8 (100%)** | **2.00** | 3 / 8 (37.5%) | `E0502`/`E0503` cap & secret leak caught (`t2`), borrow/type checks (`t1`, `t6`–`t8`) |
| `pro` · Rust + Clippy | **8 / 8** | **8 / 8 (100%)** | **2.00** | 2 / 8 (25.0%) | `clippy` + type checks on `t2`–`t4`, `t6`–`t8` |
| **Combined Total** | **16/16 vs 16/16** | **16/16 (100%) vs 15/16 (93.8%)** | **1.63 vs 1.81** | **8/16 vs 7/16** | Compiler blocked security/secret/size drifts pre-merge |

## Full `verify_eval.sh` Results

### Cohort A: `flash` (`runs/flash`)

| Task | Lang | Iters | First-Pass Errors | Compiles | Tests OK | Max File | Max Fn (`AST`) | Clean |
| :--- | :--- | :---: | :--- | :---: | :---: | ---: | ---: | :---: |
| `t1_transfer` | **Helo** | 1 | `none` | 1 | 1 | 104 | 21 | **1** |
| `t1_transfer` | Rust | 1 | `none` | 1 | 1 | 136 | 17 | **1** |
| `t2_secrets` | **Helo** | 1 | `none` | 1 | 1 | 70 | 18 | **1** |
| `t2_secrets` | Rust | 2 | `clippy::manual_slice_fill` | 1 | 1 | 96 | 26 | **1** |
| `t3_ratelimit` | **Helo** | 2 | `O001` (>200 LOC file) | 1 | 1 | 135 | 38 | **1** |
| `t3_ratelimit` | Rust | 1 | `none` | 1 | 1 | 139 | 29 | **1** |
| `t4_budget` | **Helo** | 1 | `none` | 1 | 1 | 88 | 20 | **1** |
| `t4_budget` | Rust | 1 | `none` (`clippy` passed) | 1 | 1 | 129 | **44** | **0** |
| `t5_window` | **Helo** | 1 | `none` | 1 | 1 | 47 | 16 | **1** |
| `t5_window` | Rust | 1 | `none` | 1 | 1 | 89 | 28 | **1** |
| `t6_refactor` | **Helo** | 1 | `none` | 1 | 1 | 193 | 28 | **1** |
| `t6_refactor` | Rust | 4 | `clippy::type_complexity` | 1 | 1 | 121 | 30 | **1** |
| `t7_hex_order` | **Helo** | 2 | `E0016` | 1 | 1 | 144 | 19 | **1** |
| `t7_hex_order` | Rust | 1 | `none` | 1 | 1 | 90 | 32 | **1** |
| `t8_audit_seal` | **Helo** | 1 | `none` | 1 | 1 | 148 | 27 | **1** |
| `t8_audit_seal` | Rust | 2 | `clippy::chunks_exact_to_as_chunks`, `manual_slice_fill` | 1 | 1 | 184 | 39 | **1** |

### Cohort B: `pro` (`runs/pro`)

| Task | Lang | Iters | First-Pass Errors | Compiles | Tests OK | Max File | Max Fn (`AST`) | Clean |
| :--- | :--- | :---: | :--- | :---: | :---: | ---: | ---: | :---: |
| `t1_transfer` | **Helo** | 2 | `E0282` | 1 | 1 | 158 | 31 | **1** |
| `t1_transfer` | Rust | 1 | `none` | 1 | 1 | 169 | 28 | **1** |
| `t2_secrets` | **Helo** | 2 | `E0503`, `E0502` | 1 | 1 | 148 | 27 | **1** |
| `t2_secrets` | Rust | 2 | syntax error | 1 | 1 | 189 | 33 | **1** |
| `t3_ratelimit` | **Helo** | 1 | `none` | 1 | 1 | 188 | 29 | **1** |
| `t3_ratelimit` | Rust | 1 | `none` | 1 | 1 | 192 | 38 | **1** |
| `t4_budget` | **Helo** | 1 | `none` | 1 | 1 | 170 | 20 | **1** |
| `t4_budget` | Rust | 2 | `clippy::type_complexity` | 1 | 1 | 180 | 23 | **1** |
| `t5_window` | **Helo** | 1 | `none` | 1 | 1 | 75 | 16 | **1** |
| `t5_window` | Rust | 1 | `none` | 1 | 1 | 134 | 22 | **1** |
| `t6_refactor` | **Helo** | 3 | `E0515` | 1 | 1 | 193 | 30 | **1** |
| `t6_refactor` | Rust | 2 | test/type fix | 1 | 1 | 173 | 33 | **1** |
| `t7_hex_order` | **Helo** | 3 | `E0011` | 1 | 1 | 183 | 26 | **1** |
| `t7_hex_order` | Rust | 3 | `E0432` | 1 | 1 | 182 | 32 | **1** |
| `t8_audit_seal` | **Helo** | 3 | `E0412` | 1 | 1 | 170 | 29 | **1** |
| `t8_audit_seal` | Rust | 2 | `clippy::chunks_exact_to_as_chunks` | 1 | 1 | 148 | 34 | **1** |

## Honest Takeaways & Limits

1. **Both compilers catch real defects; Helonium additionally blocks architectural & secret drift**: On `flash`, Helonium caught a `>200` LOC file immediately (`O001` on `t3_ratelimit`), whereas Rust + Clippy compiled a `44`-line function (`t4_budget`, `Clean = 0`, verified via `syn` AST spans). On `pro`, Helonium caught capability and secret-leak violations (`E0502`/`E0503` on `t2_secrets`) during iteration 1 before any test ran.
2. **Convergence effort is comparable on multi-file tasks**: Both `pro` cohorts averaged exactly **2.00 iterations** across the 8 tasks; unfamiliar Helonium borrow/lifetime diagnostics (`E0515`, `E0011`, `E0412`) caused `3` iterations on `t6`–`t8`, which directly motivated shipping the native [`helo mcp`](/tooling/agent-gateway-mcp) Agent Gateway.
3. **Methodology caveat**: All `Domain IO = 0`, `Todo = 0`, `Allows = 0`, and `Secret Leak = 0` checks passed across all 32 runs. While `n = 8` tasks × `2` models (`32` runs) is substantially broader than the initial 5-task pilot, large multi-thousand-line legacy repositories remain future work.

## Raw Machine-Readable Exports & LLM Decoding Assets

- **Raw 32-run dataset**: [`benchmarks/ai_agent_eval/results_summary.csv`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/results_summary.csv) · [`benchmarks/ai_agent_eval/results_summary.json`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/results_summary.json)
- **Constrained Decoding Grammars**: [`editors/grammars/helonium.gbnf`](https://github.com/Codernic-dev/helonium.dev/blob/main/editors/grammars/helonium.gbnf) (llama.cpp) · [`editors/grammars/helonium.lark`](https://github.com/Codernic-dev/helonium.dev/blob/main/editors/grammars/helonium.lark) (Outlines / vLLM / SGLang)
- **Compiler-Verified SFT Micro-Dataset**: [`benchmarks/ai_agent_eval/helonium_sft_micro_dataset.jsonl`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/ai_agent_eval/helonium_sft_micro_dataset.jsonl) (`10` curated instruction-to-`.hl` examples checked via `bash scripts/verify-sft-dataset.sh`)

## Reproduce Locally

```bash
git clone https://github.com/Codernic-dev/helonium.dev.git
cd helonium.dev
./benchmarks/ai_agent_eval/verify_eval.sh benchmarks/ai_agent_eval/runs/flash
./benchmarks/ai_agent_eval/verify_eval.sh benchmarks/ai_agent_eval/runs/pro
bash scripts/verify-sft-dataset.sh
```
