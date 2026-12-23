#!/usr/bin/env python3
"""Write THIRD_PARTY_LICENSES.md: the licence texts of the crates lim links.

    python3 scripts/third_party_licenses.py          # write the file
    python3 scripts/third_party_licenses.py --check  # fail if it is stale

The crates are those in the normal dependency graph of liminal-cli, the
package that builds lim, on every platform, as `cargo metadata --locked`
resolves them. Build and dev dependencies are left out, and so are
procedural macros and what they depend on: they run while lim is built
and are not part of it. Liminal's own crates are Apache-2.0 (LICENSE) and
are left out too.

For each crate the file holds every licence, copyright, notice and
authors file at the top of its package. A text that several crates ship
word for word is written once. A crate that ships no such file gets the
standard text of its licence, with the authors from its Cargo.toml as
the holders, and the file says so.

The packages must be on disk: run `cargo fetch --locked` first. Only the
Python standard library is used.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import NoReturn

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD_PARTY_LICENSES.md"
PACKAGE = "liminal-cli"

# Licence, copyright, notice and authors files: `LICENSE`, `LICENSE-MIT`,
# `LICENCE`, `license-apache-2.0`, `LICENSE_A2`, `COPYING`, `UNLICENSE`,
# `AUTHORS` and the like.
NOTICE_FILE = re.compile(
    r"^(licen[cs]e|unlicen[cs]e|copying|copyright|notice|authors)([-._][\w.-]*)?$",
    re.IGNORECASE,
)
NOT_A_NOTICE = (".rs", ".toml", ".json", ".yml", ".yaml", ".sh", ".py")

MIT = """\
MIT License

Copyright (c) {holders}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""


def apache(holders: str) -> str:
    """The Apache License 2.0, from this repository's own LICENSE."""
    text = (ROOT / "LICENSE").read_text(encoding="utf-8")
    return f"Copyright {holders}\n\n{text}"


# The LLVM exception to the Apache License 2.0, as the crates that use it
# (Cranelift's) give it at the end of their LICENSE.
LLVM_EXCEPTION = """\
--- LLVM Exceptions to the Apache 2.0 License ----

As an exception, if, as a result of your compiling your source code, portions
of this Software are embedded into an Object form of such source code, you
may redistribute such embedded portions in such Object form without complying
with the conditions of Sections 4(a), 4(b) and 4(d) of the License.

In addition, if you combine or link compiled forms of this Software with
software that is licensed under the GPLv2 ("Combined Software") and if a
court of competent jurisdiction determines that the patent provision (Section
3), the indemnity provision (Section 9) or other Section of the License
conflicts with the conditions of the GPLv2, you may retroactively and
prospectively choose to deem waived or otherwise exclude such Section(s) of
the License, but only in their entirety and only with respect to the Combined
Software.
"""


def apache_llvm(holders: str) -> str:
    """The Apache License 2.0 with the LLVM exception."""
    return f"{apache(holders)}\n\n{LLVM_EXCEPTION}"


# The standard texts this script can fall back to, in the order it
# prefers them when a crate offers a choice.
STANDARD = {
    "MIT": lambda holders: MIT.format(holders=holders),
    "Apache-2.0": apache,
    "Apache-2.0 WITH LLVM-exception": apache_llvm,
}


def fail(message: str) -> NoReturn:
    print(f"third_party_licenses: {message}", file=sys.stderr)
    sys.exit(2)


def metadata() -> dict:
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    run = subprocess.run(command, cwd=ROOT, capture_output=True, check=False)
    if run.returncode != 0:
        sys.stderr.write(run.stderr.decode("utf-8", "replace"))
        fail("`cargo metadata --locked` failed; run `cargo fetch --locked` first")
    return json.loads(run.stdout)


