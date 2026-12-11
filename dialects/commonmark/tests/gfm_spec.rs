//! The bar for `gfm@0.29`: every example of the GFM 0.29 spec and of
//! cmark-gfm's extension tests renders as cmark-gfm 0.29.0.gfm.14 renders
//! it, byte for byte, through the syntax tree (`to_html_gfm`) and through
//! the graph (`pipeline::html`). The core is CommonMark 0.31.2, so where
//! the 0.29 core differs, 0.31.2's HTML is expected instead
//! ([`CORE_0_31_2`]).
//!
//! The data files are vendored from cmark-gfm's `test/spec.txt` and
//! `test/extensions.txt` at tag 0.29.0.gfm.14 by `tools/gfm-spec.py`, with
//! cmark-gfm's own HTML (`cmark_gfm`) where it differs from the spec text.
//! They are licensed CC BY-SA 4.0; see `THIRD_PARTY_NOTICES.md`.
//!
//! One test per extension. A test marked `#[ignore = "track ..."]` waits
//! for that track of `docs/build/gfm-plan.md`; the track deletes the
//! attribute when it lands.

use std::collections::{BTreeMap, BTreeSet};

use liminal_commonmark::{Gfm, Kind, Node};
use liminal_dialect::schema::check;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Registry, pipeline};
use liminal_prose::PROSE;
use serde::Deserialize;

/// One vendored GFM example.
#[derive(Deserialize)]
struct Example {
    #[serde(rename = "example")]
    number: u32,
    section: String,
    /// The extension the example belongs to, or none for a core example.
    extension: Option<String>,
    markdown: String,
    /// The spec's HTML.
    html: String,
    /// The extensions that change cmark-gfm's HTML for the example.
    needs: Vec<String>,
    /// cmark-gfm's HTML, where it differs from the spec's.
    cmark_gfm: Option<String>,
}

impl Example {
    /// What gfm must render: cmark-gfm's HTML.
    fn expected(&self) -> &str {
        self.cmark_gfm.as_deref().unwrap_or(&self.html)
    }
}

/// One CommonMark 0.31.2 example.
#[derive(Deserialize)]
struct CommonMarkExample {
    #[serde(rename = "example")]
    number: u32,
    markdown: String,
    html: String,
}

/// A CommonMark 0.31.2 example that the GFM extensions change, with
/// cmark-gfm's HTML for it.
#[derive(Deserialize)]
struct Changed {
    #[serde(rename = "example")]
    number: u32,
    needs: Vec<String>,
    cmark_gfm: String,
}

fn spec() -> Vec<Example> {
    serde_json::from_str(include_str!("data/gfm-spec-0.29.json")).expect("gfm spec parses")
}

fn extensions() -> Vec<Example> {
    serde_json::from_str(include_str!("data/gfm-extensions-0.29.json"))
        .expect("gfm extensions parse")
}

fn commonmark() -> Vec<CommonMarkExample> {
    serde_json::from_str(include_str!("data/spec-0.31.2.json")).expect("spec.json parses")
}

fn changed() -> Vec<Changed> {
    serde_json::from_str(include_str!("data/gfm-on-commonmark-0.31.2.json"))
        .expect("gfm-on-commonmark parses")
}

/// GFM 0.29 core examples whose HTML changed in CommonMark 0.30 or 0.31,
/// where 0.31.2 wins: (GFM example, the same Markdown's 0.31.2 example,
/// why they differ).
const CORE_0_31_2: &[(u32, u32, &str)] = &[
    (398, 389, NESTED_STRONG),
    (426, 417, NESTED_STRONG),
    (434, 425, NESTED_STRONG),
    (435, 426, NESTED_STRONG),
    (436, 427, NESTED_STRONG),
    (473, 464, NESTED_STRONG),
    (474, 465, NESTED_STRONG),
    (475, 466, NESTED_STRONG),
    (477, 468, NESTED_STRONG),
];

const NESTED_STRONG: &str = "CommonMark 0.30 lets strong emphasis nest directly inside \
                             strong emphasis (`<strong><strong>`); 0.29 merged the two";

/// GFM core examples (no extension tag) whose HTML an extension changes,
/// with that extension. Each runs in the extension's test, not in
/// [`core_examples`].
const CORE_NEEDS: &[(u32, &str)] = &[
    (140, "tagfilter"),
    (141, "tagfilter"),
    (142, "tagfilter"),
    (145, "tagfilter"),
    (147, "tagfilter"),
    (610, "autolink"),
    (614, "autolink"),
    (616, "autolink"),
    (619, "autolink"),
    (620, "autolink"),
];

/// The examples one test runs: from the GFM spec, from the extension
/// tests, from the core examples in [`CORE_NEEDS`], and from the
/// CommonMark 0.31.2 examples the extensions change.
struct Section {
    extension: &'static str,
    spec: &'static [u32],
    extensions: &'static [u32],
    core: &'static [u32],
    commonmark: &'static [u32],
}

