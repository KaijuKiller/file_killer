# Changelog

The release workflow copies the section for the version being released into the GitHub release notes.

## Unreleased
- **Run programs:** pressing `Enter` (or double-clicking) on an executable file asks whether to **Run** it, **Run in terminal** or **Open** it, instead of handing it to the default app. Run starts it on its own in its folder (for programs with windows); Run in terminal runs it inside file_killer, then shows how it exited and waits for `Enter` so its output can be read. Both are also in the right-click menu and the command menu. Scripts, Linux programs and AppImages that aren't executable yet get a **Make executable** item (`chmod +x` for everyone who can read the file).

## 0.4.0
- **Drives:** USB drives and SD cards get their own DRIVES section in the sidebar, each with a bar showing how full it is and its free space, and an eject button (⏏, `e`, or right-click → Eject) that unmounts the drive and powers it off with `udisksctl`. The status line says when a drive is plugged in, and if one can't be ejected because it's in use, it names the program holding it. SD cards (▣) and USB drives (▤) have their own icons. Drives mounted under `/mnt` stay under Devices.
- **Project:** `docs/RELEASING.md` describes the release process, and `scripts/release-kit.sh` checks a release before it goes out (formatting, clippy, tests on every architecture, the Nix package, all 8 downloads and their checksums).

## 0.3.1
- **Dependencies:** updated to ratatui 0.30. This removes `lru` 0.12, which had two soundness advisories (RUSTSEC-2026-0002 and RUSTSEC-2026-0253), and the unmaintained `paste` crate, and replaces yanked versions of serde and pin-project-lite. The interface looks and works the same.
- **Project:** ready to be public. It now has CI on every push and pull request (formatting, clippy, tests, the Nix package), Dependabot, issue and pull request templates, `CONTRIBUTING.md` and `SECURITY.md`. The NixOS instructions use the public `github:KaijuKiller/file_killer` flake URL.
- **More library updates** (from Dependabot): toml 1.2, notify 9, dirs 7, signal-hook 0.4, base64 0.23 and unicode-width 0.2.3. Settings files, sidebar folders, live updates, theme reload, image previews and the trash all behave as before, and settings files stay compatible both ways with 0.3.0.
- **CI:** newer versions of the GitHub Actions used for checkout, caching and installing Nix.
- The minimum Rust version is now 1.91 (`rust-version` in `Cargo.toml`), set by the notify and ratatui dependencies.

## 0.3.0
- Rebuilt the interface to the Entropy_OS style guide:
  - **Layout:** the 0.2.0 layout is kept: a boxed top bar with the red Options button, boxed Places / folder / Preview panels (titles now in the sidebar headings' accent capitals), a status line and a key-hint line.
  - **View buttons:** ▦ ≡ now sit at the right end of the top bar, beside Options. The active one's highlight fills the bar's full height instead of floating between the border lines.
  - **Shape:** square borders everywhere.
  - **Popups:** surface backgrounds and an accent border, with the title in the border, an accent-filled selected row and a key hint line.
- **Themes:** they're now the guide's six (Entropy, Cobalt, Emerald, Amber, Amethyst, Mono) plus System. System reads the Entropy_OS desktop palette and recolours when it receives SIGUSR1. Crimson, Ocean, Forest and Violet still work as aliases. Colours are truecolor, with a 256-colour fallback.
- **Icons:** they're redrawn to the guide's icon rules: an accent outline whose shape names the kind of thing, one bright glyph, and no per-type rainbow colours.
  - The outlines are heavy box-drawing lines (about a quarter of a cell thick), and the symbols are mid-size so music, video, unknown and program files are easy to tell apart.
  - HTML/XML get `</>`, other code gets `< >`, and shell scripts now use the program icon `>_`.
- **Command menu:** `F2` / `Ctrl+P` open a searchable menu of every action. Rename moves to `r` (in Trash, `r` still restores). `1`–`9` jump to sidebar places, and `Ctrl+O` opens the selected item.
- **Confirmations:** they name the action ("Delete 3 items?" → Delete / Cancel); the destructive choice is in bright.
- **Live updates:** the folder on screen now refreshes by itself when files are added, changed, renamed or removed outside file_killer. It uses inotify, folding bursts of changes into one reload, plus a 2-second check for network shares. The cursor, marks, filter and scroll position are kept. The Devices list also updates when drives are plugged in or removed.
- **Drag and drop:** drag files or marked items onto a folder, a sidebar place or a folder in the path; a menu then offers Move here, Copy here or Link here (Move to trash when dropped on Trash). The target is highlighted while you drag, and `Esc` cancels.
- **NixOS:** the repository is now a Nix flake with packages for x86_64 and aarch64 (`file_killer`, `file_killer-full`), a NixOS module (`programs.file_killer.enable`, with SMB support on by default), an overlay and a dev shell. Releases add `file_killer-<version>-source.tar.gz`, which installs with `nix profile install`, and the release workflow builds and tests the Nix package before publishing.
- **Docs:** a shorter README with screenshots of the new interface and credits. The full feature and key reference moved to `docs/USAGE.md`, install steps to `docs/INSTALL.md`, and building and releasing to `docs/DEVELOPING.md`.
- **App icon:** the guide's file manager icon, shipped in the Arch packages and the portable builds. The portable `install.sh` now also adds a menu entry and the icon.

## 0.2.0
- Icon view (the new default) with a shape and colour for each file type. Switch to the details (text) view with `v`, `Ctrl+1` / `Ctrl+2`, the ▦/≡ buttons, the right-click menu or Options → View mode.
- Fuller right-click menu with **Open terminal here**, in a new terminal window (Konsole, GNOME Terminal, kitty, Alacritty, WezTerm, foot, xterm…) or inside file_killer. Also adds paste into a folder, copy location, view and sort options, with separators between groups.
- Shift+click range selection; Shift+F4 opens a terminal window in the current folder.
- The preview panel shows the file type.
- Downloads now include `THIRD_PARTY_LICENSES`, the copyright and licence notices of every library compiled into the program.
- Raspberry Pi builds: Arch Linux ARM packages (aarch64, armv7h) and portable builds (aarch64, armv7, armv6).

## 0.1.0
- First release: sidebar with Places, Bookmarks, Devices and Network; copy/cut/paste, rename, duplicate, trash and restore, compress and extract, properties; SMB browsing and mounting; colour themes (Crimson default); imgcat/ASCII thumbnails; Arch package and portable build for x86_64.
