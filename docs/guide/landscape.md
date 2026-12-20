# Ecosystem & Verification Landscape

As AI coding agents produce software faster than humans can inspect every line, multiple teams and research groups are converging on the same core shift: moving software guarantees from informal prompts and post-hoc reviews into **compiler-enforced rules, contracts, and machine-checked proofs**.

This page situates **Helonium v2.3.1** alongside related initiatives—acknowledging what each approach does well, where they overlap, and where their engineering trade-offs differ.

---

## 1. Related Initiatives

### Rattle (Anthropic, December 2026)

In December 2026, Anthropic open-sourced **Rattle** (`anthropics/rattle`, Apache-2.0) as a research preview exploring formal mathematical verification for AI-authored systems code.

- **Where Rattle is notably strong**:
  - Pairs Rust-like syntax and a Polonius-inspired borrow checker with **dependent types** and native `requires` / `ensures` contracts.
  - Bundles **AnTT**, a custom Cubical type-theory proof assistant built to check AI-authored proofs (including large mathematical theorem corpora).
  - Extends verification through a formal **x86-64 Linux processor model** all the way down to raw machine-code bytes, demonstrated on a verified `zlib` implementation with inline AVX-512 assembly.
  - Ships explicit agent skill files (`AGENTS.md`, `SKILL.md`) so coding agents can iterate on implementations and proofs together.
- **Scope & caveats (as documented by Anthropic)**:
  - Published explicitly as an **unmaintained research preview**, not security audited, and currently targeting **x86-64 Linux** without `glibc` integration.
  - Its trusted base still includes the frontend lowering, the proof checker, and fidelity of the x86-64 model to real silicon.

### Verified Rust: Verus, Creusot & Kani

A mature ecosystem adds formal verification directly to mainstream Rust without changing languages:

- **Verus**: SMT-based deductive verification for low-level systems Rust using ghost code and linear types (widely used for OS kernels, hypervisors, and evaluated on agent benchmarks like *VeruSAGE-Bench*).
- **Creusot**: Deductive Rust verification via Pearlite contracts, prophecy variables for mutable borrows, and termination checks.
- **Kani (AWS)**: Bit-precise symbolic model checking for Rust that detects panics, overflows, and edge-case bugs without manual interactive proofs.

**Strength**: Seamless compatibility with existing Rust codebases and libraries. **Trade-off**: Verification layers ride on top of `rustc`/LLVM, inheriting Rust's compile times and leaving ambient authority / architectural layer enforcement to external tooling.

### Interactive Proof Assistants: Lean 4, F* & Extraction Bridges

General-purpose proof assistants provide the smallest, most battle-tested trusted kernels:

- **Lean 4** (plus benchmarks such as Berkeley RDI's *Vero*): Serves as both a functional language and a theorem prover where agents fill implementation bodies against frozen specifications.
- **F\***: Effectful verification language proven on high-assurance systems such as cryptographic stacks (Project Everest).
- **Extraction toolchains (`Charon`, `Aeneas`, `Hax`)**: Lift real Rust code into Lean 4 or F\* for machine-checked proofs.

**Strength**: Highest mathematical assurance with minimal trusted kernels. **Trade-off**: Steeper proof-engineering overhead for day-to-day application, UI, and networked service development.

### Neuro-Formal Verification (NFV) Pipelines

Emerging tools (such as *Predictable Code / Predictable Machines* and Dafny/CBMC agent workflows) keep mainstream languages (Java, TypeScript, Kotlin, C#) while translating specifications and critical paths into Lean or Z3 for automated checking.

**Strength**: Zero language migration for existing enterprise teams. **Trade-off**: Translation layers between source semantics and solver models introduce extra trust boundaries and maintenance surface.

---

## 2. How Approaches Differ Architecturally

| Dimension | Rattle (Research Preview) | Verus / Kani / Creusot | Lean 4 / F* | Helonium v2.3.1 |
| :--- | :--- | :--- | :--- | :--- |
| **Primary Focus** | End-to-end proof down to x86-64 bytes | Formal checks for existing Rust code | Foundational machine-checked proofs | Everyday capability-safe systems & agent velocity |
| **Proof Mechanism** | Dependent types + AnTT Cubical prover | SMT deductive / symbolic model checking | Small interactive prover kernel | Interval/relational abstract domain + `QF_BV` SMT export + pure-`std` structural IR validation & traceability (`--cert`, `helonium-build-cert-v2`) |
| **Authority & Secrets** | Memory/spec verification focus | External / convention-based | Effect systems (especially F\*) | Built-in 11-bit `#[capabilities(...)]`, unprintable `Secret<str>`, OS sandboxes, signed `.hplug` |
| **Architecture Rules** | Not the core goal | External linters / review | Module discipline | Compiler-enforced `port`/`service`/`inject`, `O001`–`O708` |
| **Codegen & Targets** | x86-64 Linux | LLVM via `rustc` | C / LLVM / interpreters | Direct zero-LLVM x86_64, ARM64, WASM32, Metal/CUDA/WGSL/SPIR-V |
| **Status** | Unmaintained research preview | Active open-source ecosystem | Mature research & production niches | Active v2.3.1 open-core compiler & fullstack toolchain |

---

## 3. Where Helonium Sits

Helonium does **not** aim to replace deep interactive proof assistants like AnTT, Lean 4, or Coq/Rocq, nor does it prove full silicon-level equivalence to a formal CPU model.

Instead, Helonium optimizes for a different, complementary point in the design space: **fast, practical, end-to-end guardrails for shipping software daily**—especially when humans and AI agents collaborate on real backends, CLI tools, plugins, UIs, and SIMD/GPU workloads.

### Recent Milestones (v2.3.1 · 2026-12-20)

- **Security & Memory Hardening**: Strict two-segment **W^X ELF64** emission (`PF_R|PF_X` + `PF_R|PF_W`), reclaimable `JSON_TABLE` and thread-tagged `str` arenas with automatic loop/scope drops, and a 16-shard `RwLock` dense `vec_slab`.
- **Verification & Proofs**: Expanded relational DBM domain (`128` variables), semantic `Exit(104)` bounds-check elision counter, exact 64-bit **`QF_BV` SMT-LIB2 exporter**, pure-`std` **structural CFG/ref validator**, full canonical IR BLAKE3 hashing, and standalone-verifiable **`--cert`** build validation certificates (`helonium-build-cert-v2`, 3-state `verified` / `failed` / `not_checked`).
- **Compiler Performance**: Loop-depth-weighted register allocation, safe XMM-resident floating-point codegen, exact 2-fold Mersenne `%` fast path, counted `×4` loop unrolling, and adaptive inlining / LICM / CSE / devirt.
  - On 15× `v2.3.1` runs ([Benchmarks](/guide/benchmarks)): `loop200m` **`390.235 ms`** (`1.959 ms` cold / `0.305 ms` warm), `matvec` **`4.218–6.762 ms`**, and `deflate_256k_x100` **`1,262.3–1,298.8 MB/s`**.
- **Binary Size & Multi-Arch**: EOF-trailer host stitching shrinks hosted binaries from `15.83 MB` to **`3.41 MB`** (**-78.5%**), while freestanding `linux-arm64` W^X binaries (**`525–733 B`**) execute accurately under `qemu-aarch64`.

---

*See also: [Reproducible Benchmarks](/guide/benchmarks), [Security, Proofs & Test Matrix](/guide/security-and-proofs-matrix), and [AI Agents, Typed Holes & Traces](/guide/ai-dna-and-rlvr).*
