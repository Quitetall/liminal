#!/usr/bin/env python3
"""Compare lim's reading of the Markdown superset (`gfmx@1`) with pandoc's.

pandoc 3.11 is the reference, read as

    commonmark_x-smart-emoji-fancy_lists-subscript-superscript
      -implicit_header_references-gfm_auto_identifiers-raw_attribute
      -yaml_metadata_block+autolink_bare_uris

(READER below). Both sides are turned into the normal form of section 6
of docs/design/superset-plan.md: pandoc's JSON AST by this script, lim's
graph by tests/support/gfmx_norm.rs, which the `gfmx_norm` example of
liminal-commonmark prints. Usage:

    gfmx-reference.py vendor CMX_TEST_DIR OUT_DIR
        Read the examples of commonmark-extensions 0.2.8's test files
        (attributes, fenced_divs, bracketed_spans, definition_lists, math,
        alerts) from CMX_TEST_DIR and this repository's cases
        (tests/data/gfmx-cases.md), read each with pandoc, and write
        OUT_DIR/gfmx-cmx-0.2.8.json and OUT_DIR/gfmx-cases.json.

    gfmx-reference.py compare NORM [-a] [-k DIR] PATH...
        For every *.md and *.markdown file under PATH: pandoc's normal
        form of the file without its front matter against lim's of the
        whole file. NORM is the gfmx_norm binary (built by
        `cargo build -p liminal-commonmark --example gfmx_norm`). Prints a
        row per file that differs (every file with -a), then the counts;
        -k keeps both normal forms of each differing file under DIR.

    gfmx-reference.py compare-data NORM DIALECT DATA_JSON...
        The same for every example (`markdown`) of vendored JSON files,
        such as tests/data/gfm-spec-0.29.json, with lim reading them as
        DIALECT (gfmx or gfm) and pandoc reading them without front
        matter. Records without `markdown` are skipped. A case whose
        `deviation` form lim gives is printed as `dev`, not `diff`.
        Prints the examples that differ and the counts.

    gfmx-reference.py normal FILE
        Print pandoc's normal form of FILE.

The commonmark-extensions tests come from the Hackage tarball
commonmark-extensions-0.2.8.tar.gz (sha256
df949d0942dbc133724c38e4035ef77e29a4db679313ce08773e46a534a7d940), the
version pandoc 3.11 links; its later test files differ. They are
BSD-3-Clause; see THIRD_PARTY_NOTICES.md. Examples are read as upstream's
test harness reads them: `→` is a tab.

A case in gfmx-cases.md is an example in the same format, under a `##`
heading that names its section. After the `.` line there may be a line
`deviation: REASON` and then the normal form lim must give instead of
pandoc's, as JSON, hand-checked. Each case's record holds pandoc's normal
form (`pandoc`), and the deviation and lim's (`deviation`, `lim`) if
given.

The script refuses any pandoc other than 3.11. Run it with `python3 -I`
from outside the directory that holds downloaded files.
"""

import json
import os
import re
import subprocess
import sys
import tempfile

READER = (
    "commonmark_x-smart-emoji-fancy_lists-subscript-superscript"
    "-implicit_header_references-gfm_auto_identifiers-raw_attribute"
    "-yaml_metadata_block+autolink_bare_uris"
)
PANDOC_VERSION = "pandoc 3.11"
UPSTREAM = [
    "attributes.md",
    "fenced_divs.md",
    "bracketed_spans.md",
    "definition_lists.md",
    "math.md",
    "alerts.md",
]
ALERTS = ["note", "tip", "important", "warning", "caution"]
FENCE = "`" * 32
HERE = os.path.dirname(os.path.abspath(__file__))
CASES = os.path.join(HERE, "..", "tests", "data", "gfmx-cases.md")

# Read a JSON array of Markdown texts on stdin; write a JSON array of
# pandoc JSON documents (as strings), "" where reading failed.
BATCH_LUA = r"""
local reader = arg[1]
local inputs = pandoc.json.decode(io.read('a'), false)
local out = {}
for i, md in ipairs(inputs) do
  local ok, doc = pcall(pandoc.read, md, reader)
  if ok then out[i] = pandoc.write(doc, 'json') else out[i] = '' end
end
io.write(pandoc.json.encode(out))
"""


def check_pandoc():
    try:
        first = subprocess.run(
            ["pandoc", "--version"], capture_output=True, text=True, timeout=60
        ).stdout.splitlines()[0]
    except (OSError, IndexError, subprocess.TimeoutExpired):
        first = ""
    if first.strip() != PANDOC_VERSION:
        sys.exit(f"{PANDOC_VERSION} is not on PATH (found {first!r})")


