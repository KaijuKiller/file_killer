Terminal file manager with a Dolphin-style icon view, SMB network browsing, colour themes and image thumbnails. Every program download is a single statically linked binary with no dependencies.

## Which file do I need?

| Machine | `uname -m` | Arch Linux / Arch Linux ARM package | Portable (any distro) |
| --- | --- | --- | --- |
| 64-bit PC | `x86_64` | `file_killer-{VERSION}-1-x86_64.pkg.tar.zst` | `file_killer-{VERSION}-x86_64-linux-portable.tar.gz` |
| Raspberry Pi 3/4/5/Zero 2 W, 64-bit OS | `aarch64` | `file_killer-{VERSION}-1-aarch64.pkg.tar.zst` | `file_killer-{VERSION}-aarch64-linux-portable.tar.gz` |
| Raspberry Pi 2/3/4/5/Zero 2 W, 32-bit OS | `armv7l` | `file_killer-{VERSION}-1-armv7h.pkg.tar.zst` | `file_killer-{VERSION}-armv7-linux-portable.tar.gz` |
| Raspberry Pi 1/Zero/Zero W | `armv6l` | — | `file_killer-{VERSION}-armv6-linux-portable.tar.gz` |

**Arch:** `sudo pacman -U file_killer-{VERSION}-1-<arch>.pkg.tar.zst`

**Portable:** unpack it and run `./file_killer`. Settings are saved next to the program; `./install.sh` copies it to `~/.local/bin`.

**On Raspberry Pi OS:** use the portable build.

**NixOS:** download `file_killer-{VERSION}-source.tar.gz`, unpack it and run `nix profile install ./file_killer-{VERSION}`. To add it to your system configuration with the NixOS module instead, see [docs/INSTALL.md](https://github.com/KaijuKiller/file_killer/blob/v{VERSION}/docs/INSTALL.md#nixos). The portable x86_64 and aarch64 builds also run on NixOS as they are.

Check your download with `sha256sum -c SHA256SUMS`.
