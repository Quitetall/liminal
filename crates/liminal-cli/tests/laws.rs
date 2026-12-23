//! Laws across every dialect `lim` registers.
//!
//! - Every dialect renders from the graph and can be written from it: it has
//!   a schema and an emitter. Nothing is left on a syntax-tree path.
//! - The kind names of all their schemas have distinct kind ids.
//! - CommonMark → Org → CommonMark: for every example of the CommonMark
//!   specification whose conversion to Org loses nothing, the CommonMark
//!   written back from the Org text renders the specification's HTML. The
//!   number of such examples was measured once and is pinned as
//!   [`MD_ORG_MD_MIN`]; it may grow but never shrink.
//! - Org → CommonMark → Org: for each section of the Org corpus where
//!   neither conversion loses anything, the Org written back is the
//!   section's canonical Org text. The number of such sections is pinned
//!   as [`ORG_MD_ORG_MIN`].
//! - Plain text → CommonMark: for any string, the CommonMark written from
//!   its text graph renders the same HTML as the text (a property test).
//! - CSV ↔ JSON through `convert_file`, as `lim convert` runs it.
//!
//! `dialects/commonmark/tests/data/spec-0.31.2.json` is the specification's
//! own example file (<https://spec.commonmark.org/0.31.2/spec.json>), by
//! John MacFarlane, licensed CC BY-SA 4.0. See `THIRD_PARTY_NOTICES.md`.

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::{CompileTarget, compile_file, convert_file, dialects};
use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{Loss, convert};
use liminal_dialect::schema::check_kind_ids;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_org::Org;
use liminal_plaintext::Text;
use proptest::prelude::*;

/// The number of specification examples that go to Org and back to
/// CommonMark with no loss either way, as measured when the law was
/// written. It may never decrease.
///
/// It was 464 until the Org reader counted U+00A0 beside a marker as
/// whitespace, as Emacs does: example 333 (`` `\u{a0}b\u{a0}` ``) was
/// written `~\u{a0}b\u{a0}~`, which Emacs does not read as code, so it is
/// now reported as a loss.
const MD_ORG_MD_MIN: usize = 463;

/// Org corpus sections where a list follows another `-` list. CommonMark
/// writes the second list with `*` bullets, since `-` would continue the
/// first, and declares no loss, though the list's `marker` changes; the Org
/// written back then has `*` bullets. The law holds for these sections
/// once those bullets are read as `-`. When the CommonMark emitter keeps
/// the marker or reports its change, this list must go.
const CHANGED_MARKER: &[&str] = &["dialects/org/tests/data/lists.org section 0"];

/// The number of Org corpus sections (see [`org_sections`]) that go to
/// CommonMark and back with no loss either way, as measured when the law
/// was written. It may never decrease.
const ORG_MD_ORG_MIN: usize = 4;

const ORG_CORPUS: &[(&str, &str)] = &[
    (
        "examples/org/notes.org",
        include_str!("../../../examples/org/notes.org"),
    ),
    (
        "dialects/org/tests/data/lists.org",
        include_str!("../../../dialects/org/tests/data/lists.org"),
    ),
    (
        "dialects/org/tests/data/markup.org",
        include_str!("../../../dialects/org/tests/data/markup.org"),
    ),
    (
        "dialects/org/tests/data/structure.org",
        include_str!("../../../dialects/org/tests/data/structure.org"),
    ),
];

fn example(name: &str) -> Utf8PathBuf {
    Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

/// The specification's examples as `(number, markdown, html)`.
fn spec_examples() -> Vec<(u64, String, String)> {
    let examples: serde_json::Value = serde_json::from_str(include_str!(
        "../../../dialects/commonmark/tests/data/spec-0.31.2.json"
    ))
    .expect("spec.json parses");
    examples
        .as_array()
        .expect("an array of examples")
        .iter()
        .map(|example| {
            (
                example["example"].as_u64().expect("a number"),
                example["markdown"].as_str().expect("markdown").to_owned(),
                example["html"].as_str().expect("html").to_owned(),
            )
        })
        .collect()
}

/// `source`, read by `from`, written by `to`'s emitter, with its losses.
fn convert_text(
    registry: &Registry,
    from: &'static dyn Dialect,
    source: &str,
    to: &dyn Dialect,
) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, from, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, to).expect("an emitter")
}

