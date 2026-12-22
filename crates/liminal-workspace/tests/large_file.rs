//! Timings of one large Markdown page: how long [`analyze`] takes for a
//! page of 100 KB, 1 MB and 5 MB, to check that analysis scales linearly.
//!
//! Ignored by default. Run in release:
//!
//! ```text
//! cargo test --release -p liminal-workspace --test large_file -- --ignored --nocapture
//! ```

mod common;

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use liminal_workspace::{AnalyzeOptions, analyze};

/// About `bytes` of Markdown: sections of headings, paragraphs, links and
/// code, as the language server's stress test writes.
fn large_page(bytes: usize) -> String {
    let mut text = String::with_capacity(bytes + 4096);
    text.push_str("# Large\n\n");
    let mut section = 0;
    while text.len() < bytes {
        let _ = write!(
            text,
            "## Section {section}\n\nA paragraph about section {section}, with *emphasis*, `code`, \
             a [link to the small page](small.md#small), a [link here](#section-{}) and a \
             [broken one](missing-{section}.md). It goes on for a while so that the file is \
             large and has many lines.\n\n```text\nsome code {section}\n```\n\n",
            section / 2
        );
        section += 1;
    }
    text
}

#[test]
#[ignore = "a measurement: run in release with --ignored --nocapture"]
#[allow(clippy::cast_precision_loss)]
fn analysis_of_one_large_page() {
    let registry = common::registry();
    for bytes in [100 << 10, 1 << 20, 5 << 20] {
        let text: Arc<str> = Arc::from(large_page(bytes));
        let mut best = Duration::MAX;
        let runs = if bytes > 1 << 20 { 3 } else { 5 };
        let mut links = 0;
        for _ in 0..runs {
            let start = Instant::now();
            let analysis = analyze(
                &registry,
                "big.md",
                Arc::clone(&text),
                &liminal_commonmark::Gfm,
                &AnalyzeOptions::default(),
            );
            best = best.min(start.elapsed());
            links = analysis.links.len();
        }
        let mb = text.len() as f64 / 1e6;
        println!(
            "{:>8} bytes ({links} links): best of {runs} {:.1} ms, {:.1} ms/MB",
            text.len(),
            best.as_secs_f64() * 1e3,
            best.as_secs_f64() * 1e3 / mb
        );
    }
}
