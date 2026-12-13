# Reproducible Benchmarks (v2.1.0)

Every performance figure on this page was executed directly on real hardware using [`benchmarks/comp/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/comp) and [`benchmarks/scale/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/scale) with `helo v2.1.0` (accumulator TCO + `n <= 1` base-case peeling, Granlund-Montgomery constant div/rem, call-aware regalloc, and epoch-reclaimed `RwLock` host JIT). Both strengths and trade-offs vs. LLVM, GCC, and Go are reported transparently.

## Test Environment

- **CPU**: AMD Ryzen 9 9950X3D (16-core / 32-thread `x86_64`)
- **Compilers**:
  - `helo v2.1.0` (`--release`, zero external dependencies, zero LLVM)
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
| **`fib42`** (recursive) | **Helonium AOT** | **6.943 ms** (8.478) | **0.311 ms** | 15,738,096 B | **553.269 ms** (560.417) | Accumulator TCO + base-case peeling + lean frames; beats Go |
| `fib42` (recursive) | Rust (`rustc -O3`) | 34.635 ms (49.335) | — | 356,744 B | **436.999 ms** (442.524) | LLVM aggressive loop lowering |
| `fib42` (recursive) | C (`gcc -O3`) | 21.226 ms (52.850) | — | 14,512 B | 439.397 ms (447.741) | Dynamically linked `libc` |
| `fib42` (recursive) | Go (`go build`) | 15.422 ms (93.128) | — | 1,519,608 B | 771.316 ms (780.044) | Go static runtime |
| **`loop200m`** (200M iters) | **Helonium AOT** | **6.465 ms** (7.851) | **0.251 ms** | 15,738,096 B | **589.122 ms** (591.586) | Granlund-Montgomery constant `%` + leaf regs; matches Rust `-O3` |
| `loop200m` (200M iters) | Rust (`rustc -O3`) | 37.335 ms (40.086) | — | 357,320 B | 589.319 ms (592.372) | LLVM `-O3` |
| `loop200m` (200M iters) | C (`gcc -O3`) | 21.460 ms (22.723) | — | 14,512 B | **516.074 ms** (526.234) | GCC `-O3` |
| `loop200m` (200M iters) | Go (`go build`) | 15.741 ms (51.826) | — | 1,519,608 B | 625.955 ms (628.936) | Go 1.27 |

### Multi-Size Packed Ternary MatVec (`simd::ternary_matvec` vs. Auto-Vectorized LUT `-O3`)

Comparing 2-bit packed ternary matrix-vector multiplication (`matvec.hl` vs. LUT-decoded slice chunks in `matvec.rs` with `rustc -C opt-level=3 -C target-cpu=native` and `matvec.c` with `gcc -O3 -march=native`) across three structured numeric sub-metrics (`matvec_256x1024`, `matvec_1024x2048`, `matvec_2048x4096`):

| Benchmark Sub-Metric | Toolchain | Cold CLI (15× med / p95) | Warm In-Proc | Exec Median (15× med / p95) |
| :--- | :--- | ---: | ---: | ---: |
| `matvec_256x1024` (400 iters) | **Helonium AOT (`simd::ternary_matvec`)** | **7.842 ms** (10.668) | **0.604 ms** | **4.359 ms** (4.696) |
| `matvec_256x1024` (400 iters) | Rust (`rustc -O3 -C target-cpu=native`) | 90.184 ms (102.186) | — | 13.641 ms (14.328) |
| `matvec_256x1024` (400 iters) | C (`gcc -O3 -march=native`) | 59.369 ms (69.445) | — | 24.714 ms (25.470) |
| `matvec_1024x2048` (50 iters) | **Helonium AOT (`simd::ternary_matvec`)** | **7.842 ms** (10.668) | **0.604 ms** | **4.317 ms** (4.714) |
| `matvec_1024x2048` (50 iters) | Rust (`rustc -O3 -C target-cpu=native`) | 90.184 ms (102.186) | — | 13.513 ms (14.035) |
| `matvec_1024x2048` (50 iters) | C (`gcc -O3 -march=native`) | 59.369 ms (69.445) | — | 24.376 ms (26.564) |
| `matvec_2048x4096` (20 iters) | **Helonium AOT (`simd::ternary_matvec`)** | **7.842 ms** (10.668) | **0.604 ms** | **6.926 ms** (6.956) |
| `matvec_2048x4096` (20 iters) | Rust (`rustc -O3 -C target-cpu=native`) | 90.184 ms (102.186) | — | 21.631 ms (22.642) |
| `matvec_2048x4096` (20 iters) | C (`gcc -O3 -march=native`) | 59.369 ms (69.445) | — | 38.888 ms (40.627) |

