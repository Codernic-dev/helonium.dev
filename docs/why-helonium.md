# Why Helonium?

Modern software faces a compounding triad of structural failures: runaway AI-generated bloat, fragile third-party dependency graphs carrying ambient OS authority, and sluggish multi-minute compiler pipelines. **Helonium v2.0** solves these from first principles—while giving both human engineers and AI systems (such as DNA / RLVR loops) an ultra-fast, verifiable target language.

## 1. Stopping AI Code Rot with Compiler Oracles

Without machine-enforced structure, automated coding agents quickly create giant monolithic files, leave `todo!()` stubs behind, and insert suppression pragmas (`#[allow]`, `eslint-disable`). Helonium turns clean architecture into **hard, non-bypassable compiler passes**:

- **Anti-Monolith File Bound (`O001`)**: Every source file stays `<= 200` lines.
- **Function Length Bound (`O002`)**: Every function stays `<= 40` lines with shallow nesting.
- **Zero-Stub & Anti-Cheat Guards (`O101`, `O201`–`O203`)**: Suppressing linters, `todo!()`, empty bodies, and dummy adapter returns halt compilation immediately.
- **Machine-Guided Partial Synthesis (`??`)**: Instead of faking implementations, agents or developers write typed holes `??`. Sema emits `E0901` with exact expected types and in-scope bindings.

## 2. Supply-Chain Immunity, Secret Sealing & Signed Plugins

- **Zero External Compiler Crates**: Helonium's compiler, standard library (`http`, `ws`, `pg`, `redis`, `crypto`, `json`, `toml`, `csv`, `regex`, `ai`, `simd`), and linker run in 100% pure Rust `std`.
- **Static 11-Bit Capabilities (`O502`)**: No code can touch filesystem, network, database, clock, RNG, or FFI without declaring `#[capabilities(...)]`. A module marked `#[capabilities(pure)]` is statically proven side-effect free.
- **Argon Secret Hygiene (`O501`, `O503`)**: Hardcoded keys trigger `O501`; `Secret<str>` cannot be printed, logged, or serialized (`O503`).
- **Signed `.hplug` v2 Capsules & Fuel Traps**: Dynamic extensions are Ed25519 RFC 8032 signature-checked, executed with deterministic tick/memory limits via `setjmp`/`longjmp`, and isolatable under `HELO_SANDBOX_WORKER`.

## 3. Sovereign Zero-LLVM Backends & BitNet Performance

Instead of wrapping multi-gigabyte LLVM toolchains:

- **Sub-Millisecond Compilation + IR Optimizer**: `ir::opt::optimize_module` runs `mem2reg`, devirtualization (`devirt`), `licm`, `const_cse`, bounds-check elimination (`bce`), loop unrolling (`unroll`), inlining, DCE, and linear-scan register allocation—feeding direct ARM64, x86_64, WASM32, Metal 3, CUDA PTX, WGSL, and SPIR-V emission with DWARF v4 debug info and `<35 KB` static executables.
- **Deterministic RAII Without GC**: Scope-exit and assignment-time drops clean up `Vec`, `Map`, `Set`, `Bytes`, `Tensor`, structs, and temporary RValues deterministically without tracing garbage collection.
- **Lock-Free Compact Types & BitNet b1.58 SIMD**: Native `i8`/`u8`/`i32`/`u32`/`f32` scalars, `&[T]`/`&mut [T]` slices, zero-copy `MmapRegion`/`ShmRegion`, and 4-row unrolled NEON/AVX2 ternary matvec kernels run without per-element mutex overhead.
- **Self-Hosting Sovereignty**: The `selfhost/` compiler bootstraps across Linux x86_64, Linux ARM64, and macOS Apple Silicon Mach-O64 (`BLAKE3(Stage2) == BLAKE3(Stage3)`).

## 4. Native Hexagonal Architecture & Contract Proofs

Helonium makes clean decoupling native syntax via `port`, `service`, `inject`, and `mock`:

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

Design-by-Contract clauses (`requires` / `ensures`) automatically weave across all port implementations (`O402`), while Sema's interval analysis (`O403`) proves valid ranges statically. Hermetic `*.unit.hl` tests reject real I/O (`O307`), and `*.e2e.hl` tests reject mocks (`O308`).

## Comparison Matrix

| Dimension | Helonium v2.0 | Rust | Go | Python / TypeScript |
| :--- | :--- | :--- | :--- | :--- |
| **Capability Sandboxing** | 11-bit static mask + Ed25519 `.hplug` | Ambient OS | Ambient OS | Ambient OS |
| **External Toolchain** | Zero crates / Zero LLVM | Cargo + LLVM | Custom GC runtime | VMs + thousands of packages |
| **AST Quality Bounds** | Enforced `<= 200` / `40` lines | External clippy | External linters | External linters |
| **AI Verification API** | In-memory parallel `VerifyReport` + `??` | CLI cargo check | CLI go vet | CLI tsc / mypy |
| **Native IoC & Contracts** | `port`, `service`, `inject`, `requires`/`ensures` | Traits | Interfaces | Libraries |
| **BitNet b1.58 SIMD** | Native 4-row NEON / AVX2 + persistent pool | Manual crates | ASM / CGo | C/CUDA bindings |

Proceed to [Getting Started](/guide/getting-started) or explore [AI / DNA & RLVR Integration](/guide/ai-dna-and-rlvr).
