#!/usr/bin/env python3
"""Vendor the GFM 0.29 examples as JSON, and measure cmark-gfm on them.

Usage:
    python3 -I gfm-spec.py SPEC_TXT EXTENSIONS_TXT COMMONMARK_JSON OUT_DIR

SPEC_TXT and EXTENSIONS_TXT are `test/spec.txt` and `test/extensions.txt`
of https://github.com/github/cmark-gfm at tag 0.29.0.gfm.14 (commit
7fe8904ee31fa24b772ae565c4908b1394850de6). COMMONMARK_JSON is
`tests/data/spec-0.31.2.json`. The script writes

    OUT_DIR/gfm-spec-0.29.json        the examples of spec.txt
    OUT_DIR/gfm-extensions-0.29.json  the examples of extensions.txt
    OUT_DIR/gfm-on-commonmark-0.31.2.json
        the CommonMark 0.31.2 examples that the GFM extensions change, with
        cmark-gfm's HTML for them (`example`, `section`, `needs`,
        `cmark_gfm`)

and prints what it measured. It needs `cmark-gfm` 0.29.0.gfm.14 and
`cmark` 0.31.2 on PATH, and refuses any other version, because the
vendored HTML is theirs.

Examples are read the way upstream's `test/spec_tests.py` reads them: `→`
is a tab, and the word after ```` example ```` names the extension the
example needs (`disabled` examples are kept, marked `"disabled": true`).
Each example gets:

- `example`, `section`, `start_line`, `end_line`, `markdown`, `html`: as
  upstream's extractor gives them. `html` is the spec's text.
- `extension`: the extension the example exercises, or null for a core
  example. In spec.txt it is the example's tag (the two disabled examples
  are in the task list section, so `tasklist`); extensions.txt has no tags,
  so it comes from the section.
- `needs`: the extensions that change cmark-gfm's HTML for the example,
  each tried alone against none (`--unsafe` throughout). Empty for an
  example that only the core reads. A core example can need one: the
  tag filter changes five HTML block examples, and the extended autolinks
  five autolink examples.
- `cmark_gfm`: present only when cmark-gfm 0.29.0.gfm.14 with all six
  extensions and `--unsafe` writes HTML other than `html`; that HTML.

Run it with `python3 -I` from outside the directory that holds the
downloaded files.
"""

import json
import os
import re
import subprocess
import sys

ALL = ["table", "strikethrough", "autolink", "tagfilter", "tasklist", "footnotes"]
CMARK_GFM_VERSION = "cmark-gfm 0.29.0.gfm.14 "
CMARK_VERSION = "cmark 0.31.2 "
FENCE = "`" * 32

# extensions.txt has no tags; its sections name the extension.
EXTENSIONS_SECTIONS = [
    ("Tables", "table"),
    ("Table cell count mismatches", "table"),
    ("Embedded pipes", "table"),
    ("Oddly-formatted markers", "table"),
    ("Escaping", "table"),
    ("Embedded HTML", "table"),
    ("Reference-style links", "table"),
    ("Sequential cells", "table"),
    ("Interaction with emphasis", "table"),
    (
        "a table can be recognised when separated from a paragraph of text without an empty line",
        "table",
    ),
    ("Strikethroughs", "strikethrough"),
    ("Autolinks", "autolink"),
    ("HTML tag filter", "tagfilter"),
    ("Footnotes", "footnotes"),
    ("When a footnote is used multiple times, we insert multiple backrefs.", "footnotes"),
    ("Footnote reference labels are href escaped", "footnotes"),
    ("Interop", "interop"),
    ("Task lists", "tasklist"),
]

SPEC_SECTIONS = {
    "Tables (extension)": "table",
    "Task list items (extension)": "tasklist",
    "Strikethrough (extension)": "strikethrough",
    "Autolinks (extension)": "autolink",
    "Disallowed Raw HTML (extension)": "tagfilter",
}


def get_tests(path):
    """Upstream's get_tests, keeping disabled examples."""
    tests = []
    line_number = 0
    start_line = 0
    example_number = 0
    markdown_lines = []
    html_lines = []
    state = 0
    tags = []
    headertext = ""
    header_re = re.compile("#+ ")
    with open(path, "r", encoding="utf-8", newline="\n") as spec:
        for line in spec:
            line_number += 1
            stripped = line.strip()
            if stripped.startswith(FENCE + " example"):
                state = 1
                tags = stripped[len(FENCE + " example"):].split()
            elif stripped == FENCE:
                state = 0
                example_number += 1
                test = {
                    "example": example_number,
                    "section": headertext,
                    "start_line": start_line,
                    "end_line": line_number,
                    "markdown": "".join(markdown_lines).replace("→", "\t"),
                    "html": "".join(html_lines).replace("→", "\t"),
                    "tags": tags,
                }
                tests.append(test)
                start_line = 0
                markdown_lines = []
                html_lines = []
            elif stripped == ".":
                state = 2
            elif state == 1:
                if start_line == 0:
                    start_line = line_number - 1
                markdown_lines.append(line)
            elif state == 2:
                html_lines.append(line)
            elif state == 0 and re.match(header_re, line):
                headertext = header_re.sub("", line).strip()
    return tests


def run(program, args, markdown):
    done = subprocess.run(
        [program] + args,
        input=markdown.encode("utf-8"),
        capture_output=True,
        timeout=30,
        check=True,
    )
    return done.stdout.decode("utf-8")


def gfm(markdown, extensions):
    args = ["--unsafe"]
    for extension in extensions:
        args += ["-e", extension]
    return run("cmark-gfm", args, markdown)


def needs(markdown):
    none = gfm(markdown, [])
    return [x for x in ALL if gfm(markdown, [x]) != none]


