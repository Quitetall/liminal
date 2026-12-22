# GitHub-style Markdown: the `gfm@0.29` dialect

Branch `agent/gfm`, based on `bfb30587`. This plan merges three designs (parser; graph and output; round trips and safety) into one. The global rules of `docs/design/compiler-plan.md` section 0 apply to every track.

## 1. What is fixed

- `gfm@0.29` is a separate dialect in `dialects/commonmark` (crate `liminal-commonmark`). It shares the CommonMark parser through a flavor switch. `commonmark@0.31.2` does not change: its 652 examples pass byte for byte, through the syntax tree and through the graph.
- GitHub-style means: the GFM 0.29 extensions (tables, task list items, strikethrough, extended autolinks, the tag filter), footnotes as cmark-gfm renders them, YAML front matter, and GitHub heading ids in `lim build`.
- The core is CommonMark 0.31.2. Where a GFM 0.29 core example differs from 0.31.2, 0.31.2 wins.
- `.md` and `.markdown` are read as `gfm@0.29` (Brian, 2026-12-11: "We use GFM default"). Strict CommonMark is chosen by name: `--dialect commonmark` on `lim compile` and `lim convert`, `lim build --markdown commonmark`.
- The reference is `cmark-gfm 0.29.0.gfm.14 --unsafe -e table -e strikethrough -e autolink -e tagfilter -e tasklist -e footnotes`. Cargo tests use vendored data; tools that run cmark-gfm live in `dialects/commonmark/tools/`.

## 2. Measured facts

From `tools/gfm-spec.py` (cmark-gfm 0.29.0.gfm.14 and cmark 0.31.2, both installed):

