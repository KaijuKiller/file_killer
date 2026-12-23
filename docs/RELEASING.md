# Releasing file_killer

Who does what:
- **The maintainer** makes every release on GitHub: running the Release workflow or publishing a draft, tags, and repository settings.
- **Claude** (or any contributor) prepares a **release kit** and checks the release afterwards. It never runs the Release workflow, creates or pushes tags, publishes or edits releases, or changes repository settings.

## Overview

1. Bump the version and write the changelog.
2. Commit and push to `main`; CI passes.
3. Build the release kit: `scripts/release-kit.sh`.
4. The maintainer releases, using the workflow or a draft.
5. The Release workflow builds, tests and attaches every download.
6. Check the live release.

## 1. Bump the version

```bash
scripts/bump-version.sh 0.4.0
```

This updates `Cargo.toml` and `Cargo.lock`, sets `pkgver` (and `pkgrel=1`) in `packaging/arch/PKGBUILD`, changes the pinned flake URL and file names in `README.md` and `docs/INSTALL.md`, and adds an empty `## 0.4.0` section to the top of `CHANGELOG.md`. It doesn't commit.

Then fill in the changelog section. The release notes are built from it, so write it for users:
- one bullet per change, starting with a **bold label**;
- say what changed and what it means for people using the app;
- mention dependency updates that fix advisories, by RUSTSEC id.

Versioning: patch (0.3.**1**) for fixes and dependency updates with no visible change, minor (0.**4**.0) for new features or behaviour changes. 1.0 waits until the items on the road-to-1.0 checklist are done.

## 2. Commit and push

Commit to `main` and push. Check that **CI** passes on that commit (https://github.com/KaijuKiller/file_killer/actions/workflows/ci.yml).

Merge any Dependabot pull requests you want in the release **before** this step. Anything that lands on `main` later changes what the workflow builds.

## 3. Build the release kit

```bash
scripts/release-kit.sh
```

It stops at the first problem. Use `--force` for a practice kit; the kit's README then says it isn't ready.

**Readiness checks**
- on `main`, nothing uncommitted, and `main` pushed (it matches `origin/main`);
- the tag `v<version>` doesn't exist yet;
- `CHANGELOG.md` has a non-empty section for the version;
- `PKGBUILD`, `README.md` and `docs/INSTALL.md` carry the version;
- `Cargo.lock` is up to date.

**Code checks**
- `cargo fmt --check` and clippy with `-D warnings`;
- the tests on x86_64, and on aarch64, armv7 and armv6 under qemu if it's installed;
- `nix flake check` and `nix build`, if Nix is installed.

**Downloads**
- builds all 8 with `scripts/package.sh` and checks them against `SHA256SUMS`;
- runs every portable build with `--version` (the ARM builds under qemu);
- checks each portable build has `THIRD_PARTY_LICENSES`;
- installs the x86_64 Arch package into a scratch root with pacman, if pacman is installed;
- checks the source tarball holds exactly the committed files.

The kit goes to `dist/release-kit-<version>/`, also zipped as `dist/file_killer-<version>-release-kit.zip`:
- `README.md`: the release steps for this version, with links, and a table of every check and its result;
- `RELEASE_NOTES.md`: the exact notes the workflow will write (from `scripts/release-notes.sh`, which the workflow also uses);
- `downloads/`: the 8 files and `SHA256SUMS`, for trying the release first.

`dist/` is ignored by git. In a cloud session, send the zip to the maintainer; the container and its files don't last.

### Tools the kit needs

On Debian or Ubuntu (including a Claude Code cloud container):

```bash
sudo apt-get install -y libarchive-tools zstd qemu-user-static pacman-package-manager
```

```bash
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl armv7-unknown-linux-musleabihf arm-unknown-linux-musleabihf
```

Only `libarchive-tools`, `zstd` and the rustup targets are required. qemu, pacman and Nix add tests; each check that can't run is listed as SKIP in the kit's README.

## 4. Release (maintainer)

Pick one:

- **Run the workflow:** open https://github.com/KaijuKiller/file_killer/actions/workflows/release.yml, click **Run workflow** and choose `main`. It creates the `v<version>` tag on the latest `main` commit, and a release titled `file_killer v<version>` with the notes from `RELEASE_NOTES.md`.
- **Draft by hand**, to edit the notes first:
  1. On the Releases page, click **Draft a new release**.
  2. Tag `v<version>`, created on publish, targeting `main`; title `file_killer v<version>`.
  3. Paste `RELEASE_NOTES.md` as the notes. You don't need to attach any files.
  4. Click **Publish release**, not Save draft.

  Publishing creates the tag, which starts the Release workflow. The workflow finds the release and attaches the files, replacing any you uploaded.

Keep **Set as the latest release** ticked. Leave **pre-release** unticked unless the version really is a preview.

## 5. The Release workflow

`.github/workflows/release.yml` runs when you start it or when a `v*` tag is pushed.

1. **Nix flake (NixOS):** runs `nix flake check`, builds the package (which runs its tests) and runs `--version`. If this fails, nothing is published.
2. **release:**
   - checks the tag matches `Cargo.toml`, runs the tests, and builds all downloads with `scripts/package.sh`;
   - writes the notes with `scripts/release-notes.sh`;
   - creates the release, or, if the release already exists, replaces its files with `--clobber` and leaves the title and notes alone.

The whole run takes about 7 minutes. The files GitHub ends up with are the workflow's own builds, so their checksums differ from the kit's `downloads/`. That's expected: the release's own `SHA256SUMS` matches its files.

## 6. Check the live release

Claude can do this when asked to "check the release":
- the release isn't a draft, is marked Latest, and the tag points at the commit the kit was built from;
- the Release run passed both jobs;
- all 9 files download without signing in, and `sha256sum -c SHA256SUMS` passes;
- the portable builds print the right `--version`, and the Arch package installs cleanly;
- the source tarball matches the tag, and links in the notes (such as `blob/v<version>/docs/INSTALL.md`) open.

## If something goes wrong

- **The Nix job fails:** nothing is published. The usual cause is a network hiccup downloading Nix: re-run the workflow. If the flake really is broken, fix it on `main` and build a new kit.
- **The tag doesn't match `Cargo.toml`:** the workflow stops. Delete the tag, bump the version properly, and try again.
- **The wrong thing was released:** delete the release and its tag on GitHub, fix the problem on `main`, build a new kit and release again. Avoid reusing a version number that people may already have downloaded: prefer the next patch version.
- **Something landed on `main` after the kit was built:** build a new kit before releasing.

## Working in a Claude Code cloud session

- The GitHub proxy allows REST but not GraphQL. `gh release download` and some `gh` subcommands fail, so download release assets with `gh api -H "Accept: application/octet-stream" repos/KaijuKiller/file_killer/releases/assets/<id>` or plain `curl` from `github.com/.../releases/download/...`.
- Repository settings writes (description, topics, social preview, security settings) are refused through the proxy. Those are the maintainer's job anyway.
- Nix can't fetch `github:` inputs from the container. The flake's nixpkgs input uses the `channels.nixos.org` tarball for that reason.
