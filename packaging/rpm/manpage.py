#!/usr/bin/env python3
"""Turns a program's --help text (on standard input) into a manual page (on standard output).

    neoset --help | manpage.py neoset VERSION "NeoSet from the command line" > neoset.1

The help text is the single source of truth, so the manual page never disagrees with the program.
"""

import sys

SEE_ALSO = {
    "neoset": "neoset-studio",
    "neoset-studio": "neoset",
}


def escape(line):
    line = line.replace("\\", "\\e").replace("-", "\\-")
    # A line starting with . or ' would be read as a request.
    if line.startswith((".", "'")):
        line = "\\&" + line
    # Characters outside ASCII (arrows, ellipses) as groff Unicode escapes, so every formatter shows them.
    return "".join(c if ord(c) < 128 else f"\\[u{ord(c):04X}]" for c in line)


def main(argv):
    if len(argv) != 4:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    name, version, summary = argv[1], argv[2], argv[3]
    lines = sys.stdin.read().rstrip("\n").split("\n")
    out = [
        f'.TH {name.upper()} 1 "" "NeoSet {version}" "User Commands"',
        ".SH NAME",
        f"{name} \\- {summary}",
        ".SH DESCRIPTION",
        ".nf",
        *(escape(line) for line in lines),
        ".fi",
        ".SH SEE ALSO",
    ]
    other = SEE_ALSO.get(name)
    if other:
        out.append(f".BR {other} (1)")
        out.append(".br")
    out.append("https://github.com/thelinx3r/neo")
    sys.stdout.write("\n".join(out) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
