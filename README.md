# file_killer

**A terminal file manager with a Dolphin-style icon view, drag and drop, SMB network shares, colour themes and image previews.**
It's written in Rust with [ratatui](https://ratatui.rs), styled to the Entropy_OS style guide, and works with the keyboard or the mouse.

![file_killer's icon view in the default Entropy theme: Places sidebar on the left, file icons in the middle, a text preview on the right](docs/screenshots/icons.png)

It runs on Arch Linux, Raspberry Pi (64- and 32-bit), NixOS, and any other Linux through the portable build.

## Highlights

- **Icon view and details view:** big file-type icons like Dolphin, or a sortable list. Switch with `v` or the ▦ ≡ buttons.
- **Drag and drop:** drop files on a folder, a sidebar place or the path bar, then pick **Move**, **Copy** or **Link**.
- **Right-click menus:** open, open with, terminal here, cut/copy/paste, rename, compress/extract, trash and properties.
- **Network shares:** turn on SMB in ⚙ Options to scan your network, sign in and mount shares (no root needed through GVfs).
- **Previews:** text, folder contents, and images with imgcat or as coloured ASCII art.
- **Live updates:** the folder refreshes by itself when files change outside the app.
- **Themes:** Entropy (red and black, the default), Cobalt, Emerald, Amber, Amethyst, Mono, and System, which follows the Entropy_OS desktop.
- **Command menu:** `F2` / `Ctrl+P` lists every action. Trash follows the freedesktop.org spec, so it's shared with Dolphin and Nautilus.

## Screenshots

| | |
| --- | --- |
| ![Details view with sizes and dates](docs/screenshots/details.png) **Details view** | ![Image preview drawn as coloured ASCII art](docs/screenshots/thumbnails.png) **Image preview** (ASCII fallback) |
| ![Dragging backup.sh onto the Pictures folder](docs/screenshots/drag.png) **Drag and drop** | ![Menu after dropping: Move here, Copy here, Link here, Cancel](docs/screenshots/drop-menu.png) **Drop menu** |
| ![Right-click menu with Open, Cut, Copy, Rename, Compress and Trash](docs/screenshots/context-menu.png) **Right-click menu** | ![Options popup with SMB, theme, view mode and preview settings](docs/screenshots/options.png) **⚙ Options** |
| ![The Cobalt theme showing source code in the preview](docs/screenshots/theme-cobalt.png) **Cobalt theme** | ![The Amber theme in the icon view](docs/screenshots/theme-amber.png) **Amber theme** |

## Install

Get the file for your machine from the [Releases page](https://github.com/KaijuKiller/file_killer/releases). Every program download is a single static binary with no dependencies.

| Your machine | Download |
| --- | --- |
| Arch Linux, 64-bit PC | `file_killer-<version>-1-x86_64.pkg.tar.zst` → `sudo pacman -U …` |
| Arch Linux ARM (Raspberry Pi) | `…-1-aarch64.pkg.tar.zst` (64-bit) or `…-1-armv7h.pkg.tar.zst` (32-bit) |
| NixOS | the flake (see below), or `file_killer-<version>-source.tar.gz` → `nix profile install` |
| Any other Linux, Raspberry Pi OS | `…-<arch>-linux-portable.tar.gz`: unpack and run, or run `./install.sh` |

On NixOS, add the flake to your system and turn the module on:

```nix
inputs.file_killer.url = "github:KaijuKiller/file_killer/v0.4.0";
# then, in your system's modules:
file_killer.nixosModules.default
{ programs.file_killer.enable = true; }
```

**[Full install guide →](docs/INSTALL.md)** covers every architecture, the portable build, the NixOS module and building from source.

## Getting started

Start it with `file_killer`, or `file_killer ~/some/folder`.

| Key | Action |
| --- | --- |
| arrows / `hjkl`, `Enter` | move, open |
| `Backspace`, `Tab` | go back, switch between sidebar and files |
| `Space`, `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | mark, copy / cut / paste |
| `r`, `F7`, `Del` | rename, new folder, move to trash |
| `F2` or `Ctrl+P` | every action, searchable |
| `o`, `F1`, `q` | options, help, quit |

**[Usage guide →](docs/USAGE.md)** has every feature, the full key list and SMB setup.
**[Building and releasing →](docs/DEVELOPING.md)** covers building, packaging, the release process ([RELEASING.md](docs/RELEASING.md)), the Entropy_OS style notes and licence notices.
**[Changelog →](CHANGELOG.md)** · **[Contributing →](CONTRIBUTING.md)** · **[Security →](SECURITY.md)**

## Credits

file_killer was created by **[KaijuKiller](https://github.com/KaijuKiller)** together with **Claude**, an AI model made by [Anthropic](https://www.anthropic.com), working through [Claude Code](https://claude.com/claude-code).

- **KaijuKiller** came up with the project and its features, set the direction, picked the Entropy_OS style guide it follows (its file manager icon is the app icon), chose between mockups and design options, reviewed the results and runs the releases.
- **Claude** wrote the code: the Rust program and its tests, the packaging scripts, the Nix flake, the GitHub Actions workflows, this documentation and the screenshots. It also built the mockups and tested each change. Claude did this from KaijuKiller's requests and feedback.
- Every commit so far was written with Claude and carries a `Co-Authored-By: Claude …` line; see the [commit history](https://github.com/KaijuKiller/file_killer/commits/main).

file_killer is built on open-source libraries, including [ratatui](https://ratatui.rs), [crossterm](https://github.com/crossterm-rs/crossterm), [image](https://github.com/image-rs/image), [notify](https://github.com/notify-rs/notify), serde and toml. Their notices ship in `THIRD_PARTY_LICENSES` with every download.

## License

[MIT](LICENSE). The licences of the bundled libraries are listed in `THIRD_PARTY_LICENSES` (see [Licence notices](docs/DEVELOPING.md#licence-notices)).
