#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXT_NAME="codernic.helonium-language-support-2.0.0"

TARGETS=(
  "$HOME/.vscode/extensions"
  "$HOME/.cursor/extensions"
  "$HOME/.antigravity/extensions"
)

installed=0
for dir in "${TARGETS[@]}"; do
  parent="$(dirname "$dir")"
  if [[ -d "$parent" || "$dir" == "$HOME/.vscode/extensions" ]]; then
    mkdir -p "$dir"
    dest="$dir/$EXT_NAME"
    rm -rf "$dest"
    ln -s "$SCRIPT_DIR" "$dest"
    echo "Linked Helonium v2.0 extension -> $dest"
    installed=$((installed + 1))
  fi
done

echo "Done ($installed IDE extension location(s) configured)."
