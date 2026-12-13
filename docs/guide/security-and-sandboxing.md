# Security, Ed25519 Signed Capsules & OS Sandboxing

Helonium pairs compile-time capability checks with cryptographic plugin signing (`.hplug`), hard CPU/memory traps, W^X JIT guard pages, optional subprocess isolation, built-in AEAD cryptography (`AES-256-GCM`, `ChaCha20-Poly1305`), key derivation, and linear zero-copy OS memory regions.

## 1. Ed25519 Signed `.hplug` Plugin Capsules

Hot-loadable plugins and extension modules are packaged as signed `.hplug` capsules:

```bash
helo build plugin.hl --plugin -o plugin.hplug --sign-key <64-hex-seed>
```

- **Cryptographic Attestation**: Pure `std` **Ed25519 (RFC 8032)** signatures verify publisher identity and per-slice BLAKE3 digests before any native machine code or GPU payload enters executable memory.
- **Universal Multi-OS / GPU Slices (`.hplug` v3)**: Can bundle native OS slices (`OS_LINUX`, `OS_MACOS`, `OS_WINDOWS`), `WASM32` fallback, and GPU shaders (`PTX`, `SPIR-V`, `Metal`, `WGSL`) in one signed envelope.
- **Pure Determinism Gate**: Guest plugins tagged `#[capabilities(pure)]` cannot mutate shared global state across invocations, preserving deterministic `Input -> Output` behavior.
- **Zero-Copy Buffer ABI**: Guests exchange `Bytes` payloads directly (`plugin::input_bytes()`, `plugin::ret_bytes(...)`) alongside `i64` scalars.

## 2. Deterministic Fuel/Gas & Memory Caps (`setjmp`/`longjmp`)

Every bounded plugin call enforces hard computational and heap budgets:

- **Fuel / Instruction Ticks & Metered Stdlib**: Exceeding `max_ticks` or exceeding allocation limits unwinds cleanly back to the host via `setjmp`/`longjmp` traps, surfacing diagnostics in `plugin::last_trap()` without crashing the host process or hanging on infinite loops.
- **Heap Quota (`max_bytes`)**: Prevents OOM crashes from untrusted plugins.

## 3. W^X JIT Guard Pages & OS Sandbox Isolation

- **Strict W^X + Guard Pages**: Native JIT arenas never map writable and executable pages simultaneously and surround allocated slabs with unreadable guard pages.
- **Process-Level OS Sandbox (`HELO_SANDBOX_WORKER`)**: High-risk plugin execution can isolate execution in a constrained worker subprocess with dropped OS privileges.

## 4. Linear Zero-Copy OS Regions (`MmapRegion`, `ShmRegion`)

For reading large immutable weight files or fast shared-memory IPC between worker processes without lock contention:

```hl
#[capabilities("fs")]
pub fn inspect_weights(path: str) -> usize {
    let region: MmapRegion = sys::mmap_open(path);
    let view: &[u8] = region.as_slice();
    view.len()
}
```

`MmapRegion` (`sys::mmap_open`, gated by `"fs"`) and `ShmRegion` (`sys::shm_region_create` / `sys::shm_region_open`, gated by `"sys"`) provide contiguous `&[u8]` / `&mut [u8]` views with deterministic cleanup on scope exit.
