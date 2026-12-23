#!/usr/bin/env bash
# Builds a release kit for the version in Cargo.toml: checks the repository is
# ready, runs the tests, builds every download, verifies them, and puts it all in
#   dist/release-kit-<version>/       and   dist/file_killer-<version>-release-kit.zip
#
# The kit is for the maintainer, who does the release on GitHub. This script never
# creates tags, releases or pushes. See docs/RELEASING.md for the whole process.
#
# Usage: scripts/release-kit.sh [--force]
#   --force   turn failed readiness checks into warnings (for a practice kit; the
#             kit's README then says it isn't ready to release)
#
# Needs what scripts/package.sh needs. Optional, used when installed: qemu-user
# (qemu-aarch64-static, qemu-arm-static) to test the ARM builds, pacman to test
# the Arch package, nix to check the flake.
set -uo pipefail
cd "$(dirname "$0")/.."
ROOT=$(pwd)
FORCE=0
[ "${1:-}" = "--force" ] && FORCE=1

VER=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
TAG="v$VER"
KIT="dist/release-kit-$VER"
LOG=$(mktemp -d)
trap 'rm -rf "$LOG"' EXIT
RESULTS=()   # "PASS|SKIP|FAIL|WARN<TAB>text"
BLOCKERS=0

pass() { RESULTS+=("PASS	$1"); echo "  ok    $1"; }
skip() { RESULTS+=("SKIP	$1"); echo "  skip  $1"; }
warn() { RESULTS+=("WARN	$1"); echo "  warn  $1"; }
fail() {
  if [ "$FORCE" = 1 ]; then RESULTS+=("WARN	$1 (ignored with --force)"); echo "  WARN  $1"; BLOCKERS=$((BLOCKERS + 1))
  else echo "  FAIL  $1" >&2; echo >&2; echo "Stopped. Fix this, or run with --force for a practice kit." >&2; exit 1; fi
}
# check "description" command...   (output goes to a log; shown on failure)
check() {
  local what=$1; shift
  if "$@" >"$LOG/out" 2>&1; then pass "$what"; else tail -20 "$LOG/out" >&2; fail "$what"; fi
}

echo "== Readiness for $TAG"
git fetch -q origin main --tags 2>/dev/null || warn "couldn't fetch from origin; using what's known locally"
BRANCH=$(git rev-parse --abbrev-ref HEAD)
[ "$BRANCH" = main ] && pass "on branch main" || fail "on branch $BRANCH, not main"
[ -z "$(git status --porcelain --untracked-files=no)" ] && pass "no uncommitted changes" || fail "there are uncommitted changes (git status)"
if [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main 2>/dev/null)" ]; then pass "main is pushed (matches origin/main)"
else fail "local main differs from origin/main: push or pull first, the workflow builds what's on GitHub"; fi
if git ls-remote --exit-code --tags origin "refs/tags/$TAG" >/dev/null 2>&1 || git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
  fail "tag $TAG already exists: bump the version (scripts/bump-version.sh)"
else pass "tag $TAG is free"; fi
grep -q "^## \[\?$VER\]\?\( \|$\)" CHANGELOG.md && pass "CHANGELOG.md has a $VER section" || fail "CHANGELOG.md has no '## $VER' section"
grep -A2 "^## \[\?$VER\]\?\( \|$\)" CHANGELOG.md | grep -q '^- [^ ]' && pass "the $VER changelog section isn't empty" || fail "the $VER changelog section is empty"
grep -q "^pkgver=$VER$" packaging/arch/PKGBUILD && pass "PKGBUILD pkgver is $VER" || fail "packaging/arch/PKGBUILD pkgver isn't $VER"
grep -q "file_killer/$TAG\"" README.md && grep -q "file_killer/$TAG\"" docs/INSTALL.md && pass "README and INSTALL pin the flake to $TAG" \
  || fail "README.md or docs/INSTALL.md doesn't pin github:KaijuKiller/file_killer/$TAG"
