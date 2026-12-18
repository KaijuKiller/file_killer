# file_killer for Nix / NixOS, built from this source tree.
# Used by flake.nix; also works on its own:  nix-build -E 'with import <nixpkgs> {}; callPackage ./nix/package.nix {}'
{
  lib,
  stdenv,
  rustPlatform,
  python3,
  makeWrapper,
  # Helper programs file_killer calls when they're on PATH. Each is optional:
  # without it, the matching feature reports that the tool is missing. Samba
  # alone is ~370 MiB, so the default package bundles only the archive tools;
  # `file_killer-full` (or the NixOS module with smb = true) adds the rest.
  withArchives ? true, # compress / extract: zip, unzip, 7z
  withNetwork ? false, # SMB browsing: smbclient, nmblookup, avahi-browse
  withOpener ? false, # xdg-open, for "Open" (desktops normally have it already)
  samba,
  avahi,
  zip,
  unzip,
  p7zip,
  xdg-utils,
}:

let
  cargoToml = lib.importTOML ../Cargo.toml;
  runtimePath =
    lib.optionals withArchives [
      zip
      unzip
      p7zip
    ]
    ++ lib.optionals withNetwork [
      samba
      avahi
    ]
    ++ lib.optionals withOpener [ xdg-utils ];
in
rustPlatform.buildRustPackage {
  pname = "file_killer";
  version = cargoToml.package.version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ../.cargo
      ../packaging/file_killer.desktop
      ../packaging/icons
      ../packaging/licenses
      ../scripts/third_party_licenses.py
      ../README.md
      ../LICENSE
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    python3
    makeWrapper
  ];

  # Copyright notices of every crate compiled into the binary.
  postBuild = ''
    python3 scripts/third_party_licenses.py THIRD_PARTY_LICENSES \
      ${stdenv.hostPlatform.rust.rustcTarget}
  '';

  postInstall = ''
    install -Dm644 packaging/file_killer.desktop $out/share/applications/file_killer.desktop
    install -Dm644 packaging/icons/file_killer.svg $out/share/icons/hicolor/scalable/apps/file_killer.svg
    install -Dm644 README.md $out/share/doc/file_killer/README.md
    install -Dm644 LICENSE $out/share/licenses/file_killer/LICENSE
    install -Dm644 THIRD_PARTY_LICENSES $out/share/licenses/file_killer/THIRD_PARTY_LICENSES
  ''
  + lib.optionalString (runtimePath != [ ]) ''
    # Helpers go at the end of PATH, so the system's own versions win.
    wrapProgram $out/bin/file_killer --suffix PATH : ${lib.makeBinPath runtimePath}
  '';

  meta = {
    description = "Terminal file manager with an icon view, SMB browsing, themes and image thumbnails";
    homepage = "https://github.com/KaijuKiller/file_killer";
    license = lib.licenses.mit;
    mainProgram = "file_killer";
    platforms = lib.platforms.linux;
  };
}