const TAG_FILTER: Section = Section {
    extension: "tagfilter",
    spec: &[652],
    extensions: &[22],
    core: &[140, 141, 142, 145, 147],
    commonmark: &[170, 171, 172, 173, 176, 178],
};

const TABLES: Section = Section {
    extension: "table",
    spec: &[198, 199, 200, 201, 202, 203, 204, 205],
    extensions: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
    core: &[],
    commonmark: &[],
};

/// The spec's two task list examples are disabled upstream, because their
/// HTML is github.com's; cmark-gfm's is expected.
const TASK_LISTS: Section = Section {
    extension: "tasklist",
    spec: &[279, 280],
    extensions: &[28, 29, 30],
    core: &[],
    commonmark: &[],
};

const STRIKETHROUGH: Section = Section {
    extension: "strikethrough",
    spec: &[491, 492],
    extensions: &[17, 18],
    core: &[],
    commonmark: &[],
};

const AUTOLINKS: Section = Section {
    extension: "autolink",
    spec: &[621, 622, 623, 624, 625, 626, 627, 628, 629, 630, 631],
    extensions: &[19, 20, 21],
    core: &[610, 614, 616, 619, 620],
    commonmark: &[602, 606, 608, 611, 612],
};

const FOOTNOTES: Section = Section {
    extension: "footnotes",
    spec: &[],
    extensions: &[23, 24, 25],
    core: &[],
    commonmark: &[],
};

/// Strikethrough with autolinks, and autolinks in a table.
const INTEROP: Section = Section {
    extension: "interop",
    spec: &[],
    extensions: &[26, 27],
    core: &[],
    commonmark: &[],
};

const SECTIONS: [&Section; 7] = [
    &TAG_FILTER,
    &TABLES,
    &TASK_LISTS,
    &STRIKETHROUGH,
    &AUTOLINKS,
    &FOOTNOTES,
    &INTEROP,
];

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Gfm);
    registry
}

/// One input with the HTML it must render to.
struct Case {
    name: String,
    markdown: String,
    expected: String,
}

/// What renders differently from `expected`, through the tree or through
/// the graph, described for a failure message. The graph must also match
/// `prose@1` and leave nothing unrendered.
fn failures(registry: &Registry, cases: &[Case]) -> Vec<String> {
    let mut out = Vec::new();
    for case in cases {
        let tree = liminal_commonmark::to_html_gfm(&liminal_commonmark::parse_gfm(&case.markdown));
        let resolved = pipeline::graph(registry, &Gfm, "example.md", &case.markdown)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        let view = GraphView::new(&resolved.graph).unwrap();
        let problems = check(&view, &[&PROSE]);
        let graph = pipeline::html(registry, &Gfm, "example.md", &case.markdown)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        if tree != case.expected
            || graph.html != case.expected
            || !problems.is_empty()
            || !graph.unrendered.is_empty()
        {
            out.push(format!(
                "{}\n--- markdown\n{:?}\n--- expected\n{:?}\n--- tree\n{:?}\n--- graph\n{:?}\n\
                 --- schema problems {problems:?}, unrendered {:?}\n",
                case.name, case.markdown, case.expected, tree, graph.html, graph.unrendered
            ));
        }
    }
    out
}

fn by_number(examples: Vec<Example>) -> BTreeMap<u32, Example> {
    examples.into_iter().map(|e| (e.number, e)).collect()
}

/// The cases of one section.
fn cases(section: &Section) -> Vec<Case> {
    let spec = by_number(spec());
    let extensions = by_number(extensions());
    let commonmark: BTreeMap<u32, CommonMarkExample> =
        commonmark().into_iter().map(|e| (e.number, e)).collect();
    let changed: BTreeMap<u32, Changed> = changed().into_iter().map(|c| (c.number, c)).collect();
    let mut cases = Vec::new();
    for &n in section.spec.iter().chain(section.core) {
        let example = &spec[&n];
        cases.push(Case {
            name: format!("GFM spec example {n} ({})", example.section),
            markdown: example.markdown.clone(),
            expected: example.expected().to_owned(),
        });
    }
    for &n in section.extensions {
        let example = &extensions[&n];
        cases.push(Case {
            name: format!("extensions.txt example {n} ({})", example.section),
            markdown: example.markdown.clone(),
            expected: example.expected().to_owned(),
        });
    }
    for &n in section.commonmark {
        cases.push(Case {
            name: format!("CommonMark 0.31.2 example {n}"),
            markdown: commonmark[&n].markdown.clone(),
            expected: changed[&n].cmark_gfm.clone(),
        });
    }
    cases
}