cargo metadata --locked --format-version 1 --no-deps >/dev/null 2>&1 && pass "Cargo.lock is up to date" || fail "Cargo.lock is out of date: run cargo build and commit it"
COMMIT=$(git rev-parse --short HEAD)

echo "== Code checks"
check "cargo fmt --check" cargo fmt --check
check "cargo clippy --all-targets -D warnings" cargo clippy --locked --release --all-targets -- -D warnings
check "tests on x86_64 ($(cargo test --locked --release 2>&1 | grep -o '[0-9]* passed' | head -1))" cargo test --locked --release
for t in aarch64-unknown-linux-musl:qemu-aarch64-static armv7-unknown-linux-musleabihf:qemu-arm-static arm-unknown-linux-musleabihf:qemu-arm-static; do
  tg=${t%%:*} q=${t##*:}
  if command -v "$q" >/dev/null; then
    var=CARGO_TARGET_$(echo "$tg" | tr 'a-z-' 'A-Z_')_RUNNER
    check "tests on $tg (qemu)" env "$var=$q" cargo test --locked --release --target "$tg"
  else skip "tests on $tg: $q isn't installed"; fi
done
if command -v nix >/dev/null; then
  NIX=(nix --extra-experimental-features "nix-command flakes")
  check "nix flake check" "${NIX[@]}" flake check
  check "nix build (package and its tests)" "${NIX[@]}" build --no-link .#default
else skip "Nix checks: nix isn't installed (the Release workflow runs them anyway)"; fi

echo "== Building the downloads"
rm -f dist/file_killer-"$VER"-* dist/SHA256SUMS
if ! scripts/package.sh >"$LOG/pkg" 2>&1; then tail -30 "$LOG/pkg" >&2; echo "scripts/package.sh failed" >&2; exit 1; fi
FILES=(dist/file_killer-"$VER"-*.pkg.tar.zst dist/file_killer-"$VER"-*.tar.gz)
[ "${#FILES[@]}" = 8 ] && pass "8 downloads built" || fail "expected 8 downloads, got ${#FILES[@]}"

echo "== Verifying the downloads"
check "SHA256SUMS matches every file" bash -c 'cd dist && sha256sum -c SHA256SUMS'
X=$(mktemp -d); trap 'rm -rf "$LOG" "$X"' EXIT
for a in x86_64 aarch64 armv7 armv6; do
  mkdir "$X/$a"; tar -xzf "dist/file_killer-$VER-$a-linux-portable.tar.gz" -C "$X/$a"
  bin=$(find "$X/$a" -name file_killer -type f | head -1)
  case $a in x86_64) run=();; aarch64) run=(qemu-aarch64-static);; *) run=(qemu-arm-static);; esac
  if [ ${#run[@]} = 0 ] || command -v "${run[0]}" >/dev/null; then
    out=$("${run[@]}" "$bin" --version 2>&1)
    [ "$out" = "file_killer $VER" ] && pass "$a portable build runs and prints '$out'" || fail "$a portable build printed '$out'"
  else skip "$a portable build: ${run[0]} isn't installed"; fi
  lic=$(find "$X/$a" -name THIRD_PARTY_LICENSES | head -1)
  [ -s "$lic" ] || fail "$a portable build has no THIRD_PARTY_LICENSES"
done
pass "every portable build includes THIRD_PARTY_LICENSES"
if command -v pacman >/dev/null; then
  R="$X/archroot"; mkdir -p "$R/var/lib/pacman"
  if pacman -U --noconfirm --nodeps --nodeps --root "$R" --dbpath "$R/var/lib/pacman" "dist/file_killer-$VER-1-x86_64.pkg.tar.zst" >/dev/null 2>&1 \
     && pacman -Qkk --root "$R" --dbpath "$R/var/lib/pacman" file_killer 2>&1 | grep -q " 0 altered files" \
     && [ "$("$R/usr/bin/file_killer" --version)" = "file_killer $VER" ]; then
    pass "x86_64 Arch package installs with pacman, 0 altered files"
  else fail "x86_64 Arch package didn't install cleanly with pacman"; fi
else skip "Arch package install test: pacman isn't installed"; fi
mkdir "$X/src"; tar -xzf "dist/file_killer-$VER-source.tar.gz" -C "$X/src"
if diff <(git ls-files | sort) <(cd "$X/src"/* && find . -type f | sed 's|^\./||' | sort) >/dev/null; then pass "source tarball holds exactly the committed files"
else fail "source tarball doesn't match the committed files"; fi

echo "== Assembling $KIT"
rm -rf "$KIT" "dist/file_killer-$VER-release-kit.zip"
mkdir -p "$KIT/downloads"
cp "${FILES[@]}" dist/SHA256SUMS "$KIT/downloads/"
scripts/release-notes.sh "$VER" > "$KIT/RELEASE_NOTES.md"

{
  echo "# file_killer $VER — release kit"
  echo
  echo "Built from \`main\` at commit \`$COMMIT\` on $(date -u +%Y-%m-%d). Nothing has been released or tagged: the release is yours to do."
  echo
  if [ "$BLOCKERS" -gt 0 ]; then
    echo "> **Not ready to release.** $BLOCKERS readiness check(s) failed and were ignored with \`--force\`. See the checks below."
    echo
  fi
  cat <<EOF
| File | What it's for |
| --- | --- |
| \`RELEASE_NOTES.md\` | The notes the Release workflow will write. Paste them if you make the release by hand. |
| \`downloads/\` | The 8 downloads and \`SHA256SUMS\`, for trying before you release. The workflow builds its own copies, so the files on GitHub will have different checksums. |

## Release it

Full details: [docs/RELEASING.md](https://github.com/KaijuKiller/file_killer/blob/main/docs/RELEASING.md).

1. **Optional, try it:** \`sudo pacman -U downloads/file_killer-$VER-1-x86_64.pkg.tar.zst\`, or unpack a portable build and run \`./file_killer\`.
2. **Check CI** passed for \`$COMMIT\`: https://github.com/KaijuKiller/file_killer/actions/workflows/ci.yml
3. **Release**, either way:
   - **Workflow:** https://github.com/KaijuKiller/file_killer/actions/workflows/release.yml → **Run workflow** on \`main\`. It creates the \`$TAG\` tag and the release, titled \`file_killer $TAG\`, with these notes.
   - **Draft by hand:** Releases → **Draft a new release**, tag \`$TAG\` (create on publish) targeting \`main\`, title \`file_killer $TAG\`, notes from \`RELEASE_NOTES.md\`. You don't need to attach files. **Publish release** creates the tag, and that starts the Release workflow, which attaches all the files.
4. **Wait for the Release run** (about 7 minutes): both jobs, *Nix flake (NixOS)* then *release*, should pass.
5. **Check the release** has 8 files plus \`SHA256SUMS\` and is marked Latest. Or ask Claude to check it.

Don't let anything else land on \`main\` between building this kit and releasing. If something does, build a new kit.

## Checks run for this kit

| Result | Check |
| --- | --- |
EOF
  for r in "${RESULTS[@]}"; do printf '| %s | %s |\n' "${r%%	*}" "${r#*	}"; done
} > "$KIT/README.md"

(cd dist && python3 -c "import shutil,sys; shutil.make_archive(sys.argv[1], 'zip', '.', sys.argv[2])" \
  "file_killer-$VER-release-kit" "release-kit-$VER")
echo
echo "Kit ready: $ROOT/$KIT"
echo "       zip: $ROOT/dist/file_killer-$VER-release-kit.zip"
[ "$BLOCKERS" -gt 0 ] && echo "NOT READY TO RELEASE: $BLOCKERS readiness check(s) were ignored with --force."
exit 0
