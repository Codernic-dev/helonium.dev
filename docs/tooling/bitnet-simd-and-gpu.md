# BitNet b1.58 SIMD & GPU Kernel Acceleration

Helonium v2.0 ships first-class vector instructions in direct native ARM64 NEON and x86_64 AVX2 machine code alongside Metal MSL / SPIR-V compute emission and a lock-free persistent worker pool.

## 1. Compact Scalar Types & Contiguous Slices

Beyond default 64-bit `i64` / `f64`, Helonium natively supports compact types through Sema, IR lowering, and native register allocation:

- **Signed / Unsigned Compact Integers**: `i8`, `u8`, `i16`, `u16`, `i32`, `u32`, `usize`, `isize`
- **32-Bit Floating Point**: `f32`
- **Contiguous Typed Slices & Reborrowing**: `&[u8]`, `&[i8]`, `&mut [i32]` with automatic `&mut [T]` reborrowing when passed to helpers or loops, plus `Bytes::as_slice()`, `Bytes::as_i8_slice()`, and `Bytes::as_mut_i32_slice()`

## 2. Direct NEON / AVX2 Ternary Kernels (`{-1, 0, +1}`)

BitNet b1.58 matrix-vector multiplication encodes 4 ternary weights per byte (`2` bits per weight: `0 -> 0`, `1 -> +1`, `2 -> -1`), executing pure integer masked add/subtract accumulations with **zero floating-point multiplications**:

- **4-Row Unrolled Native Codegen**: Emits native ARM64 NEON (`vld1q`, `vaddvq`, masked lane ops) and x86_64 AVX2 vector instructions directly inside executable machine code without acquiring any runtime `Mutex`.
- **Single-Thread & Persistent Thread-Pool Dispatch**:
  - `simd::ternary_matvec(weights, activations, out, rows, cols)`
  - `simd::ternary_matvec_par(weights, activations, out, rows, cols, threads)` — executes over a persistent sharded/condvar thread pool with near-linear core scaling and zero per-call thread spawn latency.

```hl
#[kernel]
#[capabilities(pure)]
pub fn eval_bitnet_layer(w: &[u8], x: &[i8], out: &mut [i32], rows: i64, cols: i64) {
    simd::ternary_matvec_par(w, x, out, rows, cols, 4);
}
```

## 3. Accelerate / AMX NN Primitives, Q4/Q6 & GRPO

Beyond ternary matvec, `simd::*` and `deming::*` expose persistent worker-pool (`par_pool`) neural primitives accelerated by Apple Accelerate/AMX on macOS and SIMD on Linux/x86_64:
- **Transformer & Training Ops (`simd::*`)**: `ternary_gemm_batch`, `rmsnorm_fwd_f64`/`bwd_f64`, `swiglu_fwd_f64`/`bwd_f64`, `rope_apply_f64`, `bidir_mha_fwd_f64`/`bwd_f64`, `vocab_ptr_loss_dz`, `adamw_f64`, and `retrain_adamw_fused`.
- **Quantization, KV Prefix & RLVR (`deming::*`)**: `quant_q4_pack`/`dot`, `quant_q6_pack`/`dequant`, `kv_prefix_{new,put,get,stats}`, `grpo_advantages`, `pppo_prefix_weights`, and `grpo_step`.

## 4. Native Compiler Optimizations & Linear-Scan Regalloc

Before target emission, `ir::opt::optimize_module` applies `mem2reg`, devirtualization, `licm`, `const_cse`, bounds-check elimination (`bce`), loop unrolling + peepholes, inlining, DCE, and linear-scan register allocation across native ARM64/x86_64 general and vector registers.

## 5. Benchmarking (`helo bench kernels`)

Measure single-thread and multi-thread native JIT BitNet throughput directly against the compiler's scalar Rust reference baseline:

```bash
cargo run --bin helo -- bench kernels --rows 256 --cols 1024 --threads 4 --iters 50 --json
```

## 6. Metal 3 BitNet Sessions & Multi-GPU Dispatch (`#[kernel]`)

- **Metal 3 Session & Buffer Pool**: `simd::gpu_bitnet_{new,fwd_h,bwd_step,sync,sync_grads,upload_w,free,init_vocab,sync_vocab,step_vocab,eval_loss,eval_cand}` run forward/backward BitNet and vocabulary training directly on Apple Silicon Metal 3 command buffers.
- **Portable Multi-Backend Dispatch (`gpu::*` & `#[kernel]`)**: Functions annotated with `#[kernel]` (`O601`/`O602` verified) lower across **Metal**, **CUDA PTX**, **WebGPU (WGSL)**, and **SPIR-V**, with runtime probing via `gpu::{backend_name, device_count, cpu_isa, ternary_matvec}`.
