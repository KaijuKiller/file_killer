# Notes for Claude

file_killer is a Rust terminal file manager (ratatui + crossterm). The code is in `src/` (`app.rs` holds most of the UI logic). Docs are in `docs/`; packaging is in `packaging/`, `scripts/` and `nix/`.

## Build and check

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

CI (`.github/workflows/ci.yml`) runs the same checks plus a Nix build on every push and pull request.

## Releases

The maintainer makes every release. **Never** run the Release workflow, create or push tags, publish, edit or delete releases, or change repository settings, even if a tool would let you.

When the maintainer asks for a release (or a "release kit"), follow `docs/RELEASING.md` without needing more instructions:
1. If the version hasn't been bumped, run `scripts/bump-version.sh <version>`, write the `CHANGELOG.md` section, commit and push to `main`. Ask which version only if it isn't obvious from the changes (patch for fixes and dependency updates, minor for features).
2. Install missing tools (the list is in `docs/RELEASING.md`), run `scripts/release-kit.sh`, and fix anything it reports.
3. Send the maintainer `dist/file_killer-<version>-release-kit.zip`. Summarise what's in the release and which checks passed or were skipped.

When asked to check a release after it's published, follow "Check the live release" in `docs/RELEASING.md`.

## Commits

- Author every commit as `KaijuKiller <KaijuKiller@users.noreply.github.com>`, for example with `git -c user.name=KaijuKiller -c user.email=KaijuKiller@users.noreply.github.com commit ...`.
- Never put a personal email address or other personal details in commits, files or requests to outside services.
- Pushing code and docs to `main` is fine.

## Working with the maintainer

- When asked for a mockup, show one before changing the UI.
- The Entropy_OS style guide is the maintainer's separate document: follow it, but don't edit it unless asked to specifically. `docs/DEVELOPING.md` says how file_killer follows it.
