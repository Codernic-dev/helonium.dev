# Show HN & Technical Launch Checklist

## Positioning Rule
- **Zero hype, zero attacks on Rattle.** Lead with honest complementarity and reproducible evidence.
- **One technical comparison post first** (while Anthropic's Dec 17 Rattle release is active), then **one Show HN** backed by live proof.

## Pre-Flight Checklist
- [x] `THREAT_MODEL.md` published and linked from `SECURITY.md`
- [x] Live Zero-JS native Helonium SSR app deployed at `https://helonium.dev/app/`
- [x] Sandboxed check-only `helo check --json` live at `https://helonium.dev/app/rules/compile`
- [x] Declarative `[[rules.custom]]` enforced in `src/oracle/custom_rules.rs` (`helo.toml`)
- [x] Additive `helo inspect --json` v2 emits `modules`, `capabilities`, `hexagonal_graph`, `structs`, `enums`, `calls`, `holes`, `diagnostics`
- [x] CSF `code_daemon` streams `arch_updated` SSE to `LiveArchCanvas`
- [ ] Record 30–45s screen capture:
  1. Split screen: AI prompt on left (`AgentChatPane`), `LiveArchCanvas` on right.
  2. Agent writes a `.hl` `port` + `service` with a deliberate `O502` violation + `??` typed hole.
  3. Canvas updates live on `file_saved` (red `O502`, amber `?? 1`).
  4. Agent fixes capability + hole → canvas flips green (`OK`, `O403`).
- [ ] Copy-paste reproducible benchmark command:
  ```bash
  curl -fsSL https://helonium.dev/install.sh | bash
  helo bench loc --json
  ```

## Suggested Show HN Title
`Show HN: Helonium – Zero-LLVM Rust-like language enforcing capabilities, secrets, and architecture for AI agents`

## First Comment (Keep Technical & Candid)
Link directly to `THREAT_MODEL.md`, `https://helonium.dev/app/`, `https://helonium.dev/app/rules/compile`, and clearly state what is *not* formally verified or externally audited yet (pure-`std` crypto/TLS, parser, codegen).
