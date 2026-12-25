# The Markdown superset: the `gfmx@1` dialect

Branch `agent/superset`, stacked on `agent/gfm` (PR #16). This plan merges three designs (syntax and parser; graph, semantics and output; proof, naming and work split) into one. The global rules of `docs/design/compiler-plan.md` section 0 and the method of `docs/design/gfm-plan.md` apply. Measurements are from 2026-12-11 with pandoc 3.11, cmark-gfm 0.29.0.gfm.14 and `lim` at `7c5101a7`.

## 0. For Brian to confirm

The foundation is built on each recommendation. Changing one later is a small PR.

1. **Name.** `gfmx@1` ("GFM extended", after pandoc's `commonmark_x`). It claims no file extension: `.md` stays `gfm@0.29`, and the superset is chosen with `--dialect gfmx` or `lim build --markdown gfmx`. Not `markdown@1`, which would change what `--dialect markdown` reads today.
2. **Superscript stays out of v1.** In 10,909 registry `.md` files, `^…^` changed 16 files, all by accident (`x^128 + x^127`, `2^32 - 2^17`), and none on purpose. If wanted later, use pandoc Markdown's no-space rule.
3. **`::: task due=2026-12-20` is not a div**, as in pandoc, which takes one bare word or one `{…}` after the colons. Write `::: {.task due=2026-12-20}`; the emitter writes the braces.
4. **A class never changes a node's kind.** `## Choice {.decision status=accepted}` is a `heading` with `class = ["decision"]` and `attr.status = "accepted"`. Consumers find typed things by kind plus class. Declared class vocabularies (section 5.4) come later.
5. **`#id` is the node's durable identity** (cir's explicit id) and its HTML id, guarded so that it cannot take a shared node's id or an effect's subject (section 5.3).
6. **Key-value pairs go under `attr.`** (`attr.status`), so `{level=3}` can never change a heading's level. In HTML they are written as `data-KEY`, except `lang dir title width height role aria-* data-*`, which keep their names. Unlike pandoc, `onclick`, `style`, `href` and `src` are never written as themselves.
7. **Text pandoc drops is kept.** A stray `{#x}`, `{.b}` at the start of a paragraph or `# {#e}` stays as gfm reads it. Each such case is a listed deviation.
8. **Left out of v1:** ```` ```math ```` and `` $`…`$ `` (they would change gfm output), `{=html}` raw attributes, smart punctuation, emoji, fancy list markers, single-tilde subscript, implicit heading references and pandoc's own heading ids.
9. **Rendering.** Alerts use GitHub's markup (`markdown-alert markdown-alert-note`); math is `<span class="math inline">\(…\)</span>`, which MathJax and KaTeX's auto-render read. Pages load no script, so without one the TeX shows as text.

## 1. What is fixed

- `gfmx@1` is a separate dialect in `dialects/commonmark` (crate `liminal-commonmark`), read by the same parser through `Flavor::Gfmx`. `Flavor::gfm()` is true for it, so every GFM rule applies; every new rule sits behind `Flavor::ext()`.
- **Identity.** A document that uses none of the new syntax reads, renders, lowers and converts exactly as `gfm@0.29` does. `tests/gfmx_spec.rs` asserts it for all 1,354 vendored examples (GFM spec 672, GFM extensions 30, CommonMark 652): the same tree, spans included, the same tree HTML and the same graph HTML, and no author attributes in the graph.
- **Reference.** pandoc 3.11, reader `commonmark_x-smart-emoji-fancy_lists-subscript-superscript-implicit_header_references-gfm_auto_identifiers-raw_attribute-yaml_metadata_block+autolink_bare_uris`, on the file with its front matter stripped by gfm's rule. Its HTML writer formats differently, so structures are compared (section 6). For GFM constructs, cmark-gfm 0.29.0.gfm.14 still wins.

## 2. Extensions in and out

| Extension | In | Why |
|---|---|---|
| attributes, fenced_divs, bracketed_spans | yes | They let text say what things are. |
| definition_lists | yes | Used on purpose (mdBook glossaries, pandoc users). |
| tex_math_dollars | yes | GitHub renders `$…$`; every registry trigger was intended TeX. |
| alerts | yes | GitHub syntax; 107 registry files use it. |
| citations, bracketed only | yes (0.4) | `[see @key, p. 3]` names works of the workspace's bibliographies. pandoc's `markdown` reads them and its `commonmark_x` does not (deviation 7). `@key` alone stays text: on GitHub it is a mention. |
| footnotes, pipe_tables, task_lists, strikeout, raw HTML, autolinks, front matter | yes | Already gfm@0.29; cmark-gfm's rules win where pandoc differs. |
| superscript | no (0.2) | 16 accidental changes, 0 intended; `x^2 + y^2` would become `x<sup>2 + y</sup>2`. |
| subscript | no | GFM reads `~a~` as strikethrough. |
| smart, emoji | no | Presentation only; they rewrite the text of plain GFM files. |
| fancy_lists | no | `a.` and `i.` are paragraphs in GFM; numbering style is presentation. |
| implicit_header_references | no | `[Heading]` would become a link; GFM keeps it as text. |
| gfm_auto_identifiers | no | Heading ids are `lim build`'s job (gfm plan, decision 10). |
| raw_attribute | no | `{=latex}` targets other writers; raw HTML already exists. |
| tex_math_gfm | no | ```` ```math ```` is a GFM code block today. |

**Measured.** The seven new extensions change pandoc's AST on none of the 1,354 vendored examples and none of the repository's 198 Markdown files. Over 10,909 registry `.md` files they change 148: alerts 107, superscript 17, math 15, attributes 14, definition lists 7, divs and spans 0. Accidental triggers exist: mdBook's `{{#tabs }}` gains an id, `$5 and 10$` is math.

## 3. Syntax

### 3.1 Attributes

`src/attrs.rs` (done in the foundation) reads pandoc's grammar exactly:

- A spec is `{`, whitespace (spaces, tabs, line endings), attributes separated by whitespace, `}`. Adjacent specs form a run and merge.
- `#id`: word characters and `- _ : .`; `.class`: word characters and `- _`; `key=value` with an ASCII key `[A-Za-z_:][A-Za-z0-9_.:-]*`, no spaces around `=`, and a value in double quotes (no escapes, may hold `}` and line endings) or unquoted (no whitespace or `` <>=`'"} ``). Entities are decoded in values. A word character is not whitespace, a control, or in Unicode P or S.
- Folding: the first id wins (`id=` counts); classes keep written order without repeats (`class="a b"` splits); a repeated key replaces the earlier pair. pandoc keeps repeats inside `class=`; we drop them (deviation 4).
- The scanner remembers the next `"`, so reading from every `{` is linear.

| Written | Goes to |
|---|---|
| A line holding only a run, indent ≤ 3 | The next block in the same container; blank lines may come between. Merged in order with that block's own. |
| A run ending heading text, after whitespace | The heading (ATX after closing `#`s are stripped, or setext). Only the last run counts. |
| A run ending a fenced code info string | The code block; the text before it is the info string. pandoc puts the info word last among the classes. |
| A run after a reference definition's title or destination | Every link using it, after the link's own, until the links of the document have taken 524,288 attributes (an id, class or pair each) from definitions in all; later links take only their own. |
| A run right after an inline element | That element if it has attributes (code, link, image, span); else a span around it (pandoc's `wrapper=1`). |
| A run right after text | A span around the last word, or the last character, or the whitespace before. |
| A run with nothing before it | Text (deviation 1). |

Blocks without attributes of their own (paragraph, list, quote, hr, HTML) are wrapped in a `div`, as pandoc does. Heading, code block, table, div and alert take them directly.

### 3.2 Constructs

- **Fenced div**: indent ≤ 3, at least 3 colons, then one run or one bare word, then nothing. It interrupts paragraphs and counts toward the 128-level nesting cap. A closer is colons only, at least the opener's count; it closes the deepest open div it can, with everything inside, even a fenced code block. One line only (deviation 3).
- **Definition list**: a line `: ` or `~ ` (indent ≤ 3) after a paragraph makes that paragraph a term. Content offsets as for list items. Tight unless a blank line separates the term from its first definition. Adjacent lists merge; a link reference definition between them ends the first, as in pandoc, and so does a footnote definition (deviation 5). A definition list and each definition count one level each toward the 128-level nesting cap, so nested definitions build a tree no deeper than nested list items do and stay within a 1 MiB stack.
- **Math**: `$…$` (no space after the opener or before the closer, closer not followed by a digit) and `$$…$$`. `\` escapes, `{}` nest, `%` starts a comment to the line end. Linear by memoized brace groups.
- **Citation**: after a bracket's link, reference link, bracketed span and footnote reference fail, its inside is read as cites separated by `;`. Each part has one key, after an `@` that starts the part or follows white space (or `-@`, author suppressed), read as pandoc reads it: a letter, digit or `_`, then those and `:.#$%&-+?<>~/` where a word character follows, or `{…}` without white space. A part with no key or two, an `@` with no key, or a bracket inside makes the bracket text. Code, math, HTML and links inside hold no separator or key. The prefix and suffix are the text before and after the key as written, line breaks as spaces; the citation keeps its text, on one line, for its HTML and to be written back.
- **Alert**: `> [!NOTE]` (also TIP, IMPORTANT, WARNING, CAUTION, any case) alone on a quote's first line. The marker line is consumed; the title is not stored.
- **Interplay with GFM**: an attribute line or div opener ends a table; `: x` after a table stays a row; `- [x]{.d}` is not a task; `[^1]{.e}` puts the attributes on the reference when it is defined; URLs swallow `{…}`, as in both references.

### 3.3 Deviations from pandoc (each pinned by a case)

1. Text is never dropped: a run with nothing before it, an attribute line with no next block, `# {#e}`, a run before a reference definition. Attributes before a definition list are kept on a div around it; pandoc drops them.
2. Attribute lines apply within their own container; runs separated by blank lines merge.
3. Div openers and attribute lines are one line each.
4. Repeated classes are dropped even inside `class=`.
5. GFM wins: single-tilde strikethrough, table continuation, extended autolinks, footnote indentation, a task list mixing tasks and plain items (pandoc splits it), and a footnote definition ends a definition list as cmark-gfm ends a list there (pandoc joins the lists around it).
6. A definition list in a list item reads as at the top level. pandoc, after a blank line in an item, reads a second `: b` as a lazy continuation of the first definition, and moves a later term out of the item.
7. Citations are pandoc `markdown`'s, which `commonmark_x` reads as text; only the bracketed form. Their prefixes and suffixes are text, not inlines, and a part with a second key, or a bracket inside, is no citation (pandoc reads an in-text citation or text in the suffix there). Of the 11,264 Markdown files of a Cargo registry (2026-12-24), 16 gain a citation under gfmx: 2 copies of a paper, whose 10 citations each name entries of the BibTeX file beside it, and 14 changelogs that write a mention as `[@name]` without a link, which pandoc reads as a citation too and `lim check` reports as L0305.

## 4. The tree (foundation, done)

- `Node` gains `attrs: Option<Box<Attributes>>` and `Node::new(kind, span, children)`. CommonMark and gfm trees always have `None`.
- New `Kind`s, all gfmx only: `Div`, `Span`, `Math { display, tex }`, `Alert(AlertKind)`, `DefinitionList`, `DefinitionItem { tight }`, `Term`, `Definition`. Names: `div span math alert definition-list definition-item term definition`.
- `outline` writes attributes after a node's fields as `{#id .c k="v"}`.
- The link reference map holds a `Reference { destination, title, attrs }`.
- Spans: an inline element ends at its last `}`; a block with attribute lines starts at the first; a div runs from opener to closer; definition list and item are the hull of their children.

## 5. The graph

### 5.1 Mapping

| Written | Graph | Meaning |
|---|---|---|
| The syntax | node kind: `heading`, `div`, `span`, … | what the text is |
| `.decision` | `class`: StringList, written order | what it means |
| `status=accepted` | `attr.status`: String, never typed | its properties |
| `#db-choice` | `id`: String, the durable identity | its name |

- A class never selects a kind: a new kind would render as bare children and be lost by every emitter, kind ids would grow without bound, and one class must work on any structure.
- `attr.` keeps author keys away from structural attributes (`level`, `info`, `title`) and from any attribute prose adds later; `attr.` plus a pandoc key is always an identifier and never `liminal.*`, so `{liminal.shared=true}` is the harmless `attr.liminal.shared`.
- Wrapper spans and divs are ordinary `span` and `div` nodes. Exactly `[x]{.underline}` lowers to the existing `underline` kind, so Org underline round-trips.

### 5.2 Contract and schema (foundation, done)

- `liminal_dialect::AuthorAttributes { id, classes, pairs }` and `SyntaxNode::author_attributes()` (default `None`). `Lowering::node_with` writes them as `id`, `class` and `attr.KEY` after `form()`'s attributes; `liminal_dialect::author` names them. Parts lower through the same code.
- Attribute patterns ending in `*` match by prefix (`schema::name_matches`), in schemas and in emitter coverage; `*` alone still means every attribute.
- prose@1 gains `div`, `span`, `alert` (`type` required), `definition-list`, `definition-item` (`tight` required), `term`, `definition`, `math` (`display` when true; the TeX is the literal). `id`, `class` and `attr.*` are allowed on heading, code-block, code, link, image, table, div, span and alert.

### 5.3 Identity guards (foundation, done)

- cir finds duplicate ids separately for shared and other nodes, so an author's `{#chess.position:…}` cannot cost a shared node its id. Documents without such a clash get the same ids as before.
- `liminal_effect::attach` takes a request's subject from a shared node before any other node with that id.
- Two author nodes with one id both fall back to anchored ids (cir's `DuplicateExplicitId`); `lim build` reports it (track C).

### 5.4 Later, not in this work

Declared classes (`Schema.classes: [ClassDecl { name, kinds, attributes }]`, checked by `schema::check`), links `other.md#id` resolving to the node, and heading attributes lifted to sections.

## 6. The reference harness (foundation, done)

- `tools/gfmx-reference.py` refuses any pandoc but 3.11, reads many texts in one `pandoc lua` process, and makes pandoc's normal form. `vendor` writes `tests/data/gfmx-cmx-0.2.8.json` (90 examples of commonmark-extensions 0.2.8: attributes 28, fenced_divs 8, bracketed_spans 3, definition_lists 12, math 31, alerts 8; superscript left out) and `tests/data/gfmx-cases.json` from `tests/data/gfmx-cases.md`. `compare` and `compare-data` diff files or vendored examples against lim.
- lim's side is one Rust normaliser over the graph, `tests/support/gfmx_norm.rs`, used by `tests/gfmx_reference.rs` and printed by `examples/gfmx_norm.rs` for the tool.
- **Normal form.** JSON arrays headed by a name. Blocks: `para`, `heading level attrs`, `code-block attrs text` (classes include the info's first word; final newline removed), `html`, `quote`, `hr`, `list kind tightness item…` (`item task blocks`), `table attrs aligns rows`, `div attrs`, `alert type attrs`, `deflist` (`item tightness term def…`). Inlines: `text` (merged; runs of spaces and tabs are one space), `soft-break`, `hard-break`, `code attrs text`, `emph`, `strong`, `strike`, `span attrs` (underline is a span), `link`/`image attrs destination title` (destinations through `encode_uri`), `html`, `math inline|display tex`, `cite [prefix key suffix suppress-author]…`, `note blocks` (a footnote reference becomes its note). Attributes are `{id, classes, kv}`, classes and pairs sorted, pandoc's `wrapper` dropped. Plain and Para are both `para`; tightness is the list's or item's: `tight`, `loose`, or `-` with no paragraph. Front matter and footnote numbers are dropped.
- **Measured after integration** (2026-12-12, `compare` and `compare-data`): all 90 upstream examples agree; of the 51 cases, 37 agree and 14 give their pinned deviation; `NOT_FOLLOWED` is empty and no test is ignored. Every other difference is a GFM construct where cmark-gfm 0.29.0.gfm.14 wins (deviation 5), and lim gives cmark-gfm's reading:
  - Vendored GFM and CommonMark examples, 11 of 1,354, the same read as gfm or gfmx: table continuation by a line without pipes (GFM spec 202, extensions 16 where a table follows paragraph lines), single-tilde strikethrough (extensions 17, 18), extended autolink ends and `mailto:` (GFM spec 625, extensions 19), text inside `<…>` with a space or backslash that pandoc's `autolink_bare_uris` links (GFM spec 610, 614; CommonMark 602, 606), and footnote continuation indentation (extensions 23).
  - Repository Markdown, 2 of 200 files under `docs/`, `examples/`, `dialects/` and `README.md`: `gfm@0.29` in a table cell is not a GFM email autolink (its domain ends in a digit), and in the architecture specification a task list inside a block quote, which cmark-gfm 0.29 reads as plain items, and a table continued by a `@@` line. The other 198 agree.
  - Over the same 200 files, `lim compile --dialect gfmx` writes the same HTML as `--dialect gfm`, and `lim convert --to gfmx` then compiling gives the same HTML again.
- **Registry sample** (2026-12-12, `tools/gfmx-diff.sh -n` over the 10,910 `.md` and `.markdown` files of a local cargo registry):
  - gfmx HTML against gfm HTML: 136 files differ, the files that use (or trip) the new syntax; 10,774 are the same; none fails.
  - Round trip through the gfmx emitter: 10,897 the same, 0 different, 13 refused with the loss reported: 6 a code info string `{rust}` that pandoc would read as attributes, 6 mdBook's `{{#tabs }}` giving the same explicit id twice (pyo3's guide), 1 math in an image description, which is written as plain text (faer's paper).
  - gfm to gfmx (`convert --dialect gfm --to gfmx`): 10,902 the same, 0 different, 8 refused with the loss reported, all a code info string ending in `}`.
  - pandoc: 10,510 the same, 400 different. Of the 136 files the superset changes, 125 agree; in the other 11 every difference is a GFM construct where lim gives cmark-gfm's reading (a bare URL or email inside link text, task-list tightness, a backslash hard break, a space kept before a hard break). The other 389 read the same as gfm and gfmx, and lim's gfm HTML equals cmark-gfm's on 386 of them; the 3 left are the lazy `<br>` continuations of `docs/design/gfm-plan.md`, where 0.31.2 wins.
- `tests/gfmx_reference.rs`: one test per upstream file and per case section, each `#[ignore = "track …"]` until its track lands (`attributes.md` is split three ways: on blocks, on inlines, and example 21 on a reference definition). A case may carry `deviation` and a hand-checked `lim` form. Upstream examples lim deliberately reads otherwise are pinned in `NOT_FOLLOWED` with their deviation number, and the failing set must equal it exactly. `sections_match_the_data` checks that every example belongs to exactly one test.

## 7. HTML (track C)

- Attribute writer: ` id`, ` class`, then each `attr.K` in key order as `K` or `data-K` (section 0.6), values escaped. No author attributes, no change: gfm bytes stay the same. One attribute per HTML name (names ignore case): a key written as the name (`data-x`) beats one that becomes it (`x`), else the first key wins; a link's or image's own title beats a `title` pair. pandoc writes both.
- heading `<h2 id class data-…>`; an explicit id is written on every page and is never slugged; on build pages it takes no slug count. code block: attributes on `<pre>`, language class on `<code>`; an embedded region with attributes is wrapped in `<div …>`. code, link, image, table: added to the element.
- span `<span>`; a first class `kbd`, `mark` or `dfn` names the element (pandoc's rule). div `<div>` on its own lines. alert `<div class="markdown-alert markdown-alert-note">\n<p class="markdown-alert-title">Note</p>\n…</div>`. definition list `<dl>`, `<dt>…</dt>`, `<dd>\n…\n</dd>`, paragraphs bare when the item is tight. math as section 0.9, TeX escaped.
- `pieces` writers for `div`, `definition-list` and `alert`, so long ones render in parts. `ProseHtml::ids` returns explicit ids so no slug takes one; `Rendered.duplicate_ids` feeds `lim build`'s report.
- Landed: both renderers write every construct above, byte for byte the same, whole and in parts (`tests/gfmx_render.rs`, `crates/liminal-cli/tests/parts.rs`), and an embedded block such as `pgn` with attributes inside its `<div>` (`crates/liminal-cli/tests/superset.rs`); `lim build` reports duplicate ids at each element, and so does `lim compile --to html` when it renders by parts (`pipeline::html_by_parts`; tested in `rendering_by_parts_reports_duplicate_ids`). With `--receipts` it renders the whole Human IR and does not report them. Pieces writers split one level: a div inside a document-wide div renders whole within its piece, until `parts_of` descends.

## 8. Emitters and loss (track D)

| Graph | gfmx | gfm / commonmark | org / text |
|---|---|---|---|
| `id`, `class`, `attr.*` | `{#id .c k="v"}` | dropped, attribute loss | dropped, attribute loss |
| div | `::: {…}`, fence longer than any colon line inside; `{class=""}` with no attributes | raw `<div>` around the children, note | children, kind loss |
| span | `[…]{…}`; `{class=""}` with no attributes | raw `<span>`, note | children, kind loss |
| definition list | `Term` / `: def`; `[//]: #` between two lists | rendered HTML block, note | term paragraph then blocks, kind loss |
| alert | `> [!NOTE]` | `> [!NOTE]` (gfm reads a quote), note | children, kind loss |
| math | `$…$`, `$$…$$` | `` $`…`$ `` / ```` ```math ````, note | TeX as text, kind loss |

- `attrs::write` (done) writes `#id`/`.c` bare when they read back, else `id="…"`/`class="…"`; values always quoted with `&amp; &quot; &#10; &#13;`.
- Text needs no new escaping: every ASCII punctuation is already escaped. The trap is a code info string ending in `{…}`, which pandoc reads as attributes whatever is escaped: reported as loss.
- Every paragraph, heading and cell is read back with the gfmx parser, comparing inline trees.
- Landed: the round trip holds on all five data files and the proptests with no loss; gfm to gfmx is lossless on all 1,354 examples; gfmx to gfm is lossless on 29 and to CommonMark on 22 of the 135 superset examples (pinned in `tests/gfmx_convert.rs`). `tests/gfmx_safety.rs` holds the laws: no live disallowed tag, no `liminal.*` attribute and no event handler through any conversion. `crates/liminal-cli/tests/superset.rs` checks every emitter `lim` has: gfmx loses nothing, every other reports each new kind and author attribute.

## 9. CLI

`lim dialects` lists `gfmx@1` with `-` for files; `lim compile --dialect gfmx`, `lim convert --to gfmx` and `lim build --markdown gfmx` work now (foundation). Fragment checks in `lim build` already accept every id a page writes.

## 10. Tracks

The foundation (F, this PR's first commits) lands first. Each track then works in its own worktree, `sh /mnt/4tb/tmp/liminal-gfm/mkwt.sh gfmx-<track> agent/superset`, with its own PR into `agent/superset`. Every new test file is classified in `verification/assurance/catalog.json`.

**F: foundation (done).** `Flavor::Gfmx` and `ext()`; `Node.attrs`, `Node::new`; `src/attrs.rs`; the new `Kind`s with names, outline, lowering and stub rendering; `Reference`; prose kinds and attributes; `AuthorAttributes`, `name_matches`; the identity guards; `Gfmx` registered, `--markdown gfmx`; `GFMX_EMITTER`; the harness (tool, data, normaliser, `gfmx_spec.rs`, `gfmx_reference.rs`); `crates/liminal-cli/tests/superset.rs`; notices. What the parser tracks must use is marked `#[expect(dead_code)]` (`Flavor::ext`, `src/attrs.rs`); the track that first uses it removes the mark, and two tracks removing the same mark merge cleanly.

**A `blocks`.** Owns `src/blocks.rs`, new `src/div.rs`, `src/deflist.rs`, `src/alert.rs`, `tests/gfmx_blocks.rs`, `tests/gfmx_hostile_blocks.rs`. Attribute lines, heading and info-string attributes, reference definition attributes (filling `Reference.attrs`), fenced divs, definition lists, alerts, block wrappers. Must pass: `upstream_attributes_on_blocks`, `upstream_fenced_divs`, `upstream_definition_lists`, `upstream_alerts`, `block_cases`; hostile inputs (200 nested divs, 1M `:::` lines, `term`/`: x` ×N, nested alerts, `{.a}`×N before a heading) at 1 MiB stack, linear.

**B `inlines`.** Owns `src/inlines.rs`, `src/scan.rs`, new `src/math.rs`, `tests/gfmx_inlines.rs`, `tests/gfmx_hostile_inlines.rs`. Inline attributes and wrapper spans, bracketed spans, applying `Reference.attrs`, math. Must pass: `upstream_attributes_on_inlines`, `upstream_bracketed_spans`, `upstream_math`, `inline_cases`, and with A `upstream_attributes_on_references`; hostile inputs (`$a{`×N, `${%`×N, `$`×1 MiB, `[`×N then `]{.x}`, `{k="`×N).

**C `render`.** Owns `src/html.rs`, `crates/liminal-prose/src/html.rs`, `crates/liminal-dialect/src/html.rs`, `crates/liminal-cli/src/{build.rs,main.rs}`, `README.md`, `tests/gfmx_render.rs`. Section 7, explicit ids and duplicate reports in `lim build`, the attribute policy and its safety law (no key renders as an event handler). Must pass: `gfmx_render.rs`, the build tests (explicit id beats slug, `# B` then `# X {#b}` gives `b-1`, `other.md#id` resolves, duplicates reported), `tests/parts.rs` with gfmx.

**D `emit`.** Owns `src/emit.rs`, `dialects/{org,plaintext}/src/emit.rs`, `tests/gfmx_roundtrip.rs`, `gfmx_convert.rs`, `gfmx_safety.rs`. Section 8. Updates `crates/liminal-cli/tests/superset.rs` for what the gfmx emitter now carries. Must pass: gfmx round trip over every example of the four data files and proptests (values over arbitrary strings, divs holding colon lines); gfm to gfmx lossless (pinned count, expected 0 loss); gfmx to gfm and CommonMark with pinned counts; no live disallowed tag and no `liminal.*` through any emitter.

**Order.** F; then A and B in either order; then C; then D. Then run `tools/gfmx-diff.sh -n` (gfmx against gfm HTML, round trip, gfm to gfmx, and `gfmx-reference.py compare` against pandoc) over `docs/ examples/ README.md dialects/` and the registry sample, pin the counts and update the docs (done, section 6). `tests/gfmx_reference.rs` and `gfmx-cases.md` are shared: a track only removes its own `#[ignore]` lines, adds cases under its own section, and regenerates the JSON with the tool. A change to a `Kind` shape, `lower.rs`, `attrs.rs` or prose@1 goes in a small PR into `agent/superset`, merged into every open track.

## 11. Risks

- **Changing gfm or CommonMark output.** Every new branch is behind `ext()`; `gfmx_spec.rs` holds gfmx to gfm on all 1,354 examples, and the gfm and CommonMark suites stay as they are.
- **Misreading pandoc.** The vendored pandoc forms; any difference must be a listed deviation or a pinned `NOT_FOLLOWED` entry.
- **Quadratic scans** at `{`, `$`, `[` and `:::`. Hostile tests in A and B with the linear-time check of `tests/hostile.rs`.
- **Copied reference attributes.** N links to a definition with N classes would hold N² attributes, which lowering, rendering and every emitter copy (82 s for an 87 KB file before the bound). The bound of section 3.1 keeps it to 524,288 in all, as cmark-gfm bounds the cells a table fills in.
- **Attribute injection and forged ids.** `attr.` prefix, the HTML allowlist, the identity guards, and a safety law in C and D.
- **The normaliser hides a difference.** What it removes (whitespace runs, bullets, footnote numbers, alert titles, info words after the first, column widths) is covered by gfm's byte-for-byte tests or C's snapshots.
- **A div around a whole document** defeats rendering by parts; C's `pieces` writers split it one level, and deeper nesting waits for `parts_of` (section 7).
