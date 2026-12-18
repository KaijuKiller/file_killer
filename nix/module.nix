# NixOS module:  programs.file_killer.enable = true;
self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.file_killer;
in
{
  options.programs.file_killer = {
    enable = lib.mkEnableOption "file_killer, a terminal file manager";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "file_killer.packages.\${system}.default";
      description = "The file_killer package to install.";
    };

    smb = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Set up SMB browsing and mounting: smbclient and nmblookup (Samba),
        cifs-utils (mount.cifs), GVfs so shares mount without root through
        gio, and Avahi so servers are found by name.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [
      cfg.package
    ]
    ++ lib.optionals cfg.smb [
      pkgs.samba
      pkgs.cifs-utils
    ];
    services.gvfs.enable = lib.mkIf cfg.smb (lib.mkDefault true);
    # Find SMB servers by name (.local) when scanning the network.
    services.avahi.enable = lib.mkIf cfg.smb (lib.mkDefault true);
  };
}
