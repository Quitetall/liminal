# liminal-workspace timings

`tests/bench.rs` builds a synthetic workspace of 1,000 Markdown pages of
about 2.7 KB each (2.69 MB in all), in 20 directories. Each page has a
title in front matter (one in three), an `h1`, six `h2` parts, two `## Notes`
headings (so duplicate slugs), 12 inline links and 6 reference-style links
to other pages in four styles (relative, root-relative, `.html`, and to
pages that do not exist), fragments that match and that do not, a table with
links in its cells, a code block, and two footnotes. The workspace reports
12,442 problems.

Run each test on its own, in release, so its peak memory is its own:

```sh
cargo test --release -p liminal-workspace --test bench -- --ignored \
    --nocapture --exact cold_load_update_and_memory
cargo test --release -p liminal-workspace --test bench -- --ignored \
    --nocapture --exact cold_load_update_and_memory_keeping_graphs
```

Peak memory is `VmHWM` from `/proc/self/status`, reset through
`/proc/self/clear_refs` just before the load, less the resident size at that
moment (the input texts are already in memory).

## Results

Measured on 2026-12-22 on a 32-thread machine that other builds were using
(load average 50 to 70), so the times are upper bounds. Five runs of the
default options and two with `keep_graphs`; the rename and move rows are
from two runs of each. The update times are the best of 20.

| Measure | Budget | Default | `keep_graphs` |
|---|---|---|---|
| Cold load and analysis, then all problems | < 3 s | 173 to 347 ms | 226 to 251 ms |
| One-file edit, then all problems | < 150 ms | 23 to 75 ms | 29 to 63 ms |
| One-file edit renaming a heading, then all problems | < 150 ms | 23 to 72 ms | 30 to 58 ms |
| Peak memory, as a multiple of the input | < 50x | 17.3x to 17.5x (47 MB) | 65.5x (176 MB) |
| A new file that links name, then all problems | none | 100 to 222 ms | 95 to 129 ms |
| All problems alone | none | 23 to 75 ms | 37 to 44 ms |
| Rename a heading (2 edits) | none | 0.5 to 1.0 ms | 0.6 to 0.9 ms |
| Move a file (19 edits) | none | 0.6 to 5.7 ms | 0.6 to 0.7 ms |
| One page's graph | none | 0.6 to 0.7 ms (made again) | 0 (kept) |

## Memory: graphs are not kept

Each file's resolved graph is decoded once, read for links, anchors,
headings, footnotes and its summary, and dropped. What stays is the text
(shared through an `Arc`), the analysis tables, the position index and the
line index: 17.4x the input at its peak, under the builder's ~20x.

Keeping every graph (`WorkspaceOptions::keep_graphs`) costs 65.5x the
input, over the 50x budget, so it is off by default. `Workspace::graph`
makes one page's graph again in under a millisecond, which is fast enough
for a request that needs it, such as hover or rendering one page.

## Where the time goes

- An edit analyses one file again and resolves only its links. One that
  adds, removes or renames a file, a page or a directory's index page
  remakes the tables of names and resolves again only the links that look
  up a name whose entry changed (each file keeps the names its links look
  up, indexed by name); a change of what is left out resolves every link.
  Adding a file and removing it again, without problems, took 135 ms when
  every link was resolved again and takes 2.1 to 3.1 ms now (5 linkers;
  load average 33 to 57). With all problems after it, 193 ms became 47 to
  60 ms, most of it `all_problems`.
- `all_problems` builds every file's problems each time it is called, and
  most of the 12,442 problems here are deliberate broken links. A caller
  that holds problems per file can use `Changed::problems_changed` and
  `Workspace::problems` for one file instead (well under 0.1 ms).

## One large file

`tests/large_file.rs` analyses one Markdown page of headings, paragraphs
with links (half to a missing page) and lists, the page the language
server's 5 MB test opens, at three sizes (GFM, release, wall clock):

```sh
cargo test --release -p liminal-workspace --test large_file -- --ignored --nocapture
```

