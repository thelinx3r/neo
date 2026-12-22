#!/usr/bin/env python3
"""What is new in a NeoSet version, as Markdown, from its <release> entry in the AppStream metadata.

    release-notes.py VERSION

The same words appear in software centres (GNOME Software, Discover) and on the GitHub release, so
they are written once, in packaging/linux/com.linxen.neoset.metainfo.xml. VERSION may be a release
candidate (0.3.0~rc.1): it uses the entry of 0.3.0. Fails if there is no entry for it.
"""

import sys
import xml.etree.ElementTree as ET
from pathlib import Path

METAINFO = Path(__file__).resolve().parents[2] / "packaging" / "linux" / "com.linxen.neoset.metainfo.xml"


def text(element):
    """The element's text on one line, inline markup included."""
    return " ".join("".join(element.itertext()).split())


def notes(version):
    version = version.split("~", 1)[0]
    root = ET.parse(METAINFO).getroot()
    for release in root.iter("release"):
        if release.get("version") != version:
            continue
        description = release.find("description")
        if description is None:
            return None
        lines = []
        for part in description:
            if part.tag == "p":
                lines += [text(part), ""]
            elif part.tag in ("ul", "ol"):
                for i, item in enumerate(part.findall("li"), 1):
                    lines.append(f"{i}. {text(item)}" if part.tag == "ol" else f"- {text(item)}")
                lines.append("")
        return "\n".join(lines).strip() + "\n"
    return None


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    found = notes(argv[1])
    if not found:
        print(f"release-notes.py: no <release version=\"{argv[1].split('~', 1)[0]}\"> with a description in {METAINFO.name}", file=sys.stderr)
        return 1
    sys.stdout.write(found)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
