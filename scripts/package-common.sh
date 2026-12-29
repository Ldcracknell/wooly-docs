#!/usr/bin/env bash
# Shared setup for release packaging scripts (source this file; do not execute it).
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
VER="$(bash "$ROOT/scripts/check-version.sh")"

copy_licenses() {
  local dest="$1"
  mkdir -p "$dest"
  cp assets/fonts/LICENSE "$dest/fonts-LICENSE.txt"
  cp assets/icons/THIRD_PARTY_NOTICES.txt "$dest/icons-THIRD_PARTY_NOTICES.txt"
}
