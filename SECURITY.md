# Security policy

## Reporting a problem

Please report security issues privately, not in a public issue. Use GitHub's **Report a vulnerability** button on the [Security tab](https://github.com/KaijuKiller/file_killer/security/advisories/new).

Include what you found, how to reproduce it, and which version (`file_killer --version`) and platform you use. You'll get a reply as soon as possible, and credit in the release notes if you'd like it.

## Supported versions

Only the latest release gets fixes.

## Things worth knowing

- SMB passwords are kept in memory for the session only. They reach `smbclient` and `mount.cifs` through a temporary credentials file readable only by you (mode 600), never on the command line.
- file_killer runs other programs (`gio`, `mount`, `smbclient`, `xdg-open`, archivers, your terminal and `$EDITOR`) with arguments it builds from file names. File names are passed as separate arguments, not through a shell.