def cmark(markdown):
    return run("cmark", ["--unsafe"], markdown)


def check_versions():
    for program, want in [("cmark-gfm", CMARK_GFM_VERSION), ("cmark", CMARK_VERSION)]:
        got = subprocess.run(
            [program, "--version"], capture_output=True, timeout=30, check=True
        ).stdout.decode("utf-8")
        if not got.startswith(want):
            sys.exit(f"{program} is {got.splitlines()[0]!r}; this script needs {want.strip()}")


def extension_of(test, source):
    if source == "spec":
        tags = [tag for tag in test["tags"] if tag != "disabled"]
        if tags:
            return tags[0]
        if "disabled" in test["tags"]:
            return SPEC_SECTIONS[test["section"]]
        return None
    return dict(EXTENSIONS_SECTIONS)[test["section"]]


def vendor(tests, source):
    out = []
    for test in tests:
        entry = {
            "example": test["example"],
            "section": test["section"],
            "extension": extension_of(test, source),
        }
        if "disabled" in test["tags"]:
            entry["disabled"] = True
        entry["start_line"] = test["start_line"]
        entry["end_line"] = test["end_line"]
        entry["markdown"] = test["markdown"]
        entry["html"] = test["html"]
        entry["needs"] = needs(test["markdown"])
        actual = gfm(test["markdown"], ALL)
        if actual != test["html"]:
            entry["cmark_gfm"] = actual
        out.append(entry)
    return out


def write(path, data):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
        f.write("\n")


def numbers(items):
    return " ".join(str(n) for n in items) or "none"


def report_upstream(name, tests, upstream_extensions):
    """How cmark-gfm does on a file, run as upstream's tests run it."""
    print(f"## {name}")
    failed = []
    for test in tests:
        if "disabled" in test["tags"]:
            continue
        expected = test["html"]
        if expected.strip() == "<IGNORE>":
            continue
        extensions = upstream_extensions(test)
        if gfm(test["markdown"], extensions) != expected:
            failed.append(test["example"])
    print(f"cmark-gfm run as upstream runs it fails: {numbers(failed)}")


def main():
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    spec_path, extensions_path, commonmark_path, out_dir = sys.argv[1:]
    check_versions()
    spec = get_tests(spec_path)
    extensions = get_tests(extensions_path)
    with open(commonmark_path, encoding="utf-8") as f:
        commonmark = json.load(f)

    vendored_spec = vendor(spec, "spec")
    vendored_extensions = vendor(extensions, "extensions")
    write(os.path.join(out_dir, "gfm-spec-0.29.json"), vendored_spec)
    write(os.path.join(out_dir, "gfm-extensions-0.29.json"), vendored_extensions)

    print("# Counts")
    for name, data in [("spec.txt", vendored_spec), ("extensions.txt", vendored_extensions)]:
        sections = {}
        for entry in data:
            key = (entry["extension"] or "core", entry.get("disabled", False))
            sections[key] = sections.get(key, 0) + 1
        print(name, len(data), sorted(sections.items()))

    print("\n# cmark-gfm against the spec text")
    # Upstream: spec.txt with --unsafe and each example's own tags;
    # extensions.txt with all six.
    report_upstream("spec.txt", spec, lambda t: [x for x in t["tags"] if x != "disabled"])
    report_upstream("extensions.txt", extensions, lambda t: ALL)
    for name, data in [("spec.txt", vendored_spec), ("extensions.txt", vendored_extensions)]:
        differs = [e["example"] for e in data if "cmark_gfm" in e]
        print(f"{name}: with all six extensions, differs from the spec text: {numbers(differs)}")

    print("\n# Core of GFM 0.29 against CommonMark 0.31.2")
    # Where cmark-gfm without extensions and cmark 0.31.2 disagree on an
    # example, the core changed between 0.29 and 0.31.2.
    for name, data in [("spec.txt", vendored_spec), ("extensions.txt", vendored_extensions)]:
        core_changed = []
        for entry in data:
            if gfm(entry["markdown"], []) != cmark(entry["markdown"]):
                core_changed.append(entry["example"])
        print(f"{name}: cmark-gfm (no extensions) != cmark 0.31.2: {numbers(core_changed)}")

    print("\n# CommonMark 0.31.2 examples read with the GFM extensions")
    changed = []
    core_only = []
    for entry in commonmark:
        none = gfm(entry["markdown"], [])
        everything = gfm(entry["markdown"], ALL)
        if none != entry["html"]:
            core_only.append(entry["example"])
        if everything != none:
            if none != entry["html"]:
                print(f"example {entry['example']}: the core and the extensions both change it")
            changed.append(
                {
                    "example": entry["example"],
                    "section": entry["section"],
                    "needs": needs(entry["markdown"]),
                    "cmark_gfm": everything,
                }
            )
    print(f"cmark-gfm (no extensions) != the 0.31.2 spec: {numbers(core_only)}")
    print(
        "the six extensions change: "
        + numbers(f"{c['example']}({' '.join(c['needs'])})" for c in changed)
    )
    write(os.path.join(out_dir, "gfm-on-commonmark-0.31.2.json"), changed)

    print("\n# The GFM core examples that are also 0.31.2 examples")
    by_markdown = {e["markdown"]: e for e in commonmark}
    mapped = 0
    unmatched = []
    for entry in vendored_spec:
        if entry["extension"] is not None:
            continue
        other = by_markdown.get(entry["markdown"])
        if other is None:
            unmatched.append(entry["example"])
            continue
        mapped += 1
        if other["html"] != entry["html"]:
            print(f"  GFM {entry['example']} = 0.31.2 {other['example']}: spec HTML differs")
    print(f"{mapped} core examples have the same markdown in 0.31.2; not found: {numbers(unmatched)}")


if __name__ == "__main__":
    main()
