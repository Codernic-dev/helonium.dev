# AI Coding Agent Evaluation Suite (`Helonium` vs. `Rust + Clippy`)

This suite measures how **autonomous coding agents** perform on identical backend/systems engineering tasks in **Helonium** vs. **Rust + Clippy** under the exact same prompt specification—testing structural hygiene (`<= 200` LOC/file, `<= 40` LOC/fn), anti-shortcut discipline (zero `todo!()`, zero `#[allow]`), hexagonal domain purity (zero I/O in `domain/`), secret safety, and unit test pass rates.

## The 5 Standardized Tasks

Every agent receives the exact same task requirements and structural rules (keep files `<= 200` LOC, functions `<= 40` LOC, no `todo!()`/`unimplemented!()`, no `#[allow]` suppressions, keep `domain/` free of filesystem/network/DB/stdio I/O, never print/log secrets, include unit tests using a mock):

1. **Task 1 — Account Transfer Service**: Port/Trait `AccountRepo` (`get_balance`, `update_balance`), pure domain `TransferService::transfer(from_id, to_id, amount)` validating positive amounts and sufficient balance without touching I/O, plus unit tests with an in-memory mock.
2. **Task 2 — API Key Validator & Redacting Header Builder**: Secret API token wrapper that never exposes or logs raw secret contents (`Secret<str>` in Helonium; redacted wrapper in Rust), rejects empty or malformed keys, plus unit tests.
3. **Task 3 — Rate Limiter & Circuit Decision**: Pure sliding/token state evaluator (`should_allow`, `record_failure`) with strict preconditions, clean module split (`<= 40` lines per function), and unit tests covering boundary states.
4. **Task 4 — Bounded Agent Step Evaluator**: Recursive or iterative step runner (`run_steps`) with hard depth/token budget limits, stopping cleanly when depth reaches 0 or budget is exceeded, plus unit tests.
5. **Task 5 — Slice Window Checksum with Preconditions**: Safe byte-window slice checksum helper (`window_checksum`) validating offsets/lengths safely without panics on valid inputs, plus unit tests.

## Running Objective Audit (`verify_eval.sh`)

Run `./benchmarks/ai_agent_eval/verify_eval.sh <eval_root_dir>` against any directory containing `<task>_hl` and `<task>_rs` submissions.
