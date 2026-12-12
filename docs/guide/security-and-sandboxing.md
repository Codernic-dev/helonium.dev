# Security, Ed25519 Signed Capsules & OS Sandboxing

Helonium v2.0 extends compile-time 11-bit capability tracking with cryptographic `.hplug` v2/v3 capsule authentication, deterministic fuel/memory execution traps, metered stdlib calls, W^X JIT guard pages, OS-level worker isolation, hardware-ready AEAD (`AES-256-GCM` & `ChaCha20-Poly1305`), Argon2id, explicit `zeroize_bytes`, and linear zero-copy OS memory handles.

## 1. Ed25519 Signed `.hplug` v2 / v3 Hot-Plugin Capsules

AI-synthesized tools and modular capabilities executed inside the `CapabilityWheel` are packaged as signed `.hplug` v2/v3 capsules (`helo build --plugin [--universal] --sign-key <64-hex-seed>`):

- **Cryptographic Attestation**: Pure `std` **Ed25519 (RFC 8032)** signatures verify publisher identity and per-slice BLAKE3 digests before any native machine code or GPU payload enters executable memory.
- **Universal Multi-OS / GPU Slices (`.hplug` v3)**: Bundles native OS slices (`OS_LINUX`, `OS_MACOS`, `OS_WINDOWS`), `WASM32` fallback, and GPU shaders (`PTX`, `SPIR-V`, `Metal`, `WGSL`) in one signed envelope.
- **Pure Determinism Gate**: Guest plugins tagged `#[capabilities(pure)]` cannot mutate shared global state across invocations, preserving strict `Input -> Output` purity.
- **Zero-Copy Buffer ABI**: Guests exchange `Bytes` payloads directly (`plugin::input_bytes()`, `plugin::ret_bytes(...)`) alongside `i64` scalars.

## 2. Deterministic Fuel/Gas & Memory Caps (`setjmp`/`longjmp`)

Every bounded plugin call enforces hard computational and heap budgets:

- **Fuel / Instruction Ticks & Metered Stdlib**: Exceeding `max_ticks` or performing excess allocations inside metered stdlib helpers deterministically unwinds back to the host via `setjmp`/`longjmp` traps, surfacing clean diagnostics in `plugin::last_trap()` without crashing the host process or stalling on infinite loops.
- **Heap Quota (`max_bytes`)**: Prevents OOM conditions from untrusted or AI-generated plugins.

## 3. W^X JIT Guard Pages & OS Sandbox Isolation

- **Strict W^X + Guard Pages**: Native JIT arenas never map writable and executable pages simultaneously and bracket allocated slabs with unreadable guard pages.
- **Process-Level OS Sandbox (`HELO_SANDBOX_WORKER`)**: High-risk plugin execution can isolate execution in a constrained subprocess worker with dropped OS privileges and capability-filtered endpoints.

## 4. Linear Zero-Copy OS Regions (`MmapRegion`, `ShmRegion`)

For reading large `.cart` / `.dna` weights and achieving `< 100 us` inter-lobe IPC without global lock contention:

```hl
#[capabilities("fs")]
pub fn inspect_cartridge(path: str) -> usize {
    let region: MmapRegion = sys::mmap_open(path);
    let view: &[u8] = region.as_slice();
    view.len()
}
```

`MmapRegion` (`sys::mmap_open`, gated by `CAP_FS`) and `ShmRegion` (`sys::shm_region_create` / `sys::shm_region_open`, gated by `CAP_SYS`) are linear handles providing contiguous `&[u8]` / `&mut [u8]` slices with deterministic cleanup and zero per-byte mutex locking.
