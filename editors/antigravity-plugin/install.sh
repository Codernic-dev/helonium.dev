#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_DIR="${HOME}/.gemini/config/plugins/helonium"

mkdir -p "$(dirname "$TARGET_DIR")"
rm -rf "$TARGET_DIR"
cp -R "$SCRIPT_DIR" "$TARGET_DIR"
rm -f "$TARGET_DIR/install.sh"

echo "Installed Antigravity Helonium plugin -> $TARGET_DIR"
echo "Restart/start a new Antigravity turn or enable [helonium] in Customizations."
