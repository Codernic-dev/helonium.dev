# Capabilities, Isolation & Architecture (v2.0)

Start with one simple rule: **functions can only use system features they explicitly declare.** Helonium replaces implicit ambient OS authority with a static **11-bit capability check** at compile time and sandboxed execution for plugins at runtime.

## 1. Quick Mental Model

Think of `#[capabilities(...)]` as a compile-time permission list on every function:

- `#[capabilities(pure)]`: Zero side effects (math, parsing, business rules).
- `#[capabilities(net, stdio)]`: Can call HTTP/WebSockets and log output, **cannot** read files (`fs`) or access databases (`db`).
- Missing capability = compile error (`O502`):

```text
Violation Check: (Callee_Required & ~Caller_Held) != 0  ==>  Oracle O502
```

## 2. Clean Hexagonal Layering (`domain` / `ports` / `adapters`)

Helonium enforces clean separation between pure logic and external I/O:

- **`src/domain/`**: Pure business logic (`O304` forbids direct file, socket, or database calls).
- **`src/ports/`**: Abstract `port` interfaces with `requires` / `ensures` contracts.
- **`src/adapters/`**: Concrete implementations (`fs`, `db`, `net`, `MmapRegion`, `ShmRegion`). Low-level `sys::*` (`CAP_SYS`) is confined strictly here and in `main.hl`, `*.integ.hl`, `*.e2e.hl` (`O504`).

## 3. Complete Capability Bitmask Reference

| Token | Bit | Hex Mask | Guarded Standard Library Operations |
| :--- | :--- | :--- | :--- |
| `"fs"` | `1 << 0` | `0x001` | `fs::*`, `sys::mmap_open`, `sys::mmap_ro` |
| `"net"` | `1 << 1` | `0x002` | `http::{get, post_json, request, pool_stats}`, `Server::{bind, bind_tls}`, `SseSink::*`, `ws::*` |
| `"db"` | `1 << 2` | `0x004` | `Db::open`, `db.*`, `pg::{connect, pool_*, tx_*, with_rls_tx}`, `redis::connect` |
| `"ffi"` | `1 << 3` | `0x008` | `extern "C"`, `.hplug` plugin loading & bounded calls |
| `"ai"` | `1 << 4` | `0x010` | `AiModel::*`, `ai::*`, `deming::*` |
| `"ui"` | `1 << 5` | `0x020` | `ui::{mount, el, set_text, render_html, canvas_*}` |
| `"gpu"` | `1 << 6` | `0x040` | `#[kernel]` GPU compute kernels (Metal MSL / SPIR-V / PTX / WGSL) |
| `"sys"` | `1 << 7` | `0x080` | `sys::{region_alloc, atomic_cas, shm_region_create, shm_region_open}` |
| `"time"` | `1 << 8` | `0x100` | `time::{now_unix_sec, now_unix_ms, monotonic_ns}`, `uuid::v7` |
| `"rng"` | `1 << 9` | `0x200` | CSPRNG (`crypto::random_bytes`, `uuid::{v4, v7}`) |
| `"stdio"` | `1 << 10` | `0x400` | Structured telemetry (`log::{info, warn, error}`) (pure counters need 0 caps) |
| `"pure"` | `0` | `0x000` | Zero side effects; deterministic `Input -> Output` |
| `"all"` | `0x7FF` | `0x7FF` | Full host capability mask |

## 4. Transitive Propagation & Runtime Sandboxing

Capability checks propagate transitively across the call graph: a caller must hold the union of every bit required by functions it calls. For dynamically loaded `.hplug` plugins at runtime, Helonium adds Ed25519 signature checks, tick/heap limits, and optional OS worker sandboxing—covered in [Security, Signing & Sandboxing](/guide/security-and-sandboxing).