| Size | Before | After |
|---|---|---|
| 100 KB (1,119 links) | 30 to 50 ms | 23 to 46 ms |
| 1 MB (11,226 links) | 892 ms | 488 to 586 ms |
| 5 MB (55,485 links) | 5.0 to 6.8 s | 3.2 to 3.5 s |

Measured on 2026-12-22 with load averages of 40 to 85 before and 53 to 58
after, so both are upper bounds. Per MB, 5 MB costs 1.3 times what 1 MB
does, against 1.1 before; 100 KB is cheaper per MB as it fits in cache.

The 5 MB page is 388,397 HIR items, 388,398 nodes and as many relations.
Before, by phase: parse 80 to 260 ms, lower 130 to 300, resolve 2.2 to
3.2 s, `GraphView::new` 1.05 to 1.4 s (718 ms finding relation ends by
binary search), the anchors walk 0.75 to 1.16 s, links and index 50 ms.
What changed, with output unchanged (every spec, golden, anchor-oracle and
workspace test passes):

- `GraphView` finds relation ends through a hash index while it is built,
  and each node's provenance by one merge with the sorted provenance
  entries; `NodeRef::provenance` no longer searches.
- The resolver keeps kind ids by name, item maps by dense index, and sorts
  nodes and relations by moving each once; ids, payloads and relation ids
  of a large document are derived on up to 8 threads, as are payload
  decoding and relation ends in the view.
- The registry keeps each kind's declaration, and the anchors walk looks
  each kind's role up once.

After, by phase at 5 MB: resolve about 1.2 s (node loop 213 ms, relation
loop 339, sorting 170, provenance 135), the view about 600 ms, the anchors
walk about 600 ms (half of it the HTML id pass), parse and lower about
450 ms. The 1 s budget for 5 MB is not met. What stands in the way is the
graph's contract rather than one hot spot: each of the 776,795 nodes and
relations gets a SHA-1 (UUID v5) id and a JSON payload that the view
decodes again, and the anchors walk renders ids as the HTML backend does.
Reaching 1 s would take a graph whose payloads are not JSON text and ids
derived without hashing for nodes nobody addresses, which changes the
output ids, or a view that reads the resolver's structures directly. The
language server does not wait for it: a buffer over 256 KiB is analysed
on a thread of its own.

# lim build timings

`crates/liminal-cli/tests/site_bench.rs` builds the same 1,000 pages as a
site, through `SiteBuilder`, the code `lim build`, `lim build --watch` and
`lim serve` share:

```sh
cargo test --release -p liminal-cli --test site_bench -- --ignored --nocapture
```

- **Cold build**: `lim build`, the program, start to exit, best of five.
- **Edit to disk**: the file is changed, then the watcher's fingerprint of
  the tree is taken and compared, then `SiteBuilder::rebuild` re-reads the
  changed files, renders the affected pages and writes the changed files.
  Best and median of 20. The watcher's 300 ms poll and settling poll come
  on top, and are not counted.
- **Peak memory**: as for the workspace, around the cold build in process.

## Results

Measured on 2026-12-22, before and after polish pass 2, under the same
load: a load average of 70 to 80 on 32 threads. Both runs of each are
shown.

| Measure | Budget | Before (8408ad73) | After (b101ceed) |
|---|---|---|---|
| Cold `lim build` | < 3 s | 704, 878 ms | 395, 408 ms |
| Edit one page's text, to disk | < 150 ms | 21.7 / 26.4, 21.9 / 31.1 ms | 19.1 / 24.8, 14.0 / 22.1 ms |
| Rename a heading | none | 26.1 / 34.7, 22.8 / 31.1 ms | 21.6 / 29.4, 16.9 / 24.6 ms |
| Change a title (75 files written) | none | 35.5 / 72.2, 30.6 / 39.2 ms | 29.3 / 32.3, 19.9 / 27.1 ms |
| Add or remove a page (51 files) | none | 222 / 438, 233 / 268 ms | 47.8 / 62.8, 45.6 / 55.1 ms |
| Peak memory over the input | < 50x | 46.6x (125 MB) | 34.3x (92 MB) |

