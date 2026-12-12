# Official Accelerator Packages (`packages/`)

Helonium v2.0 ships seven zero-dependency, Oracle-verified (`O001`–`O708`) official packages and 26 pure `f64`/`f32` transcendental & clamping math intrinsics (`JIT` + `Metal MSL`).

Installed bundles automatically place `packages/helo-*` inside `~/.helonium/packages/` (or `HELO_PACKAGES_DIR`), allowing direct namespace imports anywhere without `.codernic/packages/` copies:

```hl
use helo_math::vec3::Vec3;
use helo_agent::mcp::mcp_initialize_req;
```

## Pure Float Math Intrinsics (`f64` & `f32`, `0` capabilities)

`.sin()`, `.cos()`, `.tan()`, `.exp()`, `.ln()`, `.floor()`, `.ceil()`, `.round()`, `.powf(y)`, `.atan2(x)`, `.min(b)`, `.max(b)`, `.clamp(lo, hi)`, alongside `.sqrt()`, `.abs()`, `.is_nan()`.

All 26 intrinsics execute in native W^X JIT and lower cleanly inside `#[kernel]` functions to Metal MSL (`sin`, `cos`, `exp`, `log`, `atan2`, `fmin`, `fmax`, `clamp`).

## Included Official Packages

| Package | Capabilities | Modules & Highlights |
| --- | --- | --- |
| **`helo-math`** | `pure` | `scalar`, `vec2`, `vec3`, `vec4`, `mat4`, `quat`, `stats` (slerp, perspective, cross, dot, std_dev, covariance) |
| **`helo-kernels`** | `pure`, `gpu` | `bitnet` (ternary matvec + I2_S packing), `ml_norm` (RMSNorm, LayerNorm, Softmax, RoPE), `ml_act` (SiLU, GELU, SwiGLU, AdamW, KV-cache), `shaders_sdf` (SDF primitives, smooth union, Phong), `shaders_image` (ACES, Reinhard, Gaussian) |
| **`helo-patterns`** | `pure` | `ring_buffer`, `pool` (typed handle pool), `lru_cache`, `resilience` (CircuitBreaker, TokenBucket, exponential backoff), `workflow` (guarded state machine), `evaluator_loop` (bounded Evaluator-Optimizer) |
| **`helo-physics`** | `pure` | `aabb` (`Aabb2`, `Aabb3`), `ray`, `integrator` (Symplectic Euler, Velocity Verlet, RK4), `collision`, `spatial_hash`, `particles` |
| **`helo-compute`** | `pure` | `dsp` (Hann, Hamming, DFT, Radix-2 FFT, Biquad), `graph_csr` (CSR builder, BFS, Dijkstra, PageRank), `prob` (Bloom, Count-Min, HyperLogLog), `ecs` (`SparseSetI64`), `eval_metrics` (F1, ROI, regression delta) |
| **`helo-agent`** | `pure` | `mcp` (JSON-RPC 2.0 MCP codecs), `schema_guard`, `workflow_gate` (step budget & loop breaker), `plugin_policy` (Argon manifest capability scorer), `tool_router` (CLI-first + Agentless), `harness_lock`, `risk_gate`, `bands_monitor` |
| **`helo-ui`** | `pure`, `ui` | `tokens` (`ColorToken`, `SpaceToken`, `RadiusToken`, `FontSizeToken`, `FontWeightToken`, `ShadowToken`, `TransitionToken`), `node` (`VNode`, `StyleSpec`, `A11yProps`, layout & Brick primitives), `state` (`AsyncState<T, E>`, `CircuitBreakerSpec`) |

## Auditing & Running Package Tests

```bash
helo oracle packages/helo-math
helo test packages/helo-math --unit
```
