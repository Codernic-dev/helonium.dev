# Helonium UI (`helo ui`) — Step-by-Step Guide

## 1. What Is Helonium UI in 30 Seconds?

**Helonium UI** is a typed UI compiler built into `helo`. Instead of letting developers or AI coding agents write inconsistent JSX, inline hex colors (`#3b82f6`), unaccessible buttons, or direct `fetch()` calls inside UI views, you compose UI modules in `ui/`:

```text
  XML/JSON Blueprint or .hl UI module (in ui/)
        │
        ▼   Checks layers, design tokens, A11y, state exhaustiveness (O701–O708)
  helo ui assemble / build
        │
        ▼   Emits clean, read-only code sealed with a BLAKE3 integrity hash
  src/generated-ui/   (.tsx + .types.ts   or   app.wasm.b64 + app.mjs)
```

Your host React/TypeScript or browser app imports the generated components from `src/generated-ui/`, while `helo ui verify` guarantees nobody manually edited the generated files or bypassed design tokens.

---

## 2. 5-Minute Walkthrough (`react-ts`)

Every command below is verified against `helo` v2.2.0:

### Step 1 — Initialize a UI Workspace

```bash
helo ui init my-ui --target react-ts
cd my-ui
```

This scaffolds:
- `ui-registry.json`: Catalog of your reusable UI components ("bricks") and design-system package.
- `codernic-manifest.json`: Starter project manifest configuring `"target": "react-ts"` and `"design_system"`.
- `ui/widgets/header_banner.hl` & `ui/pages/home_page.hl`: Starter typed Helonium UI components.
- `ui/blueprints/welcome.xml`: Starter declarative XML blueprint.
- `ui/AGENTS.md`: Compact workspace instructions for AI coding agents.

### Step 2 — Inspect the Catalog & Rules

```bash
helo ui guide --json
helo ui catalog --json
```

`guide --json` returns the allowed FSD layers, active UI checks (`O701`–`O708`), and registered bricks from `ui-registry.json`.

### Step 3 — Assemble an XML Blueprint and Compile to `src/generated-ui/`

```bash
helo ui assemble ui/blueprints/welcome.xml --write --build --json
```

This converts `ui/blueprints/welcome.xml` into `ui/widgets/welcome_card.hl`, checks all UI components against `O701`–`O708`, and emits typed TypeScript/React artifacts into `src/generated-ui/` (`header_banner.tsx`, `welcome_card.tsx`, `home_page.tsx`, `.types.ts`, `shared/async-state.types.ts`, `shared/helonium-ui-runtime.d.ts`, `tsconfig.generated.json`).

### Step 4 — Verify No Manual Tampering

```bash
helo ui verify --json
# {"ok":true,"diagnostics":[]}
```

If anyone edits a file inside `src/generated-ui/` directly instead of regenerating from `ui/`, `helo ui verify` fails immediately with `O708`.

---

## 3. Connecting Your Own Design System (`ui-registry.json`)

The starter `ui-registry.json` defaults `"design_system"` to `"@codernic/design-system"`, so generated `.tsx` files emit `import { tokens } from "@codernic/design-system";`. Point Helonium UI at your own React/TypeScript tokens and components with `sync-registry`:

```bash
helo ui sync-registry \
  --design-system ./src/design-system \
  --components ./src/components \
  -o ui-registry.json
```

Or change `"design_system"` in `ui-registry.json` (for example `"@/design-system"`), then re-run `helo ui build --target react-ts`.

---

## 4. Blueprints & Targets

