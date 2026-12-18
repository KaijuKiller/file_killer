#!/usr/bin/env python3
"""Write THIRD_PARTY_LICENSES: the copyright and licence notices of everything
compiled into the file_killer binary.

It covers:
  * every Rust crate linked into the program for the given targets (build-time
    tools such as proc-macros are left out, since none of their code ships),
  * the Rust standard library (from the toolchain's COPYRIGHT-library.html,
    or the copy in packaging/licenses/ if the toolchain lacks it),
  * musl libc, which the static Linux builds link in (left out when no target
    is a musl one, e.g. the Nix package, which links the system's glibc).

Usage: scripts/third_party_licenses.py OUTPUT TARGET [TARGET...]
Run from the repository root after `cargo fetch`.
"""

import html
import json
import os
import re
import subprocess
import sys

LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)([-_.].*)?$", re.I)
RULE = "=" * 78


def run(*cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout


def linked_crates(targets):
    """name+version of every crate compiled into the binary for any target."""
    used = set()
    for t in targets:
        out = run("cargo", "tree", "--locked", "--target", t, "-e", "normal,no-proc-macro",
                  "--prefix", "none", "--format", "{p}")
        for line in out.splitlines():
            line = line.replace(" (*)", "").strip()
            if line:
                name, ver = line.split()[:2]
                used.add((name, ver.lstrip("v")))
    return used


def html_to_text(s):
    s = re.sub(r"(?is)<(script|style).*?</\1>", "", s)
    s = re.sub(r"(?i)<br\s*/?>|</(p|div|h[1-6]|li|tr|pre)>", "\n", s)
    s = re.sub(r"<[^>]+>", "", s)
    s = html.unescape(s)
    lines = [l.rstrip() for l in s.splitlines()]
    return re.sub(r"\n{3,}", "\n\n", "\n".join(lines)).strip() + "\n"


def rust_std_notice(root):
    sysroot = run("rustc", "--print", "sysroot").strip()
    src = os.path.join(sysroot, "share", "doc", "rust", "COPYRIGHT-library.html")
    fallback = os.path.join(root, "packaging", "licenses", "rust-std-COPYRIGHT.txt")
    version = run("rustc", "--version").strip()
    if os.path.isfile(src):
        text = html_to_text(open(src, encoding="utf-8", errors="replace").read())
        # keep the committed fallback current for toolchains that lack the file
        with open(fallback, "w", encoding="utf-8") as f:
            f.write(f"# Generated from {version}: share/doc/rust/COPYRIGHT-library.html\n\n{text}")
        return version, text
    if os.path.isfile(fallback):
        return version, open(fallback, encoding="utf-8").read()
    sys.exit("error: no Rust standard library copyright notice found")


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    out_path, targets = sys.argv[1], sys.argv[2:]
    with_musl = any("musl" in t for t in targets)
    root = os.getcwd()
    meta = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1"))
    used = linked_crates(targets)
    pkgs = sorted(
        (p for p in meta["packages"] if (p["name"], p["version"]) in used and p["name"] != "file_killer"),
        key=lambda p: (p["name"].lower(), p["version"]),
    )

    seen_text = {}  # licence text -> crate that first included it
    parts = [
        "THIRD-PARTY SOFTWARE NOTICES FOR file_killer",
        "",
        "file_killer itself is released under the MIT licence (see LICENSE).",
        "The program binary contains the third-party components listed below.",
        "Their copyright notices and licence terms follow. Where a component",
        "offers a choice of licences, any one of them may be relied on; all",
        "supplied texts are reproduced. Source code for every crate is available",
        "from the crates.io URL given with it.",
        "",
        f"Contents: {len(pkgs)} Rust crates, the Rust standard library"
        + (", musl libc." if with_musl else "."),
        f"Targets: {', '.join(targets)}",
        "",
    ]
    missing = []
    for p in pkgs:
        d = os.path.dirname(p["manifest_path"])
        files = sorted(f for f in os.listdir(d) if LICENSE_FILE.match(f) and os.path.isfile(os.path.join(d, f)))
        lic = p.get("license") or "see licence file"
        parts += [RULE, f"{p['name']} {p['version']}", f"License: {lic}",
                  f"Source: https://crates.io/crates/{p['name']}/{p['version']}"]
        if p.get("repository"):
            parts.append(f"Repository: {p['repository']}")
        if p.get("authors"):
            parts.append("Authors: " + ", ".join(p["authors"]))
        parts.append(RULE)
        if not files:
            missing.append(p["name"])
            parts += ["(No licence file is shipped with this crate; it is licensed as stated above.)", ""]
        for f in files:
            text = open(os.path.join(d, f), encoding="utf-8", errors="replace").read().strip() + "\n"
            if text in seen_text:
                parts += [f"--- {f}: identical to the text given for {seen_text[text]} above.", ""]
            else:
                seen_text[text] = f"{p['name']} ({f})"
                parts += [f"--- {f}", "", text]

    version, std_text = rust_std_notice(root)
    parts += [RULE, f"Rust standard library ({version})", "Source: https://github.com/rust-lang/rust", RULE, "", std_text]

    musl = os.path.join(root, "packaging", "licenses", "musl-COPYRIGHT.txt")
    if with_musl:
        parts += [RULE, "musl libc", "Source: https://musl.libc.org/", RULE, "",
                  open(musl, encoding="utf-8").read().strip() + "\n"]

    with open(out_path, "w", encoding="utf-8") as f:
        f.write("\n".join(parts))
    print(f"wrote {out_path}: {len(pkgs)} crates" + (f" ({len(missing)} without licence files: {', '.join(missing)})" if missing else ""))


if __name__ == "__main__":
    main()
