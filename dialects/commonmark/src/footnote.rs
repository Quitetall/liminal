//! GFM footnotes: the definitions the block phase finds, and the pass that
//! numbers references and collects the definitions at the end of the
//! document, as cmark-gfm's `process_footnotes` does.
//!
//! The block phase fills [`FootnoteMap`] as it finalizes definitions; the
//! inline phase looks references up in it; [`collect`] runs after the
//! inline phase.

use std::collections::HashMap;
use std::ops::Range;

use crate::{Kind, Node};

/// A footnote definition [`collect`] leaves out of the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LeftOut {
    /// Where the definition is.
    pub(crate) span: Range<usize>,
    /// Its label, as written.
    pub(crate) label: String,
    /// Whether it is left out because a definition with its key comes
    /// first; else no reference uses it.
    pub(crate) duplicate: bool,
}

/// GFM footnote definitions: the label's [`footnote_key`] → the label as
/// the first definition with that key writes it.
pub(crate) type FootnoteMap = HashMap<String, String>;

/// The longest label a reference may have, in bytes, as for link labels:
/// cmark-gfm looks a longer one up in no map.
const MAX_LABEL: usize = 1000;

/// What a footnote label matches by: the label with each run of
/// whitespace made one space, trimmed, and case-folded as link labels are.
/// Whitespace is cmark-gfm's: space, tab, line feed, vertical tab, form
/// feed and carriage return. `None` for a label that is empty, only
/// whitespace, or longer than 1000 bytes: no reference can match it.
pub(crate) fn footnote_key(label: &str) -> Option<String> {
    if label.len() > MAX_LABEL {
        return None;
    }
    let mut collapsed = String::with_capacity(label.len());
    for word in label
        .split([' ', '\t', '\n', '\x0b', '\x0c', '\r'])
        .filter(|word| !word.is_empty())
    {
        if !collapsed.is_empty() {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
    }
    (!collapsed.is_empty()).then(|| collapsed.to_lowercase().to_uppercase())
}

/// Number the footnote references of a GFM document in document order,
/// and move the definitions they reference, in number order, into one
/// [`Kind::Footnotes`] node appended as the document's last child.
/// Unreferenced and duplicate definitions are dropped. References inside
/// definitions count where they stand, before the definitions move, even
/// inside a definition that is then dropped.
///
/// Of definitions with the same key, the first to end wins: a definition
/// nested in another with the same key wins over it, as in cmark-gfm,
/// which meets definitions as they end. A reference whose key no
/// definition has (which the inline phase does not make) becomes the text
/// `[^label]`, as cmark-gfm turns it back into text. Every other reference
/// takes the label its definition writes, which is the label the inline
/// phase gives it from the [`FootnoteMap`].
///
/// Returns the definitions left out, in source order, but for one inside
/// another left out.
pub(crate) fn collect(root: &mut Node) -> Vec<LeftOut> {
    let mut found = Found::default();
    find(root, &mut found);
    if found.definitions == 0 && found.references == 0 {
        return Vec::new();
    }
    let mut state = State {
        winners: found.winners,
        ended: 0,
        numbered: HashMap::new(),
        numbers: 0,
        taken: HashMap::new(),
        left_out: Vec::new(),
    };
    take(root, &mut state);
    let mut footnotes: Vec<Node> = Vec::with_capacity(state.numbered.len());
    for (key, footnote) in std::mem::take(&mut state.numbered) {
        let Some(mut definition) = state.taken.remove(&key) else {
            continue;
        };
        if let Kind::FootnoteDefinition {
            number, references, ..
        } = &mut definition.kind
        {
            *number = footnote.number;
            *references = footnote.references;
        }
        footnotes.push(definition);
    }
    // What is left was never referenced.
    for definition in state.taken.into_values() {
        if let Kind::FootnoteDefinition { label, .. } = &definition.kind {
            state.left_out.push(LeftOut {
                span: definition.span.clone(),
                label: label.clone(),
                duplicate: false,
            });
        }
    }
    let left_out = outermost(state.left_out);
    if footnotes.is_empty() {
        return left_out;
    }
    footnotes.sort_by_key(|definition| match definition.kind {
        Kind::FootnoteDefinition { number, .. } => number,
        _ => u32::MAX,
    });
    let start = footnotes.iter().map(|d| d.span.start).min().unwrap_or(0);
    let end = footnotes.iter().map(|d| d.span.end).max().unwrap_or(0);
    root.children.push(Node {
        kind: Kind::Footnotes,
        span: start..end,
        children: footnotes,
        attrs: None,
    });
    left_out
}

/// `left_out` in source order, but for each inside another.
fn outermost(mut left_out: Vec<LeftOut>) -> Vec<LeftOut> {
    left_out.sort_by_key(|left| (left.span.start, std::cmp::Reverse(left.span.end)));
    let mut kept: Vec<LeftOut> = Vec::with_capacity(left_out.len());
    for left in left_out {
        if kept
            .last()
            .is_none_or(|last| left.span.start >= last.span.end)
        {
            kept.push(left);
        }
    }
    kept
}

/// What a first walk over the tree finds.
#[derive(Default)]
struct Found {
    /// Key → the index, in the order definitions end, of the definition
    /// that wins the key, and its label.
    winners: HashMap<String, (usize, String)>,
    /// How many definitions there are.
    definitions: usize,
    /// How many references there are.
    references: usize,
}

fn find(node: &Node, found: &mut Found) {
    for child in &node.children {
        match &child.kind {
            Kind::FootnoteReference { .. } => found.references += 1,
            Kind::FootnoteDefinition { label, .. } => {
                find(child, found);
                if let Some(key) = footnote_key(label) {
                    found
                        .winners
                        .entry(key)
                        .or_insert_with(|| (found.definitions, label.clone()));
                }
                found.definitions += 1;
            }
            _ => find(child, found),
        }
    }
}

/// A footnote that a reference has numbered.
struct Numbered {
    number: u32,
    /// How many references point at it so far.
    references: u32,
}

/// The second walk's state.
struct State {
    /// As [`Found::winners`].
    winners: HashMap<String, (usize, String)>,
    /// How many definitions have ended so far.
    ended: usize,
    /// Key → its footnote, once a reference has numbered it.
    numbered: HashMap<String, Numbered>,
    /// Numbers given so far.
    numbers: u32,
    /// Key → its winning definition, taken out of the tree.
    taken: HashMap<String, Node>,
    /// The definitions left out so far: those a definition with their key
    /// comes before.
    left_out: Vec<LeftOut>,
}

/// What [`take`] does with one child.
enum Action {
    Reference(String),
    Definition(Option<String>),
    Other,
}

fn take(node: &mut Node, state: &mut State) {
    node.children.retain_mut(|child| {
        let action = match &child.kind {
            Kind::FootnoteReference { label, .. } => Action::Reference(label.clone()),
            Kind::FootnoteDefinition { label, .. } => Action::Definition(footnote_key(label)),
            _ => Action::Other,
        };
        match action {
            Action::Reference(label) => {
                number_reference(child, &label, state);
                true
            }
            Action::Definition(key) => {
                take(child, state);
                let index = state.ended;
                state.ended += 1;
                let wins = key.as_ref().is_some_and(|key| {
                    state
                        .winners
                        .get(key)
                        .is_some_and(|winner| winner.0 == index)
                });
                if !wins && let Kind::FootnoteDefinition { label, .. } = &child.kind {
                    state.left_out.push(LeftOut {
                        span: child.span.clone(),
                        label: label.clone(),
                        duplicate: true,
                    });
                }
                if wins && let Some(key) = key {
                    let definition = std::mem::replace(
                        child,
                        Node {
                            kind: Kind::Document,
                            span: 0..0,
                            children: Vec::new(),
                            attrs: None,
                        },
                    );
                    state.taken.insert(key, definition);
                }
                false
            }
            Action::Other => {
                take(child, state);
                true
            }
        }
    });
}

/// Give a reference its footnote's number and its occurrence, or make it
/// text if no definition has its key.
fn number_reference(reference: &mut Node, label: &str, state: &mut State) {
    let Some((key, label)) = footnote_key(label).and_then(|key| {
        let label = state.winners.get(&key)?.1.clone();
        Some((key, label))
    }) else {
        reference.kind = Kind::Text(format!("[^{label}]"));
        reference.children.clear();
        return;
    };
    let footnote = match state.numbered.entry(key) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(entry) => {
            state.numbers = state.numbers.saturating_add(1);
            entry.insert(Numbered {
                number: state.numbers,
                references: 0,
            })
        }
    };
    footnote.references = footnote.references.saturating_add(1);
    reference.kind = Kind::FootnoteReference {
        label,
        number: footnote.number,
        occurrence: footnote.references,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kind: Kind, span: Range<usize>, children: Vec<Node>) -> Node {
        Node {
            kind,
            span,
            children,
            attrs: None,
        }
    }

    fn reference(label: &str, at: usize) -> Node {
        node(
            Kind::FootnoteReference {
                label: label.to_owned(),
                number: 0,
                occurrence: 0,
            },
            at..at + label.len() + 3,
            Vec::new(),
        )
    }

    fn definition(label: &str, at: usize, children: Vec<Node>) -> Node {
        node(
            Kind::FootnoteDefinition {
                label: label.to_owned(),
                number: 0,
                references: 0,
            },
            at..at + 10,
            children,
        )
    }

    fn paragraph(at: usize, children: Vec<Node>) -> Node {
        node(Kind::Paragraph, at..at + 10, children)
    }

    fn document(children: Vec<Node>) -> Node {
        node(Kind::Document, 0..1000, children)
    }

    #[test]
    fn keys_fold_case_and_collapse_whitespace() {
        assert_eq!(footnote_key("Foo"), footnote_key("fOO"));
        assert_eq!(footnote_key("a\x0bb"), footnote_key(" a  b "));
        assert_eq!(footnote_key("\x0b\x0c"), None);
        assert_eq!(footnote_key(""), None);
        assert!(footnote_key(&"a".repeat(1000)).is_some());
        assert_eq!(footnote_key(&"a".repeat(1001)), None);
    }

    #[test]
    fn references_number_definitions_in_document_order() {
        let mut root = document(vec![
            paragraph(
                0,
                vec![reference("b", 0), reference("a", 5), reference("B", 8)],
            ),
            definition("a", 100, vec![paragraph(110, Vec::new())]),
            definition("b", 200, Vec::new()),
            definition("unused", 300, Vec::new()),
        ]);
        collect(&mut root);
        let expected = "\
document 0..1000
  paragraph 0..10
    footnote-reference 0..4 label=\"b\" number=1 occurrence=1
    footnote-reference 5..9 label=\"a\" number=2 occurrence=1
    footnote-reference 8..12 label=\"b\" number=1 occurrence=2
  footnotes 100..210
    footnote-definition 200..210 label=\"b\" number=1 references=2
    footnote-definition 100..110 label=\"a\" number=2 references=1
      paragraph 110..120
";
        assert_eq!(crate::outline(&root), expected);
    }

    #[test]
    fn references_inside_definitions_count_where_they_stand() {
        // `a` is never referenced, but the reference to `b` inside it
        // numbers `b`; `c`, referenced after it, is 2.
        let mut root = document(vec![
            definition("a", 0, vec![paragraph(5, vec![reference("b", 6)])]),
            paragraph(20, vec![reference("c", 20)]),
            definition("b", 40, Vec::new()),
            definition("c", 60, Vec::new()),
        ]);
        collect(&mut root);
        let expected = "\
document 0..1000
  paragraph 20..30
    footnote-reference 20..24 label=\"c\" number=2 occurrence=1
  footnotes 40..70
    footnote-definition 40..50 label=\"b\" number=1 references=1
    footnote-definition 60..70 label=\"c\" number=2 references=1
";
        assert_eq!(crate::outline(&root), expected);
    }

    #[test]
    fn the_first_definition_to_end_wins() {
        let mut root = document(vec![
            paragraph(0, vec![reference("a", 0)]),
            definition(
                "a",
                20,
                vec![definition("A", 25, vec![paragraph(28, Vec::new())])],
            ),
            definition("a", 60, Vec::new()),
        ]);
        collect(&mut root);
        let expected = "\
document 0..1000
  paragraph 0..10
    footnote-reference 0..4 label=\"A\" number=1 occurrence=1
  footnotes 25..35
    footnote-definition 25..35 label=\"A\" number=1 references=1
      paragraph 28..38
";
        assert_eq!(crate::outline(&root), expected);
    }

    #[test]
    fn a_reference_without_a_definition_becomes_text() {
        let mut root = document(vec![paragraph(0, vec![reference("x", 0)])]);
        collect(&mut root);
        assert_eq!(
            crate::outline(&root),
            "document 0..1000\n  paragraph 0..10\n    text 0..4 \"[^x]\"\n"
        );
    }

    #[test]
    fn nothing_changes_without_footnotes() {
        let mut root = document(vec![paragraph(0, Vec::new())]);
        let before = root.clone();
        collect(&mut root);
        assert_eq!(root, before);
    }

    #[test]
    fn unreferenced_definitions_are_dropped_wherever_they_are() {
        let mut root = document(vec![node(
            Kind::BlockQuote,
            0..50,
            vec![definition("a", 2, Vec::new()), paragraph(20, Vec::new())],
        )]);
        collect(&mut root);
        assert_eq!(
            crate::outline(&root),
            "document 0..1000\n  block-quote 0..50\n    paragraph 20..30\n"
        );
    }

    #[test]
    fn what_is_left_out_is_said_in_source_order_but_not_inside_another() {
        let mut root = document(vec![
            paragraph(0, vec![reference("a", 0)]),
            definition(
                "a",
                20,
                vec![definition("A", 25, vec![paragraph(28, Vec::new())])],
            ),
            definition("b", 80, vec![definition("c", 82, Vec::new())]),
            definition("a", 60, Vec::new()),
        ]);
        let said: Vec<(usize, String, bool)> = collect(&mut root)
            .into_iter()
            .map(|left| (left.span.start, left.label, left.duplicate))
            .collect();
        assert_eq!(
            said,
            [
                (20, "a".to_owned(), true),
                (60, "a".to_owned(), true),
                (80, "b".to_owned(), false),
            ]
        );
        let mut plain = document(vec![paragraph(0, Vec::new())]);
        assert_eq!(collect(&mut plain), Vec::new());
    }
}
