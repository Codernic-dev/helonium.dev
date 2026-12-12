# Capabilities, Isolation & Compiler Architecture (v2.0)

Helonium replaces ambient operating system authority with an **11-bit static capability model** at compile time, paired with **Ed25519 signed `.hplug` v2 sandboxes**, fuel/memory traps, and linear zero-copy OS handles at runtime.

## 1. The 11-Bit Static Capability Model

Every side-effecting stdlib call requires its capability bit to be declared in `#[capabilities(...)]` and allowed by the package manifest (`CAP_ALL = 0x7FF`):

```text
Violation Check: (Callee_Required & ~Caller_Held) != 0  ==>  Oracle O502
```

Functions marked `#[capabilities(pure)]` hold bitmask `0`: they cannot perform host I/O, mutate cross-call global state, spawn tasks, or touch unguarded OS resources.

### Capability Bitmask Matrix

| Token | Bit | Hex Mask | Exact Guarded Operations |
| :--- | :--- | :--- | :--- |
| `"fs"` | `1 << 0` | `0x001` | `fs::*`, `sys::mmap_open`, `sys::mmap_ro` |
| `"net"` | `1 << 1` | `0x002` | `http::{get, post_json, request, pool_stats}`, `Server::{bind, bind_tls}`, `SseSink::*`, `ws::*` |
| `"db"` | `1 << 2` | `0x004` | `Db::open`, `db.*`, `pg::{connect, pool_*, tx_*, with_rls_tx}`, `redis::connect` |
| `"ffi"` | `1 << 3` | `0x008` | `extern "C"`, `.hplug` v2 capsule loading & bounded calls |
| `"ai"` | `1 << 4` | `0x010` | `AiModel::*`, `ai::*`, `deming::*` |
| `"ui"` | `1 << 5` | `0x020` | `ui::{mount, el, set_text, render_html, canvas_*}` |
| `"gpu"` | `1 << 6` | `0x040` | `#[kernel]` GPU compute kernels (Metal MSL / SPIR-V) |
| `"sys"` | `1 << 7` | `0x080` | `sys::{region_alloc, atomic_cas, shm_region_create, shm_region_open}` |
| `"time"` | `1 << 8` | `0x100` | `time::{now_unix_sec, now_unix_ms, monotonic_ns}`, `uuid::v7` |
| `"rng"` | `1 << 9` | `0x200` | `crypto::random_bytes`, `uuid::{v4, v7}` |
| `"stdio"` | `1 << 10` | `0x400` | `log::{info, warn, error}` (pure metrics require 0 caps) |
| `"pure"` | `0` | `0x000` | Zero side effects; deterministic `Input -> Output` |
| `"all"` | `0x7FF` | `0x7FF` | Complete capability mask |

## 2. Hexagonal Architecture & System Confinement (`O504`)

- `src/domain/`: Pure domain logic (0 capabilities except explicit pure helpers; `O304` forbids I/O).
- `src/ports/`: Abstract `port` contracts with `requires` / `ensures`.
- `src/adapters/`: Infrastructure implementations (`fs`, `db`, `net`, `MmapRegion`, `ShmRegion`). `sys::*` (`CAP_SYS`) is confined strictly here and to `main.hl`, `*.integ.hl`, `*.e2e.hl` under Oracle `O504` (blocked in `domain/` and `.hplug` plugins).

## 3. Runtime Capsule Sandboxing (`.hplug` v2)

For dynamically loaded plugins and AI-synthesized `CapabilityWheel` tools, v2.0 adds three layers on top of static capabilities (see [Security, Ed25519 & Sandboxing](/guide/security-and-sandboxing)):

1. **Ed25519 RFC 8032 Capsule Verification**: Authenticates `.hplug` v2 manifests and payloads before execution.
2. **Deterministic Fuel & Memory Caps**: Bounded calls (`call_bounded` / `max_ticks` / `max_bytes`) execute inside W^X guard-page slabs with metered stdlib traps (`setjmp`/`longjmp`) and pure isolation for `#[capabilities(pure)]` guests.
3. **OS Worker Sandbox (`HELO_SANDBOX_WORKER`)**: Optional subprocess confinement separating untrusted plugin execution from host state.

## 4. Transitive Call-Graph Closure

Capability requirements propagate automatically across the call graph. Pure helpers (`#[capabilities(pure)]`) can be called from any context, whereas invoking any gated callee requires holding every bit requested by that callee or its transitive callees.
