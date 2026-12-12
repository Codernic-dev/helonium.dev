# Native Backends, DWARF v4 & Multi-Arch Self-Hosting

Helonium compiles directly from typed IR to native machine code, W^X JIT buffers, and GPU kernels with **zero LLVM and zero external linker dependencies**.

## 1. Optimization Pipeline & Native Codegen

Before machine emission, `ir::opt::optimize_module` runs `mem2reg`, devirtualization (`devirt`), loop-invariant code motion (`licm`), constant folding / CSE (`const_cse`), bounds-check elimination (`bce`), loop unrolling & peepholes (`unroll`), function inlining (`inline`), and dead code elimination (`dead`), followed by **linear-scan register allocation**:

| Target Architecture | Formats Emitted | Vector / ABI Features |
| :--- | :--- | :--- |
| **x86_64** | ELF64, Mach-O64, PE/COFF | System V AMD64, MS x64, direct AVX2 BitNet SIMD |
| **ARM64 (AArch64)** | ELF64, Mach-O64 | AAPCS64, Apple Silicon ABI, direct NEON 4-row BitNet SIMD |
| **Wasm32** | `.wasm` | MVP + DOM/Canvas UI host bridge |
| **GPU (`#[kernel]`)** | Metal (`metal`), CUDA PTX (`cuda-ptx`), SPIR-V (`spirv`), WGSL (`wgsl`) | Zero-I/O pure compute dispatch (`O601`–`O602`) |

## 2. DWARF v4 & Mach-O Debug/CodeSign Emission (`os_abi`)

The freestanding `os_abi` linker emits complete object and executable structures without calling `ld` or `lld`:

- **DWARF v4 Line Tables & Symbols**: Populates `ir::populate_ir_debug_locs` into ELF `.debug_line` / `.symtab` and Mach-O `__DWARF` / `LC_SYMTAB` sections for native stack traces and debugger line mapping.
- **macOS Code Signing (`LC_CODE_SIGNATURE`)**: Generates compliant ad-hoc SHA-256 Mach-O code directories automatically on Apple Silicon ARM64.
- **Zero-RT Downgrade**: Applications without dynamic runtime hooks compile to freestanding `<35 KB` executables.

## 3. W^X JIT Guard Pages

For `helo run` and in-memory unit verification (`verify_source_in_memory`):
1. Machine code is written into RW-only pages, patched via internal relocation tables, and sealed via `mprotect(PROT_READ | PROT_EXEC)` + instruction cache invalidation.
2. Surrounding unreadable guard pages catch out-of-bounds JIT stack/arena accesses deterministically.

## 4. Multi-Arch Triple-Bootstrap (`selfhost/`)

The self-hosted compiler in `selfhost/` implements its own lexer, parser, AST, and native emitters targeting:
- **Linux x86_64 ELF64** (`emit_x64.hl`, `emit_elf64.hl`)
- **Linux ARM64 ELF64** (`emit_arm64.hl`, `emit_arm64_*.hl`, `emit_elf64.hl`)
- **macOS Apple Silicon ARM64 Mach-O64** (`emit_arm64.hl`, `emit_macho64.hl`, `emit_macho_sha256.hl`)

Triple-bootstrap certification verifies byte-for-byte determinism across self-compilation stages:

$$\text{BLAKE3}(\text{Stage 2}) \equiv \text{BLAKE3}(\text{Stage 3})$$
