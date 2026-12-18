# Installing file_killer

← [Back to the README](../README.md)

Downloads are on the [Releases page](https://github.com/KaijuKiller/file_killer/releases).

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

## NixOS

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
