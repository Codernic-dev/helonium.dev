# Reproducible Benchmarks (v2.0.0)

Every performance figure cited in the Helonium documentation is measured from the exact commands and binaries in the repository—never synthetic estimates. You can reproduce every number below directly from a fresh clone of [`Codernic-dev/helonium.dev`](https://github.com/Codernic-dev/helonium.dev).

## Test Environment (Reference Run)

- **Compiler**: `helo v2.0.0` (`cargo build --release --bin helo`, zero external crates)
- **Architecture**: Linux `x86_64`
- **Date**: December 2026 (`v2.0.0` release binary)

---

## 1. Compiler Throughput (`helo bench loc --json`)

Measures full lexing, parsing, semantic & NLL borrow checking, IR lowering, and native `x86_64` ELF code generation across a **20,000-line benchmark program**:

```bash
helo bench loc --json
```

Observed output:

```json
{
  "loc": 20000,
  "actual_lines": 20000,
  "total_ms": 57.926,
  "lines_per_sec": 345271,
  "lex_ms": 1.799,
  "parse_ms": 1.799,
  "sema_borrow_ms": 12.221,
  "ir_lower_ms": 33.989,
  "codegen_ms": 7.260,
  "binary_bytes": 1336717
}
```

- **Throughput**: **345,271 lines/sec** (`57.9 ms` total for 20,000 LOC end-to-end).

---

## 2. Release AOT Binary Size (`examples/showcase.hl`)

Because Helonium compiles directly to ELF / Mach-O / PE without embedding LLVM, garbage collectors, or C runtimes (and applies reachability tree-shaking), standalone executables stay tiny:

```bash
helo build examples/showcase.hl --release -o /tmp/showcase
wc -c /tmp/showcase
```

Observed output:

- **Compile time**: `0.56 ms` (`148,322 lines/s`)
- **Executable size**: **`4,643 bytes` (`4.5 KB`)** standalone Linux `x86_64` ELF binary (`kept 6/6 fns, 121/121 B rodata`).

---

## 3. Ternary SIMD Kernel vs. Scalar Rust (`helo bench kernels --json`)

Measures unrolled SIMD ternary matrix-vector multiplication (`simd::ternary_matvec`, `256 x 1024`, `50` iterations) against the compiler's built-in scalar Rust reference loop:

```bash
helo bench kernels --json
```

Observed output:

```json
{
  "rows": 256,
  "cols": 1024,
  "threads": 4,
  "iters": 50,
  "helo_1t_ms": 0.528,
  "helo_1t_gops": 24.824,
  "helo_par_ms": 2.014,
  "helo_par_gops": 6.508,
  "rust_ref_ms": 6.403,
  "rust_ref_gops": 2.047,
  "speedup_vs_ref": 12.13
}
```

- **Single-thread SIMD**: **`0.528 ms`** (`24.824 GOPS`) vs. **`6.403 ms`** scalar Rust reference (**`12.13x` speedup** on `256x1024`). *(Note: for small `256x1024` matrices, thread-pool wake overhead outweighs parallelism, so single-threaded execution is faster; multi-thread scaling applies to larger weight matrices.)*

---

## Reproduce on Your Machine

```bash
git clone https://github.com/Codernic-dev/helonium.dev
cd helonium.dev
cargo build --release --bin helo

./target/release/helo bench loc --json
./target/release/helo bench kernels --json
./target/release/helo build examples/showcase.hl --release -o /tmp/showcase && ls -lh /tmp/showcase
```
