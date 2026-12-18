{
  description = "file_killer: terminal file manager with an icon view, SMB browsing, themes and image thumbnails";

  # The official NixOS 26.11 channel (a tarball; `nix flake update` moves it to
  # the newest channel release).
  inputs.nixpkgs.url = "https://channels.nixos.org/nixos-26.11/nixexprs.tar.xz";

  outputs =
    { self, nixpkgs }:
    let
      # PCs and 64-bit Raspberry Pi (3/4/5/Zero 2 W). 32-bit Pis can use the
      # portable armv7/armv6 builds from the releases page.
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAll (pkgs: rec {
        file_killer = pkgs.callPackage ./nix/package.nix { };
        # Also bundles Samba, Avahi and xdg-utils for SMB browsing and "Open".
        file_killer-full = file_killer.override {
          withNetwork = true;
          withOpener = true;
        };
        default = file_killer;
      });

      apps = forAll (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.default}/bin/file_killer";
        };
      });

      overlays.default = final: prev: {
        file_killer = final.callPackage ./nix/package.nix { };
        file_killer-full = final.file_killer.override {
          withNetwork = true;
          withOpener = true;
        };
      };

      nixosModules.default = import ./nix/module.nix self;

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.default ];
          packages = [
            pkgs.clippy
            pkgs.rustfmt
            pkgs.rust-analyzer
          ];
        };
      });

      formatter = forAll (pkgs: pkgs.nixfmt);
    };
}
