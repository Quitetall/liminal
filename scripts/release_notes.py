#!/usr/bin/env python3
"""Print one version's section of CHANGELOG.md as GitHub release notes.

    python3 scripts/release_notes.py 0.2.0 > notes.md

CHANGELOG.md is wrapped at 72 columns, but GitHub shows each newline of a
release's notes as a line break. So the lines of each paragraph and list
item are joined. Headings, blank lines, list markers, tables and code
blocks are kept as they are.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import NoReturn

CHANGELOG = Path(__file__).resolve().parent.parent / "CHANGELOG.md"
STARTS_BLOCK = re.compile(r"\s*([-*+]|\d+[.)])\s|#|\|")


def fail(message: str) -> NoReturn:
    print(f"release_notes: {message}", file=sys.stderr)
    sys.exit(1)


def section(changelog: str, version: str) -> str:
    """The text under `## [VERSION]`, up to the next `## [` heading."""
    lines: list[str] = []
    inside = False
    for line in changelog.split("\n"):
        if line.startswith("## ["):
            inside = line.startswith(f"## [{version}]")
            continue
        if inside:
            lines.append(line)
    return "\n".join(lines).strip("\n")


def unwrap(text: str) -> str:
    """Each paragraph and list item on one line."""
    out: list[str] = []
    fence = False
    for line in text.split("\n"):
        if line.lstrip().startswith("```"):
            fence = not fence
            out.append(line)
            continue
        previous = out[-1] if out else ""
        joins = (
            not fence
            and line.strip()
            and not STARTS_BLOCK.match(line)
            and previous.strip()
            and not previous.startswith(("#", "|"))
            and not previous.lstrip().startswith("```")
        )
        if joins:
            out[-1] = previous.rstrip() + " " + line.strip()
        else:
            out.append(line)
    return "\n".join(out)


def main() -> None:
    if len(sys.argv) != 2:
        fail("usage: release_notes.py VERSION")
    notes = section(CHANGELOG.read_text(encoding="utf-8"), sys.argv[1])
    if not notes.strip():
        fail(f"CHANGELOG.md has no section for {sys.argv[1]}")
    print(unwrap(notes))


if __name__ == "__main__":
    main()
