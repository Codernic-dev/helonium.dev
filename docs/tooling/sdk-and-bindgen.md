# SDK, Bindgen, WIT, and Migration Tooling

The Helonium SDK (`helo sdk`) and migration engine (`helo migrate`) enable bidirectional interoperability between Helonium, native C ABIs, WebAssembly Component Models (WIT), and foreign language ecosystems (TypeScript, Python, Rust).

## Command Overview

```bash
# Generate foreign language bindings from Helonium packages
helo sdk bindings [--lang <ts|py|c>] [-o <out_dir>]

# Generate Helonium extern bindings from C headers
helo sdk bindgen <header.h> [-o <out_dir>] [--prefix <prefix>]

# Export WebAssembly Component Model WIT interface definitions
helo sdk wit [package_path] [-o <output.wit>]

# Audit legacy foreign codebases for Helonium capability readiness
helo migrate audit <path> [--lang <rust|go|c>]

# Convert foreign code directly to Helonium AST
helo migrate convert <source_file> -o <target.hl>

# Generate bidirectional FFI adapter bridge
helo migrate bridge <header_or_spec> -o <bridge_dir>
```

---

## C ABI Header Bindgen (`helo sdk bindgen`)

The `bindgen` command parses ISO C99/C11 header files using Helonium's integrated clang-free AST parser and emits type-safe `extern "C"` Helonium modules.

### Usage

```bash
helo sdk bindgen /usr/include/sodium.h -o src/ffi/sodium/ --prefix crypto_
```

### Generated Output Example

Given a C declaration:

```c
// sodium.h
int crypto_aead_chacha20poly1305_encrypt(
    unsigned char *c, unsigned long long *clen_p,
    const unsigned char *m, unsigned long long mlen,
    const unsigned char *ad, unsigned long long adlen,
    const unsigned char *nsec, const unsigned char *npub,
    const unsigned char *k
);
```

Helonium generates clean, memory-safe interface declarations:

```hl
// src/ffi/sodium/bindings.hl
extern "C" {
    fn crypto_aead_chacha20poly1305_encrypt(
        c: &mut Bytes,
        clen_p: &mut i64,
        m: &Bytes,
        mlen: i64,
        ad: &Bytes,
        adlen: i64,
        nsec: &Bytes,
        npub: &Bytes,
        k: &Bytes
    ) -> i32;
}
```

---

## WebAssembly Component Model WIT (`helo sdk wit`)

Helonium natively supports the W3C WebAssembly Component Model. The `sdk wit` command extracts public ports and data structures, emitting formal `.wit` interface definitions.

### Usage

```bash
helo sdk wit src/ports/sensor_port.hl -o wit/sensor.wit
```

### Generated WIT Specification

```wit
package codernic:sensor@1.0.0;

interface sensor-reading {
    record reading-meta {
        sensor-id: string,
        timestamp-ns: s64,
        temperature-celsius: float64,
        is-nominal: bool,
    }

    record-telemetry: func(sample: reading-meta) -> result<s64, string>;
}

world sensor-gateway {
    export sensor-reading;
}
```

---

## Foreign Language & Closed Binary SDKs (`helo sdk bindings`)

To embed Helonium libraries within TypeScript, Python, Rust, or C runtimes—or distribute closed-source binary SDKs without `.hl` source disclosure via `helo build --emit cdylib`—`helo sdk` generates `clippy`-clean, ABI-hashed wrapper artifacts (`ED_FFI_SDK_ABI_HASH`, `HeloBytes`, `HeloJson`, `HeloOption`, `HeloResult`):

| Output Artifact | Purpose | Highlights |
| :--- | :--- | :--- |
| **C Header (`.h`)** | C / C++ / Python CFFI | Struct layouts (`#[repr(C)]`), `HeloBytes` / `HeloJson` / `HeloResult_*` types |
| **Rust FFI (`_ffi.rs`)** | Native Rust hosts | Zero-`#[allow]` `clippy`-clean extern declarations + `ED_FFI_SDK_ABI_HASH` |
| **TypeScript (`.d.ts`)** | Node / Browser / WASM | `bigint` / `number` / `Uint8Array` / `HeloResult<T, E>` declarations |
| **WIT (`.wit`)** | W3C Component Model | Portable interface & world definitions |

```bash
# Build native shared library (.so / .dylib / .dll) without DWARF + emit SDK
helo build my_sdk --emit cdylib -o dist/libmy_sdk.so
helo sdk bindings my_sdk -o dist/sdk/
helo sdk wit my_sdk -o dist/sdk/my_sdk.wit
```

---

## Legacy Migration Engine (`helo migrate`)

The `migrate` subsystem guides modernization of legacy Rust, Go, or C codebases into sovereign Helonium modules.

### 1. Capability Audit (`helo migrate audit`)

Scans foreign source code for ambient authority violations (e.g., unconstrained network requests, unrestricted filesystem access):

```bash
$ helo migrate audit legacy_service/ --lang rust
[AUDIT] Scanning legacy_service/ (Rust) ...
Found 14 ambient I/O calls:
- std::net::TcpStream::connect (4 occurrences) -> Needs CAP_NET
- std::fs::File::open (8 occurrences) -> Needs CAP_FS
- std::time::SystemTime::now (2 occurrences) -> Needs CAP_TIME
Recommendation: Extract into 2 ports and isolate in adapters.
```

### 2. Automated AST Conversion (`helo migrate convert`)

Translates structural code and pure algorithms directly into Helonium syntax:

```bash
helo migrate convert legacy_service/src/math.rs -o src/domain/math.hl
```

### 3. FFI Bridge Synthesis (`helo migrate bridge`)

Generates dual-ended bridge adapters connecting legacy C/Rust libraries with new Helonium ports, enforcing `O504` capability confinement at the boundary.
