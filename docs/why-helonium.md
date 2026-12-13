# Why Helonium?

Modern software faces three recurring problems: codebases growing into unmaintainable monoliths (especially under AI-assisted coding), third-party packages inheriting full OS permissions, and slow multi-minute compiler loops. **Helonium v2.0** solves all three inside the compiler itself.

## In Plain Terms: What Helonium Changes

- **Instead of trusting optional linters**, the compiler enforces small files (`<= 200` lines), short functions (`<= 40` lines), and zero fake placeholders (`todo!()`, silent stubs).
- **Instead of ambient OS access**, functions declare what they touch (`#[capabilities(fs, net, ...)]`) and sensitive values wrapped in `Secret<str>` cannot be printed or serialized.
- **Instead of heavy external toolchains**, a single Rust binary compiles straight to machine code, WebAssembly, or GPU kernels without LLVM.

---

## 1. Stopping Code Rot Inside the Compiler

Without machine-enforced structure, fast iteration often leaves behind huge files, empty stubs, and suppressed warnings (`#[allow]`, `eslint-disable`). Helonium turns maintainability into **hard compiler rules**:

- **File & Function Size Limits (`O001`, `O002`)**: Default `<= 200` lines/file and `<= 40` lines/fn, **configurable per project in `helo.toml`** (`1..=400` and `1..=90`)—so teams can adapt limits without opening the door to unbounded 2,000-line monoliths.
- **Zero-Stub & Anti-Suppression Rules (`O101`, `O201`–`O203`)**: Suppressing checks, `todo!()`, empty bodies, and dummy adapter returns halt compilation immediately.
- **Explicit Work-in-Progress with Typed Holes (`??`)**: Instead of faking implementations, write `??`. Type checking reports `E0901` with the expected type and every in-scope variable.

## 2. Explicit Authority, Sealed Secrets & Signed Plugins

- **Zero External Compiler Crates**: Helonium's compiler, standard library (`http`, `ws`, `pg`, `redis`, `crypto`, `json`, `toml`, `csv`, `regex`, `ai`, `simd`), and linker run in 100% pure Rust `std`.
- **Static 11-Bit Capabilities (`O502`)**: No code can touch files, network sockets, databases, clocks, RNG, or C FFI without declaring `#[capabilities(...)]`. Functions marked `#[capabilities(pure)]` are guaranteed side-effect free.
- **Compile-Time Secret Protection (`O501`, `O503`)**: Hardcoded keys trigger `O501`; `Secret<str>` values cannot be printed, formatted, or JSON-serialized (`O503`).
- **Signed `.hplug` Plugins & Resource Traps**: Dynamic plugins are Ed25519 signature-checked and execute under deterministic tick/memory limits and optional OS worker isolation.

## 3. Direct Zero-LLVM Backends & Native Performance

Instead of wrapping multi-gigabyte LLVM toolchains:

- **Sub-Millisecond JIT & IR Optimizer**: `ir::opt::optimize_module` runs SSA promotion (`mem2reg`), devirtualization, loop-invariant code motion, bounds-check elimination, unrolling, inlining, and register allocation—emitting ARM64, x86_64, WASM32, Metal 3, CUDA PTX, WGSL, and SPIR-V directly into small (`<35 KB`) binaries.
- **Deterministic Memory Cleanup Without GC**: Scope-exit and reassignment drops free `Vec`, `Map`, `Set`, `Bytes`, `Tensor`, and structs deterministically with no garbage collector pauses.
- **SIMD & Shared-Memory Primitives**: Fixed-width numeric types (`i8`/`u8`/`i32`/`u32`/`f32`), `&[T]`/`&mut [T]` slices, zero-copy `MmapRegion`/`ShmRegion`, and unrolled NEON/AVX2 ternary matrix kernels run cleanly without global locks.
- **Self-Hosting Compiler**: The `selfhost/` subset bootstraps itself on Linux x86_64, Linux ARM64, and macOS Apple Silicon (`BLAKE3(Stage2) == BLAKE3(Stage3)`).

## 4. Built-In Clean Architecture & Contracts

Helonium makes dependency inversion first-class syntax via `port`, `service`, `inject`, and `mock`:

```hl
#[capabilities(db, stdio)]
pub port AccountPort {
    fn find_balance(&self, id: i64) -> Result<i64, str>
        requires id > 0
        ensures result.is_ok();
}

#[capabilities(db, stdio)]
pub service TransferService {
    inject account_repo: &AccountPort,
}

impl TransferService {
    pub fn transfer(&self, from: i64, amount: i64) -> Result<i64, str>
        requires from > 0 && amount > 0
    {
        let balance = self.account_repo.find_balance(from)?;
        if balance < amount {
            return Err("Insufficient funds");
        }
        log::info("Transfer approved");
        Ok(balance - amount)
    }
}
```

Design-by-Contract clauses (`requires` / `ensures`) automatically apply across all port implementations (`O402`), while static interval analysis (`O403`) proves valid ranges at compile time. Isolated unit tests (`*.unit.hl`) forbid real I/O (`O307`), and end-to-end tests (`*.e2e.hl`) forbid mocks (`O308`).

## Comparison Matrix

| Dimension | Helonium v2.0 | Rust | Go | Python / TypeScript |
| :--- | :--- | :--- | :--- | :--- |
| **Capability Sandboxing** | 11-bit static mask + Ed25519 `.hplug` | Ambient OS | Ambient OS | Ambient OS |
| **External Toolchain** | Zero crates / Zero LLVM | Cargo + LLVM | Custom GC runtime | VMs + large package trees |
| **Structural Limits** | Compiler-enforced `<= 200` / `40` lines | External clippy | External linters | External linters |
| **AI Verification API** | In-memory parallel verification + `??` | CLI cargo check | CLI go vet | CLI tsc / mypy |
| **Native IoC & Contracts** | `port`, `service`, `inject`, `requires`/`ensures` | Traits | Interfaces | Libraries |
| **Ternary SIMD** | Native NEON / AVX2 kernels built in | Manual crates | ASM / CGo | C/CUDA bindings |

Next: [Download v2.0.0](/guide/download) or follow the [Getting Started (5-Min Tour)](/guide/getting-started).
