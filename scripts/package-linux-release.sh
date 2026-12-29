#!/usr/bin/env bash
# Package a release tarball for Linux (run after `cargo build --release`).
set -euo pipefail
# shellcheck source=scripts/package-common.sh
source "$(dirname "${BASH_SOURCE[0]}")/package-common.sh"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
BIN="${TARGET_DIR}/release/wooly-docs"
if [[ ! -f "$BIN" ]]; then
  echo "Missing $BIN — build with: cargo build --release" >&2
  exit 1
fi
NAME="wooly-docs-${VER}-linux-arch-x86_64"
rm -rf "dist/$NAME" "dist/${NAME}.tar.gz"
mkdir -p "dist/$NAME/licenses"
ln "$BIN" "dist/$NAME/wooly-docs" 2>/dev/null || cp "$BIN" "dist/$NAME/"
cp assets/icons/app-icon.svg "dist/$NAME/app-icon.svg"
cp scripts/install-desktop-user.sh "dist/$NAME/install-portable-menu.sh"
chmod +x "dist/$NAME/install-portable-menu.sh"
cp packaging/linux-portable.txt "dist/$NAME/README.txt"
copy_licenses "dist/$NAME/licenses"
if command -v pigz >/dev/null 2>&1; then
  tar -cf - -C dist "$NAME" | pigz -9 > "dist/${NAME}.tar.gz"
else
  tar -cf - -C dist "$NAME" | gzip -9 > "dist/${NAME}.tar.gz"
fi
echo "Wrote dist/${NAME}.tar.gz"
