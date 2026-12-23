#!/usr/bin/env bash
# Prints the GitHub release notes for a version: the "Which file do I need?"
# text from packaging/release-notes.md, then that version's CHANGELOG.md section.
# Used by the Release workflow and by scripts/release-kit.sh, so both write the
# same notes.
#
# Usage: scripts/release-notes.sh [VERSION]   (default: the version in Cargo.toml)
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=${1:-$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)}
sed "s/{VERSION}/$VERSION/g" packaging/release-notes.md
changes=$(awk -v v="$VERSION" '
  $0 ~ "^## \\[?" v "\\]?([ ]|$)" { f = 1; next }
  /^## / { f = 0 }
  f' CHANGELOG.md)
if [ -n "$changes" ]; then
  printf '\n## What'"'"'s new in %s\n%s\n' "$VERSION" "$changes"
fi
