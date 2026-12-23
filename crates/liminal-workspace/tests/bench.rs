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
#[allow(dead_code)]
mod synthetic;

use std::time::{Duration, Instant};

use synthetic::{FILES, best, ms, name, pages, reset_peak, status};

use liminal_workspace::{Workspace, WorkspaceOptions};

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
    // The same, without the problems: what resolving links again costs.
    let (add_alone, linkers) = best(10, || {
        let changed = workspace.update(&added, "# Added\n\n## Notes\n");
        workspace.remove(&added);
        changed.links_changed.len()
    });
    println!(
        "add a file (and remove it), no problems: {} ({linkers} linkers)",
        ms(add_alone)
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
