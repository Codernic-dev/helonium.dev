# Security Policy

## Supported Versions

| Version | Status |
| :--- | :--- |
| `2.2.x` | Supported (active security & compiler updates) |
| `< 2.0` | End of life |

## Security Model & Scope

Helonium enforces three explicit security layers documented in [THREAT_MODEL.md](THREAT_MODEL.md) and [Security, Memory Safety & Proofs Matrix](https://helonium.dev/wiki/guide/security-and-proofs-matrix.html):

1. **Compile-Time Invariants (Non-Negotiable)**: Ownership / NLL borrow checking, 11-bit static capability checking (`O502`), `Secret<str>` log/serialization leakage prevention (`O503`), hardcoded credential scanning (`O501`), anti-suppression (`O101`), and `O403` static interval proofs. `helo.toml` and declarative `[[rules.custom]]` entries cannot weaken or disable any security oracle.
2. **Runtime Execution Boundaries**: Signed `.hplug` Ed25519 capsule verification (RFC 8032), `W^X` + platform guard zones for JIT regions, HMAC-authenticated disk caches, and bounded CPU/memory runtime limits. See `THREAT_MODEL.md` for explicit OS sandbox differences (Linux / macOS / Windows) and pure-`std` crypto audit status.
3. **Host OS & FFI Boundary**: `extern "C"` FFI calls run native code outside Helonium borrow/capability guarantees under OS host privileges (`#[capabilities(ffi)]`). Untrusted source parsing (`helo check --json`) should run check-only in a resource-bounded subprocess.

## Reporting a Vulnerability

If you discover a security vulnerability in the compiler, stdlib/crypto implementation, `.hplug` capsule loader, JIT memory protections, or toolchain installers, please report it responsibly **without** opening a public GitHub issue.

- **Email**: `security@helonium.dev`
- **Include**: Affected component & version (`2.2.x`), minimal `.hl` / `.hplug` or CLI reproduction steps, and expected vs. observed behavior.

We acknowledge valid reports within **48 hours** and coordinate remediation and advisory publication prior to public disclosure.

## Reproducible Security Conformance Tests

Run the security & proofs conformance suite locally from a source checkout:

```bash
cargo test --test v04_sovereign_tests --test v095_cap_sys_tests \
  --test v16_p1_plugin_hardening_tests --test v17_s4_security_ed25519_sandbox_tests \
  --test v20_relational_proofs_tests
```
