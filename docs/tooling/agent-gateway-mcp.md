# Helonium Agent Gateway (`helo mcp`)

AI coding agents work best when compiler checks, architectural audits, automated fixes, and hermetic tests are exposed directly as structured tools instead of fragile shell pipelines.

`helo mcp` starts a **zero-dependency Model Context Protocol (MCP) server** over standard input/output (`stdio`), supporting both newline-delimited JSON-RPC (Claude Code, Cursor, Codex, Antigravity) and `Content-Length` framing.

## Setup (One-Line Config)

### Standard Developer Mode (Full Loop)

```json
{
  "mcpServers": {
    "helonium": {
      "command": "helo",
      "args": ["mcp"]
    }
  }
}
```

### Read-Only Audit Mode (`--read-only`)

For untrusted review agents or CI inspectors that must never modify disk files or run test subprocesses:

```json
{
  "mcpServers": {
    "helonium-readonly": {
      "command": "helo",
      "args": ["mcp", "--read-only"]
    }
  }
}
```

> [!WARNING] Security Boundary
> `helo mcp` is a **local developer workspace gateway**, not an OS-level isolation sandbox. Running `helo_test` spawns local compilation/test processes with workspace permissions, and `helo_fix` modifies files when explicitly given `apply=true` and `confirm=true` (preview-only `dry_run` by default). Use `--read-only` to disable disk writes and code execution.

Verify initialization from any terminal:

```bash
printf '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}\n{"jsonrpc":"2.0","id":2,"method":"tools/list"}\n' | helo mcp --read-only
```

## Available MCP Tools

| Tool Name | Underlying Compiler API / Command | Purpose |
| :--- | :--- | :--- |
| `helo_check` | `check_project` / `verify_source_in_memory` | Typecheck, NLL borrow-check, capability check, typed holes (`??`), and compiler oracles on a project path or inline `source` snippet |
| `helo_oracle` | `audit_project` + `build_compliance_json` | Clean-Architecture audit (`ports`, `services`, contracts, limits), `rule_tiers` breakdown, and optional compliance seals (`eu-ai-act,iso42001,nist`) |
| `helo_fix` | `fix::apply_fixes_to_path` | Defaults to safe preview (`apply=false`). Writing files on disk requires explicit `apply=true` and `confirm=true` (blocked in `--read-only`) |
| `helo_test` | `helo test <path> --json` (subprocess isolated) | Runs `--all`, `--unit`, `--integ`, or `--e2e` tests in subprocess isolation so test stdout never corrupts JSON-RPC (blocked in `--read-only`) |
| `helo_inspect` | `inspect::inspect_path_json` | Exports modules, hexagonal `port`/`service`/`inject` graph, `O403` contract proof status, and typed holes |
| `helo_ui_verify` | `check_project_mode(..., Audit)` + `verify_out_dir_antidrift` | Validates Helonium UI layers, design tokens, accessibility, and BLAKE3 generated-output hashes (`O001`–`O708`) |
| `helo_attestation` | `audit_project` + `blake3::hash_hex` | Emits a BLAKE3-sealed attestation JSON binding `compiler_version`, `compiler_git_sha`, project `git_commit`, `oracle`, and compliance profiles |

## Example Autonomous Agent Loop

1. Generate or edit `.hl` modules (using `??` typed holes when scaffolding).
2. Call `helo_check` with `{"path": "."}` or `{"source": "..."}` to retrieve structured diagnostics and expected types.
3. Call `helo_fix` with `{"path": ".", "dry_run": false}` when compiler-suggested edits apply cleanly.
4. Call `helo_oracle` to confirm all non-negotiable security (`O101`, `O501`–`O504`) and project budget invariants pass.
5. Call `helo_test` (`{"path": ".", "tier": "unit"}`) before finishing.
