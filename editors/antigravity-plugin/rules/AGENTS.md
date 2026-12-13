# Helonium (.hl) Always-On Rules

When reading, creating, or modifying `.hl` files or Helonium compiler code:

1. **Recognize `.hl` as Helonium v2.0** — a statically typed, Rust-inspired systems & AI-native language with linear ownership, NLL borrows, Design-by-Contract (`requires` / `ensures`), hexagonal primitives (`port`, `service`, `inject`, `mock`), capabilities (`#[capabilities(...)]`), and BitNet SIMD kernels (`#[kernel]`, `simd::ternary_matvec`).
2. **Place `requires` and `ensures` AFTER `-> ReturnType` and BEFORE `{` (or `;` on `port` methods)** — never above `fn`.
3. **Respect Structural Bounds**: keep `.hl` and compiler `.rs` files `<= 200` LOC/file and functions `<= 40` LOC/fn (configurable via `helo.toml`). Never insert forbidden suppression attributes (`#[allow]`, `#[ignore]`).
4. **Enforce Hexagonal Purity (`O304`)**: keep `domain/` free of direct `fs::`, `http::`, `db::`, `ai::`, or console I/O; communicate through `port` contracts and `inject` fields in `service` structs. Keep mocks in `*.mock.hl` (`mock Name for Port`).
5. **Protect Secrets (`O501`–`O503`)**: always wrap credentials in `Secret<str>` (`argon::secret_env(...)`) and never pass `Secret<str>` to `println` or `#[derive(Json)]`.
6. **Use `helo check --json` / `helo oracle` / `helo test --all` / `helo fmt`** to verify changes (`cargo run --bin helo -- ...` when inside the compiler repo).
7. **Always Use Helonium UI for Frontend Work (`O701`–`O708`)**: Whenever creating or modifying UI in a Helonium project, start with `helo ui guide --json` and `helo ui catalog --json`, compose registered bricks via XML/JSON blueprints (`helo ui assemble <bp.xml> --write --build`), and verify with `helo ui verify --json`. Never hand-edit `src/generated-ui/` or reinvent registered `ui-registry.json` bricks.
