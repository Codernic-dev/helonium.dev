#!/usr/bin/env bash
set -euo pipefail

REPO="${HELO_REPO:-Codernic-dev/helonium.dev}"
PREFIX="${HELO_PREFIX:-$HOME/.helonium}"
VERSION="${HELO_VERSION:-latest}"
FROM_LOCAL=""
FROM_SOURCE=0
INSTALL_EDITORS=1
MODIFY_PATH=0
TOKEN="${GITHUB_TOKEN:-${GH_TOKEN:-}}"

usage() {
  cat <<'EOF'
Helonium v2.2 Cross-Platform Installer (macOS / Linux)

Usage:
  install.sh [options]

Options:
  --version <ver>       Release version/tag (default: latest)
  --from-local <path>   Install offline from a local .tar.gz release bundle
  --from-source         Build from source inside a cloned Helonium repository
  --prefix <dir>        Installation prefix (default: ~/.helonium)
  --no-editors          Skip installing VS Code / Antigravity / Claude Code integrations
  --modify-path         Append ~/.helonium/bin to your shell profile PATH
  -h, --help            Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="$2"; shift 2 ;;
    --from-local) FROM_LOCAL="$2"; shift 2 ;;
    --from-source) FROM_SOURCE=1; shift ;;
    --prefix) PREFIX="$2"; shift 2 ;;
    --no-editors) INSTALL_EDITORS=0; shift ;;
    --modify-path) MODIFY_PATH=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

detect_target() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "${os}:${arch}" in
    Darwin:arm64|Darwin:aarch64) echo "aarch64-apple-darwin" ;;
    Darwin:x86_64) echo "x86_64-apple-darwin" ;;
    Linux:x86_64|Linux:amd64) echo "x86_64-unknown-linux-gnu" ;;
    Linux:aarch64|Linux:arm64) echo "aarch64-unknown-linux-gnu" ;;
    *)
      echo "Unsupported OS/architecture: ${os}/${arch}" >&2
      exit 1
      ;;
  esac
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

verify_checksum_mandatory() {
  local archive="$1" sums_file="$2"
  if [[ ! -f "$sums_file" ]]; then
    echo "error: missing SHA256SUMS.txt checksum manifest ($sums_file); refusing unverified install" >&2
    exit 1
  fi
  local base expected actual
  base="$(basename "$archive")"
  expected="$(awk -v f="$base" '{ gsub(/^\*/, "", $2); if ($2 == f) { print $1; exit } }' "$sums_file")"
  if [[ -z "$expected" ]]; then
    echo "error: no SHA-256 entry for ${base} in ${sums_file}; refusing unverified install" >&2
    exit 1
  fi
  actual="$(sha256_file "$archive")"
  if [[ "$actual" != "$expected" ]]; then
    echo "SHA-256 mismatch for $base (expected $expected, got $actual)" >&2
    exit 1
  fi
  echo "Verified SHA-256: $actual" >&2
}

download_release_bundle() {
  local target="$1" workdir="$2"
  local api_url release_json ver archive_name sums_path=""
  if ! command -v curl >/dev/null 2>&1; then
    echo "curl is required for online installation" >&2
    exit 1
  fi

  local auth_args=()
  if [[ -n "$TOKEN" ]]; then
    auth_args=(-H "Authorization: Bearer $TOKEN")
  fi

  if [[ "$VERSION" == "latest" ]]; then
    if [[ -n "$TOKEN" ]]; then
      api_url="https://api.github.com/repos/${REPO}/releases/latest"
      release_json="$(curl -fsSL -H "Accept: application/vnd.github+json" "${auth_args[@]}" "$api_url")"
      ver="$(printf '%s' "$release_json" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
    else
      local redir
      redir="$(curl -fsSLI -o /dev/null -w '%{redirect_url}' "https://github.com/${REPO}/releases/latest" || true)"
      ver="${redir##*/}"
      if [[ -z "$ver" || "$ver" == "latest" ]]; then
        release_json="$(curl -fsSL -H "Accept: application/vnd.github+json" "https://api.github.com/repos/${REPO}/releases/latest" || true)"
        ver="$(printf '%s' "$release_json" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
      fi
    fi
  else
    ver="v${VERSION#v}"
  fi

  if [[ -z "$ver" ]]; then
    echo "Could not resolve release tag from https://github.com/${REPO} (set GITHUB_TOKEN if private repo)." >&2
    exit 1
  fi

  local plain_ver="${ver#v}"
  archive_name="helonium-${plain_ver}-${target}.tar.gz"
  local dest_archive="${workdir}/${archive_name}"
  sums_path="${workdir}/SHA256SUMS.txt"

  echo "Downloading ${archive_name} (${ver})..." >&2
  if [[ -n "$TOKEN" ]]; then
    [[ -n "${release_json:-}" ]] || release_json="$(curl -fsSL -H "Accept: application/vnd.github+json" "${auth_args[@]}" "https://api.github.com/repos/${REPO}/releases/tags/${ver}")"
    local asset_url sums_url
    asset_url="$(python3 -c 'import json,sys; d=json.loads(sys.stdin.read()); n=sys.argv[1]; print(next((a["url"] for a in d.get("assets",[]) if a["name"]==n), ""))' "$archive_name" <<< "$release_json")"
    sums_url="$(python3 -c 'import json,sys; d=json.loads(sys.stdin.read()); print(next((a["url"] for a in d.get("assets",[]) if a["name"]=="SHA256SUMS.txt"), ""))' <<< "$release_json")"
    if [[ -z "$asset_url" ]]; then
      echo "Release ${ver} does not contain asset ${archive_name}" >&2
      exit 1
    fi
    curl -fsSL -H "Accept: application/octet-stream" "${auth_args[@]}" "$asset_url" -o "$dest_archive"
    if [[ -z "$sums_url" ]]; then
      echo "Release ${ver} does not contain SHA256SUMS.txt; refusing unverified install" >&2
      exit 1
    fi
    curl -fsSL -H "Accept: application/octet-stream" "${auth_args[@]}" "$sums_url" -o "$sums_path"
  else
    local base_url="https://github.com/${REPO}/releases/download/${ver}"
    curl -fsSL "${base_url}/${archive_name}" -o "$dest_archive"
    curl -fsSL "${base_url}/SHA256SUMS.txt" -o "$sums_path"
  fi

  verify_checksum_mandatory "$dest_archive" "$sums_path"
  echo "$dest_archive"
}