def linked_packages(meta: dict) -> list[dict]:
    """The third-party packages in liminal-cli's normal dependency graph."""
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    workspace = set(meta["workspace_members"])
    roots = [i for i in workspace if packages[i]["name"] == PACKAGE]
    if len(roots) != 1:
        fail(f"no single workspace package named {PACKAGE}")

    def proc_macro(package: dict) -> bool:
        return any("proc-macro" in t["kind"] for t in package["targets"])

    seen: set[str] = set()
    stack = roots
    while stack:
        at = stack.pop()
        if at in seen:
            continue
        seen.add(at)
        for dep in nodes[at]["deps"]:
            normal = any(k["kind"] is None for k in dep["dep_kinds"])
            if normal and not proc_macro(packages[dep["pkg"]]):
                stack.append(dep["pkg"])
    found = [packages[i] for i in seen - workspace]
    return sorted(found, key=lambda p: (p["name"].lower(), p["version"]))


def crate_name(package: dict, repeated: set[str]) -> str:
    """The crate's name, with its version only when the graph holds two.

    Leaving versions out keeps this file the same across most version
    bumps: it changes when a crate, a licence or a licence file does.
    """
    if package["name"] in repeated:
        return f"{package['name']} {package['version']}"
    return package["name"]


def clean(text: str) -> str:
    """Line endings made LF, trailing spaces and outer blank lines dropped."""
    text = text.lstrip("\ufeff").replace("\r\n", "\n").replace("\r", "\n")
    lines = [line.rstrip() for line in text.split("\n")]
    return "\n".join(lines).strip("\n") + "\n"


def notice_files(package: dict) -> list[tuple[str, str]]:
    """(label, text) for each notice file at the top of the package."""
    top = Path(package["manifest_path"]).parent
    paths = {
        f"`{f.name}`": f
        for f in top.iterdir()
        if f.is_file()
        and NOTICE_FILE.match(f.name)
        and not f.name.lower().endswith(NOT_A_NOTICE)
    }
    if package.get("license_file"):
        named = top / package["license_file"]
        if not named.is_file():
            fail(f"{package['name']} {package['version']}: no file {package['license_file']}")
        paths.setdefault(f"`{package['license_file']}`", named)
    found = []
    for label in sorted(paths, key=str.lower):
        try:
            text = paths[label].read_bytes().decode("utf-8")
        except UnicodeDecodeError:
            fail(f"{package['name']} {package['version']}: {label} is not UTF-8")
        if text.strip():
            found.append((label, clean(text)))
    return found


def spdx_choice(expression: str) -> list[str] | None:
    """The licences to give, from STANDARD, to meet an SPDX expression."""
    spaced = expression.replace("/", " OR ").replace("(", " ( ").replace(")", " ) ")
    tokens = spaced.split()
    if not tokens:
        return None
    at = 0

    def peek() -> str | None:
        return tokens[at] if at < len(tokens) else None

    def take() -> str:
        nonlocal at
        at += 1
        return tokens[at - 1]

    def either() -> list[str] | None:
        options = [both()]
        while peek() == "OR":
            take()
            options.append(both())
        usable = [o for o in options if o is not None]
        if not usable:
            return None
        order = list(STANDARD)
        return min(usable, key=lambda o: (len(o), [order.index(i) for i in o]))

    def both() -> list[str] | None:
        needed = term()
        while peek() == "AND":
            take()
            more = term()
            if needed is None or more is None:
                needed = None
            else:
                needed = needed + [i for i in more if i not in needed]
        return needed

    def term() -> list[str] | None:
        if peek() == "(":
            take()
            inner = either()
            take()
            return inner
        name = take()
        if peek() == "WITH":
            take()
            name = f"{name} WITH {take()}"
        return [name] if name in STANDARD else None

    return either()


def holders(package: dict) -> str:
    authors = package.get("authors") or []
    names = [re.sub(r"\s*<[^>]*>", "", a).strip() for a in authors]
    names = [n for n in names if n]
    return ", ".join(names) if names else f"the {package['name']} authors"


def fence(text: str) -> str:
    longest = max((len(run) for run in re.findall(r"`+", text)), default=0)
    return "`" * max(3, longest + 1)