Helonium UI lowers validated components to canonical JSON IR (`helo-ui-ir/v1`), inspectable via `helo ui ir --json`, and emits:
- **`react-ts`**: Typed `.tsx`, `.types.ts`, Redux Toolkit `.slice.ts` (`#[state_machine]`), Redux-Saga `.saga.ts` (`#[effect_port]` + `#[circuit_breaker]`), `shared/async-state.types.ts`, and `tsconfig.generated.json`.
- **`wasm32-web`**: `app.wasm.b64`, `app.mjs`, and `app.ui-bridge.hl` mounting via `ui::mount` / `ui::el`.
- **`--emitter <exe|.hplug>`**: External binaries or signed `.hplug` plugins reading `helo-ui-ir/v1` JSON on `stdin` and returning `{ "files": [{ "rel_path", "content" }], "diagnostics": [] }`.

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

Built-in tokens and `VNode` constructors live in `packages/helo-ui/` (`ColorToken`, `SpaceToken`, `RadiusToken`, `FontSizeToken`, `FontWeightToken`, `ShadowToken`, `TransitionToken`, `StyleSpec`, `A11yProps`, `AsyncState<T, E>`, `CircuitBreakerSpec`).

## 5. Deep Dive: FSD Layers & Static Checks (`O701`–`O708`)

Imports must flow strictly downward (`app -> pages -> widgets -> features -> entities -> shared`), enforced by `O701`:

| Layer | Path Pattern | Rank | Role |
| :--- | :--- | :---: | :--- |
| **Shared** | `ui/shared/` (`*.atom.hl`, `*.shared.hl`) | `0` | Tokens, base primitives, low-level atoms |
| **Entities** | `ui/entities/` (`*.entity.hl`) | `1` | Domain-aligned UI models and cards |
| **Features** | `ui/features/` (`*.feature.hl`, `*.molecule.hl`) | `2` | User interactions (no sibling imports) |
| **Widgets** | `ui/widgets/` (`*.widget.hl`, `*.organism.hl`) | `3` | Composite UI blocks (no sibling imports) |
| **Pages** | `ui/pages/` (`*.page.hl`, `*.template.hl`) | `4` | Route-level compositions |
| **App** | `ui/app/` (`*.app.hl`) | `5` | Root shell, providers, routing |

## 6. Static UI Checks (`O701`–`O708`)

- **`O701` (FSD Layer Discipline)**: Enforces downward imports and blocks cross-slice sibling imports in `features/` and `widgets/`.
- **`O702` (No Brick Reinvention)**: Blocks raw `ui::el(...)` outside `shared/`/`atoms/` and rejects local reinvention of registered `ui-registry.json` bricks.
- **`O703` (Zero Magic CSS)**: Rejects hardcoded hex colors, `rgb()`/`hsl()`, raw dimensions (`px`, `rem`, `em`, `vh`, `vw`), and inline `style` attributes.
- **`O704` (Pure Views)**: Confines `#[component]` views to `pure`/`ui` capabilities (blocks `http::`, `fs::`, `db::`, `ai::`, `sys::`, `extern "C"`).
- **`O705` (Exhaustive State Machines)**: Forbids `_ =>` catch-all wildcards when matching `AsyncState<T, E>` or `#[state_machine]` enums.
- **`O706` (Mandatory Accessibility)**: Requires non-empty `A11yProps` (`aria_label` or `alt`) on `button`, `input`, `link`, `modal`, and `image`.
- **`O707` (Component Export Contract)**: Enforces a single public component or state-machine export per UI module, explicit `-> VNode` return type, and explicit `*Props` parameter.
- **`O708` (BLAKE3 Anti-Drift)**: Verifies `@generated by helo-ui — DO NOT EDIT (blake3: ...)` stamps on all emitted files.

## 6. CLI Quick Reference

```bash
helo ui init <dir> [--target react-ts|wasm32-web] [--emitter <path>]
helo ui guide --json
helo ui catalog [--level atom|molecule|organism] [--search <q>] --json
helo ui assemble <blueprint.xml|json> --write --build [--json]
helo ui sync-registry --design-system <dir> --components <dir> [-o ui-registry.json]
helo ui build [path] [--target ...] [--emitter <path|.hplug>] [-o <out_dir>] [--json]
helo ui verify [path] [-o <out_dir>] [--json]
helo ui ir [path] [--json]
```
