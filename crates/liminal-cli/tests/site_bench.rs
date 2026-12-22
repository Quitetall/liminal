//! Timings and peak memory of `lim build` on the synthetic workspace of
//! 1,000 pages that `liminal-workspace`'s bench uses: a cold build, and a
//! rebuild after one file changes, from noticing the change to the site
//! updated on disk.
//!
//! Ignored by default. Run it on its own, in release, so its peak memory is
//! its own:
//!
//! ```text
//! cargo test --release -p liminal-cli --test site_bench -- --ignored --nocapture
//! ```

#[allow(dead_code)]
#[path = "../../liminal-workspace/tests/synthetic/mod.rs"]
mod synthetic;

use std::collections::BTreeSet;
use std::process::Command;
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::watch::Fingerprint;
use liminal_cli::{BuildOptions, Markdown, SiteBuilder};
use synthetic::{FILES, ms, name, pages, reset_peak, status};

fn options(root: &Utf8Path, out: &Utf8Path) -> BuildOptions {
    BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.to_owned(),
        out: out.to_owned(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    }
}

/// The best, median and worst of `times`.
fn spread(times: &mut [Duration]) -> String {
    times.sort();
    format!(
        "best {}, median {}, worst {}",
        ms(times[0]),
        ms(times[times.len() / 2]),
        ms(times[times.len() - 1])
    )
}

/// What one edit does to the site: change the files, then say which
/// files changed (a rename is given back by the fingerprint).
struct Edit {
    what: &'static str,
    apply: fn(&Utf8Path, usize),
}

fn replace(root: &Utf8Path, page: usize, from: &str, to: &str) {
    let path = root.join(name(page));
    let text = std::fs::read_to_string(&path).unwrap();
    let first = text
        .find(from)
        .unwrap_or_else(|| panic!("{from} in page {page}"));
    let end = text[first..].find('\n').map_or(text.len(), |at| first + at);
    let mut changed = text[..first].to_owned();
    changed.push_str(to);
    changed.push_str(&text[end..]);
    std::fs::write(path, changed).unwrap();
}

const EDITS: [Edit; 4] = [
    Edit {
        what: "Edit one page's text",
        apply: |root, run| {
            replace(
                root,
                500,
                "This page is one of",
                &format!("This page is one of {run} or so."),
            );
        },
    },
    Edit {
        what: "Rename a heading",
        apply: |root, run| replace(root, 500, "## Part 3", &format!("## Part 3 v{run}")),
    },
    Edit {
        what: "Change a page's title",
        apply: |root, run| replace(root, 502, "# Page 502", &format!("# Page 502 v{run}")),
    },
    Edit {
        what: "Add or remove a page",
        apply: |root, run| {
            let path = root.join("sec0/new.md");
            if run % 2 == 0 {
                std::fs::write(path, "# New\n\n[a page](page20.md) [gone](page1020.md)\n").unwrap();
            } else {
                std::fs::remove_file(path).unwrap();
            }
        },
    },
];

#[test]
#[ignore = "a timing run: in release, on its own"]
#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn cold_build_rebuild_and_memory() {
    let base = Utf8PathBuf::from(std::env::temp_dir().to_string_lossy().into_owned())
        .join(format!("lim-site-bench-{}", std::process::id()));
    let root = base.join("src");
    let pages = pages();
    let input: usize = pages.iter().map(|(_, text)| text.len()).sum();
    for (name, text) in &pages {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text.as_bytes()).unwrap();
    }
    drop(pages);
    println!("{FILES} pages, {:.2} MB", input as f64 / 1e6);

    // A cold `lim build`, the program, from start to exit.
    let mut cold = Vec::new();
    for run in 0..5 {
        let out = base.join(format!("cold{run}"));
        let start = Instant::now();
        let status = Command::new(env!("CARGO_BIN_EXE_lim"))
            .args(["build", root.as_str(), "--out", out.as_str()])
            .output()
            .unwrap();
        cold.push(start.elapsed());
        assert!(
            status.status.code().is_some_and(|code| code <= 1),
            "{}",
            String::from_utf8_lossy(&status.stderr)
        );
    }
    let cold_best = *cold.iter().min().unwrap();
    println!("Cold `lim build` (the program): {}", spread(&mut cold));
    let index = std::fs::read(base.join("cold0/search-index.json")).unwrap();
    println!(
        "Search index: {:.2} MB, {} bytes a page",
        index.len() as f64 / 1e6,
        index.len() / FILES
    );

    // A cold build in this process, for its peak memory.
    let out = base.join("site");
    let options = options(&root, &out);
    let measured = reset_peak();
    let before = status("VmRSS:").unwrap_or(0);
    let start = Instant::now();
    let (mut builder, built) = SiteBuilder::new(&options).unwrap();
    let in_process = start.elapsed();
    let peak = status("VmHWM:").unwrap_or(0).saturating_sub(before);
    println!(
        "Cold build in process: {} ({} pages, {} problems, {} files written)",
        ms(in_process),
        built.pages.len(),
        built.diagnostics.len(),
        built.files_written
    );
    if measured {
        println!(
            "Peak memory over the input: {:.1}x ({:.1} MB)",
            peak as f64 / input as f64,
            peak as f64 / 1e6
        );
    }
    drop(built);

    // Each edit, then noticing it (the watcher's fingerprint of the tree)
    // and rebuilding: the site is on disk when it returns.
    let mut seen = Fingerprint::of(&options);
    let mut text_edit = Duration::MAX;
    for (at, edit) in EDITS.iter().enumerate() {
        let mut times = Vec::new();
        let mut noticing = Vec::new();
        let mut written = BTreeSet::new();
        for run in 0..20 {
            (edit.apply)(&root, run);
            let start = Instant::now();
            let now = Fingerprint::of(&options);
            let changed = now.changes(&seen);
            noticing.push(start.elapsed());
            seen = now;
            assert!(!changed.is_empty(), "{}: no change seen", edit.what);
            let built = builder.rebuild(&changed).unwrap();
            times.push(start.elapsed());
            written.insert(built.files_written);
        }
        if at == 0 {
            text_edit = *times.iter().min().unwrap();
        }
        println!(
            "{}: {} (noticing it: {}); files written: {:?}",
            edit.what,
            spread(&mut times),
            ms(*noticing.iter().min().unwrap()),
            written
        );
    }

    std::fs::remove_dir_all(&base).unwrap();
    assert!(
        cold_best < Duration::from_secs(3),
        "cold build {cold_best:?}"
    );
    assert!(
        text_edit < Duration::from_millis(150),
        "an edit {text_edit:?}"
    );
    assert!(!measured || peak < 50 * input, "peak memory {peak}");
}
