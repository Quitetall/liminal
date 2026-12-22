//! Timings and peak memory of a synthetic workspace of 1,000 pages of
//! about 3 KB each, with headings (some duplicated), links between pages
//! with fragments, reference-style links, footnotes, tables and code.
//!
//! Ignored by default. Run one test at a time, in release, so each
//! process's peak memory is its own:
//!
//! ```text
//! cargo test --release -p liminal-workspace --test bench -- --ignored \
//!     --nocapture --exact cold_load_update_and_memory
//! cargo test --release -p liminal-workspace --test bench -- --ignored \
//!     --nocapture --exact cold_load_update_and_memory_keeping_graphs
//! ```
//!
//! Peak memory is read from Linux's `/proc/self/status` (`VmHWM`), reset
//! through `/proc/self/clear_refs` before the load; elsewhere it is not
//! measured.

mod common;

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use liminal_workspace::{Workspace, WorkspaceOptions};

const FILES: usize = 1_000;
const SECTIONS: usize = 20;

/// A small deterministic random number generator.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % n
    }
}

fn name(page: usize) -> String {
    format!("sec{}/page{page}.md", page % SECTIONS)
}

/// A link from `from` to page `to`, in one of several styles.
fn link(random: &mut Random, from: usize, to: usize) -> String {
    let dir = if from % SECTIONS == to % SECTIONS {
        String::new()
    } else {
        format!("../sec{}/", to % SECTIONS)
    };
    let fragment = match random.below(5) {
        0 => String::new(),
        1 => "#notes".to_owned(),
        2 => "#notes-1".to_owned(),
        3 => format!("#part-{}", random.below(6)),
        _ => format!("#missing-{}", random.below(3)),
    };
    match random.below(6) {
        0 => format!("{dir}page{to}.html{fragment}"),
        1 => format!("/sec{}/page{to}.md{fragment}", to % SECTIONS),
        2 => format!("{dir}page{}.md", to + FILES),
        _ => format!("{dir}page{to}.md{fragment}"),
    }
}

/// The text of page `page`.
fn page(page: usize) -> String {
    let mut random = Random(page as u64 + 1);
    let mut text = String::with_capacity(3_200);
    if page.is_multiple_of(3) {
        let _ = writeln!(text, "---\ntitle: Page number {page}\n---\n");
    }
    let _ = writeln!(text, "# Page {page}\n");
    let _ = writeln!(
        text,
        "This page is one of {FILES}. It links to others[^a] and is linked to in turn, \
         with words around the links so that each page is about three kilobytes.\n"
    );
    for part in 0..6 {
        let _ = writeln!(text, "## Part {part}\n");
        for _ in 0..2 {
            let to = random.below(FILES);
            let other = random.below(FILES);
            let _ = writeln!(
                text,
                "A paragraph with *emphasis*, `code` and a [link]({}) to another page, \
                 then [a second one]({}) and a [reference][r{part}] link.\n",
                link(&mut random, page, to),
                link(&mut random, page, other),
            );
        }
        if part == 2 {
            let to = random.below(FILES);
            let _ = writeln!(
                text,
                "| Column | Link |\n|---|---|\n| one | [cell]({}) |\n| two | [self](#part-1) |\n",
                link(&mut random, page, to),
            );
        }
        if part == 4 {
            text.push_str("```rust\nfn main() {\n    println!(\"[not](a.md)\");\n}\n```\n\n");
        }
    }
    text.push_str("## Notes\n\nSome notes[^b].\n\n## Notes\n\nMore notes.\n\n");
    for part in 0..6 {
        let to = random.below(FILES);
        let _ = writeln!(text, "[r{part}]: {}", link(&mut random, page, to));
    }
    text.push_str("\n[^a]: The first footnote, with [a link](#notes).\n");
    text.push_str("[^b]: The second footnote.\n");
    text
}

fn pages() -> Vec<(String, Arc<str>)> {
    (0..FILES).map(|n| (name(n), Arc::from(page(n)))).collect()
}

/// A field of `/proc/self/status`, in bytes.
fn status(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with(field))?;
    let kb: usize = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

/// Reset the peak resident size to the present one.
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

fn ms(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1_000.0)
}

fn best<T>(runs: usize, mut f: impl FnMut() -> T) -> (Duration, T) {
    let mut best = Duration::MAX;
    let mut last = None;
    for _ in 0..runs {
        let start = Instant::now();
        let out = f();
        best = best.min(start.elapsed());
        last = Some(out);
    }
    (best, last.expect("ran"))
}