/// `source`, read by `dialect`, rendered from its graph.
fn html(registry: &Registry, dialect: &'static dyn Dialect, source: &str) -> String {
    let page = pipeline::html(registry, dialect, "input", source)
        .unwrap_or_else(|error| panic!("{error} for {source:?}"));
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    page.html
}

#[test]
fn every_dialect_has_a_schema_and_an_emitter() {
    let registry = dialects();
    assert!(!registry.all().is_empty());
    for dialect in registry.all() {
        assert!(
            !dialect.schemas().is_empty(),
            "{} has no schema, so it cannot render from the graph",
            dialect.id()
        );
        assert!(
            registry.primary_schema(*dialect).is_some(),
            "{}",
            dialect.id()
        );
        assert!(
            dialect.emitter().is_some(),
            "{} has no emitter",
            dialect.id()
        );
    }
    let fallback = registry.fallback().expect("a fallback dialect");
    assert!(!fallback.schemas().is_empty());
}

#[test]
fn kind_ids_are_distinct_across_the_registry() {
    let registry = dialects();
    assert_eq!(check_kind_ids(registry.schemas()), Ok(()));
}

#[test]
fn commonmark_through_org_and_back_renders_the_spec_html() {
    let registry = dialects();
    let examples = spec_examples();
    assert_eq!(examples.len(), 652);
    let mut lossless = 0;
    let mut failed = Vec::new();
    let mut details = Vec::new();
    for (number, markdown, expected) in &examples {
        let (org, losses) = convert_text(&registry, &CommonMark, markdown, &Org);
        if !losses.is_empty() {
            continue;
        }
        let (back, losses) = convert_text(&registry, &Org, &org, &CommonMark);
        if !losses.is_empty() {
            continue;
        }
        lossless += 1;
        let actual = html(&registry, &CommonMark, &back);
        if &actual != expected {
            failed.push(*number);
            details.push(format!(
                "example {number}\n--- markdown\n{markdown:?}\n--- org\n{org:?}\n\
                 --- back\n{back:?}\n--- expected\n{expected:?}\n--- actual\n{actual:?}\n"
            ));
        }
    }
    eprintln!(
        "{lossless} of {} examples go to Org and back with no loss",
        examples.len()
    );
    assert!(
        failed.is_empty(),
        "{} examples render differently after Org: {failed:?}\n\n{}",
        failed.len(),
        details.join("\n")
    );
    assert!(
        lossless >= MD_ORG_MD_MIN,
        "{lossless} lossless examples, fewer than the pinned {MD_ORG_MD_MIN}"
    );
}

/// The Org corpus cut into sections: the text before the first heading,
/// then each heading with what follows it up to the next heading. Most
/// files use something CommonMark cannot carry (tags, TODO keywords,
/// strike-through, underline) somewhere; cut up, the other sections still
/// test the law.
fn org_sections() -> Vec<(String, String)> {
    let mut sections = Vec::new();
    for (name, source) in ORG_CORPUS {
        let mut current = String::new();
        let mut index = 0;
        for line in source.split_inclusive('\n') {
            let stars = line.bytes().take_while(|&b| b == b'*').count();
            let heading = stars > 0 && line.as_bytes().get(stars) == Some(&b' ');
            if heading && !current.is_empty() {
                sections.push((
                    format!("{name} section {index}"),
                    std::mem::take(&mut current),
                ));
                index += 1;
            }
            current.push_str(line);
        }
        if !current.is_empty() {
            sections.push((format!("{name} section {index}"), current));
        }
    }
    sections
}

