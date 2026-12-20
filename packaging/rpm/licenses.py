#!/usr/bin/env python3
"""Licences of the crates built into the NeoSet binaries, for packaging.

    licenses.py summary PACKAGE      the SPDX expression for one binary (neoset-cli or neoset-studio)
    licenses.py check SPEC           fail if the spec's License: tags differ from the summaries
    licenses.py collect DIR          write DIR/LICENSE.dependencies and copy every crate's licence
                                     files to DIR/crates/NAME-VERSION/

Only crates linked into a binary count: normal dependencies, for the Linux targets the packages are
built for. Build scripts, procedural macros and dev-dependencies do not end up in the binary.
Run it from the workspace root; it reads `cargo metadata` (offline when the crates are vendored).
"""

import json
import os
import re
import shutil
import subprocess
import sys

TARGETS = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]
BINARIES = {"neoset": "neoset-cli", "neoset-studio": "neoset-studio"}
OWN = "MIT OR Apache-2.0"
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense|authors)([-._].*)?$", re.I)


def metadata(target):
    cmd = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    if os.environ.get("CARGO_NET_OFFLINE"):
        cmd.append("--offline")
    return json.loads(subprocess.run(cmd, check=True, capture_output=True, text=True).stdout)


def linked(meta, root_name):
    """Ids of the external packages linked into `root_name`'s binary."""
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    members = set(meta["workspace_members"])
    roots = [p["id"] for p in meta["packages"] if p["name"] == root_name and p["id"] in members]
    if not roots:
        sys.exit(f"licenses.py: no workspace package named {root_name}")
    seen, stack = set(), list(roots)
    while stack:
        pid = stack.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            if not any(k["kind"] is None for k in dep["dep_kinds"]):
                continue
            target = pkgs[dep["pkg"]]
            if any("proc-macro" in t["kind"] for t in target["targets"]):
                continue
            stack.append(dep["pkg"])
    return {pid: pkgs[pid] for pid in seen if pid not in members}


def all_linked(root_name):
    out = {}
    for target in TARGETS:
        meta = metadata(target)
        out.update(linked(meta, root_name))
    return out


def split_and(expr):
    """The parts of an SPDX expression joined by a top-level AND, without their outer brackets."""
    parts, depth, start = [], 0, 0
    for i, ch in enumerate(expr):
        depth += ch == "("
        depth -= ch == ")"
        if depth == 0 and expr.startswith(" AND ", i):
            parts.append(expr[start:i])
            start = i + 5
    parts.append(expr[start:])
    out = []
    for part in (p.strip() for p in parts):
        while part.startswith("(") and part.endswith(")") and part.count("(") == 1:
            part = part[1:-1].strip()
        out.append(part)
    return out


def normalise_one(expr):
    """A licence choice like `A OR B` (or `A/B`, the old Cargo spelling), alternatives in one order."""
    expr = re.sub(r"\s*/\s*", " OR ", expr.strip())
    if "(" not in expr:
        expr = " OR ".join(sorted(set(re.split(r"\s+OR\s+", expr)), key=str.lower))
    return expr


def normalise(expr):
    """The crate's licence as a sorted list of parts that all apply (a top-level AND)."""
    if not expr:
        return None
    return sorted({normalise_one(p) for p in split_and(expr.strip())}, key=str.lower)


def summary(root_name):
    parts = set()
    for p in all_linked(root_name).values():
        e = normalise(p.get("license"))
        if e is None:
            sys.exit(f"licenses.py: {p['name']} {p['version']} has no SPDX licence in its manifest")
        parts.update(e)
    parts.discard(normalise_one(OWN))
    ordered = [OWN] + sorted(parts, key=str.lower)
    return " AND ".join(f"({e})" if " OR " in e else e for e in ordered)


def check(spec_path):
    with open(spec_path, encoding="utf-8") as f:
        spec = f.read()
    # The first License: belongs to the main package (neoset), the one after `%package studio` to the studio.
    main = re.search(r"^License:\s*(.+)$", spec, re.M)
    studio_part = spec.split("%package studio", 1)
    studio = re.search(r"^License:\s*(.+)$", studio_part[1], re.M) if len(studio_part) == 2 else None
    ok = True
    for rpm_name, found in (("neoset", main), ("neoset-studio", studio)):
        want = summary(BINARIES[rpm_name])
        # The studio also embeds egui's default fonts (licences listed by epaint_default_fonts above)
        # and Hack, which carries the Bitstream Vera licence besides MIT.
        if rpm_name == "neoset-studio":
            want += " AND Bitstream-Vera"
        have = found.group(1).strip() if found else None
        if have != want:
            ok = False
            print(f"{spec_path}: License of {rpm_name} should be:\n  {want}\nbut is:\n  {have}")
    if ok:
        print("License tags match the crates built into each binary.")
    return 0 if ok else 1


def collect(dest):
    crates = {}
    for root_name in BINARIES.values():
        crates.update(all_linked(root_name))
    os.makedirs(os.path.join(dest, "crates"), exist_ok=True)
    lines = [
        "Crates built into the NeoSet binaries (neoset and neoset-studio), with their licences.",
        "Each crate's own licence and notice files are in crates/NAME-VERSION/.",
        "",
    ]
    missing = []
    for p in sorted(crates.values(), key=lambda p: (p["name"], p["version"])):
        name = f"{p['name']}-{p['version']}"
        root = os.path.dirname(p["manifest_path"])
        files = sorted(f for f in os.listdir(root) if LICENCE_FILE.match(f) and os.path.isfile(os.path.join(root, f)))
        if p.get("license_file"):
            lf = os.path.join(root, p["license_file"])
            if os.path.isfile(lf) and os.path.basename(lf) not in files:
                files.append(os.path.relpath(lf, root))
        # Fonts bundled in a crate (egui's default fonts) carry their licences next to them.
        fonts = os.path.join(root, "fonts")
        if os.path.isdir(fonts):
            files += sorted(os.path.join("fonts", f) for f in os.listdir(fonts) if f.endswith(".txt"))
        out = os.path.join(dest, "crates", name)
        os.makedirs(out, exist_ok=True)
        for f in files:
            shutil.copyfile(os.path.join(root, f), os.path.join(out, os.path.basename(f)))
        if not files:
            missing.append(name)
            os.rmdir(out)
        lines.append(f"{name:48} {p.get('license') or p.get('license_file')}")
    if missing:
        lines += [
            "",
            "These crates ship no licence file of their own; their manifests name the licence above,",
            "whose text is in LICENSE-MIT and LICENSE-APACHE next to this file:",
        ]
        lines += [f"  {m}" for m in missing]
    with open(os.path.join(dest, "LICENSE.dependencies"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"{len(crates)} crates, {len(missing)} without a licence file of their own")
    return 0


def main(argv):
    if len(argv) == 3 and argv[1] == "summary":
        print(summary(argv[2]))
        return 0
    if len(argv) == 3 and argv[1] == "check":
        return check(argv[2])
    if len(argv) == 3 and argv[1] == "collect":
        return collect(argv[2])
    print(__doc__.strip(), file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
