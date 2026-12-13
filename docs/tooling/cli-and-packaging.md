# Helonium CLI & Packaging (v2.1)

The unified `helo` binary handles script execution (`run`), compilation (`build`), static checking (`check`, `oracle`), testing (`test`), formatting (`fmt`), UI compilation (`ui`), SDK generation (`sdk`), and IDE LSP (`lsp`).

## Command Reference

```bash
helo run    [path] [--receipt <out.json>] [-- <args>...]   # W^X JIT execution + receipt
helo build  [path] [-o out] [--target <t>] [--emit cdylib] [--plugin] [--universal]
helo ui     <init|guide|catalog|assemble|sync-registry|build|verify|ir>  # Typed UI compiler
helo check  [path] [--json]                                # Typecheck + NLL + interval/SMT proofs + Oracles
helo fix    [path] [--dry-run] [--json]                    # Deterministic safe auto-fixes
helo test   [path] [--unit | --integ | --e2e | --all | --mutate | --fuzz] [--json]
helo fmt    [path] [--check]                               # Canonical deterministic formatting
helo ast    <file.hl> [--json | --from-json]               # Canonical AST JSON round-trip
helo lsp                                                   # Zero-dep JSON-RPC 2.0 Language Server
helo mcp [--read-only]                                    # Model Context Protocol (MCP) Agent Gateway
helo version [--json]                                      # Compiler version, git revision & commit SHA
helo oracle [path] [--compliance[=eu-ai-act,iso42001,nist]] [--json]
helo init   <dir>  [--lib | --app]                         # Scaffold clean-architecture project
helo pack   [path] [--cpk | --caf] [-o out]                # Deterministic BLAKE3 bundle
helo bundle [path] [--universal] [-o out.caf]              # Universal multi-device .caf v2 bundle
helo inspect <app.caf> [--json]                            # Verify and inspect .caf v2 bundle
helo symbols [path] [--json]                               # Symbol table & port ABI hashes
helo sdk    [bindings|bindgen|wit] [path] [-o dir]         # Emit C/Rust/TS/WIT SDK & import C headers
helo migrate <audit|convert|bridge|verify> [args...]       # Migrate Rust crates to Helonium
helo bench  [loc | <file.hl> | kernels] [--json]           # Compiler, JIT, or BitNet SIMD benchmarks
helo targets                                               # List supported CPU, WASM32, and GPU targets
```

## AI & RLVR Machine-Readable APIs (`--json`)

- **`helo check --json`**: Returns `{ "ok": ..., "diagnostics": [...], "holes": [...], "oracle": ... }` with exact byte spans, line/col, expected vs found types, and `??` typed-hole scopes.
- **`helo ast <file.hl> --json` & `--from-json`**: Deterministic AST serialization aligned with `helo fmt` for non-autoregressive AST synthesis.
- **`helo oracle --json`**: Emits per-file line counts, max function line counts, and any `O001`–`O708` violations (`--compliance=eu-ai-act,iso42001,nist` adds BLAKE3-sealed compliance sections).
- **`helo test --unit --json` / `--mutate`**: Hermetic unit test pass/fail status, or isolated child-worker AST mutation testing (`--min-score`).
- **`helo bench kernels --json`**: Compares single-thread and multi-thread NEON/AVX2 `simd::ternary_matvec_par` vs Rust scalar reference throughput.

## Manifests & Receipts

- **`helo.toml` / project manifest**: Configures entry point, capability bounds, and execution quotas (`codernic-manifest.json` / `codernic-app.json` are also recognized).
- **`helo.lock`**: Deterministic BLAKE3 content lockfile.
- **`helo run --receipt <file.json>`**: Writes BLAKE3 execution digest, exit code, duration, and oracle attestation.
- **DWARF v4 & Mach-O Symbols**: Native builds emit `.debug_line` / `__DWARF`, symbol tables (`LC_SYMTAB`), and SHA-256 Mach-O `LC_CODE_SIGNATURE` superblobs automatically.
