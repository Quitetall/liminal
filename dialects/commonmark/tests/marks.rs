//! Strike-through and underline, which CommonMark has no syntax for, are
//! written as raw HTML, and each is reported as lost once, in a note that
//! says how it was written.

use liminal_commonmark::CommonMark;
use liminal_dialect::emit::{LossWhat, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Registry, pipeline};
use liminal_org::Org;

/// The CommonMark written for the Org text `source`, with the losses as
/// `kind: note` lines.
fn org_to_commonmark(source: &str) -> (String, Vec<String>) {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Org);
    let resolved = pipeline::graph(&registry, &Org, "s.org", source).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("one document");
    let (text, losses) = convert(&registry, document, &CommonMark).expect("an emitter");
    let losses = losses
        .into_iter()
        .map(|loss| match loss.what {
            LossWhat::Kind => format!("{} is not carried", loss.kind),
            LossWhat::Attribute(name) => format!("{}.{name}", loss.kind),
            LossWhat::Relation(name) => format!("{} -{name}->", loss.kind),
            LossWhat::Note(note) => format!("{}: {note}", loss.kind),
        })
        .collect();
    (text, losses)
}

#[test]
fn strike_and_underline_are_written_as_raw_html_and_reported_once() {
    let (text, losses) = org_to_commonmark("a +gone+ and _under_\n");
    assert_eq!(text, "a <del>gone</del> and <u>under</u>\n");
    assert_eq!(
        losses,
        [
            "strike: written as raw HTML <del>…</del>, which reads back as html-inline",
            "underline: written as raw HTML <u>…</u>, which reads back as html-inline",
        ]
    );
}

#[test]
fn nested_marks_are_each_reported() {
    let (text, losses) = org_to_commonmark("+a _b_ *c*+\n");
    assert_eq!(text, "<del>a <u>b</u> **c**</del>\n");
    assert_eq!(losses.len(), 2, "{losses:?}");
    assert!(losses[0].starts_with("strike: written as raw HTML <del>"));
    assert!(losses[1].starts_with("underline: written as raw HTML <u>"));
}
