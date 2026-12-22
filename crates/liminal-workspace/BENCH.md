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

- An edit analyses one file again and resolves only its links, unless it
  adds, removes or renames a file, a page or a directory's index page.
  Then every link of every file is resolved again (the "new file" row);
  that could be cut to the links whose paths name what changed.
- `all_problems` builds every file's problems each time it is called, and
  most of the 12,442 problems here are deliberate broken links. A caller
  that holds problems per file can use `Changed::problems_changed` and
  `Workspace::problems` for one file instead (well under 0.1 ms).
