# file_killer

A terminal file manager written in Rust with [ratatui](https://ratatui.rs) and crossterm.
You can drive it with the keyboard or the mouse. The default theme is **Crimson** (red on black).

```
╭ file_killer ─────────────────────────────────────────────╮╭─────────────╮
│ ◀  ▶  ▲  │ /home/user/Pictures                           ││  ⚙ Options  │   ← red options button
╰──────────────────────────────────────────────────────────╯╰─────────────╯
╭ Places ──────╮╭ Pictures ─────────────── 12 items ╮╭ Preview ─────────╮
│PLACES        ││  Name ▲          Size Modified    ││  (thumbnail)     │
│ ⌂ Home       ││  ▸ Holidays/        — 2026-…      ││                  │
│ ↓ Downloads  ││  ▨ cat.png    1.2 MiB 2026-…      ││ cat.png          │
│ ✕ Trash      ││                                   ││ Size: 1.2 MiB    │
│DEVICES       ││                                   ││                  │
│NETWORK       ││                                   ││                  │   ← shown when SMB is enabled
│ ⇄ Network    ││                                   ││                  │
```

## Install

Every download contains a statically linked binary, so it has no runtime dependencies.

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
sudo pacman -U file_killer-0.2.0-1-x86_64.pkg.tar.zst
```

Remove it with `sudo pacman -R file_killer`.

**Portable (any x86_64 Linux):**

```bash
tar -xzf file_killer-0.2.0-x86_64-linux-portable.tar.gz
./file_killer-0.2.0-x86_64-linux-portable/file_killer
```

The portable build keeps its settings in `config.toml` next to the binary.

**From source:** run `cargo build --release`, or on Arch run `makepkg -si` in `packaging/arch/`.
`scripts/package.sh` rebuilds both downloads into `dist/`.

## Features

- **Icon view (default)**, like Dolphin: a grid of large icons with a shape and colour for each file type. Types include folders, images, video, audio, archives, PDFs, documents, spreadsheets, presentations, source code, text, programs, disk images, fonts, and links (broken links are marked). Switch to the **details (text) view** with `v`, `Ctrl+1` / `Ctrl+2`, the `▦` / `≡` buttons in the top bar, the right-click menu, or Options → View mode.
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
- **Selection and navigation:**
  - mark several items, select all, filter by name
  - back, forward and up; clickable breadcrumbs; go-to-location with Tab completion
- **View:**
  - show or hide hidden files
  - sort by name, size, date or type (folders first is optional); click a column header to sort by it
- **Mouse:** click, double-click, right-click context menus, scroll wheel
- **Options menu:** the red **⚙ Options** button at the top right, or `o` / `F9`:
  - Enable SMB (network shares)
  - Colour theme: Crimson (default), Ocean, Forest, Amber, Violet, Mono
  - hidden files, preview panel, thumbnail mode, sorting, confirm-before-trash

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
| `↑↓` / `jk`, `Enter`, `←` / `h` | move, open, parent folder |
| `Backspace` / `Alt+←`, `Alt+→` | back, forward |
| `Tab` | switch between sidebar and files |
| `Space`, `Ctrl+A`, `Esc` | mark, mark all, clear |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | copy / cut / paste |
| `F2`, `F7`, `Ctrl+N`, `Ctrl+D` | rename, new folder, new file, duplicate |
| `Del`, `Shift+Del`, `r` | trash, delete permanently, restore (in Trash) |
| `/`, `.`, `s` / `S` | filter, hidden files, sort / reverse |
| `m` or right-click | context menu |
| `i`, `e`, `Ctrl+L`, `Ctrl+B` | properties, editor, go to, bookmark |
| `F4`, `Shift+F4` | shell inside file_killer, terminal window |
| `v` / `Ctrl+1` / `Ctrl+2` | toggle icon / details view |
| `←→↑↓` (icon view) | move around the grid |
| `o` / `F9`, `F3`, `F5` | options, toggle preview, refresh |
| `q` | quit |

## Releasing

`.github/workflows/release.yml` builds, tests and publishes every download as a GitHub release.

1. Bump `version` in `Cargo.toml`, run `cargo build` so `Cargo.lock` updates, and add a section for the new version to `CHANGELOG.md`.
2. Commit and push to `main`.
3. Either open the repo's **Actions** tab, choose **Release**, then **Run workflow**, or push a tag: `git tag v0.3.0 && git push origin v0.3.0`.

The workflow creates the `v<version>` tag and the release. It writes the notes from `packaging/release-notes.md` plus the matching `CHANGELOG.md` section, and attaches the Arch packages, the portable builds and `SHA256SUMS`. Running it again for a version that already has a release replaces that release's files.

## License

file_killer is released under the [MIT licence](LICENSE).

Each download is a single static binary. Besides file_killer's own code it contains open-source Rust libraries, the Rust standard library and musl libc. Their licences are all permissive: mostly MIT and/or Apache-2.0, with some BSD, Zlib, ISC and BSL-1.0, plus MPL-2.0 for the unmodified `option-ext` crate. Their copyright notices are collected in `THIRD_PARTY_LICENSES`:
- in the Arch packages, at `/usr/share/licenses/file_killer/THIRD_PARTY_LICENSES`
- in the portable archives, next to the binary

`scripts/third_party_licenses.py` generates this file from `Cargo.lock` at build time. The musl and Rust standard library notices are kept in `packaging/licenses/`.
