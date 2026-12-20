#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="2.3.1"
TARGET=""
OUT_DIR="$ROOT_DIR/dist"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version)
      VERSION="${2#v}"
      shift 2
      ;;
    --target)
      TARGET="$2"
      shift 2
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    -h|--help)
      echo "Usage: $0 [--version <ver>] [--target <triple>] [--out-dir <dir>]"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

HOST_TRIPLE="$(rustc -vV | awk '/^host:/ { print $2 }')"
TARGET_TRIPLE="${TARGET:-$HOST_TRIPLE}"

cd "$ROOT_DIR"
TARGET_BASE="$(cargo metadata --format-version=1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
TARGET_BASE="${TARGET_BASE:-$ROOT_DIR/target}"

MIGRATE_BASE="$(cargo metadata --manifest-path "$ROOT_DIR/tools/helo-migrate/Cargo.toml" --format-version=1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
MIGRATE_BASE="${MIGRATE_BASE:-$ROOT_DIR/tools/helo-migrate/target}"

echo "Building Helonium v${VERSION} release binaries for ${TARGET_TRIPLE}..."
if [[ -n "$TARGET" ]]; then
  cargo build --release --target "$TARGET" --bin helo --bin helo-host
  cargo build --release --manifest-path "$ROOT_DIR/tools/helo-migrate/Cargo.toml" --target "$TARGET"
  BIN_DIR="${TARGET_BASE}/${TARGET}/release"
  MIGRATE_DIR="${MIGRATE_BASE}/${TARGET}/release"
else
  cargo build --release --bin helo --bin helo-host
  cargo build --release --manifest-path "$ROOT_DIR/tools/helo-migrate/Cargo.toml"
  BIN_DIR="${TARGET_BASE}/release"
  MIGRATE_DIR="${MIGRATE_BASE}/release"
fi

PKG_NAME="helonium-${VERSION}-${TARGET_TRIPLE}"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT
BUNDLE_DIR="${STAGE_DIR}/${PKG_NAME}"

mkdir -p "$BUNDLE_DIR/bin" "$BUNDLE_DIR/editors" "$BUNDLE_DIR/docs" "$OUT_DIR"

cp "$BIN_DIR/helo" "$BUNDLE_DIR/bin/helo"
cp "$BIN_DIR/helo-host" "$BUNDLE_DIR/bin/helo-host"
if [[ ! -f "$MIGRATE_DIR/helo-migrate" ]]; then
  echo "error: expected helo-migrate binary at $MIGRATE_DIR/helo-migrate" >&2
  exit 1
fi
cp "$MIGRATE_DIR/helo-migrate" "$BUNDLE_DIR/bin/helo-migrate"
chmod +x "$BUNDLE_DIR/bin/helo" "$BUNDLE_DIR/bin/helo-host" "$BUNDLE_DIR/bin/helo-migrate"
cp "$ROOT_DIR/LICENSE" "$BUNDLE_DIR/LICENSE"

# Copy editor, Tree-sitter, IDE, and AI-agent SDKs (excluding node_modules / build)
for sub in antigravity-plugin claude-code neovim textmate vscode zed; do
  if [[ -d "$ROOT_DIR/editors/$sub" ]]; then
    mkdir -p "$BUNDLE_DIR/editors/$sub"
    tar -C "$ROOT_DIR/editors/$sub" --exclude="node_modules" --exclude="build" -cf - . | tar -C "$BUNDLE_DIR/editors/$sub" -xf -
  fi
done

mkdir -p "$BUNDLE_DIR/editors/tree-sitter"
for item in Cargo.toml grammar.js highlights.scm package.json tree-sitter.json bindings queries src; do
  if [[ -e "$ROOT_DIR/editors/tree-sitter/$item" ]]; then
    cp -R "$ROOT_DIR/editors/tree-sitter/$item" "$BUNDLE_DIR/editors/tree-sitter/$item"
  fi
done

mkdir -p "$BUNDLE_DIR/packages"
for pkg in "$ROOT_DIR"/packages/helo-*; do
  if [[ -d "$pkg" ]]; then
    pkg_name="$(basename "$pkg")"
    mkdir -p "$BUNDLE_DIR/packages/$pkg_name"
    tar -C "$pkg" --exclude="target" --exclude=".git" -cf - . | tar -C "$BUNDLE_DIR/packages/$pkg_name" -xf -
  fi
done

cp "$ROOT_DIR/docs/public/llms.txt" "$BUNDLE_DIR/docs/llms.txt"

cat > "$BUNDLE_DIR/README-INSTALL.txt" <<EOF
Helonium v${VERSION} (${TARGET_TRIPLE}) — Compiler & SDK Bundle
==================================================================

Contents:
  bin/helo, bin/helo-host      Native compiler, JIT, test runner, static checks, Helonium UI & LSP
  bin/helo-migrate             Rust-to-Helonium migrator
  packages/helo-*              Official packages (math, kernels, patterns, physics, compute, agent, ui)
  editors/vscode/              VS Code / Cursor / Antigravity IDE extension + LSP client
  editors/antigravity-plugin/  Global Antigravity plugin
  editors/claude-code/         Global Claude Code skill
  editors/tree-sitter/         Tree-sitter grammar, C11 parser.c & 5 query files
  editors/zed/, editors/neovim/ Zed & Neovim configs
  docs/llms.txt                AI-ready Helonium v2.0 language reference
  LICENSE                      Apache-2.0 Open-Core License (https://github.com/Codernic-dev/helonium.dev)

Quick Install (macOS / Linux):
  1. Copy into ~/.helonium and add ~/.helonium/bin to your PATH
  2. Run ./editors/vscode/install.sh
  3. Run ./editors/antigravity-plugin/install.sh
  4. Run ./editors/claude-code/install.sh
EOF

ARCHIVE_PATH="$OUT_DIR/${PKG_NAME}.tar.gz"
tar -C "$STAGE_DIR" -czf "$ARCHIVE_PATH" "$PKG_NAME"

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

HASH="$(sha256_file "$ARCHIVE_PATH")"
SUMS_FILE="$OUT_DIR/SHA256SUMS.txt"
touch "$SUMS_FILE"
TMP_SUMS="$(mktemp)"
grep -v "  ${PKG_NAME}.tar.gz\$" "$SUMS_FILE" > "$TMP_SUMS" || true
echo "${HASH}  ${PKG_NAME}.tar.gz" >> "$TMP_SUMS"
mv "$TMP_SUMS" "$SUMS_FILE"

echo "Created: $ARCHIVE_PATH"
echo "SHA256 : $HASH"
