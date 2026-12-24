//! A query, as `lim query`, a `lim-query` block and the language server's
//! `liminal.query` read it: parsed, then run over a small workspace of
//! `gfmx@1` pages, and written in a `lim-query` block of a page analysed
//! with its body rendered.
//!
//! The input is the query's text.
//!
//! Checks:
//! - parsing never panics, and gives the same answer twice;
//! - an error's place is a slice of the query, and its message and hint
//!   are not empty;
//! - a query that parses runs without a panic, finds no more than its
//!   `limit:`, and finds only elements of the workspace's files;
//! - in a page, a block whose query does not parse is a problem whose range
//!   is a slice of the page, and one that parses is marked in the body's
//!   HTML, at the code block it replaces.

#![no_main]

use std::cell::RefCell;
use std::sync::Arc;

use libfuzzer_sys::fuzz_target;
use liminal_commonmark::{Gfm, Gfmx};
use liminal_dialect::Dialect as _;
use liminal_dialect::html::SiteOptions;
use liminal_fuzz::registry;
use liminal_workspace::{AnalyzeOptions, Query, Render, Workspace, WorkspaceOptions, analyze};

/// The pages the queries run over: headings with attributes, tasks, spans,
/// divs and links between the pages.
const PAGES: [(&str, &str); 3] = [
    (
        "notes.md",
        "# Notes {.log}\n\n## Fix login {.task status=open due=2026-12-30 estimate=3}\n\n\
         See [the plan](sub/plan.md#steps).\n\n- [ ] Write the tests {#tests}\n- [x] Read\n\n\
         {.quote author=\"Ann Lee\"}\nA paragraph with [a span]{.term #span} in it.\n\n\
         ::: {.note}\nA note with `code`{.cmd}.\n:::\n\n## Ship it {.task status=done estimate=10}\n",
    ),
    (
        "sub/plan.md",
        "# Plan\n\n## Steps {.task status=open}\n\n1. [Fix login](../notes.md#fix-login)\n\
         2. [ ] Ünïcode task {due=2027-01-01}\n",
    ),
    ("other.txt", "Plain text, with no elements but its file.\n"),
];

thread_local! {
    static WORKSPACE: RefCell<Option<Workspace>> = const { RefCell::new(None) };
}

/// Run `query` over the pages, and check what it finds.
fn run(query: &Query) {
    WORKSPACE.with(|cell| {
        let mut cell = cell.borrow_mut();
        let workspace = cell.get_or_insert_with(|| {
            let mut workspace =
                Workspace::new(liminal_workspace::dialects(), WorkspaceOptions::default());
            workspace.read_as(Gfm.id(), &Gfmx);
            workspace.load(
                PAGES
                    .iter()
                    .map(|(name, text)| ((*name).to_owned(), Arc::from(*text)))
                    .collect(),
            );
            workspace
        });
        let found = query.run(workspace);
        if let Some(limit) = query.limit() {
            assert!(
                found.len() <= limit,
                "{} found past limit:{limit}",
                found.len()
            );
        }
        for found in &found {
            let file = workspace
                .file(&found.file.name)
                .expect("a file of the workspace");
            assert!(
                file.elements.iter().any(|element| element == found.element),
                "an element not of {}",
                file.name
            );
        }
    });
}

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    let parsed = Query::parse(&text);
    assert_eq!(parsed, Query::parse(&text), "parsed twice, differently");
    match &parsed {
        Ok(query) => run(query),
        Err(error) => {
            assert!(error.at.start <= error.at.end, "{error:?}");
            assert!(
                text.get(error.at.clone()).is_some(),
                "{error:?} in {text:?}"
            );
            assert!(
                !error.message.is_empty() && !error.hint.is_empty(),
                "{error:?}"
            );
            assert!(error.column(&text) >= 1);
        }
    }
    // The query in a block of a page.
    // A fence longer than any run of backticks in the query, so no line of
    // it closes the block.
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    let page = format!("# Q\n\n{fence}lim-query\n{text}\n{fence}\n");
    let options = AnalyzeOptions {
        render: Render::Body(SiteOptions::ALL),
        ..AnalyzeOptions::default()
    };
    let analysis = analyze(
        registry(),
        "q.md",
        Arc::from(page.as_str()),
        &Gfmx,
        &options,
    );
    for problem in &analysis.problems {
        if let Some(span) = &problem.span {
            assert!(
                page.get(span.range.clone()).is_some(),
                "{problem:?} in {page:?}"
            );
        }
    }
    let body = analysis.body.as_ref().expect("a rendered body");
    for (range, block) in &body.queries {
        assert!(body.html.get(range.clone()).is_some(), "{range:?}");
        assert!(
            body.html[range.clone()].starts_with("<pre"),
            "{:?}",
            &body.html[range.clone()]
        );
        assert!(analysis.query_blocks[*block].query.is_ok());
    }
});
