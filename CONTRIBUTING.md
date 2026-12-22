# Contributing

Bug reports, ideas and pull requests are welcome.

## Reporting bugs

Open an issue with the **Bug report** template. Please include `file_killer --version`, your distribution, your terminal (and whether you use tmux), and the steps to reproduce.

## Pull requests

1. Fork the repository and branch from `main`.
2. Make your change, and add a test if it's logic that can be tested without a terminal.
3. Run the same checks CI runs:

   ```bash
   cargo fmt
   ```

   ```bash
   cargo clippy --all-targets -- -D warnings
   ```

   ```bash
   cargo test
   ```

4. For interface changes, include a screenshot in the pull request.
5. Add a line to the top section of `CHANGELOG.md` if users would notice the change.

The interface follows the Entropy_OS style guide: use the theme's colour roles (`theme.rs`), never fixed colours, and keep borders square.

## Releases

Releases are made by the maintainer. See [docs/DEVELOPING.md](docs/DEVELOPING.md) for how they're built.

## Licence

By contributing, you agree that your contributions are licensed under the [MIT licence](LICENSE).
