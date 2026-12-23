#!/usr/bin/env bash
# Sets a new version everywhere it appears:
#   Cargo.toml and Cargo.lock, packaging/arch/PKGBUILD (pkgrel back to 1),
#   the pinned flake URL and file names in README.md and docs/INSTALL.md,
#   and a new empty section at the top of CHANGELOG.md.
# It doesn't commit. Fill in the changelog, check `git diff`, then commit.
#
# Usage: scripts/bump-version.sh NEW_VERSION     e.g. scripts/bump-version.sh 0.4.0
set -euo pipefail
cd "$(dirname "$0")/.."
NEW=${1:?usage: scripts/bump-version.sh NEW_VERSION}
[[ $NEW =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "error: version must look like 1.2.3" >&2; exit 1; }
OLD=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
[ "$OLD" != "$NEW" ] || { echo "error: Cargo.toml is already at $NEW" >&2; exit 1; }

sed -i "0,/^version *= *\"$OLD\"/s//version = \"$NEW\"/" Cargo.toml
cargo update --offline -p file_killer >/dev/null 2>&1 || cargo update -p file_killer >/dev/null
sed -i "s/^pkgver=.*/pkgver=$NEW/; s/^pkgrel=.*/pkgrel=1/" packaging/arch/PKGBUILD
sed -i "s/${OLD//./\\.}/$NEW/g" README.md docs/INSTALL.md
if ! grep -q "^## $NEW\b" CHANGELOG.md; then
  awk -v v="$NEW" '!done && /^## / { print "## " v "\n- \n"; done = 1 } { print }' CHANGELOG.md > CHANGELOG.md.new
  mv CHANGELOG.md.new CHANGELOG.md
fi

echo "Version $OLD -> $NEW. Changed files:"
git status --short
echo
echo "Next: write the '## $NEW' section in CHANGELOG.md, check 'git diff', commit and push to main,"
echo "then build the kit with scripts/release-kit.sh (see docs/RELEASING.md)."
