#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_DIR="${HOME}/.claude/skills/helonium"

mkdir -p "$(dirname "$TARGET_DIR")"
rm -rf "$TARGET_DIR"
cp -R "$SCRIPT_DIR/skills/helonium" "$TARGET_DIR"

echo "Installed Claude Code Helonium skill -> $TARGET_DIR"