#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn run(keep_graphs: bool) {
    let files = pages();
    let input: usize = files.iter().map(|(_, text)| text.len()).sum();
    let average = input / files.len();
    println!(
        "{} files, {:.2} MB, {average} bytes each; keep_graphs = {keep_graphs}",
        files.len(),
        input as f64 / 1e6
    );

    let measured = reset_peak();
    let base = status("VmRSS:").unwrap_or(0);
    let start = Instant::now();
    let mut workspace = Workspace::new(
        common::registry(),
        WorkspaceOptions {
            keep_graphs,
            ..WorkspaceOptions::default()
        },
    );
    workspace.load(files.clone());
    let load = start.elapsed();
    let start = Instant::now();
    let problems = workspace.all_problems();
    let first_problems = start.elapsed();
    let cold = load + first_problems;
    let peak = status("VmHWM:").unwrap_or(0).saturating_sub(base);
    let held = status("VmRSS:").unwrap_or(0).saturating_sub(base);
    println!(
        "cold: load {} + all problems {} = {} ({} problems)",
        ms(load),
        ms(first_problems),
        ms(cold),
        problems.len()
    );
    if measured {
        println!(
            "memory: peak {:.1} MB = {:.1}x input; held after load {:.1} MB = {:.1}x input",
            peak as f64 / 1e6,
            peak as f64 / input as f64,
            held as f64 / 1e6,
            held as f64 / input as f64,
        );
    }

    // An edit that renames nothing: one file is analysed again.
    let edited = name(7);
    let original = files[7].1.to_string();
    let mut flip = false;
    let (text_edit, changed) = best(20, || {
        flip = !flip;
        let text = if flip {
            original.replace("A paragraph", "One paragraph")
        } else {
            original.clone()
        };
        let changed = workspace.update(&edited, text.as_str());
        let problems = workspace.all_problems();
        (changed, problems.len())
    });
    println!(
        "update (text) + all problems: {} ({} files changed)",
        ms(text_edit),
        changed.0.files.len()
    );

    // An edit that changes a heading's id: the linkers' problems change.
    let (heading_edit, changed) = best(20, || {
        flip = !flip;
        let text = if flip {
            original.replace("## Part 1\n", "## Section 1\n")
        } else {
            original.clone()
        };
        let changed = workspace.update(&edited, text.as_str());
        let problems = workspace.all_problems();
        (changed, problems.len())
    });
    println!(
        "update (heading) + all problems: {} ({} problems changed)",
        ms(heading_edit),
        changed.0.problems_changed.len()
    );

    // A new file, which some links name: every link is resolved again.
    let added = format!("sec3/page{}.md", 3 + FILES);
    let (add, changed) = best(10, || {
        let changed = workspace.update(&added, "# Added\n\n## Notes\n");
        let problems = workspace.all_problems();
        workspace.remove(&added);
        (changed, problems.len())
    });
    println!(
        "add a file + all problems (and remove it): {} ({} linkers)",
        ms(add),
        changed.0.links_changed.len()
    );
    let (problems_only, _) = best(20, || workspace.all_problems().len());
    println!("all problems alone: {}", ms(problems_only));
    let (one, _) = best(20, || workspace.problems(&edited).len());
    println!("one file's problems: {}", ms(one));
    let (references, count) = best(20, || workspace.references(&name(11), None).len());
    println!("references to one file: {} ({count})", ms(references));
    let (rename, rename_edits) = best(5, || {
        workspace
            .rename_heading(&name(11), 2, "Renamed part")
            .map(|rename| rename.edits.values().map(Vec::len).sum::<usize>())
    });
    println!(
        "rename a heading: {} ({} edits)",
        ms(rename),
        rename_edits.unwrap_or(0)
    );
    let (moved, move_edits) = best(5, || {
        workspace
            .rename_file(&name(11), "moved/elsewhere.md")
            .map(|rename| rename.edits.values().map(Vec::len).sum::<usize>())
    });
    println!(
        "move a file: {} ({} edits)",
        ms(moved),
        move_edits.unwrap_or(0)
    );

    let (graph, made) = best(20, || workspace.graph(&name(11)).is_some());
    println!(
        "one page's graph{}: {}",
        if keep_graphs {
            ", kept"
        } else {
            ", made again"
        },
        ms(graph)
    );
    assert!(made);

    if cfg!(debug_assertions) {
        println!("debug build: budgets are for release builds");
        return;
    }
    assert!(cold < Duration::from_secs(3), "cold load {cold:?}");
    assert!(
        text_edit < Duration::from_millis(150) && heading_edit < Duration::from_millis(150),
        "update and problems {text_edit:?}, {heading_edit:?}"
    );
    // Keeping every graph is an option for small workspaces, and over
    // the budget: see BENCH.md.
    if measured && !keep_graphs {
        assert!(peak < 50 * input, "peak memory {peak} for {input} bytes");
    }
}

#[test]
#[ignore = "a timing run: in release, one test at a time"]
fn cold_load_update_and_memory() {
    run(false);
}

#[test]
#[ignore = "a timing run: in release, one test at a time"]
fn cold_load_update_and_memory_keeping_graphs() {
    run(true);
}
