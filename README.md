# file_killer

A terminal file manager written in Rust with [ratatui](https://ratatui.rs) and crossterm, styled to the
[Entropy_OS style guide](#entropy_os-style). You can drive it with the keyboard or the mouse.

```
┌ ◆ file_killer ──────────────────────────────────────────────┐┌─────────────┐
│ ◀  ▶  ▲  │ /home/user/Pictures                    │  ▦  ≡  ││  ⚙ Options  │   ← red options button
└─────────────────────────────────────────────────────────────┘└─────────────┘
┌ PLACES ──────┐┌ PICTURES ─────────────── 12 items ┐┌ PREVIEW ─────────┐
│ ⌂ Home       ││  ┏━━━┓      ┏━━━━┓                ││  (thumbnail)     │
│ ↓ Downloads  ││  ┃   ┗━━━━┓ ┃    ┗━┓             ││                  │
│ ✕ Trash      ││  ┣━━━━━━━━┫ ┃    ● ┃             ││ cat.png          │
│ DEVICES      ││  ┃        ┃ ┃▂▅▇▅▃▂┃             ││ Type  Image      │
│ ▤ Root (/)   ││  ┗━━━━━━━━┛ ┗━━━━━━┛             ││                  │
│ NETWORK      ││   Holidays   cat.png              ││                  │   ← shown when SMB is enabled
│ ⇄ Network    ││                                   ││                  │
└──────────────┘└───────────────────────────────────┘└──────────────────┘
 ~/Pictures                                              sort: Name ▲ · 41 GiB free
 F1 Help  F2 Menu  r Rename  F7 New dir  ^C Copy  ^X Cut  ^V Paste  Del Trash  …
```

## Install

Every download contains a statically linked binary, so it has no runtime dependencies. For NixOS, see [NixOS](#nixos) below.

| Your machine | Arch package | Portable |
| --- | --- | --- |
| 64-bit PC | `…-1-x86_64.pkg.tar.zst` | `…-x86_64-linux-portable.tar.gz` |
| Raspberry Pi 3 / 4 / 5 / Zero 2 W, 64-bit OS | `…-1-aarch64.pkg.tar.zst` | `…-aarch64-linux-portable.tar.gz` |
| Raspberry Pi 2 / 3 / 4 / 5 / Zero 2 W, 32-bit OS | `…-1-armv7h.pkg.tar.zst` | `…-armv7-linux-portable.tar.gz` |
| Raspberry Pi 1 / Zero / Zero W | (none) | `…-armv6-linux-portable.tar.gz` |

Run `uname -m` to see which one you need: `aarch64` → aarch64, `armv7l` → armv7, `armv6l` → armv6.
The Arch packages are for Arch Linux and Arch Linux ARM. On Raspberry Pi OS, use the portable build.
The examples below use the x86_64 file names; substitute your architecture.

**Arch Linux package:**

```bash
sudo pacman -U file_killer-0.3.0-1-x86_64.pkg.tar.zst
```

Remove it with `sudo pacman -R file_killer`.

**Portable (any x86_64 Linux):**

```bash
tar -xzf file_killer-0.3.0-x86_64-linux-portable.tar.gz
./file_killer-0.3.0-x86_64-linux-portable/file_killer
```

The portable build keeps its settings in `config.toml` next to the binary. Its `install.sh` copies the program to `~/.local/bin` and adds a menu entry and the app icon (`--no-desktop` skips those).

**From source:** run `cargo build --release`, or on Arch run `makepkg -si` in `packaging/arch/`.
`scripts/package.sh` rebuilds every download into `dist/`.

### NixOS

The repository is a Nix flake. It has packages for `x86_64-linux` and `aarch64-linux` (PCs and 64-bit Raspberry Pis), a NixOS module and an overlay. It builds against the NixOS 26.11 channel.

**As part of your system** (`/etc/nixos/flake.nix`):

```nix
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  # The repository is private: this uses your SSH key for GitHub.
  inputs.file_killer.url = "git+ssh://git@github.com/KaijuKiller/file_killer?ref=refs/tags/v0.3.0";
  inputs.file_killer.inputs.nixpkgs.follows = "nixpkgs";

  outputs = { nixpkgs, file_killer, ... }: {
    nixosConfigurations.my-pc = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        file_killer.nixosModules.default
        { programs.file_killer.enable = true; }
      ];
    };
  };
}
```

Then run `sudo nixos-rebuild switch`. `programs.file_killer.smb` is on by default. It installs smbclient and cifs-utils and turns on GVfs and Avahi, so SMB browsing and mounting work. Set it to `false` for just the file manager.

**From the release download** (no GitHub access needed):

```bash
tar -xzf file_killer-0.3.0-source.tar.gz
```

```bash
nix profile install ./file_killer-0.3.0
```

Or try it without installing: `nix run ./file_killer-0.3.0`.

**Packages:**
- `file_killer`, the default: includes zip, unzip and 7z for compressing and extracting.
- `file_killer-full`: also bundles Samba, Avahi and xdg-utils. That's about 500 MiB with its dependencies, against about 70 MiB for the default.

On NixOS the module's `smb` option is the lighter way to get SMB support. The portable x86_64 and aarch64 builds also run on NixOS as they are, since they're static.

## Features

- **Icon view (default)**, like Dolphin: a grid of large icons drawn to the style guide's icon rules. The outline is drawn in heavy box lines, and its shape names the kind of thing (folder, page with a folded corner, taped box for archives, drive for disk images). A symbol inside tells file types apart: text, documents, PDFs, spreadsheets, presentations, HTML/XML (`</>`), code (`< >`), programs and shell scripts (`>_`), images, audio, video, fonts, links and broken links. Switch to the **details (text) view** with `v`, `Ctrl+1` / `Ctrl+2`, the `▦` / `≡` buttons in the top bar, the right-click menu, or Options → View mode.
- **Right-click menu** with the usual actions:
  - open, open with
  - **open terminal here**, in a new terminal window (Konsole, GNOME Terminal, kitty, Alacritty, WezTerm, foot, xterm and others, or `$TERMINAL`) or inside file_killer
  - cut, copy, paste, paste into this folder, copy location
  - rename, duplicate, symlink
  - compress, extract
  - trash, delete
  - add to Places, properties

  Right-click on empty space for new folder or file, view mode, sorting and hidden files.
- **Sidebar**, laid out like Dolphin or Nautilus:
  - **Places:** Home, Desktop, Documents, Downloads, Music, Pictures, Videos, Trash
  - **Bookmarks** you add yourself
  - **Devices:** `/` plus anything mounted under `/media`, `/run/media` or `/mnt`
  - **Network**, which appears only when SMB is turned on
- **Editing:**
  - copy, cut and paste (run in the background with a progress bar)
  - rename, duplicate, new folder, new file, create symlink
  - move to trash, delete permanently, restore from trash, empty trash. The trash follows the freedesktop.org spec, so Dolphin and Nautilus share it.
  - compress to .tar.gz or .zip, extract here
  - properties, including a permission editor (chmod)
  - open, open with…, edit in `$EDITOR`, open a terminal here
- **Live updates:** the folder on screen refreshes by itself when files are added, changed, renamed or removed by other programs. It uses inotify, plus a check every 2 seconds for network shares, and keeps the cursor, marks, filter and scroll position. The Devices list follows drives being plugged in or removed.
- **Selection and navigation:**
  - mark several items, select all, filter by name
  - back, forward and up; clickable breadcrumbs; go-to-location with Tab completion
- **View:**
  - show or hide hidden files
  - sort by name, size, date or type (folders first is optional); click a column header to sort by it
- **Drag and drop:** drag files onto a folder, a sidebar place or a folder in the path, and choose **Move here**, **Copy here** or **Link here** when you let go (dropping on Trash moves them to the trash). Drag one of several marked items to take them all. `Esc` cancels a drag.
- **Mouse:** click, double-click, drag and drop, right-click context menus, scroll wheel
- **Command menu:** `F2` or `Ctrl+P` lists every action with its key; type to search.
- **Options menu:** the red **⚙ Options** button at the top right, or `o` / `F9`:
  - Enable SMB (network shares)
  - Theme: Entropy (red & black), Cobalt, Emerald, Amber, Amethyst, Mono, or System (follows the Entropy_OS desktop). The old names Crimson, Ocean, Forest and Violet still work.
  - view mode, hidden files, preview panel, thumbnail mode, sorting, confirm-before-trash

  Settings are saved to `~/.config/file_killer/config.toml`.
- **Thumbnails:** when you select an image (png, jpg, gif, bmp, webp, ico, tiff, tga, pnm), the preview panel shows it:
  - with the **imgcat** inline-image protocol on terminals that support it (iTerm2, WezTerm, Konsole, mintty, VS Code, Tabby, Rio, Hyper, Warp). Inside tmux, the image is wrapped for tmux passthrough.
  - otherwise as **coloured ASCII art**.
  - set `FILE_KILLER_IMGCAT=1` or `0` to force imgcat on or off, or choose a mode in Options.
  - text files show their first lines; folders show how many items they contain.

## SMB / network shares

1. Open **⚙ Options** and turn on **Enable SMB**. A **Network** entry appears in the sidebar.
2. Open **Network**. file_killer scans your local IPv4 subnet(s) for SMB servers on ports 445 and 139, and also checks mDNS with `avahi-browse` if it is installed. It lists each server's shares using `smbclient` if available.
3. Select a **host** to get a credential prompt (username, domain, password). It then lists the host's shares using those credentials.
4. Select a **share** to get a credential prompt. It then mounts the share:
   - first through **`gio mount`** (GVfs, no root needed), with the share appearing under `/run/user/UID/gvfs/…`
   - if that fails, through **`mount -t cifs`** (as root, or via `sudo -n`)
5. Mounted shares appear under *Network* in the sidebar. Press `u` (or right-click → Unmount) to unmount one.
6. **Connect to server…** lets you type `smb://host/share` directly.

Passwords are kept in memory for the session only. They are passed to `smbclient` and `mount.cifs` through a temporary credentials file readable only by you (mode 600), never on the command line.

Optional tools:

| Tool | Package | Used for |
| --- | --- | --- |
| `smbclient` | `smbclient` / `samba-client` | listing shares |
| `gio` | `gvfs`, `gvfs-smb` / `gvfs-backends` | mounting without root |
| `mount.cifs` | `cifs-utils` | fallback mounting |
| `avahi-browse` | `avahi-utils` | finding servers by name |

## Keys

Press `F1` inside the program for the full list.

| Key | Action |
| --- | --- |
| `↑↓` / `jk`, `Enter`, `←` / `h` | move, open, parent folder (in the icon view `←→` move sideways) |
| `Backspace` / `Alt+←`, `Alt+→` | back, forward |
| `Tab` | switch between sidebar and files |
| `Space`, `Ctrl+A`, `Esc` | mark, mark all, clear |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | copy / cut / paste |
| `F2` / `Ctrl+P` | menu of every action |
| `r`, `F7`, `Ctrl+N`, `Ctrl+D` | rename, new folder, new file, duplicate |
| `1` … `9` | jump to the 1st … 9th place in the sidebar |
| `Del`, `Shift+Del`, `r` in Trash | trash, delete permanently, restore |
| `/`, `.`, `s` / `S` | filter, hidden files, sort / reverse |
| `m` or right-click | context menu |
| `i`, `e`, `Ctrl+O`, `Ctrl+L`, `Ctrl+B` | properties, editor, open, go to, bookmark |
| `F4`, `Shift+F4` | shell inside file_killer, terminal window |
| `v` / `Ctrl+1` / `Ctrl+2` | toggle icon / details view |
| `o` / `F9`, `F3`, `F5` | options, toggle preview, refresh |
| `q`, `Ctrl+Q` | quit (`Esc` never quits) |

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

## Releasing

`.github/workflows/release.yml` builds, tests and publishes every download as a GitHub release.

1. Bump `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` updates, and add a section for the new version to `CHANGELOG.md`.
2. Commit and push to `main`.
3. Either open the repo's **Actions** tab, choose **Release**, then **Run workflow**, or push a tag: `git tag v0.3.0 && git push origin v0.3.0`.

The workflow creates the `v<version>` tag and the release. It writes the notes from `packaging/release-notes.md` plus the matching `CHANGELOG.md` section, and attaches the Arch packages, the portable builds, the source archive (with the Nix flake) and `SHA256SUMS`. It builds and tests the Nix package first and stops if that fails. Running it again for a version that already has a release replaces that release's files.

## License

file_killer is released under the [MIT licence](LICENSE).

Each download is a single static binary. Besides file_killer's own code it contains open-source Rust libraries, the Rust standard library and musl libc. Their licences are all permissive: mostly MIT and/or Apache-2.0, with some BSD, Zlib, ISC and BSL-1.0, plus MPL-2.0 for the unmodified `option-ext` crate. Their copyright notices are collected in `THIRD_PARTY_LICENSES`:
- in the Arch packages, at `/usr/share/licenses/file_killer/THIRD_PARTY_LICENSES`
- in the portable archives, next to the binary
- in the Nix package, at `share/licenses/file_killer/THIRD_PARTY_LICENSES` (the Nix build links the system's glibc instead of musl)

`scripts/third_party_licenses.py` generates this file from `Cargo.lock` at build time. The musl and Rust standard library notices are kept in `packaging/licenses/`.