- `test/spec.txt` at tag `0.29.0.gfm.14` (commit `7fe8904e`) has 672 examples: 648 core, 22 tagged for an extension (table 8, strikethrough 2, autolink 11, tagfilter 1), and 2 disabled task-list examples. `test/extensions.txt` has 30: table 16, strikethrough 2, autolink 3, tagfilter 1, footnotes 3, interop 2, task lists 3. Both are CC BY-SA 4.0; vendored as `tests/data/gfm-spec-0.29.json` and `gfm-extensions-0.29.json`.
- Run as upstream runs them (spec.txt with each example's own tag, extensions.txt with all six), cmark-gfm passes every example.
- With all six extensions on, cmark-gfm differs from the spec text on 12 spec.txt examples and 1 extensions.txt example. We follow cmark-gfm on all of them, so the vendored files carry its HTML (`cmark_gfm`):
  - tag filter: core HTML-block examples 140, 141, 142, 145, 147;
  - extended autolinks: core autolink examples 610, 614, 616, 619, 620;
  - task lists: 279, 280, whose spec HTML is github.com's, not cmark-gfm's;
  - extensions.txt 20, whose expected HTML is `<IGNORE>`.
- Core changes between 0.29 and 0.31.2 (cmark-gfm without extensions against cmark 0.31.2): GFM examples 398, 426, 434, 435, 436, 473, 474, 475 and 477, all emphasis. They are 0.31.2 examples 389, 417, 425, 426, 427, 464, 465, 466 and 468, and 0.31.2's HTML is expected. On the 652 CommonMark examples cmark-gfm also differs at 28 (`&#87654321;`) and 354 (`*£*bravo`); 0.31.2 wins there too.
- The six extensions change 11 of the 652 CommonMark examples: tag filter 170, 171, 172, 173, 176, 178; autolinks 602, 606, 608, 611, 612. cmark-gfm's HTML for them is vendored as `gfm-on-commonmark-0.31.2.json`.
- 72 of the repository's `.md` files start with front matter.

## 3. Decisions

Where the designs disagreed, the choice and the reason:

1. **The switch** is `pub(crate) enum Flavor { CommonMark, Gfm }`, threaded through `blocks::parse` and an inline `Context { refmap, footnotes, flavor }`. One flavor, not seven option bools: the reference always runs all six extensions, and clippy pedantic refuses structs of bools. Every GFM branch starts with a `flavor` check; CommonMark paths stay as they are.
2. **Footnotes are collected into a trailing `footnotes` root.** After the inline phase the parser numbers every reference in document order (counting references inside definitions where they stand, as cmark-gfm's `process_footnotes` does), moves the referenced definitions, in number order, into one `Kind::Footnotes` node appended as the last root, and drops unreferenced and duplicate definitions (as link reference definitions are dropped). The HTML backend has no end-of-document hook and no state across parts, so this is what lets a page render in parts. The cost: in a gfm tree with footnotes, the last root and its children are not in source order; the gfm span test exempts that root (its span is the hull of its children).
3. **Numbers are attributes set at parse time**: a reference carries `label` (the definition's label as written), `number` and `occurrence`; a definition carries `label`, `number` and `references`. Rendering needs no global pass.
4. **Tasks** are `Kind::TaskItem { checked }` in the tree, so `Kind::Item` and every CommonMark match on it stay untouched. In the graph a task is a prose `item` with `task = "checked" | "unchecked"`. A string, not a bool, because loss reporting treats `false` as absent, so an unchecked box would vanish silently; a string also leaves room for Org's `[-]`.
5. **The tag filter is a graph attribute.** `html-block` and `html-inline` get `tagfilter = true` only where filtering changes the literal. A gfm-only pass over the Human IR sets it after lowering (the `SyntaxNode` contract gives `form()` no context, and changing `Kind::HtmlBlock` would touch every CommonMark match). `to_html_gfm` filters raw HTML in the tree renderer. `liminal_prose::{tagfilter_block, tagfilter_inline}` are the one filter.
6. **Tables**: `Kind::Table { alignments }`, `Kind::TableRow { header }`, `Kind::TableCell`. Alignment lives on the table only. Rows keep the cells written; cells past the header's count are dropped and missing cells are not materialized: the renderer pads to the column count. The parser still counts padded cells to stop a table where cmark-gfm does (`0x80000`).
7. **Front matter**: `Kind::FrontMatter(text)` as the document's first child, prose `front-matter` with `format = "yaml"` and the text between the fences (each line with its `\n`) as its literal. It is content (so emitters that cannot write it report it), renders nothing, and its `title:` is the `lim build` page title. Rule: the first line is `---` plus optional spaces or tabs; the second line starts a YAML mapping (`key:` then a space, a tab or the line's end, the key not starting with a space, tab, `#` or `-`); a later line `---` or `...` (plus spaces or tabs) closes it; otherwise there is no front matter. The mapping rule keeps CommonMark example 96 (`---\nFoo\n---\nBar\n---`) a heading; the two designs' looser rule (any non-blank second line) broke it. All 72 front matter blocks in this repository start with `schema:` or `id:`.
8. **Strikethrough** lowers to the existing `strike` kind. `~` flanking uses 0.31.2's classes (P and S); `~£~a` is a listed deviation from cmark-gfm.
9. **Autolink hosts** use cmark-gfm's punctuation class (P only, Unicode 16). `liminal_dialect::unicode` holds the P, S, Cf and Pc tables, generated once; CommonMark's flanking class is P ∪ S as before.
10. **Heading ids** only in `lim build` pages, for headings of every dialect: github-slugger's rule and duplicate handling (`a`, `a-1`, `a-1-1` stay unique), except that U+200C and U+200D are kept, as GitHub keeps them; no `id` for the first heading whose slug is empty, though it counts, so the next gets `-1`. A heading never takes a footnote's `fn-`/`fnref-` id. `lim compile --to html` stays without ids.
11. **Emitters**: the gfm emitter does not write by parts. It writes footnote definitions at the end (where the graph has them) and front matter first. The CommonMark emitter carries tables, tasks and footnotes as raw HTML with a loss note, following the existing `strike` precedent. Org and plain text report the new kinds through coverage and skip front matter.
12. **cmark-gfm quirks we match**: `[x]` anywhere on a task line checks it; a 100-tilde cap; a footnote definition ends at a whitespace-only line with less than 4 columns of indent; no reference definitions in a paragraph that becomes a table header's prefix, and `\|` loses its backslash there, even in code. Quirks we do not match: cmark-gfm is quadratic on nested `[^` (we must stay linear), and its Unicode tables are older.

Smaller choices: before a line break, GFM trims spaces and tabs from text as the source has it, as cmark-gfm does, while CommonMark still trims only spaces, so that its behaviour does not change; an HTML block of kinds 1 to 5 that ends with a blank line, at its container's end, keeps its last line ending in GFM's literal, so that it renders every blank line as cmark-gfm does, while CommonMark drops it, as before, and renders one line ending less; where such a CommonMark block ends a list item before another item, its blank line makes the list loose, so the gfm emitter reports that GFM renders one more line ending there; footnote labels match like link labels (case-folded, whitespace collapsed); footnote definition nesting counts toward the shared 128-level cap; emails inside image alt text become links in the tree (the HTML is the same); `--markdown` takes only `commonmark|gfm`; `lim dialects` shows `-` for a dialect without extensions.

## 4. The graph (`prose@1` additions)

| kind | attributes | children |
|---|---|---|
| `table` | `align` StringList, required: one of `none left center right` per column | `table-row` |
| `table-row` | `header` Bool, required | `table-cell` |
| `table-cell` | | inlines |
| `footnote-reference` | `label` String, `number` Integer, `occurrence` Integer, all required | |
| `footnote-definition` | `label` String, `number` Integer, `references` Integer, all required | blocks |
| `footnotes` | | `footnote-definition` |
| `front-matter` | `format` String, required; literal | |

New optional attributes: `item.task` (String) and `html-block.tagfilter`, `html-inline.tagfilter` (Bool). Extended autolinks are plain `link` nodes. Every new kind has role content.

## 5. HTML shapes (cmark-gfm's, byte for byte)

- **Table**: `<table>`, `<thead>` around the header row, `<tbody>` around body rows (omitted when there are none), one cell per column, `<th>`/`<td>` with ` align="left|center|right"` unless `none`; each tag on its own line (`cr`).
- **Task item**: `<li><input type="checkbox" disabled="" /> ` or `<li><input type="checkbox" checked="" disabled="" /> `, then the children as for an item. In a loose item the paragraph's `cr` gives `/> \n<p>`.
- **Strike**: `<del>…</del>`.
- **Footnotes** (track `render`): a reference is `<sup class="footnote-ref"><a href="#fn-L" id="fnref-L[-k]" data-footnote-ref>N</a></sup>`; the section is `<section class="footnotes" data-footnotes>\n<ol>\n` … `</ol>\n</section>\n`; each definition `<li id="fn-L">\n` … `</li>\n` with back-references appended to its last paragraph, or on their own line when the last block is not a paragraph. `L` is the label through `encode_uri` and `escape_href`.
- **Tag filter**: a `<` that starts `title textarea style xmp iframe noembed noframes script plaintext` (any case, optional `/`) followed by whitespace, `>` or `/>` becomes `&lt;`. In an HTML block every such `<` is filtered, comments included; in inline HTML only the leading `<` (cmark-gfm checks an inline node as one tag), so inline `<!-- <script> -->` stays live. The round-trip design assumed comments are always filtered; track `emit`'s law L8 must use the same two rules.
- **Front matter**: nothing.

## 6. Tracks

The foundation (`F`, this PR's first commits) lands first. Then four tracks work in parallel, each in its own worktree made with `sh /mnt/4tb/tmp/liminal-gfm/mkwt.sh gfm-<track> agent/gfm`, each with its own PR into `agent/gfm` (or into `main` once F is merged).

### F: foundation (done in this PR)

- `Flavor`, the inline `Context`, `parse_gfm`, `to_html_gfm`, `lower_gfm`, and the `Gfm` dialect (id `gfm@0.29`, no extensions, schema `prose@1`, emitter `GFM_EMITTER`), registered after CommonMark in `crates/liminal-cli/src/compile.rs`. `lim dialects` shows `-` for a dialect without extensions.
- The new `Kind` variants with doc comments, their names, outline, lowering and tree rendering; the `prose@1` kinds and attributes; `PROSE_HTML` arms. Tables, task items, strikethrough, front matter and the tag filter render completely; the footnote kinds render their children until track `render` replaces them.
- Complete: the tag filter (`liminal_prose::{tagfilter_block, tagfilter_inline, mark_tagfilter}`, applied by gfm lowering and `to_html_gfm`), so its examples pass now; front matter (`src/front_matter.rs`, read by `blocks::parse` for gfm).
- `liminal_dialect::unicode` (P, S, Cf and Pc tables, Unicode 16.0.0, generated by `crates/liminal-dialect/tools/unicode-tables.py`) replaces `dialects/commonmark/src/punct.rs`; `liminal_dialect::html::encode_uri` replaces `scan::normalize_uri`. No behaviour change.
- Stubs with final signatures: `src/footnote.rs` (`FootnoteMap`, filled by the block phase and passed to the inline phase in `Context`; `collect`, called after the inline phase). `Context.footnotes` and `Context.flavor` carry `#[expect(dead_code)]`, which fails the build once track `inlines` reads them, so it must delete them.
- The gfm emitter writes as the CommonMark emitter does, under its own coverage, so every new kind and attribute is reported lost until track `emit` teaches it. The CommonMark, Org and plain-text emitters leave `front-matter` out.
- `tests/gfm_spec.rs` (section 7), classified in `verification/assurance/catalog.json`. Every new test file a track adds must be classified there too, or CI's assurance check fails.

### A `blocks`: tables, task items, footnote definitions

- Owns `dialects/commonmark/src/blocks.rs`, new `src/table.rs` (`split_row`, `unescape_pipes`, which track `emit` also uses), `src/footnote.rs`, and new test files `tests/gfm_blocks.rs`, `tests/gfm_hostile_blocks.rs`.
- Tables (header = the paragraph's last line, `table_visited`, rows, the 65535-column and `0x80000` cell caps, `raw_pipes`), task items (placement after list item start, `[x]` anywhere), footnote definitions (start after thematic break, continuation rule, `FootnoteMap` filled at finalize, with `footnote_key` the shared label normalization), and `footnote::collect` (numbering, the trailing `footnotes` root, dropping unreferenced and duplicate definitions). References inside definitions count where they stand.
- Must pass: `gfm_spec.rs` tests `tables`, `task_lists`; its own quirk tests; hostile inputs of the parser design (§6) for its features, at 1 MiB stack with the linear-time check of `tests/hostile.rs`.

### B `inlines`: strikethrough, autolinks, footnote references

- Owns `src/inlines.rs`, `src/scan.rs`, new `src/autolink.rs`, and test files `tests/gfm_inlines.rs`, `tests/gfm_hostile_inlines.rs`.
- `~`/`~~` with the 100 cap and exact-length matching; www, URL and email autolinks (`check_domain` with the underscore rule and P-only host class, `autolink_delim` trimming, the scheme unput, the email pass over merged text with snapped spans, no autolinks inside link text or after an open `[`); footnote references in `parse_close_bracket` (the `bracket_after` guard keeps lookups linear; unknown references stay raw text).
- Must pass: `strikethrough`, `autolinks` (including core 610–620 and CommonMark 602–612), and with A merged, `interop`. References are tested against a hand-filled `FootnoteMap` until A merges.

### C `render`: footnote HTML, heading ids, titles, CLI

- Owns `dialects/commonmark/src/html.rs`, `crates/liminal-prose/src/html.rs`, new `crates/liminal-prose/src/footnotes.rs`, `crates/liminal-dialect/src/html.rs`, `crates/liminal-dialect/src/unicode.rs`, `crates/liminal-cli/src/{build.rs,main.rs,lib.rs}`, `README.md` and `dialects/org/README.md`.
- Footnote rendering in both renderers (with `pieces` writers for `table` and `footnotes` so long ones render in parts), `Page::with_heading_ids` and `slug`, `render_into`, `front_matter_title`, `lim build --markdown commonmark|gfm`. Front matter is already parsed, so titles need no other track.
- Must pass: `footnotes` (needs A and B), the build tests of the graph design §10, `tests/parts.rs` with gfm sources. Existing build tests that change (`<h1 id="hello">`, `#top-section` now resolving) are rewritten here.

### D `emit`: emitters and laws

- Owns `dialects/commonmark/src/emit.rs`, `dialects/org/src/emit.rs`, `dialects/plaintext/src/emit.rs`, `crates/liminal-dialect/src/emit.rs` (for `Emission::render_html`), and test files `tests/gfm_roundtrip.rs`, `tests/gfm_convert.rs`, `tests/gfm_safety.rs`, `dialects/org/tests/gfm.rs`, `dialects/plaintext/tests/gfm.rs`.
- The gfm emitter (tables, tasks, `~~`, footnotes, front matter, the email and tag-filter notes, a read-back check parsed as gfm), the CommonMark fallbacks (raw HTML with notes; never a live disallowed tag), Org and plain-text handling.
- Must pass: laws L6 (gfm round trip over every vendored example and proptests), L7 (CommonMark ↔ gfm, pinned lossless counts), L8 (no live disallowed tag through any emitter), as in the round-trip design §5.

### Order and shared edits

- Merge order: F, then A and B (either order), then C, then D. Run `tools/gfm-diff.sh` (C or D adds it: cmark-gfm against `lim compile --dialect gfm` with front matter stripped, plus the round-trip and CommonMark columns) over `docs/`, `examples/`, `README.md` and `dialects/`, pin the counts, then update the docs.
- `tests/gfm_spec.rs` is shared: each track only deletes the `#[ignore]` lines of its own tests. `CORE_NEEDS` and `CORE_0_31_2` change only with the vendored data.
- A change to a `Kind` shape, `lower.rs` or `prose@1` goes in a small PR into `agent/gfm`, merged into every open track.
- `liminal-cli` gains a dependency on `liminal-prose` in track C, for `front_matter_title`.

## 7. Test harness (`dialects/commonmark/tests/gfm_spec.rs`)

Every vendored example runs through `to_html_gfm(&parse_gfm(md))` and through the graph (`pipeline::html` with `Gfm`, no unrendered kinds, `schema::check` clean). The expected HTML is `cmark_gfm` when present, else `html`, except for the nine `CORE_0_31_2` examples, whose expected HTML is 0.31.2's.

| test | examples | runs |
|---|---|---|
| `core_examples` | the 648 core examples, less the 10 in `CORE_NEEDS` | now |
| `commonmark_examples_read_as_gfm` | the 652 CommonMark examples, less the 11 the extensions change | now |
| `tag_filter` | spec 652, extensions 22, core 140 141 142 145 147, CommonMark 170 171 172 173 176 178 | now |
| `tables` | spec 198–205, extensions 1–16 | `track blocks` |
| `task_lists` | spec 279 280 (disabled upstream), extensions 28–30 | `track blocks` |
| `strikethrough` | spec 491 492, extensions 17 18 | `track inlines` |
| `autolinks` | spec 621–631, extensions 19–21, core 610 614 616 619 620, CommonMark 602 606 608 611 612 | `track inlines` |
| `interop` | extensions 26 27 | `track inlines` (and blocks) |
| `footnotes` | extensions 23–25 | `track render` |
| `sections_match_the_data` | the section lists above against the vendored files | now |
| `every_span_is_inside_its_parent_and_in_order`, `truncated_and_spliced_examples_parse_lower_and_render` | every example of all three files, cut and spliced (four splices per third character; the graph must render what the tree renders) | now |

`core_examples` asserts that the examples where gfm and cmark-gfm differ are exactly `CORE_0_31_2`, and that each renders 0.31.2's HTML instead, so the list cannot grow silently. The section lists are asserted against the vendored data, so a regenerated file that moves an example fails loudly.

## 8. Integration

The four tracks are merged into `agent/gfm` in the order above. Every test in `gfm_spec.rs` runs and passes, as do the tracks' own tests; `spec.rs` and `graph.rs` still pass the 652 CommonMark examples.

- One footnote key: `footnote::footnote_key` (vertical tab and form feed are whitespace; a label over 1000 bytes has no key). The inline phase and the gfm emitter use it, so a reference, its definition and the emitter's check fold a label the same way.
- Pinned counts: CommonMark to GFM, 644 of 652 examples convert with no loss; GFM to CommonMark, 660 of 702 (`tests/gfm_convert.rs`). GFM to Org converts 482 of 702 with no loss (printed, not pinned).
- `dialects/commonmark/tools/gfm-diff.sh` over `docs/`, `examples/`, `README.md` and `dialects/` (198 files, 72 with front matter): gfm 196 same, 2 different; round trip 198 same; CommonMark 196 same, 2 different. The two are `examples/mixed/chess-note.md` and `examples/site/notes/opening.md`, whose `pgn` and `fen` code blocks `lim` renders as chess boards in both dialects (a lim feature, not a parsing difference).
- Over the 10,766 `.md` files of a local cargo registry: gfm 10,762 same, 4 different; round trip all same; CommonMark 10,765 same, 1 different. In three of the four, a raw HTML line (`<br>`) continues a paragraph lazily, in a list item or a footnote definition; 0.31.2 allows that and 0.29 does not, so 0.31.2 wins. The fourth, and the CommonMark difference, are `cmark`'s unclosed code span bug: in ``` `a `b`` / `c` / `d` ``` it leaves `` `d` `` as text, where the specification makes it code.
