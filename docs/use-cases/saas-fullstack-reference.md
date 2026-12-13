# Fullstack SaaS Reference Application (`examples/saas_platform`)

Beyond isolated single-file examples, [`examples/saas_platform/`](https://github.com/Codernic-dev/helonium.dev/tree/main/examples/saas_platform) demonstrates a multi-module fullstack application built and audited continuously in CI:

* **Backend (`backend/`, `17` modules, `485` LOC)**
  * **Ports**: `UserRepoPort` (`save_user`, `user_role`, `check_password_hash`, `project_count`, `create_project`), `SessionPort`, `NotifierPort`
  * **Pure Domain (`src/domain/`)**: `rbac.hl` (`#[pure]` role checks for `admin` / `member` / `viewer`) and `auth_service.hl` (`Secret<str>` authentication via `expose_for_auth()`, `requires` preconditions, zero direct I/O)
  * **Adapters (`src/adapters/`)**: `DbUserRepo` (`Db::open` SQL + KV persistence), `MemSessionStore`, `http_api.hl` REST endpoints (`/health`, `/api/projects`, `/api/billing/check`)
  * **3-Tier Tests**: `tests/unit/saas_auth.unit.hl`, `tests/integ/saas_db_api.integ.hl`, `tests/e2e/saas_flow.e2e.hl`
* **Frontend (`frontend/`, Helonium UI -> React/TSX)**
  * XML blueprints (`ui/blueprints/welcome.xml`, `ui/blueprints/saas_console.xml`) compiled via `helo ui assemble --write --build` into `9` typed React/TSX files in `src/generated-ui/` sealed with BLAKE3 anti-drift verification (`O701`–`O708`).

## Verified Audit Metrics

| Check | Command | Measured Result |
| :--- | :--- | :--- |
| Typecheck & Oracles | `helo check examples/saas_platform/backend --json` | `ok: true` (`1.81 ms`, `3` ports, `2` services, `9` contracts, max file `66` LOC) |
| Full Architecture Audit | `helo oracle examples/saas_platform/backend` | `PASS` (`2.51 ms`, `193,223 lines/s`, max file `87` / max fn `22` LOC) |
| 3-Tier JIT Test Suite | `helo test examples/saas_platform/backend --all` | `6 passed; 0 failed` in `3.05 ms` |
| Native Execution | `helo run examples/saas_platform/backend` | `exit status: 0` in `1.92 ms` |
| Frontend UI Verify | `helo ui verify . --json` (`frontend/`) | `{"ok":true,"diagnostics":[]}` (`9` generated TSX/TS files) |
