# Helonium Fullstack SaaS Reference (`examples/saas_platform`)

Complete Clean-Architecture backend + Helonium UI React/TSX frontend demonstrating:

- **Backend (`backend/`)**: Hexagonal IoC (`UserRepoPort`, `SessionPort`, `SaasAuthService`), `#[pure]` RBAC matrix (`admin` / `member` / `viewer`), `Secret<str>` auth verification (`O501`–`O503`), `Db` SQL/KV persistence, HTTP/1.1 REST route dispatch, and 3-tier tests (`unit` / `integ` / `e2e`).
- **Frontend (`frontend/`)**: Helonium UI (`helo ui`) XML blueprints compiled into type-checked React/TSX components in `src/generated-ui/` and sealed with BLAKE3 anti-drift verification (`O701`–`O708`).
- **Container (`Dockerfile`)**: Multi-stage/slim deployment layout for the compiled binary.

## Verify Locally

```bash
helo check examples/saas_platform/backend --json
helo oracle examples/saas_platform/backend
helo test examples/saas_platform/backend --all
helo run examples/saas_platform/backend
(cd examples/saas_platform/frontend && helo ui build --target react-ts --json && helo ui verify . --json)
```
