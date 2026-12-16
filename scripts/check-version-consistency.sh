#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PKG_VER=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
MIG_VER=$(awk -F'"' '/^version = / { print $2; exit }' tools/helo-migrate/Cargo.toml)
META_VER=$(awk -F= '/^version=/ { print $2; exit }' RELEASE_META)
META_DATE=$(awk -F= '/^date=/ { print $2; exit }' RELEASE_META)

echo "Checking version consistency against Cargo.toml ($PKG_VER)..."
test -n "$PKG_VER"
test "${MIG_VER%%.*}" = "${PKG_VER%%.*}" || { echo "FAIL: tools/helo-migrate/Cargo.toml=$MIG_VER major != ${PKG_VER%%.*}"; exit 1; }
test "$META_VER" = "$PKG_VER" || { echo "FAIL: RELEASE_META=$META_VER != $PKG_VER"; exit 1; }
test -n "$META_DATE" || { echo "FAIL: RELEASE_META date is empty"; exit 1; }

MAJ_MIN="${PKG_VER%.*}.x"
grep -q "\`${MAJ_MIN}\`" SECURITY.md || { echo "FAIL: SECURITY.md missing ${MAJ_MIN}"; exit 1; }
grep -q "Helonium v${PKG_VER} " site/index.html || { echo "FAIL: site/index.html meta missing v${PKG_VER}"; exit 1; }
grep -q "\"helo_version\": \"Helonium (helo) v${PKG_VER}" benchmarks/scale/results.json || {
  echo "FAIL: benchmarks/scale/results.json helo_version mismatch"; exit 1;
}
grep -q '"cpu": "[^"]' benchmarks/scale/results.json || {
  echo "FAIL: benchmarks/scale/results.json cpu is empty"; exit 1;
}
echo "OK: all metadata files match Helonium v${PKG_VER}."
