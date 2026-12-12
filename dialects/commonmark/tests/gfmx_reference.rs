//! `gfmx@1` against pandoc 3.11, the superset's reference reader. Each
//! vendored example holds pandoc's normal form of its Markdown
//! (`tools/gfmx-reference.py vendor` made it), and lim's normal form of
//! its graph (`tests/support/gfmx_norm.rs`) must equal it, or the
//! hand-checked form a case gives where lim deliberately reads otherwise
//! (section 3.3 of `docs/build/superset-plan.md`).
//!
//! The data: `tests/data/gfmx-cmx-0.2.8.json`, the examples of
//! commonmark-extensions 0.2.8 (pandoc 3.11's Markdown library) for each
//! extension the superset takes, and `tests/data/gfmx-cases.json`, this
//! project's cases from `tests/data/gfmx-cases.md`.
//!
//! One test per upstream file and per case section. A test whose syntax a
//! track of the plan has yet to build is ignored with that track's name;
//! the track removes the `ignore`. Only the `gfm` cases, which use none of
//! the new syntax, run now: they show that the two normalisers agree.

#[path = "support/gfmx_norm.rs"]
mod gfmx_norm;

use std::collections::BTreeSet;

use liminal_commonmark::Gfmx;
use serde::Deserialize;
use serde_json::Value;

/// An example of commonmark-extensions' tests.
#[derive(Deserialize)]
struct Upstream {
    file: String,
    example: u32,
    start_line: u32,
    markdown: String,
    pandoc: Value,
}

/// One of this project's cases.
#[derive(Deserialize)]
struct Case {
    section: String,
    example: u32,
    start_line: u32,
    markdown: String,
    pandoc: Value,
    /// Why lim reads it otherwise than pandoc, if it does.
    deviation: Option<String>,
    /// lim's normal form, when it deviates.
    lim: Option<Value>,
}

fn upstream() -> Vec<Upstream> {
    serde_json::from_str(include_str!("data/gfmx-cmx-0.2.8.json")).expect("upstream examples")
}

fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("data/gfmx-cases.json")).expect("cases")
}

/// The examples of `attributes.md` that put attributes on inlines (track
/// `inlines`), and the one that puts them on a link reference definition,
/// which needs both tracks. The rest put them on blocks (track `blocks`).
const ATTRIBUTES_ON_INLINES: &[u32] = &[12, 13, 14, 22, 23, 24, 25, 26];
const ATTRIBUTES_ON_REFERENCES: &[u32] = &[21];

/// Upstream examples lim deliberately reads otherwise than pandoc, as
/// `(file, example, deviation of section 3.3 of the plan)`. The examples
/// that fail must be exactly these. A track adds an entry only with a
/// case in `gfmx-cases.md` that pins what lim reads instead.
const NOT_FOLLOWED: &[(&str, u32, u32)] = &[];

/// Whether an upstream example belongs to the test for `group`.
fn in_group(example: &Upstream, group: &str) -> bool {
    let attributes = example.file == "attributes.md";
    let on_inlines = ATTRIBUTES_ON_INLINES.contains(&example.example);
    let on_references = ATTRIBUTES_ON_REFERENCES.contains(&example.example);
    match group {
        "attributes on blocks" => attributes && !on_inlines && !on_references,
        "attributes on inlines" => attributes && on_inlines,
        "attributes on references" => attributes && on_references,
        file => example.file == file,
    }
}

/// The groups of upstream examples, one test each.
const GROUPS: &[&str] = &[
    "attributes on blocks",
    "attributes on inlines",
    "attributes on references",
    "fenced_divs.md",
    "bracketed_spans.md",
    "definition_lists.md",
    "math.md",
    "alerts.md",
];

/// lim's normal form of `markdown`, as JSON text, or the error.
fn lim(markdown: &str) -> String {
    match gfmx_norm::normal_form(&Gfmx, markdown) {
        Ok(form) => serde_json::to_string(&form).expect("JSON"),
        Err(error) => format!("error: {error}"),
    }
}

