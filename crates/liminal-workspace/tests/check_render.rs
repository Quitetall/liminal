//! `lim check` renders a page only to find the problems rendering finds,
//! and only a page that may have one ([`Render::Problems`]): its problems
//! are those of the page rendered as `lim build` renders it.

mod common;

use std::sync::Arc;

use liminal_cir::view::GraphView;
use liminal_dialect::html::{SiteOptions, may_warn};
use liminal_dialect::{Code, Dialect, Problem};
use liminal_workspace::{AnalyzeOptions, Render, analyze};

/// TeX that is not rendered as math: it defines a macro.
const BAD: &str = r"\def\x{1}\x";

fn problems(dialect: &'static dyn Dialect, text: &str, render: Render) -> Vec<Problem> {
    let options = AnalyzeOptions {
        render,
        ..AnalyzeOptions::default()
    };
    analyze(
        &common::registry(),
        "page.md",
        Arc::from(text),
        dialect,
        &options,
    )
    .problems
}

/// Whether the page `text` may warn when it is rendered.
fn page_may_warn(dialect: &'static dyn Dialect, text: &str) -> bool {
    let registry = common::registry();
    let options = AnalyzeOptions {
        keep_graph: true,
        ..AnalyzeOptions::default()
    };
    let file = analyze(&registry, "page.md", Arc::from(text), dialect, &options);
    let graph = file.graph.expect("a graph");
    let view = GraphView::new(&graph).expect("a view");
    let document = view.document_at("page.md").expect("a document");
    may_warn(&registry, document)
}

#[test]
fn a_check_finds_the_math_a_build_cannot_render_wherever_it_is() {
    let pages = [
        format!("${BAD}$\n"),
        format!("$${BAD}$$\n"),
        format!("# A ${BAD}$ heading\n"),
        format!("- an item ${BAD}$\n"),
        format!("> quoted ${BAD}$\n"),
        format!("| a |\n| - |\n| ${BAD}$ |\n"),
        format!("[a ${BAD}$ link](b.md)\n"),
        format!("Text.[^n]\n\n[^n]: A note ${BAD}$\n"),
        format!("Term\n: ${BAD}$\n"),
        format!("::: note\n${BAD}$\n:::\n"),
        format!("```math\n{BAD}\n```\n"),
        format!("```math {{.wide}}\n{BAD}\n```\n"),
        format!("> ```math\n> {BAD}\n> ```\n"),
    ];
    for page in &pages {
        for site in [SiteOptions::ALL, SiteOptions::default()] {
            let built = problems(&liminal_commonmark::Gfmx, page, Render::Body(site));
            assert!(
                built.iter().any(|p| p.code == Code::MathNotRendered),
                "a build of {page:?} finds the math: {built:?}"
            );
            let checked = problems(&liminal_commonmark::Gfmx, page, Render::Problems(site));
            assert_eq!(checked, built, "{page:?}");
        }
        assert!(page_may_warn(&liminal_commonmark::Gfmx, page), "{page:?}");
    }
}

#[test]
fn a_page_with_no_math_is_not_rendered_to_be_checked() {
    let pages = [
        "# Title\n\nText with `code`, *emphasis* and a [link](b.md).\n",
        "```rust\nfn main() {}\n```\n",
        "```mathematics\nnot math\n```\n",
        "| a | b |\n| - | - |\n| 1 | 2 |\n",
        "Text.[^n]\n\n[^n]: A note.\n",
    ];
    for page in pages {
        assert!(!page_may_warn(&liminal_commonmark::Gfmx, page), "{page:?}");
        let built = problems(
            &liminal_commonmark::Gfmx,
            page,
            Render::Body(SiteOptions::ALL),
        );
        let checked = problems(
            &liminal_commonmark::Gfmx,
            page,
            Render::Problems(SiteOptions::ALL),
        );
        assert_eq!(checked, built, "{page:?}");
    }
}

#[test]
fn data_and_chess_pages_are_not_rendered_to_be_checked() {
    assert!(!page_may_warn(
        &liminal_data::Json,
        r#"{"title": "A", "rows": [1, 2.5, "three", null]}"#
    ));
    assert!(!page_may_warn(&liminal_data::Csv, "a,b\n1,2\n"));
    assert!(!page_may_warn(
        &liminal_chess::Pgn,
        "[Event \"A\"]\n\n1. e4 e5 2. Nf3 *\n"
    ));
}

#[test]
fn a_check_keeps_no_body() {
    let options = AnalyzeOptions {
        render: Render::Problems(SiteOptions::ALL),
        ..AnalyzeOptions::default()
    };
    let text = format!("${BAD}$\n");
    let file = analyze(
        &common::registry(),
        "page.md",
        Arc::from(text.as_str()),
        &liminal_commonmark::Gfmx,
        &options,
    );
    assert!(file.body.is_none());
}

/// The problems of the data file `text`, read whole or, past `bare_over`
/// bytes, only for its diagnostics.
fn data_problems(
    dialect: &'static dyn Dialect,
    text: &str,
    bare_over: Option<usize>,
) -> (Vec<Problem>, bool) {
    let options = AnalyzeOptions {
        render: Render::Problems(SiteOptions::ALL),
        bare_data_over: bare_over,
        keep_graph: true,
        ..AnalyzeOptions::default()
    };
    let file = analyze(
        &common::registry(),
        "data.json",
        Arc::from(text),
        dialect,
        &options,
    );
    (file.problems, file.graph.is_some())
}

#[test]
fn a_large_data_file_is_read_for_its_diagnostics_alone() {
    let files: [(&'static dyn Dialect, &str); 5] = [
        (
            &liminal_data::Json,
            r#"{"title": "A", "rows": [1, 2.5, "three", null]}"#,
        ),
        (
            &liminal_data::Json,
            "{\"a\": NaN, \"b\": [1, 2,], // a comment\n}",
        ),
        (&liminal_data::Json, "[1, 2] trailing"),
        (&liminal_data::Csv, "a,b\n1,2\n3\n4,5,6\n"),
        (&liminal_data::Csv, "a,\"b\n1,2\n"),
    ];
    for (dialect, text) in files {
        let (whole, kept) = data_problems(dialect, text, None);
        assert!(kept, "{text:?} read whole keeps its graph");
        let (bare, kept) = data_problems(dialect, text, Some(0));
        assert_eq!(bare, whole, "{text:?}");
        assert!(!kept, "{text:?} read bare keeps no graph");
        let (under, kept) = data_problems(dialect, text, Some(text.len()));
        assert_eq!(under, whole, "{text:?}");
        assert!(kept, "{text:?} no longer than the limit is read whole");
    }
    // Not data: a page is read whole, however long.
    let (_, kept) = {
        let options = AnalyzeOptions {
            bare_data_over: Some(0),
            keep_graph: true,
            ..AnalyzeOptions::default()
        };
        let file = analyze(
            &common::registry(),
            "page.md",
            Arc::from("# A page\n"),
            &liminal_commonmark::Gfm,
            &options,
        );
        (file.problems, file.graph.is_some())
    };
    assert!(kept, "a Markdown page is never read bare");
}