Edit rows give best / median. Earlier, at a load average of 24, the
version before polish built cold in 219 to 303 ms and took 5.4 to 15 ms
for an edit and 85 to 235 ms to add or remove a page.

An edit writes one file: the page. A title change writes the 50 pages of
its directory, whose sidebars show it, the pages it links to, whose
backlinks show it, and the index.

## Polish pass 2

Timed by phase (perf's call graphs do not unwind on this machine), on
the cold build: CPU time summed over threads, then the wall time.

| Phase | CPU before | Notes |
|---|---|---|
| Render page bodies | 1,083 ms | Highlighting code was 1,074 ms of it |
| Resolve | 566 ms | Inside `liminal-cir`: ids are SHA-1 UUIDs |
| `GraphView::new` | 118 ms | Decodes every payload: 6% of the CPU |
| Anchors, parse, lower | 106, 94, 72 ms | |
| Assemble all pages, in memory | 43 ms wall | All 1,001 held at once (~25 MB) |
| Resolve every link again (page set changed) | 22 ms wall | |

Fixed, by measured cost and nearness to budget:

1. **Highlighting** (f766c2f0): highlighted code is kept by language and
   code, up to 8 MB. An edit no longer re-highlights a page's unchanged
   blocks. The synthetic pages share one code block, so the cold gain here
   is larger than a real site's.
2. **Peak memory** (b101ceed): a page is rendered when it is written and
   dropped, not held with the whole site; `lim check` renders no page.
   46.6x to 34.3x.
3. **Adding or removing a page** (2b3c58ee, b101ceed): links are resolved
   again on several threads; only the pages in directories whose sidebar or
   breadcrumbs changed, and those whose links, backlinks or shared nodes
   changed, are rendered again, not every page. Median 268 to 438 ms down
   to 55 to 63 ms.

`GraphView::new` was not changed. It is 6% of the cold CPU and under
0.1 ms an edit, and decoding lazily would change `liminal-cir`'s view
API, which the language server also uses.


## Elements for queries

Each file keeps its elements for `lim query` (`FileAnalysis::elements`):
here every heading, 9 a page in the 1,000-page workspace and 16,300 in the
5 MB page, which have no tasks or attributes. Measured on 2026-12-22 on
the commit before elements and after, in one session, load average 14 to
27 (best of each run):

| Measure | Before | After |
|---|---|---|
| 1,000 pages: cold load | 60 to 72 ms | 69 to 73 ms |
| 1,000 pages: all problems alone | 10.5 to 11.0 ms | 11.2 to 11.7 ms |
| 1,000 pages: peak memory | 50.8 MB, 18.9x | 52.3 MB, 19.4x |
| 5 MB page | 1.47 to 1.52 s | 0.88 to 1.03 s |

The 5 MB times are within the machine's noise; elements add no measurable
time. The extra memory is the elements' text, about 1.5 MB for 9,000
headings. A node is checked for an author's id, class or attribute only
in a file whose text has a `{`, as the class index already was, and the
problems of `[classes]` are not looked for when none is declared.

# lim lsp timings

`crates/liminal-lsp/tests/lsp/stress.rs` opens a workspace of 1,000 linked
Markdown files in the language server over its in-memory connection, then
edits one file 20 times and times each edit until the server publishes its
problems, and times requests (definition, hover, references) between the
edits:

```sh
cargo test --release -p liminal-lsp --test lsp -- --ignored --nocapture \
    --exact stress::latency_of_an_edit_in_1000_files
```

The test fails over 100 ms, the budget for an edit. Measured on
2026-12-22 on the 32-thread machine with other builds running:

| Measure | Budget | Result |
|---|---|---|
| Load 1,000 files | none | 101 ms |
| Edit → problems published, median of 20 | < 100 ms | 50.9 ms |
| A request between edits | none | 0.5 ms |

Of an edit's 50.9 ms, 50 ms is the debounce (`DEBOUNCE` in
`crates/liminal-lsp/src/server.rs`), which waits for more typing before
the file is analysed again; the analysis and its problems take under a
millisecond.
