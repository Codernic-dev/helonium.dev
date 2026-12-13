# Guarded AI, SIMD Compute, and C FFI Confinement

Helonium is uniquely architected for machine intelligence workloads and hardware-accelerated compute kernels. By coupling fine-grained capability checks (`CAP_AI`) with automated contract boundaries and native C FFI isolation, developers can execute AI pipelines with guaranteed memory and safety invariants.

## Guarded AI Inference and Safety Filtering

The `ai` standard library provides prompt sanitization, token estimation, and lightweight embedding similarity checks under the `CAP_AI` permission boundary.

```hl
#[capabilities("ai", "stdio")]
fn evaluate_semantic_query(user_query: str, reference_corpus: str) -> Result<i64, str> {
    // 1. Verify prompt safety before feeding into model pipeline
    if !ai::prompt_safe(user_query) {
        let clean_prompt: str = ai::sanitize_prompt(user_query);
        let mut err_meta: Json = json::object();
        err_meta.set_str("original", user_query);
        err_meta.set_str("sanitized", clean_prompt);
        log::warn("Unsafe prompt intercepted and sanitized", &err_meta);
    }

    // 2. Estimate token count for quota enforcement
    let token_count: i64 = ai::estimate_tokens(user_query);
    if token_count > 4096 {
        return Err("Input prompt exceeds max context budget");
    }

    // 3. Generate deterministic hash embeddings (128-dimensional)
    let q_embed: Vec<i64> = ai::embed_hash(user_query, 128);
    let ref_embed: Vec<i64> = ai::embed_hash(reference_corpus, 128);

    // 4. Compute cosine similarity score (scaled integer -1000 to +1000)
    let sim_score: i64 = ai::cosine_sim(&q_embed, &ref_embed);
    Ok(sim_score)
}
```

## Hardware-Accelerated SIMD and Compute Kernels

High-performance numerical routines in Helonium leverage the `simd` standard module and `#[kernel]` annotations. The compiler lowers these routines directly to AVX2/AVX-512 on x86_64 or NEON on ARM64.

```hl
#[kernel]
fn vector_linear_combination(
    alpha: f64,
    x: &Vec<f64>,
    y: &mut Vec<f64>
) -> f64 {
    // SIMD axpy: y = alpha * x + y in-place
    simd::axpy_f64(alpha, x, y);

    // High-throughput SIMD dot product and summation
    let dot: f64 = simd::dot_f64(x, y);
    let sum: f64 = simd::sum_f64(y);
    dot + sum
}
```

## Deming PDCA Continuous Learning Engine

The `deming` module implements tensor operations and continuous learning loops through Plan-Do-Check-Act (PDCA) gradient cycles:

```hl
#[capabilities("ai")]
fn train_step_epoch(batch_x: &Vec<f64>, lr: f64) -> Result<bool, str> {
    // Allocate 2D Tensors (rows x cols)
    let mut weights: Tensor = deming::randn(16, 8, 42);
    let grad: Tensor = deming::ones(16, 8);
    let mut m_state: Tensor = deming::zeros(16, 8);
    let mut v_state: Tensor = deming::zeros(16, 8);

    // Initialize PDCA trainer and gradient tape
    let mut trainer: PdcaTrainer = deming::pdca_new(lr);
    let tape: Tape = deming::tape_new();

    // Execute AdamW optimization step
    deming::adamw_step(&mut weights, &grad, &mut m_state, &mut v_state, lr, 1);

    // Persist model weights to portable checkpoint format (.dmg)
    let saved: bool = deming::save_dmg("checkpoints/model.dmg", &weights);
    if !saved {
        return Err("Failed to checkpoint weights");
    }

    Ok(true)
}

#[capabilities("ai")]
fn restore_checkpoint(path: str) -> Result<Tensor, str> {
    let res = deming::load_dmg(path);
    match res {
        Ok(t) => Ok(t),
        Err(e) => Err("Checkpoint restoration failed: " + e),
    }
}
```

## Safe C FFI via SDK Bindgen and O504 Confinement

When integrating legacy native libraries (e.g., cuBLAS or proprietary C engines), Helonium strictly forbids direct ambient FFI in business code. All C bindings must be generated via the SDK and confined within adapter boundaries.

### Generating Typed Bindings

```bash
helo sdk bindgen /usr/include/matrix_accel.h -o src/ffi/matrix/
```

The generator emits strictly-typed C declarations:

```hl
// Generated in src/ffi/matrix/matrix_accel.hl
extern "C" {
    fn c_gemm_f64(m: i64, n: i64, k: i64, a: &Vec<f64>, b: &Vec<f64>, c: &mut Vec<f64>);
}
```

### Confining FFI in Adapters (`O504`)

The generated foreign symbols are quarantined within an adapter implementing a pure port:

```hl
// src/ports/matrix_port.hl
port MatrixComputePort {
    fn compute_gemm(a: &Vec<f64>, b: &Vec<f64>, m: i64, n: i64) -> Vec<f64>;
}

// src/adapters/c_matrix_adapter.hl
struct NativeMatrixAdapter {
    handle: i64,
}

#[capabilities("sys")]
impl MatrixComputePort for NativeMatrixAdapter {
    fn compute_gemm(self, a: &Vec<f64>, b: &Vec<f64>, m: i64, n: i64) -> Vec<f64> {
        let mut out: Vec<f64> = Vec::new();
        c_gemm_f64(m, n, m, a, b, &mut out);
        out
    }
}
```

### Capability Verification Summary

| Subsystem | Verified Signatures | Safety Invariant |
| :--- | :--- | :--- |
| **`ai`** | `prompt_safe`, `sanitize_prompt`, `embed_hash` | Isolated under `CAP_AI` boundary |
| **`simd`** | `dot_f64`, `sum_f64`, `axpy_f64` | Pure compiler vectorization |
| **`deming`** | `pdca_new`, `adamw_step`, `save_dmg` | Isolated under `CAP_AI` boundary |
| **C FFI** | Generated via `helo sdk bindgen` | Hard-gated under `O504` adapter quarantine |

*Oracle Validation*:
- `O504` verifies that raw C FFI calls are quarantined exclusively inside adapters.
- Domain services interact solely via the pure `MatrixComputePort`, preserving zero-cost testability and formal contracts.
