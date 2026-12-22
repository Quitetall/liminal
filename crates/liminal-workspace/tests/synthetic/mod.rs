//! A synthetic workspace of 1,000 Markdown pages of about 2.7 KB each, in
//! 20 directories, for timing runs, and the tools to time them: shared by
//! this crate's bench and `lim`'s.

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const FILES: usize = 1_000;
pub(crate) const SECTIONS: usize = 20;

/// A small deterministic random number generator.
pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % n
    }
}

pub(crate) fn name(page: usize) -> String {
    format!("sec{}/page{page}.md", page % SECTIONS)
}

/// A link from `from` to page `to`, in one of several styles.
pub(crate) fn link(random: &mut Random, from: usize, to: usize) -> String {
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
pub(crate) fn page(page: usize) -> String {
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

pub(crate) fn pages() -> Vec<(String, Arc<str>)> {
    (0..FILES).map(|n| (name(n), Arc::from(page(n)))).collect()
}

/// A field of `/proc/self/status`, in bytes.
pub(crate) fn status(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with(field))?;
    let kb: usize = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

/// Reset the peak resident size to the present one.
pub(crate) fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

pub(crate) fn ms(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1_000.0)
}

pub(crate) fn best<T>(runs: usize, mut f: impl FnMut() -> T) -> (Duration, T) {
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
