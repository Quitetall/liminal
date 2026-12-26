# liminal-cite timings

`tests/format_bench.rs` times [`format()`](src/format.rs) in two styles:
weavon-citeproc's default author-date style, and the note style of
`tests/format/note.csl`. It times two pages:

- one that cites one work;
- one with 200 citations of 100 works, every tenth citation in a
  footnote and every third with a locator.

The works are of five types, each with an author, a title, a date, a
container, a publisher, pages, a volume and a URL. Each call reads the
style and its locale anew, as a site does for each page that cites.

Run it in release:

```sh
cargo test --release -p liminal-cite --test format_bench -- --ignored --nocapture
```

## Budgets

| Measure | Budget | Why |
|---|---|---|
| One citation | < 5 ms | A site formats each citing page's citations on its own, so a cold build of 1,000 citing pages pays this 1,000 times, spread across threads. That stays well inside the 3 s cold-build budget. |
| 200 citations of 100 works | < 100 ms | An edit to a citing page formats its citations again, so this has to fit in the 150 ms budget for an edit to a rebuilt site. |

## Results

Measured on 2026-12-26 in release, on a 32-thread machine that other
builds were using (load average 52 to 64), so the times are upper bounds.
Three runs; each time is the best of 10 calls for one citation and the best
of 5 calls for a page.

| Measure | Author-date | Note |
|---|---|---|
| One citation | 0.7 to 0.9 ms | 0.2 to 0.3 ms |
| 200 citations of 100 works | 13.8 to 26.0 ms | 9.2 to 16.2 ms |
