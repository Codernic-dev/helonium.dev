# Reproducible Benchmarks (v2.0.0)

Every performance figure on this page was executed directly on real hardware using [`benchmarks/comp/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/comp) and `helo v2.0.0`. Both strengths and trade-offs vs. LLVM, GCC, and Go are reported transparently.

## Test Environment

- **CPU**: AMD Ryzen 9 9950X3D (16-core / 32-thread `x86_64`)
- **Compilers**:
  - `helo v2.0.0` (`--release`, zero external dependencies, zero LLVM)
  - `rustc 1.99.0-nightly` (`-C opt-level=3 -C target-cpu=native`, LLVM backend)
  - `gcc 16.2.1` (`-O3 -march=native`)
  - `go 1.27.5` (`-ldflags="-s -w"`)
- **Methodology**: 5 runs per binary; internal monotonic nanosecond timers exclude process spawn overhead. `strip` is executed symmetrically across **every** toolchain (including Helonium AOT hosted binaries; minimal sectionless ELFs like `examples/showcase.hl` are emitted pre-stripped at `4,643 B`).

---

## 1. Fair AOT Comparison (`Helonium` vs. `Rust -O3` vs. `GCC -O3` vs. `Go`)

Reproduce all rows below directly from a clean clone:

```bash
./benchmarks/comp/run_benchmarks.sh
```

| Benchmark | Toolchain | Cold Compile | Stripped Binary | Median Exec Time | Notes |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **`fib42`** (recursive) | **Helonium AOT** | **7.74 ms** | 15,739,072 B | 1001.499 ms | Links full static runtime for `time::` + `println` |
| `fib42` (recursive) | Rust (`rustc -O3`) | 49.49 ms | 356,744 B | **437.257 ms** | LLVM aggressive recursion/inlining |
| `fib42` (recursive) | C (`gcc -O3`) | 53.23 ms | 14,512 B | 444.766 ms | Dynamically linked `libc` |
| `fib42` (recursive) | Go (`go build`) | 91.65 ms | 1,519,608 B | 770.372 ms | Go static runtime |
| **`loop200m`** (200M iters) | **Helonium AOT** | **7.96 ms** | 15,739,072 B | 696.523 ms | Within ~10–18% of Go / LLVM `-O3` |
| `loop200m` (200M iters) | Rust (`rustc -O3`) | 42.38 ms | 357,320 B | 588.713 ms | LLVM `-O3` |
| `loop200m` (200M iters) | C (`gcc -O3`) | 24.46 ms | 14,512 B | **521.091 ms** | GCC `-O3` |
| `loop200m` (200M iters) | Go (`go build`) | 56.37 ms | 1,519,608 B | 629.610 ms | Go 1.27 |

### Multi-Size Packed Ternary MatVec (`simd::ternary_matvec` vs. Auto-Vectorized LUT `-O3`)

Comparing 2-bit packed ternary matrix-vector multiplication (`matvec.hl` vs. LUT-decoded slice chunks in `matvec.rs` with `rustc -C opt-level=3 -C target-cpu=native` and `matvec.c` with `gcc -O3 -march=native`) across three matrix sizes:

| Toolchain | Cold Compile | `256×1024` (400 iters) | `1024×2048` (50 iters) | `2048×4096` (20 iters) |
| :--- | ---: | ---: | ---: | ---: |
| **Helonium AOT (`simd::ternary_matvec`)** | **7.37 ms** | **4.347 ms** | **4.348 ms** | **6.934 ms** |
| **Rust (`rustc -O3 -C target-cpu=native`)** | 104.02 ms | 13.623 ms | 14.122 ms | 21.753 ms |
| **C (`gcc -O3 -march=native`)** | 64.07 ms | 25.027 ms | 24.225 ms | 38.566 ms |

**Key Takeaways**:
- Helonium's zero-LLVM compiler builds AOT binaries in **7.3–8.0 ms** (5×–14× faster than `rustc -O3` on single files, 3×–8× faster than `gcc -O3`).
- On scalar loop workloads (`loop200m`), Helonium reaches within **~10–18%** of Go and Rust `-O3`, while LLVM/GCC remain ~2.3× faster on deep uninlined recursion (`fib42`).
- On packed 2-bit ternary weights (`matvec`), Helonium's dedicated SIMD intrinsic sustains a **~3.1×** speedup over `rustc -C opt-level=3 -C target-cpu=native` LUT auto-vectorization across all three tested matrix sizes (`matvec` measures two specialized kernel approaches rather than isolating scalar codegen alone).

---

## 2. Binary Sizes: Pure Standalone vs. Full Runtime

- **Pure / Minimal Stdlib Binary (`examples/showcase.hl`)**:
  `helo build examples/showcase.hl --release` compiles in **`0.56 ms`** to a **`4,643-byte` (`4.5 KB`)** standalone Linux `x86_64` ELF executable (`kept 6/6 fns`).
- **Full-Runtime Binary (`benchmarks/comp/*.hl`)**:
  When a program invokes heavy static runtime modules (such as `time::monotonic_ns` or `simd::`), `helo` statically links the self-contained runtime archive (**`15.7 MB`**) rather than relying on external shared libraries.

---

## 3. Built-In Compiler Throughput (`helo bench loc --json`)

```bash
helo bench loc --json
```

Measures lexing, parsing, semantic/borrow analysis, IR lowering, and native `x86_64` codegen across **20,000 LOC** (`345,271 lines/sec` total):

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

Next: see the [AI Coding Agent Benchmark](/guide/ai-agent-benchmark) or [Security, Proofs & Test Matrix](/guide/security-and-proofs-matrix).
