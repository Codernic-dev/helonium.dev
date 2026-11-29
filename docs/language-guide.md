# Helonium Language Guide (Public Reference)

Helonium (`.hl`) is a statically typed systems programming language engineered for verifiable software and deterministic AI-assisted workflows.

## 1. Type System & Memory Ownership

- **Scalar types**: `i8`, `u8`, `i16`, `u16`, `i32`, `u32`, `i64`, `u64`, `isize`, `usize`, `f32`, `f64`, `bool`, `str`, `()`.
- **Ownership & Borrowing**: Linear move semantics for owned buffers and handles (`Bytes`, `Vec<T>`, `Map<K, V>`, `Set<T>`, `Secret<str>`), with non-lexical borrows (`&T`, `&mut T`, `&[T]`, `&mut [T]`).
- **Algebraic & Generic Types**: `Option<T>`, `Result<T, E>`, user-defined `struct` / `enum` generics (`struct Pair<A, B>`, `fn id<T>(x: T) -> T`).

## 2. Design-by-Contract

Preconditions (`requires`) and postconditions (`ensures`) are first-class syntax placed after the return type and before the body (or `;` in a `port` signature):

```hl
#[capabilities(pure)]
pub fn apply_discount(price_cents: i64, bps: i64) -> i64
    requires price_cents >= 0 && bps >= 0 && bps <= 5000
    ensures result >= 0 && result <= price_cents
{
    price_cents - (price_cents * bps) / 10_000
}
```

## 3. Hexagonal Architecture Primitives

Helonium enforces clean dependency boundaries natively in the language:

- `port`: Abstract capability boundary with contract clauses.
- `service`: Domain coordinator injecting `&Port` / `&mut Port` dependencies via `inject`.
- `mock`: Deterministic test double strictly isolated to test targets and blocked from production builds.

```hl
pub port AccountStore {
    fn balance(&self, id: i64) -> Result<i64, str>
        requires id > 0
        ensures result >= 0;
}

pub service BillingService {
    inject store: &AccountStore,
}
```

## 4. Capabilities & Secret Protection

- Declare side-effect boundaries explicitly via `#[capabilities(pure | fs, net, db, ui, sys, ...)]`.
- Wrap credentials in `Secret<str>` to prevent accidental logging, stringification, or JSON serialization at compile time.

## 5. AI-Native Developer Loop

- **Typed Holes (`??`)**: Place `??` in any expression position to query the compiler for the exact `expected_type` and `in_scope` bindings.
- **Machine-Readable Diagnostics**: `helo check --json` and `helo lsp` deliver structured diagnostics for automated verification loops.

## 6. Essential CLI Commands

```bash
helo check [path] [--json]       # Typecheck, ownership, contracts, and architecture checks
helo test [path] --all [--json]  # Run isolated unit, integration, and end-to-end tests
helo fmt [path] [--check]        # Deterministic canonical formatting
helo build [path] -o out         # Compile native or WebAssembly artifacts
helo ui build [path] [--json]    # Compile contract-driven UI modules
helo lsp                         # Start Language Server Protocol endpoint
```
