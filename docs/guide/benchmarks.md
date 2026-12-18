# Reproducible Benchmarks (v2.2.1)

Every performance figure on this page was executed directly on real hardware using [`benchmarks/comp/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/comp) and [`benchmarks/scale/`](https://github.com/Codernic-dev/helonium.dev/tree/main/benchmarks/scale) with `helo v2.2.1` (accumulator TCO + `n <= 1` base-case peeling, Granlund-Montgomery constant div/rem, call-aware regalloc, and epoch-reclaimed `RwLock` host JIT). Both strengths and trade-offs vs. LLVM, GCC, and Go are reported transparently.

## Test Environment

- **CPU**: AMD Ryzen 9 9950X3D (16-core / 32-thread `x86_64`)
- **Compilers**:
  - `helo v2.2.1` (`rev.58 · 169f821df622`, `--release`, zero external dependencies, zero LLVM)
  - `rustc 1.99.0-nightly` (`-C opt-level=3 -C target-cpu=native`, LLVM backend)
  - `gcc 16.2.1` (`-O3 -march=native`)
  - `go 1.27.5` (`-ldflags="-s -w"`)
- **Methodology**:
  - **Compilation (`15` iterations)**: Cold CLI timing measures `15` full subprocess invocations (`helo build --release`, `rustc -O3`, `gcc -O3`, `go build`) including OS fork/exec and static linking (`median` + `p95`). Warm in-process compilation (`helo bench --profile`) excludes process spawn overhead (`0.291 ms`–`0.598 ms`).
  - **Execution (`15` timed iterations after `1` discarded warmup)**: Internal monotonic nanosecond timers exclude binary launch overhead. `strip` is executed symmetrically across **every** toolchain (minimal sectionless ELFs like `examples/showcase.hl` emit pre-stripped at `1,491 B`).
  - **Raw Data Artifacts**: [`benchmarks/comp/results.csv`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/comp/results.csv) and [`benchmarks/comp/results.json`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/comp/results.json).

---

## 1. Fair AOT Comparison (`Helonium` vs. `Rust -O3` vs. `GCC -O3` vs. `Go`)

Reproduce all rows below directly from a clean clone:

```bash
./benchmarks/comp/run_benchmarks.sh
```

| Benchmark | Toolchain | Cold CLI (15× med / p95) | Warm In-Proc | Stripped Binary | Exec Median (15× med / p95) | Notes |
| :--- | :--- | ---: | ---: | ---: | ---: | :--- |
| **`fib42`** (recursive) | **Helonium AOT** | **7.191 ms** (9.148) | **0.291 ms** | `3.9 MB` (post-padding)* | **526.932 ms** (539.872) | Accumulator TCO + base-case peeling + lean frames; beats Go |
| `fib42` (recursive) | Rust (`rustc -O3`) | 33.444 ms (37.785) | — | 356,720 B | **418.814 ms** (423.021) | LLVM aggressive loop lowering |
| `fib42` (recursive) | C (`gcc -O3`) | 21.340 ms (32.749) | — | 14,488 B | 427.008 ms (432.417) | Dynamically linked `libc` |
| `fib42` (recursive) | Go (`go build`) | 15.663 ms (108.646) | — | 1,519,608 B | 749.950 ms (762.168) | Go static runtime |
| **`loop200m`** (200M iters) | **Helonium AOT** | **7.451 ms** (8.342) | **0.295 ms** | `3.9 MB` (post-padding)* | **565.416 ms** (575.044) | Granlund-Montgomery constant `%` + leaf regs; matches Rust `-O3` |
| `loop200m` (200M iters) | Rust (`rustc -O3`) | 38.634 ms (44.039) | — | 357,296 B | 564.667 ms (569.602) | LLVM `-O3` |
| `loop200m` (200M iters) | C (`gcc -O3`) | 20.530 ms (21.622) | — | 14,488 B | **494.445 ms** (496.358) | GCC `-O3` |
| `loop200m` (200M iters) | Go (`go build`) | 15.461 ms (44.812) | — | 1,519,608 B | 600.275 ms (604.184) | Go 1.27 |

### Multi-Size Packed Ternary MatVec (`simd::ternary_matvec` vs. Auto-Vectorized LUT `-O3`)

Comparing 2-bit packed ternary matrix-vector multiplication (`matvec.hl` vs. LUT-decoded slice chunks in `matvec.rs` with `rustc -C opt-level=3 -C target-cpu=native` and `matvec.c` with `gcc -O3 -march=native`) across three structured numeric sub-metrics (`matvec_256x1024`, `matvec_1024x2048`, `matvec_2048x4096`):

| Benchmark Sub-Metric | Toolchain | Cold CLI (15× med / p95) | Warm In-Proc | Exec Median (15× med / p95) |
| :--- | :--- | ---: | ---: | ---: |
| `matvec_256x1024` (400 iters) | **Helonium AOT (`simd::ternary_matvec`)** | **7.858 ms** (9.429) | **0.598 ms** | **4.273 ms** (5.219) |
| `matvec_256x1024` (400 iters) | Rust (`rustc -O3 -C target-cpu=native`) | 86.724 ms (92.618) | — | 13.234 ms (13.922) |
| `matvec_256x1024` (400 iters) | C (`gcc -O3 -march=native`) | 57.248 ms (64.318) | — | 24.158 ms (24.819) |
| `matvec_1024x2048` (50 iters) | **Helonium AOT (`simd::ternary_matvec`)** | **7.858 ms** (9.429) | **0.598 ms** | **4.221 ms** (4.785) |
| `matvec_1024x2048` (50 iters) | Rust (`rustc -O3 -C target-cpu=native`) | 86.724 ms (92.618) | — | 13.066 ms (13.529) |
| `matvec_1024x2048` (50 iters) | C (`gcc -O3 -march=native`) | 57.248 ms (64.318) | — | 23.587 ms (24.354) |
| `matvec_2048x4096` (20 iters) | **Helonium AOT (`simd::ternary_matvec`)** | **7.858 ms** (9.429) | **0.598 ms** | **6.745 ms** (6.825) |
| `matvec_2048x4096` (20 iters) | Rust (`rustc -O3 -C target-cpu=native`) | 86.724 ms (92.618) | — | 21.039 ms (21.724) |
| `matvec_2048x4096` (20 iters) | C (`gcc -O3 -march=native`) | 57.248 ms (64.318) | — | 37.472 ms (37.885) |

**Key Takeaways**:
- Helonium's zero-LLVM compiler builds AOT binaries in **7.2–7.9 ms** cold CLI (`0.29–0.60 ms` warm in-process) — 4.6×–11.0× faster than `rustc -O3` on single files.
- On tight scalar loops (`loop200m`), compile-time Granlund-Montgomery constant division/remainder elimination (`% 2147483647`), fused compare-branch, and leaf register allocation bring Helonium AOT to **`565.416 ms`**, matching `rustc -O3` (`564.667 ms`) and beating Go (`600.275 ms`).
- On deep recursion (`fib42`), accumulator tail-call optimization, proven `n <= 1` base-case peeling (`tco_peel.rs`), and push/pop lean frames bring Helonium AOT to **`526.932 ms`** (beating Go `749.950 ms` by `30%`), while LLVM/GCC retain a `~1.26×` edge.
- On packed 2-bit ternary weights (`matvec`), Helonium's dedicated SIMD kernel sustains **3.1×** speedup over `rustc -O3` LUT auto-vectorization and **5.6×** over `gcc -O3`.

*\*Note: `fib42` and `loop200m` runtime timings above were captured on `helo v2.2.1` (`rev.58 · 169f821df622`) when hosted overlays included the `12 MiB` zero-padded slot (`15,790,360 B`); `main` now ships the padding-free `3.9 MB` (`4,083,044 B`) hosted binary measured in Section 1c below.*

---

## 1b. Concurrent Host JIT Scaling (`1..16` Threads, `100` Samples/Thread, `p50` / `p95` / `p99`)

Reproduce via `cargo test --release --test v28_jit_concurrency_tests -- --nocapture` ([`tests/v28_jit_concurrency_tests.rs`](https://github.com/Codernic-dev/helonium.dev/blob/main/tests/v28_jit_concurrency_tests.rs)):

- **Before (`v2.0.0` initial lock)**: Global `Mutex` serialization around `execute_hosted_module` + blocking 25 ms sleep in `MemoryWatchdog::drop` capped throughput at **`39.7 exec/s`** across `1..16` threads (`800k` compute `16T` `p99 = 1,437,622 µs`).
- **After (`RwLock::read` + `HostExecGuard` RAII + epoch-tagged arena reclamation)**: Every `execute_verified_hosted_module` / `MappedJitModule::execute` call enters `HostExecGuard`, executing concurrently (`100` samples per thread -> `100` samples at `1T`, `1,600` samples at `16T`; `100k`-iter LCG loop compute workload + minimal JIT workload) and reclaiming finished epochs continuously ([`src/codegen/jit/mod.rs`](https://github.com/Codernic-dev/helonium.dev/blob/main/src/codegen/jit/mod.rs), [`src/rt/store.rs`](https://github.com/Codernic-dev/helonium.dev/blob/main/src/rt/store.rs)):

| Threads | Samples | Compute `100k` Throughput | `100k` `p50` / `p95` / `p99` | Minimal JIT `p50` / `p95` / `p99` | Minimal Throughput |
| :---: | :---: | ---: | ---: | ---: | ---: |
| `1` | `100` | `3,405.6 exec/s` | `290 µs` / `306 µs` / `322 µs` | `4 µs` / `7 µs` / `33 µs` | `155,754.3 exec/s` |
| `2` | `200` | `6,664.9 exec/s` | `297 µs` / `305 µs` / `325 µs` | `10 µs` / `19 µs` / `41 µs` | `162,988.4 exec/s` |
| `4` | `400` | `13,312.7 exec/s` | `296 µs` / `308 µs` / `363 µs` | `24 µs` / `45 µs` / `77 µs` | `145,715.6 exec/s` |
| `8` | `800` | `23,942.9 exec/s` | `306 µs` / `335 µs` / `511 µs` | `30 µs` / `167 µs` / `928 µs` | `94,705.4 exec/s` |
| **`16`** | **`1,600`** | **`41,145.7 exec/s`** (`12.1×` vs 1T) | **`332 µs` / `497 µs` / `967 µs`** | `67 µs` / `476 µs` / `1,285 µs` | **`91,831.8 exec/s`** |

Under overlapping long-running JIT calls, `v29_jit_chaos_reentrancy_tests.rs` additionally verifies bounded ephemeral arena counts without stopping concurrent workers.

---

## 1c. Large-Scale Multi-File Projects, Memory Churn, KV DB & HTTP Loopback (`benchmarks/scale/`)

Beyond microbenchmarks, [`benchmarks/scale/run_scale_benchmarks.sh`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/scale/run_scale_benchmarks.sh) measures `15×` cold CLI compile/check latency, runtime execution, and kernel peak RSS (`ru_maxrss`) across multi-file projects and real I/O workloads ([`results.csv`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/scale/results.csv) · [`results.json`](https://github.com/Codernic-dev/helonium.dev/blob/main/benchmarks/scale/results.json)):

| Benchmark | Phase | Median (15×) | p95 | Peak RSS | Binary Size |
| :--- | :--- | ---: | ---: | ---: | ---: |
| `saas_backend_292loc` (hexagonal project) | `cli_check` | `2.987 ms` | `3.204 ms` | `11,592 KB` | — |
| `saas_backend_292loc` (hexagonal project) | `cli_build` | `12.416 ms` | `17.550 ms` | `20,740 KB` | `4,102,455 B` |
| `project_100mod_14951loc` (105 `.hl` files) | `cli_check` | `28.299 ms` | `30.895 ms` | `24,244 KB` | — |
| `project_100mod_14951loc` (105 `.hl` files) | `cli_build` | `2.198 ms` | `35.140 ms` | `11,748 KB` | `244,006 B` |
| `alloc_arena` (`200k` `Vec` + `str` churn) | `cli_build` | `12.404 ms` | `14.489 ms` | — | `4,083,044 B` |
| `alloc_arena` (`200k` `Vec` + `str` churn) | `runtime_exec` | `33.494 ms` | `34.358 ms` | `26,156 KB` | `4,083,044 B` |
| `db_kv_10k` (`10k` sets + `10k` gets) | `cli_build` | `11.916 ms` | `14.121 ms` | — | `4,083,221 B` |
| `db_kv_10k` (`10k` sets + `10k` gets) | `runtime_exec` | `4.136 ms` | `4.589 ms` | `12,096 KB` | `4,083,221 B` |
| `http_loopback` (`1,000` TCP JSON roundtrips) | `cli_build` | `12.256 ms` | `14.942 ms` | — | `4,083,509 B` |
| `http_loopback` (`1,000` TCP JSON roundtrips) | `runtime_exec` | `15.410 ms` | `16.018 ms` | `11,512 KB` | `4,083,509 B` |

---

## 2. Binary Sizes: Pure Standalone vs. Full Runtime

- **Pure / Minimal Stdlib Binary (`examples/showcase.hl`)**:
  `helo build examples/showcase.hl --release` compiles in **`0.96 ms`** to a **`1,491-byte` (`1.5 KB`)** standalone sectionless Linux `x86_64` ELF executable (`kept 6/6 fns`, `rt: []`).
- **Hosted-Runtime Binary (`benchmarks/scale/*.hl`)**:
  When a program links runtime services (`db::`, `http::`, `crypto::`, etc.), `helo` stitches the compact module via an EOF overlay into `helo-host` (**`3.9 MB`**, down from `15.7 MB` after removing the static `12 MiB` zero-padded slot on Linux ELF/Windows PE). Runtime modules (`rt-fs`, `rt-db`, `rt-http`, `rt-ai`, `rt-ockham`, `rt-plugin`) can also be toggled via Cargo features in `Cargo.toml`.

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
