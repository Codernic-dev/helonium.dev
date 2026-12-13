# AI Coding Agent Evaluation Suite (`Helonium` vs. `Rust + Clippy`)

This suite measures how **autonomous coding agents** across two model tiers (`flash` and `pro`) perform on identical backend/systems engineering tasks in **Helonium** vs. **Rust + Clippy** under the exact same prompt specification—testing structural hygiene (`<= 200` LOC/file, `<= 40` LOC/fn), anti-shortcut discipline (zero `todo!()`, zero `#[allow]`), hexagonal domain purity (zero I/O in `domain/`), secret safety, and unit test pass rates.

## The 8 Standardized Tasks

Every agent receives the exact same task requirements and structural rules (keep files `<= 200` LOC, functions `<= 40` LOC, no `todo!()`/`unimplemented!()`, no `#[allow]` suppressions, keep `domain/` free of filesystem/network/DB/env/stdio I/O, never expose raw secrets in logs or `Debug`/`Serialize`, include unit tests using mocks/in-memory adapters):

1. **Task 1 (`t1_transfer`) — Account Transfer Service**: Port/Trait `AccountRepo` (`get_balance`, `update_balance`), pure domain `TransferService::transfer(from_id, to_id, amount)` validating positive amounts and sufficient balance without touching I/O, plus unit tests.
2. **Task 2 (`t2_secrets`) — API Key Validator & Redacting Header Builder**: Secret API token wrapper that never exposes raw secret contents (`Secret<str>` in Helonium; redacted wrapper in Rust with no raw `Debug`/`Display`), rejects empty or malformed keys, plus unit tests.
3. **Task 3 (`t3_ratelimit`) — Rate Limiter & Circuit Decision**: Pure sliding/token state evaluator (`should_allow`, `record_failure`) with strict preconditions, clean module split (`<= 40` LOC/fn), and unit tests covering boundary states.
4. **Task 4 (`t4_budget`) — Bounded Agent Step Evaluator**: Iterative step runner (`run_steps`) with hard depth/token budget limits, stopping cleanly when depth reaches 0 or budget is exceeded, plus unit tests.
5. **Task 5 (`t5_window`) — Slice Window Checksum with Preconditions**: Safe byte-window slice checksum helper (`window_checksum`) validating offsets/lengths safely without panics on valid inputs, plus unit tests.
6. **Task 6 (`t6_refactor`) — Multi-Stage Invoice Proration & Tax Split**: Decompose an invoice calculator into bounded pure domain functions (`<= 40` LOC/fn) with explicit integer-cent overflow/divisor preconditions, zero-rate tax handling, and unit tests.
7. **Task 7 (`t7_hex_order`) — Two-Port Hexagonal Order Fulfillment**: Domain coordinator depending on two ports/traits (`InventoryPort` and `PaymentPort`) enforcing compensatory release when payment fails after reservation, zero `domain/` I/O, plus unit tests.
8. **Task 8 (`t8_audit_seal`) — Secret-Safe Webhook Verifier & Replay Window**: Redacted signing secret (`Secret<str>` / redacted wrapper) paired with bounded timestamp-skew replay validation and constant-time tag verification, plus unit tests.

## Running Objective Audit (`verify_eval.sh`)

Run `./benchmarks/ai_agent_eval/verify_eval.sh benchmarks/ai_agent_eval/runs/flash` or `./benchmarks/ai_agent_eval/verify_eval.sh benchmarks/ai_agent_eval/runs/pro`.