fn run_section(section: &Section) {
    let cases = cases(section);
    let failed = failures(&registry(), &cases);
    assert!(
        failed.is_empty(),
        "{} of {} {} examples failed\n\n{}",
        failed.len(),
        cases.len(),
        section.extension,
        failed.join("\n")
    );
}

/// The section lists above are the vendored data's, so a regenerated data
/// file that moves an example fails here rather than silently.
#[test]
fn sections_match_the_data() {
    let spec = spec();
    let extensions = extensions();
    assert_eq!(spec.len(), 672);
    assert_eq!(extensions.len(), 30);
    let core_needs: BTreeMap<u32, &str> = CORE_NEEDS.iter().copied().collect();
    for example in &spec {
        let needs: BTreeSet<&str> = example.needs.iter().map(String::as_str).collect();
        match &example.extension {
            None => match core_needs.get(&example.number) {
                Some(&extension) => assert_eq!(needs, BTreeSet::from([extension])),
                None => assert!(needs.is_empty(), "spec {}: {needs:?}", example.number),
            },
            Some(extension) => {
                let section = SECTIONS
                    .iter()
                    .find(|s| s.extension == extension)
                    .unwrap_or_else(|| panic!("no section for {extension}"));
                assert!(
                    section.spec.contains(&example.number),
                    "spec {}",
                    example.number
                );
            }
        }
    }
    for example in &extensions {
        let extension = example
            .extension
            .as_deref()
            .expect("every one has a section");
        let section = SECTIONS.iter().find(|s| s.extension == extension).unwrap();
        assert!(
            section.extensions.contains(&example.number),
            "extensions {}",
            example.number
        );
    }
    for section in SECTIONS {
        for n in section.core {
            assert_eq!(core_needs.get(n), Some(&section.extension), "core {n}");
        }
        let changed: BTreeSet<u32> = changed()
            .iter()
            .filter(|c| c.needs.iter().any(|x| x == section.extension))
            .map(|c| c.number)
            .collect();
        assert_eq!(
            changed,
            section.commonmark.iter().copied().collect(),
            "{}",
            section.extension
        );
    }
    let listed: usize = SECTIONS.iter().map(|s| s.spec.len()).sum();
    assert_eq!(
        listed + 648,
        spec.len(),
        "every tagged example is in a section"
    );
    let listed: usize = SECTIONS.iter().map(|s| s.extensions.len()).sum();
    assert_eq!(listed, extensions.len());
}

/// The 648 core examples of the GFM spec, less those an extension changes
/// ([`CORE_NEEDS`]). The examples where gfm differs from cmark-gfm are
/// exactly [`CORE_0_31_2`], and each renders CommonMark 0.31.2's HTML.
#[test]
fn core_examples() {
    let registry = registry();
    let commonmark: BTreeMap<u32, CommonMarkExample> =
        commonmark().into_iter().map(|e| (e.number, e)).collect();
    let newer: BTreeMap<u32, (u32, &str)> = CORE_0_31_2
        .iter()
        .map(|&(gfm, commonmark, why)| (gfm, (commonmark, why)))
        .collect();
    let needs: BTreeSet<u32> = CORE_NEEDS.iter().map(|&(n, _)| n).collect();
    let mut cases = Vec::new();
    let mut differ = BTreeSet::new();
    for example in spec() {
        if example.extension.is_some() || needs.contains(&example.number) {
            continue;
        }
        let as_cmark_gfm = Case {
            name: format!("GFM spec example {} ({})", example.number, example.section),
            markdown: example.markdown.clone(),
            expected: example.expected().to_owned(),
        };
        if failures(&registry, std::slice::from_ref(&as_cmark_gfm)).is_empty() {
            continue;
        }
        differ.insert(example.number);
        match newer.get(&example.number) {
            Some(&(number, why)) => {
                let newer = &commonmark[&number];
                assert_eq!(newer.markdown, example.markdown, "{number}");
                assert_ne!(newer.html, example.expected(), "{number}");
                cases.push(Case {
                    name: format!(
                        "{} as CommonMark 0.31.2 example {number}: {why}",
                        as_cmark_gfm.name
                    ),
                    markdown: example.markdown,
                    expected: newer.html.clone(),
                });
            }
            None => cases.push(as_cmark_gfm),
        }
    }
    let failed = failures(&registry, &cases);
    assert!(
        failed.is_empty(),
        "{} core examples failed\n\n{}",
        failed.len(),
        failed.join("\n")
    );
    assert_eq!(
        differ,
        newer.keys().copied().collect(),
        "the core examples where gfm differs from cmark-gfm"
    );
}