def pandoc_asts(texts):
    """pandoc's JSON AST of each text, or None where pandoc failed."""
    if not texts:
        return []
    with tempfile.TemporaryDirectory() as tmp:
        script = os.path.join(tmp, "batch.lua")
        with open(script, "w", encoding="utf-8") as f:
            f.write(BATCH_LUA)
        result = subprocess.run(
            ["pandoc", "lua", script, READER],
            input=json.dumps(texts),
            capture_output=True,
            text=True,
            timeout=3600,
        )
    if result.returncode != 0:
        sys.exit(f"pandoc failed: {result.stderr.strip()}")
    return [json.loads(doc) if doc else None for doc in json.loads(result.stdout)]


# --- The normal form of pandoc's AST (docs/design/superset-plan.md 6) ---


def encode_uri(s):
    """liminal_dialect::html::encode_uri: lim stores destinations so."""
    keep = set(b";/?:@&=+$,-_.!~*'()#%")
    out = []
    for c in s.encode("utf-8"):
        if (c < 128 and chr(c).isalnum()) or c in keep:
            out.append(chr(c))
        else:
            out.append("%{:02X}".format(c))
    return "".join(out)


def attributes(attr, drop=()):
    ident, classes, pairs = attr
    out = {}
    if ident:
        out["id"] = ident
    classes = sorted(set(c for c in classes if c not in drop))
    if classes:
        out["classes"] = classes
    pairs = sorted([k, v] for k, v in pairs if k != "wrapper")
    if pairs:
        out["kv"] = pairs
    return out


def push_text(out, text):
    text = re.sub(r"[ \t]+", " ", text)
    if not text:
        return
    if out and out[-1][0] == "text":
        if out[-1][1].endswith(" ") and text.startswith(" "):
            text = text[1:]
        out[-1][1] += text
    else:
        out.append(["text", text])


def inlines(items):
    out = []
    for item in items:
        inline(item, out)
    return out


def inline(item, out):
    t, c = item["t"], item.get("c")
    if t == "Str":
        push_text(out, c)
    elif t == "Space":
        push_text(out, " ")
    elif t == "SoftBreak":
        out.append(["soft-break"])
    elif t == "LineBreak":
        out.append(["hard-break"])
    elif t in ("Emph", "Strong", "Strikeout"):
        name = {"Emph": "emph", "Strong": "strong", "Strikeout": "strike"}[t]
        out.append([name] + inlines(c))
    elif t == "Underline":
        out.append(["span", {"classes": ["underline"]}] + inlines(c))
    elif t == "Code":
        out.append(["code", attributes(c[0]), c[1]])
    elif t == "Math":
        kind = "display" if c[0]["t"] == "DisplayMath" else "inline"
        out.append(["math", kind, c[1]])
    elif t == "RawInline":
        out.append(["html", c[1]] if c[0] == "html" else [["raw-inline", c[0]], c[1]])
    elif t in ("Link", "Image"):
        name = t.lower()
        url, title = c[2]
        out.append([name, attributes(c[0]), encode_uri(url), title] + inlines(c[1]))
    elif t == "Span":
        out.append(["span", attributes(c[0])] + inlines(c[1]))
    elif t == "Note":
        out.append(["note"] + blocks(c))
    else:
        out.append([["unknown-inline", t]])


def blocks(items):
    return [block(item) for item in items]


def tightness(holders):
    """`tight` if a holder's paragraph is Plain, `loose` if Para, `-` if
    no holder has a paragraph as a direct child."""
    kinds = {b["t"] for holder in holders for b in holder}
    if "Para" in kinds:
        return "loose"
    if "Plain" in kinds:
        return "tight"
    return "-"


def task_item(item):
    """An item's normal form, with GFM's task box taken off its text."""
    task = None
    if item and item[0]["t"] in ("Plain", "Para"):
        first = item[0]["c"]
        boxes = {"\u2610": "unchecked", "\u2612": "checked"}
        if (
            len(first) >= 2
            and first[0]["t"] == "Str"
            and first[0]["c"] in boxes
            and first[1]["t"] == "Space"
        ):
            task = boxes[first[0]["c"]]
            item = [{"t": item[0]["t"], "c": first[2:]}] + item[1:]
    return ["item", task] + blocks(item)


def cell(cell_blocks):
    out = []
    for b in cell_blocks:
        if b["t"] in ("Plain", "Para"):
            out.extend(inlines(b["c"]))
        else:
            out.append(block(b))
    return out


