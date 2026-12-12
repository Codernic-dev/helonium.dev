# Sovereign Module Forge Specification (v1.1.0)
<!-- Sovereign Architecture Specification under PLAN-SOVEREIGN-FORGE-002 -->

## Executive Summary
The Sovereign Module Forge (`tools/helo-forge`) provides deterministic, zero-hallucination scaffolding, evolution, and verification of Codernic modules in Helonium v0.5. It enforces Fowler's Generation-Gap pattern, Clean Architecture boundaries, C-ABI export contracts, Polyglot SDK bindings (C, Rust, TypeScript, WIT), Feature-Sliced Design (FSD) frontend architecture, and strict static verification via `fsd_oracle` and `tsc --noEmit`.

## 7 Best-Practice Pillars

### Pillar 1: Gate 0 Reuse-Before-Forge (`PLAN-COC-COE-003`)
Before scaffolding any module, Gate 0 inspects the entity identity and namespace against canonical sovereign `@codernic/*` cross-cutting bricks:
- `@codernic/rbac` (RBAC, permissions, role matrices)
- `@codernic/security-center-sso` (SSO, OIDC, SAML, authentication)
- `@codernic/vault-manager` (secret storage, credential vault)
- `@codernic/general-configuration-manager` (GCM centralized configuration)
- `@codernic/sql-engine` (relational query kernel)
- `@codernic/state-kernel` (algebraic state management)
- `@codernic/ui-components` (sovereign design system)

Any attempt to forge a duplicate cross-cutting capability without declaring upstream dependencies fails closed with `ForgeError::BrickOverlap`.

### Pillar 2: Fowler's Generation-Gap Pattern
Scaffolded projects strictly bifurcate generated infrastructure from human/LLM logic:
- `src/generated/*.gen.hl`: Read-only shells marked with mode `0444` (`0o444`). Contains boilerplate structs, record definitions, SQL adapters, and service wiring. Regenerated cleanly during Day-2 syncs.
- `src/domain/slots/*.hl`: Narrow ISP port implementations. Writable exclusively within slot boundaries. Never clobbered or modified during Day-2 blueprint evolution.

### Pillar 3: CCM Wildcard & Test-Anchor Integrity (`PROTOCOL-QUA-007`)
Slot implementations and tests are delimited by cryptographically guarded tokens:
- Slot bodies: `// [CCM-WILDCARD:<ID>]` ... `// [/CCM-WILDCARD:<ID>]`.
- Verification anchors: `// [CCM-TEST-ANCHOR:<ID>]` ... `// [/CCM-TEST-ANCHOR:<ID>]`.

Four Anti-Complacency rules are enforced on every slot contract:
1. Minimum 1 `Nominal` test case.
2. Minimum 1 `Boundary` or `ErrorOrInvariant` test case (vetoes happy-path-only suites).
3. Active invocation of target function; non-empty, non-comment assertions.
4. Anti-Tautology Veto: rejects identical expressions (`expr == expr`) and superficial checks (`.is_ok() == true`).

Tampering with test anchors or generated shells triggers immediate rollback and fails closed with explicit error codes (`GENERATED_SHELL_TAMPERED`, `CCM_TEST_ANCHOR_STRIPPED`, `CCM_TEST_ANCHOR_TAMPERED`).

### Pillar 4: Clean Architecture Backend & Transport Moulds (L0–L3)
Backend code generation strictly adheres to Clean Architecture layers:
- **L0 (Domain Entity)**: Strongly-typed Newtype IDs (`<Entity>Id`), algebraic FSM transitions with `is_valid_transition`, Argon DLP classification (`Secret<str>` for `SecretCredential`, automated redactors for `ConfidentialPii` under Swiss nLPD).
- **L1 (Persistence)**: Segregated ISP ports (`<Entity>ReaderPort`, `<Entity>WriterPort`), SQLite `Db` repository implementation (`src/generated/sql_store_gen.hl`), and standalone mock (`mocks/store_mock.mock.hl`).
- **L2 (Use Case & Service)**: Narrow ISP policy port (`<Entity>PolicyPort`), dependency-injected service (`<Entity>Service` with `wire(...)`), and GCM configuration files (`config/codernic.config.json`, `config/schema.json`).
- **L3 (Transport Shell & Polyglot SDK)**: C-ABI exports (`ffi_<entity>_health`, `ffi_<entity>_can_transition`, `ffi_<slot>`), JSON RPC dispatcher (`dispatch_<entity>_rpc`), HTTP endpoint binding (`Server::bind` under `CAP_NET`), and polyglot SDK bindings in `sdk/` (`<stem>.h`, `<stem>_ffi.rs`, `<stem>.d.ts`, `<stem>.wit`). Integration tests verify RPC dispatch and FFI health under `[CCM-TEST-ANCHOR:TRANSPORT_RPC]`.

### Pillar 5: Frontend Moulds & Verification (L4–L5)
Frontend modules follow Codernic `Protocol C-02` governance under `layers/frontend/`:
- **Feature-Sliced Design (FSD)**: Strict hierarchy: `shared` -> `entities` -> `features` -> `widgets` -> `pages`. Cross-slice and upward imports strictly forbidden, enforced via `fsd_oracle`.
- **Atomic Design & Naming**: Single-responsibility components in `kebab-case` directories and file stems. Exactly one top-level export declaration per `.ts`/`.tsx` file.
- **Strict Typing & React Discipline**: Sibling `*.types.ts` contract declarations; zero `React.FC`/`React.FunctionalComponent`, zero `any`, and zero `as unknown`. Ambient `declare namespace JSX` for typed intrinsic elements (`div`, `main`, `section`, `header`, `h2`, `span`, `button`).
- **State & Resilience**: Circuit breaker state machine (`stepCircuitBreaker`) combined with transition sagas (`execute<Entity>TransitionSaga`) refusing state mutations during open breaker status.
- **Argon DLP Frontend Guard**: Fields marked `SecretCredential` in blueprint are omitted from frontend entity models; leaking secret identifiers in frontend triggers immediate DLP veto.
- **Verification Gates**: Rigorous verification via `verify_frontend_fsd` static AST analysis and `tsc --noEmit -p layers/frontend/tsconfig.json` strict type checking.

### Pillar 6: DepGuard & Pirsig AST Complexity Firewall
All generated artifacts and modified files pass the Sovereign Complexity Firewall:
- Maximum 180 lines per file (200 in helonium tools; target <= 170).
- Maximum 34 lines per function/method (target <= 30).
- Zero compiler or clippy warnings (`-D warnings`).
- Zero `todo!()`, `unimplemented!()`, or mock stubs in production paths.
- `cargo deny` ban on banned crates, duplicate dependencies, and unapproved licenses.

### Pillar 7: DNA Framework Sovereign Coder Slot Contract
Autonomous coding agents interact with slots via atomic, bounded modifications:
- `CodeAstProjector`: Emits isolated `BodyExpr` AST fragments strictly `<= 34` LOC.
- Sandboxed Verification: Executes `helonium::check_project`, `helonium::audit_project`, and in-memory JIT tests before commit.
- Failure Mode: Emits `CorticalDecision::ReportMissingTool` on missing capabilities rather than attempting out-of-band workarounds.
