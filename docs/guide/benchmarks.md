# Reproducible Benchmarks (v2.0.0)

Every performance figure on this page was executed directly on real hardware using [`benchmarks/comp/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/comp) and `helo v2.0.0`. Both strengths and trade-offs vs. LLVM, GCC, and Go are reported transparently.

## Test Environment

- **CPU**: AMD Ryzen 9 9950X3D (16-core / 32-thread `x86_64`)
- **Compilers**:
  - `helo v2.0.0` (`--release`, zero external dependencies, zero LLVM)
  - `rustc 1.99.0-nightly` (`-C opt-level=3 -C target-cpu=native`, LLVM backend)
  - `gcc 16.2.1` (`-O3 -march=native`)
  - `go 1.27.5` (`-ldflags="-s -w"`)
- **Methodology**:
  - **Compilation (`15` iterations)**: Cold CLI timing measures `15` full subprocess invocations (`helo build --release`, `rustc -O3`, `gcc -O3`, `go build`) including OS fork/exec and static linking (`median` + `p95`). Warm in-process compilation (`helo bench --profile`) excludes process spawn overhead (`0.212 ms`–`0.610 ms`).
  - **Execution (`15` timed iterations after `1` discarded warmup)**: Internal monotonic nanosecond timers exclude binary launch overhead. `strip` is executed symmetrically across **every** toolchain (minimal sectionless ELFs like `examples/showcase.hl` emit pre-stripped at `4,643 B`).
  - **Raw Data Artifacts**: [`benchmarks/comp/results.csv`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/comp/results.csv) and [`benchmarks/comp/results.json`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/comp/results.json).

---

## 1. Fair AOT Comparison (`Helonium` vs. `Rust -O3` vs. `GCC -O3` vs. `Go`)

Reproduce all rows below directly from a clean clone:

```bash
./benchmarks/comp/run_benchmarks.sh
```

| Benchmark | Toolchain | Cold CLI (15× med / p95) | Warm In-Proc | Stripped Binary | Exec Median (15× med / p95) | Notes |
| :--- | :--- | ---: | ---: | ---: | ---: | :--- |
| **`fib42`** (recursive) | **Helonium AOT** | **7.44 ms** (8.12) | **0.212 ms** | 15,738,096 B | **702.984 ms** (710.456) | Accumulator TCO + lean push/pop frames; beats Go |
| `fib42` (recursive) | Rust (`rustc -O3`) | 37.91 ms (40.36) | — | 356,744 B | **435.240 ms** (444.822) | LLVM aggressive loop lowering |
| `fib42` (recursive) | C (`gcc -O3`) | 22.45 ms (32.47) | — | 14,512 B | 442.387 ms (447.356) | Dynamically linked `libc` |
| `fib42` (recursive) | Go (`go build`) | 15.84 ms (40.00) | — | 1,519,608 B | 771.230 ms (778.473) | Go static runtime |
| **`loop200m`** (200M iters) | **Helonium AOT** | **7.98 ms** (8.74) | **0.288 ms** | 15,738,096 B | **590.437 ms** (596.737) | Granlund-Montgomery constant `%` + leaf regs; matches Rust `-O3` |
| `loop200m` (200M iters) | Rust (`rustc -O3`) | 38.76 ms (40.80) | — | 357,320 B | 589.980 ms (594.457) | LLVM `-O3` |
| `loop200m` (200M iters) | C (`gcc -O3`) | 20.96 ms (23.52) | — | 14,512 B | **516.088 ms** (518.080) | GCC `-O3` |
| `loop200m` (200M iters) | Go (`go build`) | 15.57 ms (42.73) | — | 1,519,608 B | 627.337 ms (630.221) | Go 1.27 |

### Multi-Size Packed Ternary MatVec (`simd::ternary_matvec` vs. Auto-Vectorized LUT `-O3`)

Comparing 2-bit packed ternary matrix-vector multiplication (`matvec.hl` vs. LUT-decoded slice chunks in `matvec.rs` with `rustc -C opt-level=3 -C target-cpu=native` and `matvec.c` with `gcc -O3 -march=native`) across three matrix sizes:

| Toolchain | Cold CLI (15×) | Warm In-Proc | `256×1024` (400 iters) | `1024×2048` (50 iters) | `2048×4096` (20 iters) |
| :--- | ---: | ---: | ---: | ---: | ---: |
| **Helonium AOT (`simd::ternary_matvec`)** | **8.31 ms** | **0.610 ms** | **4.379 ms** | **4.353 ms** | **6.989 ms** |
| **Rust (`rustc -O3 -C target-cpu=native`)** | 90.55 ms | — | 13.609 ms | 13.523 ms | 21.693 ms |
| **C (`gcc -O3 -march=native`)** | 60.58 ms | — | 24.963 ms | 26.162 ms | 38.856 ms |

**Key Takeaways**:
- Helonium's zero-LLVM compiler builds AOT binaries in **7.4–8.3 ms** cold CLI (`0.21–0.61 ms` warm in-process) — 4.9×–10.9× faster than `rustc -O3` on single files.
- On tight scalar loops (`loop200m`), compile-time Granlund-Montgomery constant division/remainder elimination (`% 2147483647`), fused compare-branch, and leaf register allocation bring Helonium AOT to **`590.4 ms`**, matching `rustc -O3` (`590.0 ms`) and beating Go (`627.3 ms`).
- On deep recursion (`fib42`), accumulator tail-call optimization and push/pop lean frames improve Helonium from `1001.5 ms` to **`703.0 ms`** (beating Go `771.2 ms`), while LLVM/GCC retain a `~1.6×` edge via aggressive call frame shrink-wrapping/unrolling.
- On packed 2-bit ternary weights (`matvec`), Helonium's dedicated SIMD kernel sustains **3.1×** speedup over `rustc -O3` LUT auto-vectorization and **5.5×** over `gcc -O3`.

---

## 1b. Concurrent Host JIT Scaling (`1..16` Threads, `p50` / `p99`)

Reproduce via `cargo test --release --test v28_jit_concurrency_tests -- --nocapture` ([`tests/v28_jit_concurrency_tests.rs`](https://github.com/Codernic-dev/helonium.dev/blob/main/tests/v28_jit_concurrency_tests.rs)):

- **Before (`v2.0.0` initial lock)**: Global `Mutex` serialization around `execute_hosted_module` + blocking 25 ms sleep in `MemoryWatchdog::drop` capped throughput at **`39.7 exec/s`** across `1..16` threads (`16T` `work` `p99 = 1,437,622 µs`, `fast` `p99 = 984,425 µs`).
- **After (`RwLock::read` + condvar-backed shared watchdog + thread-local `OVERRIDE_ARGS`)**: Workers execute concurrently with zero mutual exclusion during JIT execution, reclaiming ephemeral arenas safely only when active reader count reaches `0`:

| Threads | Compute Loop `800k` Throughput | `800k` `p50` | `800k` `p99` | Minimal JIT `p50` / `p99` | Minimal Throughput |
| :---: | ---: | ---: | ---: | ---: | ---: |
| `1` | `412.5 exec/s` | `2,415 µs` | `2,419 µs` | `5 µs` / `13 µs` | `55,177.7 exec/s` |
| `2` | `826.1 exec/s` | `2,412 µs` | `2,422 µs` | `15 µs` / `37 µs` | `70,712.0 exec/s` |
| `4` | `1,627.5 exec/s` | `2,424 µs` | `2,450 µs` | `36 µs` / `93 µs` | `65,183.6 exec/s` |
| `8` | `3,065.2 exec/s` | `2,423 µs` | `3,013 µs` | `95 µs` / `120 µs` | `69,310.7 exec/s` |
| **`16`** | **`5,455.4 exec/s`** (`13.2×` vs 1T, `137.8×` vs locked) | **`2,449 µs`** | **`4,012 µs`** (`358×` lower!) | `67 µs` / `601 µs` | **`70,522.8 exec/s`** |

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