fn check_upstream(group: &str) {
    let examples: Vec<Upstream> = upstream()
        .into_iter()
        .filter(|example| in_group(example, group))
        .collect();
    assert!(!examples.is_empty(), "no examples in {group}");
    let mut failed = BTreeSet::new();
    let mut report = Vec::new();
    for example in &examples {
        let ours = lim(&example.markdown);
        let theirs = serde_json::to_string(&example.pandoc).expect("JSON");
        if ours != theirs {
            failed.insert((example.file.clone(), example.example));
            report.push(format!(
                "{} example {} (line {}) {:?}\n  pandoc {theirs}\n  lim    {ours}",
                example.file, example.example, example.start_line, example.markdown
            ));
        }
    }
    let expected: BTreeSet<(String, u32)> = NOT_FOLLOWED
        .iter()
        .map(|&(file, example, _)| (file.to_owned(), example))
        .filter(|(file, example)| {
            examples
                .iter()
                .any(|e| &e.file == file && e.example == *example)
        })
        .collect();
    assert!(
        failed == expected,
        "{group}: {} of {} examples differ; expected exactly {expected:?}\n\n{}",
        failed.len(),
        examples.len(),
        report.join("\n")
    );
}

fn check_cases(section: &str) {
    let cases: Vec<Case> = cases()
        .into_iter()
        .filter(|case| case.section == section)
        .collect();
    assert!(!cases.is_empty(), "no cases in {section}");
    let mut report = Vec::new();
    for case in &cases {
        let expected = case.lim.as_ref().unwrap_or(&case.pandoc);
        let ours = lim(&case.markdown);
        let theirs = serde_json::to_string(expected).expect("JSON");
        if ours != theirs {
            let whose = if case.deviation.is_some() {
                "expected (deviation)"
            } else {
                "pandoc"
            };
            report.push(format!(
                "{section} case {} (line {}) {:?}\n  {whose} {theirs}\n  lim    {ours}",
                case.example, case.start_line, case.markdown
            ));
        }
    }
    assert!(
        report.is_empty(),
        "{section}: {} of {} cases differ\n\n{}",
        report.len(),
        cases.len(),
        report.join("\n")
    );
}

#[test]
fn gfm_cases() {
    check_cases("gfm");
}

#[test]
#[ignore = "track blocks"]
fn block_cases() {
    check_cases("blocks");
}

#[test]
#[ignore = "track inlines"]
fn inline_cases() {
    check_cases("inlines");
}

#[test]
#[ignore = "track blocks"]
fn upstream_attributes_on_blocks() {
    check_upstream("attributes on blocks");
}

#[test]
#[ignore = "track inlines"]
fn upstream_attributes_on_inlines() {
    check_upstream("attributes on inlines");
}

#[test]
#[ignore = "tracks blocks and inlines"]
fn upstream_attributes_on_references() {
    check_upstream("attributes on references");
}

#[test]
#[ignore = "track blocks"]
fn upstream_fenced_divs() {
    check_upstream("fenced_divs.md");
}

#[test]
#[ignore = "track inlines"]
fn upstream_bracketed_spans() {
    check_upstream("bracketed_spans.md");
}

#[test]
#[ignore = "track blocks"]
fn upstream_definition_lists() {
    check_upstream("definition_lists.md");
}

#[test]
#[ignore = "track inlines"]
fn upstream_math() {
    check_upstream("math.md");
}

#[test]
#[ignore = "track blocks"]
fn upstream_alerts() {
    check_upstream("alerts.md");
}

/// Every example and case belongs to exactly one test, the data has the
/// counts the plan gives, and every entry of `NOT_FOLLOWED` names an
/// example that exists.
#[test]
fn sections_match_the_data() {
    let upstream = upstream();
    assert_eq!(upstream.len(), 90);
    for example in &upstream {
        let groups = GROUPS
            .iter()
            .filter(|group| in_group(example, group))
            .count();
        assert_eq!(
            groups, 1,
            "{} example {} is in {groups} groups",
            example.file, example.example
        );
    }
    for &(file, number, deviation) in NOT_FOLLOWED {
        assert!(
            upstream
                .iter()
                .any(|e| e.file == file && e.example == number),
            "NOT_FOLLOWED names {file} example {number}, which does not exist"
        );
        assert!(
            (1..=5).contains(&deviation),
            "{file} {number}: deviation {deviation}"
        );
    }
    let cases = cases();
    assert_eq!(cases.len(), 30);
    let sections: BTreeSet<&str> = cases.iter().map(|case| case.section.as_str()).collect();
    assert_eq!(sections, BTreeSet::from(["blocks", "gfm", "inlines"]));
    for case in &cases {
        assert_eq!(
            case.deviation.is_some(),
            case.lim.is_some(),
            "{} case {}: a deviation needs lim's form and a reason",
            case.section,
            case.example
        );
    }
}
