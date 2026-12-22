# Building, packaging and releasing

← [Back to the README](../README.md)

## Building

```bash
cargo build --release
```

```bash
cargo test --release
```

With Nix, `nix develop` gives a shell with the Rust toolchain, clippy and rust-analyzer, and `nix build` builds the package.

## Packaging

`scripts/package.sh` builds every download into `dist/`:
- the Arch Linux / Arch Linux ARM packages (`x86_64`, `aarch64`, `armv7h`)
- the portable builds (`x86_64`, `aarch64`, `armv7`, `armv6`)
- the source archive with the Nix flake
- `SHA256SUMS`

All the program builds are static musl binaries. The ARM targets link with `rust-lld` (see `.cargo/config.toml`), so no cross C toolchain is needed: only `rustup target add` for each target, plus `bsdtar`, `zstd` and `python3`.

The Nix flake lives in `flake.nix` and `nix/` (`package.nix` for the package, `module.nix` for the NixOS module).

## Continuous integration

`.github/workflows/ci.yml` runs on every push to `main` and every pull request: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and a build of the Nix package. Dependabot opens weekly pull requests for outdated Rust crates and GitHub Actions.

## Releasing

Releases are made by the maintainer.

`.github/workflows/release.yml` builds, tests and publishes every download as a GitHub release.

1. Bump `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` updates, and add a section for the new version to `CHANGELOG.md`.
2. Commit and push to `main`.
3. Either open the repo's **Actions** tab, choose **Release**, then **Run workflow**, or push a tag: `git tag v0.3.0 && git push origin v0.3.0`.

The workflow creates the `v<version>` tag and the release. It writes the notes from `packaging/release-notes.md` plus the matching `CHANGELOG.md` section, and attaches the Arch packages, the portable builds, the source archive (with the Nix flake) and `SHA256SUMS`. It builds and tests the Nix package first and stops if that fails. Running it again for a version that already has a release replaces that release's files.

## Entropy_OS style

file_killer follows the Entropy_OS style guide's rules for applications:
- **Layout:** file_killer keeps its own layout rather than one of the guide's two families (A1). It has a boxed top bar with the red Options button, boxed Places / folder / Preview panels titled like the sidebar headings, a status line and a key-hint line.
- **Shape:** square corners, with accent borders on focus (F3, A2).
- **Colour:** every colour is a role, in truecolor, with a 256-colour fallback when `COLORTERM` isn't `truecolor`/`24bit` (F1, A3).
- **Themes:** the six standard themes plus System (F2).
- **Keys:** the standard keys, shown on every screen (A5).
- **Popups:** square, with an accent border (A6).
- **Confirmations:** they name the action (F5).

**System theme:** this reads `$XDG_CONFIG_HOME/entropy/palette.toml`, then `/etc/entropy/theme/palette.toml`, then falls back to built-in Entropy (A4). Unknown keys are ignored, and missing ones fall back to Entropy. On `SIGUSR1` the palette is read again, so Entropy_OS Settings can recolour a running file_killer. When the theme is System and `~/.config/entropy/` exists, file_killer adds itself to `themed-apps` there. On Entropy_OS the default theme is System; elsewhere it's Entropy.

**Packaging (A8):** the app icon, `packaging/icons/file_killer.svg`, is the guide's file manager icon (OS10 `system-file-manager`). It's installed as `share/icons/hicolor/scalable/apps/file_killer.svg`, and `file_killer.desktop` points at it.

## Licence notices

Each download is a single static binary. Besides file_killer's own code it contains open-source Rust libraries, the Rust standard library and musl libc. Their licences are all permissive: mostly MIT and/or Apache-2.0, with some BSD, Zlib, ISC and BSL-1.0, plus MPL-2.0 for the unmodified `option-ext` crate. Their copyright notices are collected in `THIRD_PARTY_LICENSES`:
- in the Arch packages, at `/usr/share/licenses/file_killer/THIRD_PARTY_LICENSES`
- in the portable archives, next to the binary
- in the Nix package, at `share/licenses/file_killer/THIRD_PARTY_LICENSES` (the Nix build links the system's glibc instead of musl)

`scripts/third_party_licenses.py` generates this file from `Cargo.lock` at build time. The musl and Rust standard library notices are kept in `packaging/licenses/`.