#[test]
fn org_through_commonmark_and_back_is_canonical() {
    let registry = dialects();
    let sections = org_sections();
    let mut lossless = 0;
    for (name, source) in &sections {
        let (canonical, losses) = convert_text(&registry, &Org, source, &Org);
        assert!(losses.is_empty(), "{name}: {losses:?}");
        let (markdown, losses) = convert_text(&registry, &Org, source, &CommonMark);
        if !losses.is_empty() {
            continue;
        }
        let (back, losses) = convert_text(&registry, &CommonMark, &markdown, &Org);
        if !losses.is_empty() {
            continue;
        }
        lossless += 1;
        let back = if CHANGED_MARKER.contains(&name.as_str()) {
            assert_ne!(back, canonical, "{name} no longer changes a marker");
            back.replace("\n * ", "\n- ")
        } else {
            back
        };
        assert_eq!(
            back, canonical,
            "{name}\n--- org\n{source}\n--- markdown\n{markdown}"
        );
    }
    eprintln!(
        "{lossless} of {} Org sections go to CommonMark and back with no loss",
        sections.len()
    );
    assert!(
        lossless >= ORG_MD_ORG_MIN,
        "{lossless} lossless sections, fewer than the pinned {ORG_MD_ORG_MIN}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Any text, written as CommonMark from its graph, renders as the text
    /// does.
    #[test]
    fn text_as_commonmark_renders_the_same(source in "(?s).{0,400}") {
        let registry = dialects();
        let (markdown, _) = convert_text(&registry, &Text, &source, &CommonMark);
        prop_assert_eq!(
            html(&registry, &CommonMark, &markdown),
            html(&registry, &Text, &source),
            "markdown {:?}",
            markdown
        );
    }

    /// Text made of the characters CommonMark gives meaning to.
    #[test]
    fn markup_like_text_as_commonmark_renders_the_same(
        source in "[-*_`#>+=.)(\\[\\]!<&\\\\|~ \t\r\n0-9a]{0,200}",
    ) {
        let registry = dialects();
        let (markdown, _) = convert_text(&registry, &Text, &source, &CommonMark);
        prop_assert_eq!(
            html(&registry, &CommonMark, &markdown),
            html(&registry, &Text, &source),
            "markdown {:?}",
            markdown
        );
    }
}

/// A scratch directory of this test binary's own.
fn scratch(name: &str) -> Utf8PathBuf {
    let directory = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("laws")
        .join(name);
    std::fs::create_dir_all(&directory).expect("create the scratch directory");
    directory
}

/// `path` converted to `to` with no loss, written to `out`.
fn convert_to(path: &Utf8Path, to: &str, out: &Utf8Path) -> Vec<u8> {
    let converted = convert_file(path, to, None, false).expect("converts");
    assert!(
        !converted.refused,
        "{path} to {to} loses {:?}",
        converted.losses
    );
    std::fs::write(out, &converted.output).expect("write the output");
    converted.output
}

#[test]
fn csv_and_json_convert_into_each_other() {
    let directory = scratch("csv-json");
    let csv = example("data/people.csv");
    let canonical_csv = compile_file(&csv, CompileTarget::Canonical, None)
        .expect("canonical CSV")
        .output;

    // CSV → JSON → CSV gives the canonical CSV.
    let json = directory.join("people.json");
    convert_to(&csv, "json", &json);
    let back = convert_to(&json, "csv", &directory.join("people.csv"));
    assert_eq!(
        String::from_utf8(back).unwrap(),
        String::from_utf8(canonical_csv).unwrap()
    );

    // A JSON array of flat string objects → CSV → JSON gives the canonical
    // JSON.
    let strings = directory.join("strings.json");
    std::fs::write(
        &strings,
        r#"[{"name": "Ada", "field": "mathematics"}, {"name": "Grace", "field": "computing"}]"#,
    )
    .unwrap();
    let canonical_json = compile_file(&strings, CompileTarget::Canonical, None)
        .expect("canonical JSON")
        .output;
    let as_csv = directory.join("strings.csv");
    convert_to(&strings, "csv", &as_csv);
    let back = convert_to(&as_csv, "json", &directory.join("strings-back.json"));
    assert_eq!(
        String::from_utf8(back).unwrap(),
        String::from_utf8(canonical_json).unwrap()
    );

    // JSON with numbers in it does not fit CSV: refused unless the loss is
    // accepted.
    let people = example("data/people.json");
    let refused = convert_file(&people, "csv", None, false).expect("converts");
    assert!(refused.refused);
    assert!(
        refused
            .losses
            .iter()
            .any(|loss| loss.message.contains("data.number")),
        "{:?}",
        refused.losses
    );
    let accepted = convert_file(&people, "csv", None, true).expect("converts");
    assert!(!accepted.refused);
    assert_eq!(accepted.output, refused.output);
}