TMP_WORK="$(mktemp -d)"
trap 'rm -rf "$TMP_WORK"' EXIT

TARGET="$(detect_target)"
ARCHIVE=""

if [[ "$FROM_SOURCE" -eq 1 ]]; then
  if [[ ! -f "Cargo.toml" || ! -x "scripts/package-release.sh" ]]; then
    echo "--from-source must be run from the Helonium repository root" >&2
    exit 1
  fi
  ./scripts/package-release.sh --version "2.2.0" --target "$TARGET" --out-dir "$TMP_WORK"
  ARCHIVE="$TMP_WORK/helonium-2.2.0-${TARGET}.tar.gz"
elif [[ -n "$FROM_LOCAL" ]]; then
  [[ -f "$FROM_LOCAL" ]] || { echo "Local archive not found: $FROM_LOCAL" >&2; exit 1; }
  ARCHIVE="$FROM_LOCAL"
  verify_checksum_mandatory "$ARCHIVE" "$(dirname "$ARCHIVE")/SHA256SUMS.txt"
else
  ARCHIVE="$(download_release_bundle "$TARGET" "$TMP_WORK")"
fi

EXTRACT_DIR="$TMP_WORK/extract"
mkdir -p "$EXTRACT_DIR" "$PREFIX"
tar -xzf "$ARCHIVE" -C "$EXTRACT_DIR"
BUNDLE_ROOT="$(find "$EXTRACT_DIR" -mindepth 1 -maxdepth 1 -type d | head -n 1)"

rm -rf "$PREFIX/bin" "$PREFIX/editors" "$PREFIX/docs" "$PREFIX/packages"
mkdir -p "$PREFIX/bin"
cp -R "$BUNDLE_ROOT/bin/." "$PREFIX/bin/"
chmod +x "$PREFIX/bin/helo" "$PREFIX/bin/helo-host" "$PREFIX/bin/helo-migrate" 2>/dev/null || true
[[ -d "$BUNDLE_ROOT/editors" ]] && cp -R "$BUNDLE_ROOT/editors" "$PREFIX/editors"
[[ -d "$BUNDLE_ROOT/packages" ]] && cp -R "$BUNDLE_ROOT/packages" "$PREFIX/packages"
[[ -d "$BUNDLE_ROOT/docs" ]] && cp -R "$BUNDLE_ROOT/docs" "$PREFIX/docs"
[[ -f "$BUNDLE_ROOT/README-INSTALL.txt" ]] && cp "$BUNDLE_ROOT/README-INSTALL.txt" "$PREFIX/README-INSTALL.txt"

if [[ "$INSTALL_EDITORS" -eq 1 && -d "$PREFIX/editors" ]]; then
  echo "Configuring editor & AI-agent integrations..."
  [[ -x "$PREFIX/editors/vscode/install.sh" ]] && "$PREFIX/editors/vscode/install.sh" || true
  [[ -x "$PREFIX/editors/antigravity-plugin/install.sh" ]] && "$PREFIX/editors/antigravity-plugin/install.sh" || true
  [[ -x "$PREFIX/editors/claude-code/install.sh" ]] && "$PREFIX/editors/claude-code/install.sh" || true
fi

if [[ "$MODIFY_PATH" -eq 1 ]]; then
  line="export PATH=\"${PREFIX}/bin:\$PATH\""
  for rc in "$HOME/.zshrc" "$HOME/.bashrc" "$HOME/.profile"; do
    if [[ -f "$rc" ]] && ! grep -qF "${PREFIX}/bin" "$rc"; then
      printf '\n# Helonium toolchain\n%s\n' "$line" >> "$rc"
      echo "Updated PATH in $rc"
    fi
  done
fi

echo ""
echo "Helonium installed cleanly into: $PREFIX"
echo "Add to your PATH if not already present:"
echo "  export PATH=\"${PREFIX}/bin:\$PATH\""
echo "Verify with:"
echo "  ${PREFIX}/bin/helo --version"
