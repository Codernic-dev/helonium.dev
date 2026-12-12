# Helonium UI (`helo ui`) — Brick-First Agentic Frontend

Helonium UI extends Helonium v2.0 (`.hl`) into a **compiled Single Source of Truth (SSOT)** frontend backbone. Instead of letting coding agents emit ad-hoc HTML, inline CSS, or inconsistent React/TSX boilerplate, Helonium UI enforces **Brick-First assembly**, Feature-Sliced Design (FSD) boundaries, design-token discipline, and static frontend oracles (`O701`–`O708`) before lowering to canonical `UiModuleIr` (`helo-ui-ir/v1`).

## 1. Brick-First Workflow

1. **Discover registered bricks & tokens**:
   ```bash
   helo ui guide --json
   helo ui catalog --json
   ```
   Inspect `ui-registry.json` and `packages/helo-ui/` tokens (`ColorToken`, `SpaceToken`, `RadiusToken`, `ShadowToken`).
2. **Compose via XML or JSON Blueprint**:
   Declare component trees with `<brick use="..." a11y="..." />` rather than reinventing atoms or raw DOM nodes.
3. **Assemble & Build**:
   ```bash
   helo ui assemble <blueprint.xml> --write --build --json
   ```
4. **Verify Oracles & Anti-Drift**:
   ```bash
   helo ui verify --json
   ```

## 2. Two-Axis Decoupling & Emitted Artifacts

- **$N$ Pluggable Emitters**: Built-in targets or any external executable / signed `.hplug` capsule reading `UiModuleIr` (`helo-ui-ir/v1`) JSON on `stdin` and returning `{ "files": [{ "rel_path", "content" }], "diagnostics": [] }`:
  - **`react-ts`**: Emits `.tsx`, `.types.ts`, Redux Toolkit `.slice.ts` (`#[state_machine]`), Redux-Saga `.saga.ts` (`#[effect_port]` + `#[circuit_breaker]`), `shared/async-state.types.ts`, and `tsconfig.generated.json`.
  - **`synetics`**: Emits `.syn`, `.types.ts`, `.signal.ts`, and `.resource.ts`.
  - **`wasm32-web`**: Emits `app.wasm.b64`, `app.mjs`, and `app.ui-bridge.hl` mounting via `ui::mount` / `ui::el`.
  - **`--emitter <exe|.hplug>`**: Delegates emission to external binaries or Ed25519-signed `.hplug` sandbox capsules.
- **$M$ Declarative Design Systems**: Bound via `ui-registry.json` (`helo ui sync-registry`) without writing custom compiler emitters.

## 3. XML / JSON Blueprints & Official `helo-ui` Package

Blueprints accept `<component>` (or JSON equivalents) with `<props>`, `<tree>`, `<brick use="..." a11y="..." />`, `<card>`, `<stack>`, `<row>`, `<button>`, `<input>`, `<link>`, `<modal>`, `<image>`, `<slot>`, `requires`, `slice`, and `layer`:

```xml
<component name="order_card" level="organism" layer="widgets" slice="orders" requires="props.title.len() &gt; 0">
  <props><prop name="title" type="str"/></props>
  <tree>
    <card style="card_surface">
      <stack style="plain">
        <text expr="props.title" color="Neutral900"/>
        <brick use="Button" a11y="Submit order"/>
      </stack>
    </card>
  </tree>
</component>
```

The official `packages/helo-ui/` library provides closed token enums (`ColorToken`, `SpaceToken`, `RadiusToken`, `FontSizeToken`, `FontWeightToken`, `ShadowToken`, `TransitionToken`), `AsyncState<T, E>`, `CircuitBreakerSpec`, `StyleSpec`, `A11yProps` (contract-checked with `requires`), and typed `VNode` constructors (`stack`, `row`, `text`, `button`, `button_action`, `link`, `input`, `input_bound`, `badge`, `card`, `modal`, `image`, `slot`, `extern_mount`, `brick`), plus attributes `#[component(...)]`, `#[state_machine]`, `#[effect_port]`, `#[circuit_breaker(...)]`, and `#[extern_component(pkg="...", symbol="...")]`.

## 4. FSD / Atomic Layer Hierarchy

Imports must flow strictly downward (`app -> pages -> widgets -> features -> entities -> shared`), enforced by `O701`:

| Layer | Path Pattern | Rank | Role |
| :--- | :--- | :---: | :--- |
| **Shared** | `ui/shared/` (`*.atom.hl`, `*.shared.hl`) | `0` | Tokens, base primitives, low-level atoms |
| **Entities** | `ui/entities/` (`*.entity.hl`) | `1` | Domain-aligned UI models and cards |
| **Features** | `ui/features/` (`*.feature.hl`, `*.molecule.hl`) | `2` | User interactions (no sibling imports) |
| **Widgets** | `ui/widgets/` (`*.widget.hl`, `*.organism.hl`) | `3` | Composite UI blocks (no sibling imports) |
| **Pages** | `ui/pages/` (`*.page.hl`, `*.template.hl`) | `4` | Route-level compositions |
| **App** | `ui/app/` (`*.app.hl`) | `5` | Root shell, providers, routing |

## 5. Frontend Oracles (`O701`–`O708`)

- **`O701` (FSD Layer Discipline)**: Enforces downward imports and blocks cross-slice sibling imports in `features/` and `widgets/`.
- **`O702` (No Brick Reinvention)**: Blocks raw `ui::el(...)` outside `shared/`/`atoms/` and rejects local reinvention of registered `ui-registry.json` bricks.
- **`O703` (Zero Magic CSS)**: Rejects hardcoded hex colors, `rgb()`/`hsl()`, raw dimensions (`px`, `rem`, `em`, `vh`, `vw`), and inline `style` attributes.
- **`O704` (Pure Views)**: Confines `#[component]` views to `pure`/`ui` capabilities (blocks `http::`, `fs::`, `db::`, `ai::`, `sys::`, `extern "C"`).
- **`O705` (Exhaustive State Machines)**: Forbids `_ =>` catch-all wildcards when matching `AsyncState<T, E>` or `#[state_machine]` enums.
- **`O706` (Mandatory Accessibility)**: Requires non-empty `A11yProps` (`aria_label` or `alt`) on `button`, `input`, `link`, `modal`, and `image`.
- **`O707` (Protocol C-02)**: Enforces a single public component/state-machine export per UI module, explicit `-> VNode` return type, and explicit `*Props` parameter.
- **`O708` (BLAKE3 Anti-Drift)**: Verifies `@generated by helo-ui — DO NOT EDIT (blake3: ...)` stamps on all emitted files.

## 6. CLI Quick Reference

```bash
helo ui init <dir> [--target react-ts|synetics|wasm32-web] [--emitter <path>]
helo ui guide --json
helo ui catalog --json
helo ui assemble <blueprint.xml> --write --build [--json]
helo ui sync-registry --design-system <dir> --components <dir> [-o ui-registry.json]
helo ui build [path] [--target ...] [--emitter <path|.hplug>] [-o <out_dir>] [--json]
helo ui verify [path] [-o <out_dir>] [--json]
helo ui ir [path] [--json]
```
