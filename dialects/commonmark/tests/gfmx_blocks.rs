//! `gfmx@1` block syntax in the tree: attribute lines, heading, code and
//! fenced div attributes, definition lists and alerts (track `blocks` of
//! `docs/design/superset-plan.md`). What pandoc reads is checked in
//! `tests/gfmx_reference.rs`; these check what its normal form does not
//! show: spans, spec ranges and outlines, and that GFM reads none of it.

use liminal_commonmark::{AlertKind, Kind, Node, outline, parse_gfm, parse_gfmx};

/// The outline of `text` read as `gfmx@1`, without the document line.
fn tree(text: &str) -> String {
    let outline = outline(&parse_gfmx(text));
    outline
        .split_once('\n')
        .map_or(String::new(), |(_, rest)| rest.to_owned())
}

fn kinds(node: &Node, out: &mut Vec<&'static str>) {
    out.push(node.kind.name());
    for child in &node.children {
        kinds(child, out);
    }
}

/// Whether no node of the tree has attributes.
fn no_attrs(node: &Node) -> bool {
    node.attrs.is_none() && node.children.iter().all(no_attrs)
}

/// Every kind name in the tree.
fn all_kinds(node: &Node) -> Vec<&'static str> {
    let mut out = Vec::new();
    kinds(node, &mut out);
    out
}

#[test]
fn attribute_lines_merge_into_the_block_after_them_which_starts_at_the_first() {
    assert_eq!(
        tree("{#a}\n{.b k=v}\n\n# H {.c}\n"),
        "  heading 0..23 level=1 {#a .b .c k=\"v\"}\n    text 17..18 \"H\"\n"
    );
    assert_eq!(
        tree("{.x}\npara\n"),
        "  div 0..9 {.x}\n    paragraph 5..9\n      text 5..9 \"para\"\n"
    );
}

#[test]
fn spec_ranges_are_source_ranges() {
    let text = "{#a}\n{.b}{k=v}\n# H {.c}\n\n```py {#d}\nx\n```\n\n::: {#e}\n:::\n\nS {#f}\n-\n";
    let root = parse_gfmx(text);
    let specs: Vec<&str> = root
        .children
        .iter()
        .filter_map(|node| node.attrs.as_deref())
        .flat_map(|attrs| attrs.specs.clone())
        .map(|range| &text[range])
        .collect();
    assert_eq!(
        specs,
        ["{#a}", "{.b}", "{k=v}", "{.c}", "{#d}", "{#e}", "{#f}"]
    );
}

#[test]
fn headings_and_code_blocks_take_a_trailing_run() {
    assert_eq!(
        tree("```py {#c .d}\nx\n```\n"),
        "  code-block 0..19 info=\"py\" \"x\\n\" {#c .d}\n"
    );
    assert_eq!(
        tree("Setext {#s}\n===\n"),
        "  heading 0..15 level=1 {#s}\n    text 0..6 \"Setext\"\n"
    );
    // Only the last run, after a space, counts; an escaped brace is text.
    // The earlier run is inline: it wraps the space before it, as in pandoc.
    assert_eq!(
        tree("# A {.a} {.b}\n"),
        "  heading 0..13 level=1 {.b}\n    text 2..3 \"A\"\n    span 3..8 {.a}\n      text 3..4 \" \"\n"
    );
    for text in ["# A\\{.b}\n", "# A \\{.b}\n", "# {#e}\n", "# A{#b}\n"] {
        assert!(
            parse_gfmx(text).children[0].attrs.is_none(),
            "{text:?}: {}",
            tree(text)
        );
    }
}

#[test]
fn a_div_runs_from_its_opener_to_its_closer() {
    assert_eq!(
        tree("::: a\nx\n:::\n"),
        "  div 0..11 {.a}\n    paragraph 6..7\n      text 6..7 \"x\"\n"
    );
    // Unclosed, it runs to the end of its container.
    assert_eq!(
        tree("> ::: a\n> x\n\ny\n"),
        "  block-quote 0..11\n    div 2..11 {.a}\n      paragraph 10..11\n        text 10..11 \"x\"\n  paragraph 13..14\n    text 13..14 \"y\"\n"
    );
}

#[test]
fn a_div_inside_a_list_item_keeps_the_list_tight() {
    let root = parse_gfmx("- ::: a\n  x\n  :::\n- b\n");
    assert!(
        matches!(root.children[0].kind, Kind::List { tight: true, .. }),
        "{}",
        outline(&root)
    );
}

#[test]
fn definition_items_hull_their_terms_and_definitions() {
    assert_eq!(
        tree("Term\n: one\n: two\n\nOther\n\n: loose\n"),
        "  definition-list 0..32
    definition-item 0..16 tight=true
      term 0..4
        text 0..4 \"Term\"
      definition 5..10
        paragraph 7..10
          text 7..10 \"one\"
      definition 11..16
        paragraph 13..16
          text 13..16 \"two\"
    definition-item 18..32 tight=false
      term 18..23
        text 18..23 \"Other\"
      definition 25..32
        paragraph 27..32
          text 27..32 \"loose\"
"
    );
}

#[test]
fn a_term_drops_its_link_reference_definitions() {
    // The definitions are read, and the rest of the paragraph is the
    // term; a paragraph of definitions alone is no term.
    let term = tree("[a]: /u\nTerm [a]\n: d\n");
    assert!(
        term.contains(
            "      term 0..16\n        text 8..13 \"Term \"\n        link 13..16 destination=\"/u\""
        ),
        "{term}"
    );
    assert!(!all_kinds(&parse_gfmx("[a]: /u\n: d\n")).contains(&"term"));
}

#[test]
fn alerts_are_marked_on_a_quote_s_first_line() {
    assert_eq!(
        tree("> [!TIP]\n> x\n\n> > [!note]\n"),
        "  alert 0..12 type=tip\n    paragraph 11..12\n      text 11..12 \"x\"\n  block-quote 14..25\n    alert 16..25 type=note\n"
    );
    for (marker, kind) in [
        ("NOTE", AlertKind::Note),
        ("tip", AlertKind::Tip),
        ("Important", AlertKind::Important),
        ("WARNING", AlertKind::Warning),
        ("caution", AlertKind::Caution),
    ] {
        let root = parse_gfmx(&format!("> [!{marker}]\n> x\n"));
        assert_eq!(root.children[0].kind, Kind::Alert(kind), "{marker}");
    }
    // Not on the first line, or with text after it: a quote.
    for text in ["> x\n> [!NOTE]\n", "> [!NOTE] x\n", ">\n> [!NOTE]\n"] {
        assert_eq!(
            parse_gfmx(text).children[0].kind,
            Kind::BlockQuote,
            "{text:?}"
        );
    }
}

#[test]
fn gfm_reads_none_of_it() {
    for text in [
        "{#a}\n# H {.c}\n",
        "::: a\nx\n:::\n",
        "Term\n: d\n",
        "> [!NOTE]\n> x\n",
        "```py {.a}\nx\n```\n",
        "[a]: /u {.b}\n\n[a]\n",
    ] {
        let root = parse_gfm(text);
        let kinds = all_kinds(&root);
        for new in ["div", "alert", "definition-list", "term", "definition"] {
            assert!(!kinds.contains(&new), "{text:?} gives a {new} in gfm");
        }
        assert!(!outline(&root).contains('{') || text.contains('{'));
        assert!(no_attrs(&root), "{text:?}");
    }
}