def render(packages: list[dict]) -> str:
    texts: dict[str, int] = {}  # the text, its whitespace collapsed -> its number
    bodies: list[str] = []
    users: list[list[str]] = []
    rows = []
    fallbacks = []
    names = [p["name"] for p in packages]
    repeated = {n for n in names if names.count(n) > 1}
    for package in packages:
        crate = crate_name(package, repeated)
        licence = package.get("license") or "(none given)"
        files = notice_files(package)
        if not files:
            choice = spdx_choice(package.get("license") or "")
            if not choice:
                fail(f"{crate} ships no licence file and {licence} has no text here")
            files = [
                (f"the standard {i} text", clean(STANDARD[i](holders(package))))
                for i in choice
            ]
            fallbacks.append(crate)
        numbers = []
        for name, text in files:
            key = " ".join(text.split())
            if key not in texts:
                texts[key] = len(bodies) + 1
                bodies.append(text)
                users.append([])
            number = texts[key]
            users[number - 1].append(f"{crate} ({name})")
            if number not in numbers:
                numbers.append(number)
        links = ", ".join(f"[{n}](#text-{n})" for n in numbers)
        rows.append(f"| {crate} | {licence.replace('|', '/')} | {links} |")

    out = [
        "# Third-party licences",
        "",
        "`lim` is built from Liminal's own crates and from the third-party crates",
        "below. Liminal's own code is under the Apache License 2.0",
        "([`LICENSE`](LICENSE)). The files in it taken from other projects, and",
        "the themes and syntax definitions that syntect builds into `lim`, are",
        "listed in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).",
        "",
        "This file holds the licence, copyright and authors files that each",
        "third-party crate ships, so that every copy of `lim` carries their",
        "notices.",
        "",
        "The crates are those in the normal dependency graph of `liminal-cli`, the",
        "package that builds `lim`, on every platform. Procedural macros and",
        "build dependencies, and what they depend on, run only while `lim` is",
        "built, and are left out. Cargo resolves the graph for the whole",
        "workspace, so a few of the crates listed are not linked into every",
        "build of `lim`.",
        "",
        "Where a crate offers a choice of licences, the texts of all of them that",
        "it ships are here. A text that several crates ship word for word is",
        "written once.",
        "",
    ]
    if fallbacks:
        out += [
            "These crates ship no licence file, so their entries give the standard",
            "text of the licence their `Cargo.toml` names, with the crate's authors",
            "as the copyright holders: " + ", ".join(fallbacks) + ".",
            "",
        ]
    out += [
        "`scripts/third_party_licenses.py` writes this file from `cargo metadata`",
        "and the crates' own files. It names a crate's version only when two",
        "versions are in the graph, so it changes when a crate is added or",
        "removed or a crate's licence or licence files change, and CI fails",
        "until it is written again. Do not edit it by hand.",
        "",
        f"## Crates ({len(packages)})",
        "",
        "| Crate | Licence | Texts |",
        "|---|---|---|",
        *rows,
        "",
        f"## Texts ({len(bodies)})",
    ]
    for number, (body, who) in enumerate(zip(bodies, users), start=1):
        mark = fence(body)
        out += ["", f"### Text {number}", "", "From " + ", ".join(who) + "."]
        out += ["", f"{mark}text", body.rstrip("\n"), mark]
    return "\n".join(out) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument(
        "--check", action="store_true", help="fail if the file is not current"
    )
    args = parser.parse_args()
    text = render(linked_packages(metadata()))
    if args.check:
        current = ""
        if OUT.exists():
            current = OUT.read_text(encoding="utf-8").replace("\r\n", "\n")
        if current != text:
            print(
                "THIRD_PARTY_LICENSES.md does not match Cargo.lock. Run "
                "`python3 scripts/third_party_licenses.py` (or `just third-party`) "
                "and commit the result.",
                file=sys.stderr,
            )
            sys.exit(1)
        print("THIRD_PARTY_LICENSES.md is current.")
        return
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
