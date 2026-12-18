# Multi-Project Proofs & Case Studies

To demonstrate Helonium outside isolated microbenchmarks, the repository ships **eleven multi-file projects, official packages, standalone apps, and self-hosted compiler programs** written in Helonium and verified automatically on every CI run via [`scripts/verify-projects.sh`](https://github.com/Codernic-dev/helonium.dev/blob/main/scripts/verify-projects.sh) (wired into [`.github/workflows/pages.yml`](https://github.com/Codernic-dev/helonium.dev/blob/main/.github/workflows/pages.yml)).

## 1. Reproducible Proof Matrix

Run the entire suite locally with one command:

```bash
bash scripts/verify-projects.sh
```

| Project / Artifact | Scope | `.hl` LOC (Files) | Verification Commands | Verified Result (Linux `x86_64` Release) |
| :--- | :--- | ---: | :--- | :--- |
| [`examples/saas_platform/backend`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/saas_platform/backend) | Hexagonal SaaS API (RBAC, DB, HTTP, plugin FFI) | `468` (`26` files) | `helo check --json`, `helo oracle --json`, `helo test --all` | **6/6 tests passed** (`1` mock) in **`3.58 ms`** (`126,663 lines/s`), kept `33/38` fns, `rt: ["core", "db", "plugin_ffi"]` |
| [`examples/saas_platform/frontend`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/saas_platform/frontend) | Brick-First Helonium UI SaaS frontend (`O701`–`O708`) | `37` + blueprints (`17` files) | `helo ui verify . --json` | **`"ok": true`** (`ui-registry.json`, blueprint & FSD oracle check) |
| [`examples/ai_guard_app`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/ai_guard_app) | AI Guard Checkout (SQL ledger, hot-reload plugins, 7 capabilities) | `459` (`14` files) | `helo check --json`, `helo oracle --json`, `helo test --all` | **7/7 tests passed** (`0` mocks) in **`1.26 ms`** (`298,226 lines/s`), kept `22/22` fns, `rt: ["core", "fs", "db", "ai", "ockham", "plugin_ffi"]` |
| [`selfhost/`](https://github.com/Codernic-dev/helonium.dev/tree/main/selfhost) | Self-hosted Helonium compiler bootstrap (`helo_selfhost`) | `4,668` (`39` files) | `helo check`, `helo oracle --json`, `helo test --all` | **4/4 tests passed** (`1` mock), ELF64 E2E self-compile in **`30.84 ms`** (`check` in `22.88 ms`, `200,714 lines/s`), kept `393/393` fns |
| [`packages/helo-agent`](https://github.com/Codernic-dev/helonium.dev/tree/main/packages/helo-agent) | Official AI agent harness & MCP governance library | `944` (`11` files) | `helo test --unit` | **6/6 unit tests passed** (`0` mocks) in **`5.70 ms`** (`167,578 lines/s`), kept `60/60` fns, `rt: ["core", "json"]` |
| [`examples/showcase.hl`](https://github.com/Codernic-dev/helonium.dev/blob/main/examples/showcase.hl) | Standalone zero-runtime ELF64 native executable | `82` (`1` file) | `helo build --release` + execute binary | Built **`1,491 B`** native `linux-x64` binary in **`0.79 ms`** (`104,621 lines/s`), `rt: []`, exits `0` |
| [`examples/helo_gate`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_gate) | Zero-Trust AI Agent / MCP Firewall (`Secret<str>`, BLAKE3 audit log) | `223` (`5` files) | `helo check --json`, `helo oracle --json`, `helo test --all`, `helo build --release` + run | **2/2 tests passed** in **`0.73 ms`** (`196,915 lines/s`), built **`4,122,504 B`** binary in **`23.72 ms`**, exits `0` |
| [`examples/helo_vault`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_vault) | AES-256-GCM Secret Vault (pure domain + pluggable crypto adapter) | `201` (`6` files) | `helo check --json`, `helo oracle --json`, `helo test --all`, `helo build --release` + run | **2/2 tests passed** in **`0.82 ms`** (`207,677 lines/s`), built **`4,123,497 B`** binary in **`24.14 ms`**, exits `0` |
| [`examples/helo_kv`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_kv) | Contract-checked TTL key-value engine with clock port & eviction | `234` (`5` files) | `helo check --json`, `helo oracle --json`, `helo test --all`, `helo build --release` + run | **2/2 tests passed** in **`0.80 ms`** (`259,865 lines/s`), built **`4,120,755 B`** binary in **`24.01 ms`**, exits `0` |
| [`examples/helo_webhooks`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_webhooks) | HMAC-SHA256 anti-replay webhook verifier & bounded retry queue | `298` (`6` files) | `helo check --json`, `helo oracle --json`, `helo test --all`, `helo build --release` + run | **3/3 tests passed** in **`1.01 ms`** (`262,454 lines/s`), built **`4,122,463 B`** binary in **`24.83 ms`**, exits `0` |
| [`examples/helo_embed`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/helo_embed) | BitNet b1.58 ternary `{-1, 0, +1}` SIMD vector search (`#[kernel]`) | `321` (`6` files) | `helo check --json`, `helo oracle --json`, `helo test --all`, `helo build --release` + run | **3/3 tests passed** in **`0.98 ms`** (`281,182 lines/s`), `2` proven contracts, `1` elided bounds check, **`4,125,969 B`** binary in **`23.71 ms`** |

> In addition to the eleven projects above, [`benchmarks/scale/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/scale) validates `project_100mod_14951loc` (**105 `.hl` files**, ~15k LOC) in **`25.903 ms`** median `cli_check`. See [Reproducible Benchmarks](/guide/benchmarks#1c-large-scale-multi-file-projects-memory-churn-kv-db-http-loopback-benchmarks-scale).

---

## 2. Case Study Highlights

### 2.1 Hexagonal Fullstack SaaS (`examples/saas_platform/`)
- **Architecture**: Separates pure domain models and RBAC policy from SQL/HTTP adapters (`backend/`) and couples them to a declarative brick-first frontend (`frontend/`) checked against `O701`–`O708`.
- **Verified suites**:
  - Unit: `tests::unit::onboarding::test_welcome_unit`, `tests::unit::saas_auth::test_rbac_policy_matrix`, `tests::unit::saas_auth::test_auth_service_blocks_viewer_mutations`
  - Integration & E2E: `tests::integ::saas_db_api::test_db_and_http_handler_integration`, `tests::e2e::onboarding::test_welcome_e2e`, `tests::e2e::saas_flow::test_saas_end_to_end_admin_lifecycle`

### 2.2 AI Guard Checkout (`examples/ai_guard_app/`)
- **Security & capabilities**: Manifest declares explicit capabilities (`fs`, `net`, `db`, `ffi`, `ai`, `sys`, `time`) with pure fee calculation isolated from SQL ledger and plugin adapters.
- **Verified suites**:
  - Pure & unit tests: `test_fee_calculation_pure`, `test_checkout_approved_flow`, `test_checkout_high_risk_rejection`
  - SQL, plugin hot-reload & E2E: `test_sql_ledger_integration`, `test_hot_reload_plugins`, `test_e2e_checkout_real_adapters`, `test_ockham_e2e_pipeline`

### 2.3 Self-Hosted Compiler Bootstrap (`selfhost/`)
- **Scale & strict bounds**: `4,668` lines of `.hl` across `39` files adhering to the `200` LOC/file and `40` LOC/fn compiler oracle limits (`["fs"]` capability).
- **Verified suites**: `test_compiler_unit_mock_build`, `test_compiler_unit_oracle_bounds`, `test_e2e_self_compile_check`, and `test_e2e_self_compile_build_elf64` (generating a standalone ELF64 binary from inside the `.hl` compiler).

### 2.4 Official Agent Harness (`packages/helo-agent/`)
- **Why it matters**: Helonium's own MCP codec, CLI-first router, anti-early-victory harness lock, and risk gates are written in `.hl` (`944` LOC) and verified with 6 native tests (`test_mcp_codec_and_schema_guard`, `test_workflow_gate_and_plugin_policy`, `test_cli_first_tool_router`, `test_harness_lock_anti_early_victory`, `test_risk_gate_tiers_and_judge`, `test_bands_monitor_and_agentless_phases`).

### 2.5 Dogfood Security & Utility Suite (`examples/helo_gate`, `helo_vault`, `helo_kv`, `helo_webhooks`, `helo_embed`)
Five open-source reference applications built end-to-end under strict hexagonal isolation (`port`/`service`/`inject`), capability checks (`O502`–`O504`), and SMT contracts (`O401`–`O403`):
- **`helo_gate` (AI Agent / MCP Firewall)**: Pure policy evaluator enforcing tool allowlists, `#[budget(tokens = 4096, fuel = 64, max_depth = 4)]` bounds, `Secret<str>` exfiltration detection, and chained `crypto::blake3` audit receipts (`O502` verified).
- **`helo_vault` (AES-256-GCM Secret Vault)**: Sealed `Secret<str>` key management isolating pure nonce/length contracts from `crypto::aes_256_gcm_seal` / `_open` with SHA-256 key derivation (verified against both default pure-std and `HELO_CRYPTO_BACKEND=system`).
- **`helo_kv` (Contract-Checked TTL KV Store)**: Hexagonal `KvService` injecting `KvStorePort` + `ClockPort` (`SysClock` with `#[capabilities(time)]`, deterministic `ManualClock` unit tests), enforcing `O103` anti-cheat assertions and `O403` expiry contracts.
- **`helo_webhooks` (Anti-Replay Webhook Verifier)**: Pure timestamp skew window & retry backoff contracts coupled to `crypto::hmac_sha256` and `crypto::constant_time_eq` via `SignerPort` + `ReplayPort`.
- **`helo_embed` (BitNet b1.58 Ternary Vector Search)**: `#[kernel]` slice execution (`simd::ternary_matvec`, `slice_sum_i32`) with statically proven trit-packing contracts (`2` proven contracts, `1` elided bounds check).