**Key Takeaways**:
- Helonium's zero-LLVM compiler builds AOT binaries in **6.5–7.8 ms** cold CLI (`0.25–0.60 ms` warm in-process) — 5.0×–11.5× faster than `rustc -O3` on single files.
- On tight scalar loops (`loop200m`), compile-time Granlund-Montgomery constant division/remainder elimination (`% 2147483647`), fused compare-branch, and leaf register allocation bring Helonium AOT to **`589.122 ms`**, matching `rustc -O3` (`589.319 ms`) and beating Go (`625.955 ms`).
- On deep recursion (`fib42`), accumulator tail-call optimization, proven `n <= 1` base-case peeling (`tco_peel.rs`), and push/pop lean frames improve Helonium from `1001.5 ms` -> `703.0 ms` -> **`553.269 ms`** (beating Go `771.316 ms` by `28%`), while LLVM/GCC retain a `~1.26×` edge.
- On packed 2-bit ternary weights (`matvec`), Helonium's dedicated SIMD kernel sustains **3.1×** speedup over `rustc -O3` LUT auto-vectorization and **5.6×** over `gcc -O3`.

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

In `v2.1.0`, adding per-invocation epoch arena reclamation (`HostExecGuard` RAII + panic-safe reentrant depth tracking in [`src/codegen/jit/mod.rs`](https://github.com/Codernic-dev/helonium.dev/blob/main/src/codegen/jit/mod.rs) and [`src/rt/store.rs`](https://github.com/Codernic-dev/helonium.dev/blob/main/src/rt/store.rs)) further improved **16-thread** `800k`-loop throughput to **`6,232.1 exec/s`** (`p50 = 2,395 µs`, `p99 = 2,622 µs`) and minimal-JIT throughput to **`82,020.5 exec/s`**, while continuously reclaiming finished threads' ephemeral allocations even under overlapping long-running JIT calls (`tests/v29_jit_chaos_reentrancy_tests.rs`).

---

## 1c. Large-Scale Multi-File Projects, Memory Churn, KV DB & HTTP Loopback (`benchmarks/scale/`)

Beyond microbenchmarks, [`benchmarks/scale/run_scale_benchmarks.sh`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/scale/run_scale_benchmarks.sh) measures `15×` cold CLI compile/check latency, runtime execution, and kernel peak RSS (`ru_maxrss`) across multi-file projects and real I/O workloads ([`results.csv`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/scale/results.csv) · [`results.json`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/scale/results.json)):

| Benchmark | Phase | Median (15×) | p95 | Peak RSS | Binary Size |
| :--- | :--- | ---: | ---: | ---: | ---: |
| `saas_backend_292loc` (hexagonal project) | `cli_check` | `3.092 ms` | `3.520 ms` | `11,080 KB` | — |
| `saas_backend_292loc` (hexagonal project) | `cli_build` | `10.320 ms` | `12.107 ms` | `37,376 KB` | `15,738,104 B` |
| `project_100mod_14951loc` (105 `.hl` files) | `cli_check` | `49.489 ms` | `51.127 ms` | `19,252 KB` | — |
| `project_100mod_14951loc` (105 `.hl` files) | `cli_build` | `56.547 ms` | `58.565 ms` | `22,060 KB` | `260,030 B` |
| `alloc_arena` (`200k` `Vec` + `str` churn) | `cli_build` | `7.775 ms` | `8.191 ms` | — | `15,738,104 B` |
| `alloc_arena` (`200k` `Vec` + `str` churn) | `runtime_exec` | `28.680 ms` | `29.506 ms` | `32,340 KB` | `15,738,104 B` |
| `db_kv_10k` (`10k` sets + `10k` gets) | `cli_build` | `6.995 ms` | `8.894 ms` | — | `15,738,104 B` |
| `db_kv_10k` (`10k` sets + `10k` gets) | `runtime_exec` | `4.163 ms` | `5.096 ms` | `11,504 KB` | `15,738,104 B` |
| `http_loopback` (`1,000` TCP JSON roundtrips) | `cli_build` | `7.030 ms` | `10.483 ms` | — | `15,738,104 B` |
| `http_loopback` (`1,000` TCP JSON roundtrips) | `runtime_exec` | `15.034 ms` | `17.393 ms` | `11,740 KB` | `15,738,104 B` |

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