def block(item):
    t, c = item["t"], item.get("c")
    if t in ("Plain", "Para"):
        return ["para"] + inlines(c)
    if t == "Header":
        return ["heading", c[0], attributes(c[1])] + inlines(c[2])
    if t == "CodeBlock":
        return ["code-block", attributes(c[0]), c[1]]
    if t == "RawBlock":
        if c[0] == "html":
            return ["html", c[1].rstrip("\n")]
        return [["raw-block", c[0]], c[1]]
    if t == "BlockQuote":
        return ["quote"] + blocks(c)
    if t == "HorizontalRule":
        return ["hr"]
    if t == "BulletList":
        return ["list", "bullet", tightness(c)] + [task_item(i) for i in c]
    if t == "OrderedList":
        (start, _style, delim), items = c
        delim = ")" if delim["t"] == "OneParen" else "."
        return ["list", ["ordered", start, delim], tightness(items)] + [
            task_item(i) for i in items
        ]
    if t == "Table":
        attr, _caption, colspecs, head, bodies, _foot = c
        align = {
            "AlignDefault": "none",
            "AlignLeft": "left",
            "AlignCenter": "center",
            "AlignRight": "right",
        }
        aligns = [align[spec[0]["t"]] for spec in colspecs]
        rows = list(head[1])
        for body in bodies:
            rows.extend(body[2])
            rows.extend(body[3])
        out = ["table", attributes(attr), aligns]
        for row in rows:
            cells = [cell(x[4]) for x in row[1]]
            cells = (cells + [[] for _ in aligns])[: len(aligns)]
            out.append(cells)
        return out
    if t == "Div":
        attr, children = c
        kinds = [k for k in attr[1] if k in ALERTS]
        if (
            kinds
            and children
            and children[0]["t"] == "Div"
            and children[0]["c"][0][1] == ["title"]
        ):
            kind = kinds[-1]
            return ["alert", kind, attributes(attr, drop=(kind,))] + blocks(children[1:])
        return ["div", attributes(attr)] + blocks(children)
    if t == "DefinitionList":
        out = ["deflist"]
        for term, definitions in c:
            entry = ["item", tightness(definitions), ["term"] + inlines(term)]
            entry.extend(["def"] + blocks(d) for d in definitions)
            out.append(entry)
        return out
    return [["unknown-block", t]]


def normal_form(ast):
    if ast is None:
        return ["error", "pandoc could not read it"]
    return blocks(ast["blocks"])


# --- Front matter, stripped by lim's rule (src/front_matter.rs) ---


def strip_front_matter(text):
    """The text without its front matter, by the rule of gfm@0.29: a
    first line `---`, a second line that starts a YAML mapping, and a later
    `---` or `...` line."""
    lines = text.splitlines(keepends=True)

    def fence(line, f):
        line = line.rstrip("\r\n")
        return line.startswith(f) and line[len(f) :].strip(" \t") == ""

    def mapping(line):
        line = line.rstrip("\r\n")
        if not line or line[0] in " \t#-":
            return False
        return any(
            ch == ":" and i > 0 and line[i + 1 : i + 2] in ("", " ", "\t")
            for i, ch in enumerate(line)
        )

    if len(lines) < 2 or not fence(lines[0].lstrip("﻿"), "---"):
        return text
    if not mapping(lines[1]):
        return text
    for at in range(2, len(lines)):
        if fence(lines[at], "---") or fence(lines[at], "..."):
            return "".join(lines[at + 1 :])
    return text


# --- Reading spec-format examples ---


def examples(path):
    """(number, start_line, markdown, after) for each example of a file in
    the CommonMark spec format, with `section`, the last `##` heading."""
    out = []
    section = None
    lines = open(path, encoding="utf-8").read().split("\n")
    at = 0
    while at < len(lines):
        line = lines[at]
        if line.startswith("## "):
            section = line[3:].strip()
        if line.strip() == FENCE + " example":
            start = at + 1
            markdown, after = [], []
            part = markdown
            at += 1
            while at < len(lines) and lines[at].strip() != FENCE:
                if lines[at] == "." and part is markdown:
                    part = after
                else:
                    part.append(lines[at])
                at += 1
            text = "".join(m + "\n" for m in markdown).replace("→", "\t")
            out.append(
                {
                    "number": len(out) + 1,
                    "start_line": start,
                    "section": section,
                    "markdown": text,
                    "after": "\n".join(after).strip(),
                }
            )
        at += 1
    return out