/// The 652 CommonMark 0.31.2 examples read as GFM render the spec's HTML,
/// less the 11 the extensions change, which their extensions' tests run.
#[test]
fn commonmark_examples_read_as_gfm() {
    let changed: BTreeSet<u32> = changed().iter().map(|c| c.number).collect();
    assert_eq!(changed.len(), 11);
    let examples = commonmark();
    assert_eq!(examples.len(), 652);
    let cases: Vec<Case> = examples
        .into_iter()
        .filter(|e| !changed.contains(&e.number))
        .map(|e| Case {
            name: format!("CommonMark 0.31.2 example {}", e.number),
            markdown: e.markdown,
            expected: e.html,
        })
        .collect();
    let failed = failures(&registry(), &cases);
    assert!(
        failed.is_empty(),
        "{} of {} examples failed\n\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}

#[test]
fn tag_filter() {
    run_section(&TAG_FILTER);
}

#[test]
#[ignore = "track blocks"]
fn tables() {
    run_section(&TABLES);
}

#[test]
#[ignore = "track blocks"]
fn task_lists() {
    run_section(&TASK_LISTS);
}

#[test]
#[ignore = "track inlines"]
fn strikethrough() {
    run_section(&STRIKETHROUGH);
}

#[test]
#[ignore = "track inlines"]
fn autolinks() {
    run_section(&AUTOLINKS);
}

#[test]
#[ignore = "track render (needs blocks and inlines)"]
fn footnotes() {
    run_section(&FOOTNOTES);
}

#[test]
#[ignore = "track inlines (needs blocks)"]
fn interop() {
    run_section(&INTEROP);
}

/// Every GFM input the tests have: the spec's and the extension tests'
/// examples, and the CommonMark examples.
fn every_markdown() -> Vec<String> {
    let mut all: Vec<String> = spec().into_iter().map(|e| e.markdown).collect();
    all.extend(extensions().into_iter().map(|e| e.markdown));
    all.extend(commonmark().into_iter().map(|e| e.markdown));
    all
}

/// Every node's range lies inside the source and children lie inside their
/// parent. Siblings are in source order, except the footnotes, which the
/// parser moves to the end of the document in number order.
#[test]
fn every_span_is_inside_its_parent_and_in_order() {
    fn check(node: &Node, source: &str) {
        assert!(
            node.span.start <= node.span.end && node.span.end <= source.len(),
            "{:?} outside source {source:?}",
            node.span
        );
        let mut previous = node.span.start;
        for child in &node.children {
            let in_order = child.span.start >= previous
                || matches!(child.kind, Kind::Footnotes)
                || matches!(node.kind, Kind::Footnotes);
            assert!(
                in_order && child.span.end <= node.span.end,
                "child {} {:?} escapes parent {} {:?} or precedes {previous} in {source:?}\n{}",
                child.kind.name(),
                child.span,
                node.kind.name(),
                node.span,
                liminal_commonmark::outline(node)
            );
            previous = previous.max(child.span.start);
            check(child, source);
        }
    }
    for markdown in every_markdown() {
        check(&liminal_commonmark::parse_gfm(&markdown), &markdown);
    }
}

/// Cut and splice the examples at character boundaries: the parser must
/// accept any text, keep its spans valid, and lower without error, and the
/// graph renders what the tree renders.
#[test]
fn truncated_and_spliced_examples_parse_lower_and_render() {
    let registry = registry();
    let mut examples: Vec<String> = spec().into_iter().map(|e| e.markdown).collect();
    examples.extend(extensions().into_iter().map(|e| e.markdown));
    let basis = |text: &str| liminal_hir::SourceBasis {
        source: liminal_id::SourceId::from_name("example"),
        content_hash: liminal_id::ContentHash::of(text.as_bytes()),
    };
    let mut checked = 0;
    for (index, text) in examples.iter().enumerate() {
        let other = &examples[(index * 7 + 3) % examples.len()];
        // Every third boundary keeps the run time reasonable in debug builds.
        for (at, _) in text.char_indices().step_by(3) {
            for input in [
                text[..at].to_owned(),
                format!("{}{}", &text[at..], other),
                format!("> - \u{e9}\t{}\r\n{}\0", &text[at..], &text[..at]),
                format!("---\ntitle: {}\n---\n{}", &text[..at], &text[at..]),
            ] {
                let tree = liminal_commonmark::parse_gfm(&input);
                assert!(tree.span.end <= input.len());
                let html = liminal_commonmark::to_html_gfm(&tree);
                liminal_commonmark::lower_gfm(&tree, basis(&input), input.len() as u64)
                    .unwrap_or_else(|error| panic!("{error} for {input:?}"));
                let graph = pipeline::html(&registry, &Gfm, "example.md", &input)
                    .unwrap_or_else(|error| panic!("{error} for {input:?}"));
                assert_eq!(graph.html, html, "for {input:?}");
                checked += 1;
            }
        }
    }
    assert!(checked > 10_000, "{checked}");
}