def vendor(cmx_dir, out_dir):
    check_pandoc()
    upstream = []
    for name in UPSTREAM:
        for example in examples(os.path.join(cmx_dir, name)):
            upstream.append(
                {
                    "file": name,
                    "example": example["number"],
                    "start_line": example["start_line"],
                    "markdown": example["markdown"],
                }
            )
    cases = []
    for example in examples(CASES):
        record = {
            "section": example["section"],
            "example": example["number"],
            "start_line": example["start_line"],
            "markdown": example["markdown"],
        }
        after = example["after"]
        if after:
            first, _, rest = after.partition("\n")
            if not first.startswith("deviation: "):
                sys.exit(f"gfmx-cases.md:{example['start_line']}: expected `deviation: REASON`")
            record["deviation"] = first[len("deviation: ") :].strip()
            record["lim"] = json.loads(rest)
        cases.append(record)
    asts = pandoc_asts(
        [strip_front_matter(r["markdown"]) for r in upstream]
        + [strip_front_matter(r["markdown"]) for r in cases]
    )
    for record, ast in zip(upstream + cases, asts):
        record["pandoc"] = normal_form(ast)
    for name, records in (("gfmx-cmx-0.2.8.json", upstream), ("gfmx-cases.json", cases)):
        with open(os.path.join(out_dir, name), "w", encoding="utf-8") as f:
            json.dump(records, f, ensure_ascii=False, indent=1)
            f.write("\n")
    counts = {}
    for record in upstream:
        counts[record["file"]] = counts.get(record["file"], 0) + 1
    print("upstream:", ", ".join(f"{k} {v}" for k, v in counts.items()), f"(all {len(upstream)})")
    sections = {}
    for record in cases:
        sections[record["section"]] = sections.get(record["section"], 0) + 1
    deviations = sum(1 for r in cases if "deviation" in r)
    print("cases:", ", ".join(f"{k} {v}" for k, v in sections.items()),
          f"(all {len(cases)}, {deviations} deviations)")


# --- Comparing ---


def lim_forms(norm, dialect, texts):
    result = subprocess.run(
        [norm, dialect],
        input=json.dumps(texts),
        capture_output=True,
        text=True,
        timeout=3600,
    )
    if result.returncode != 0:
        sys.exit(f"{norm} failed: {result.stderr.strip()}")
    return json.loads(result.stdout)


def files_under(paths):
    out = []
    for path in paths:
        if os.path.isfile(path):
            out.append(path)
            continue
        for root, dirs, names in os.walk(path):
            dirs.sort()
            for name in sorted(names):
                if name.endswith((".md", ".markdown")):
                    out.append(os.path.join(root, name))
    return sorted(out)


def compare(norm, args):
    check_pandoc()
    show_all, keep = False, None
    while args and args[0].startswith("-"):
        flag = args.pop(0)
        if flag == "-a":
            show_all = True
        elif flag == "-k" and args:
            keep = args.pop(0)
        else:
            sys.exit("usage: gfmx-reference.py compare NORM [-a] [-k DIR] PATH...")
    names, texts = [], []
    for name in files_under(args):
        try:
            texts.append(open(name, encoding="utf-8").read())
            names.append(name)
        except UnicodeDecodeError:
            print(f"skip   {name} (not UTF-8)")
    pandoc = [normal_form(a) for a in pandoc_asts([strip_front_matter(t) for t in texts])]
    lim = lim_forms(norm, "gfmx", texts)
    same = 0
    for name, p, l in zip(names, pandoc, lim):
        if p == l:
            same += 1
            if show_all:
                print(f"same   {name}")
            continue
        print(f"diff   {name}")
        if keep:
            target = os.path.join(keep, name.replace(os.sep, "_"))
            os.makedirs(target, exist_ok=True)
            for side, form in (("pandoc.json", p), ("lim.json", l)):
                with open(os.path.join(target, side), "w", encoding="utf-8") as f:
                    json.dump(form, f, ensure_ascii=False, indent=1)
    print(f"files={len(names)} same={same} diff={len(names) - same}")


def compare_data(norm, dialect, paths):
    check_pandoc()
    labels, texts, pinned = [], [], []
    for path in paths:
        for record in json.load(open(path, encoding="utf-8")):
            if "markdown" not in record:
                continue
            number = record.get("example")
            labels.append(f"{os.path.basename(path)} {number}")
            texts.append(record["markdown"])
            pinned.append(record.get("lim") if "deviation" in record else None)
    pandoc = [normal_form(a) for a in pandoc_asts([strip_front_matter(t) for t in texts])]
    lim = lim_forms(norm, dialect, texts)
    differ = deviate = 0
    for label, p, l, pin in zip(labels, pandoc, lim, pinned):
        if p == l:
            continue
        if pin is not None and pin == l:
            deviate += 1
            print(f"dev    {label}")
        else:
            differ += 1
            print(f"diff   {label}")
    same = len(texts) - differ - deviate
    print(f"examples={len(texts)} same={same} deviation={deviate} diff={differ}")


def main(argv):
    if len(argv) == 3 and argv[0] == "vendor":
        vendor(argv[1], argv[2])
    elif len(argv) >= 3 and argv[0] == "compare":
        compare(argv[1], argv[2:])
    elif len(argv) >= 4 and argv[0] == "compare-data":
        compare_data(argv[1], argv[2], argv[3:])
    elif len(argv) == 2 and argv[0] == "normal":
        check_pandoc()
        text = strip_front_matter(open(argv[1], encoding="utf-8").read())
        print(json.dumps(normal_form(pandoc_asts([text])[0]), ensure_ascii=False, indent=1))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
