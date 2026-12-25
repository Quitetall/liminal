//! `gfmx@1`'s inline syntax, case by case, against pandoc 3.11
//! (`commonmark_x`, read as `tools/gfmx-reference.py` reads it): inline
//! attributes and the spans they wrap around inlines, bracketed spans and
//! TeX math. Each case holds pandoc's normal form of its Markdown, made by
//! the tool, and lim's normal form of its graph (`support/gfmx_norm.rs`)
//! must equal it. The cases lim reads otherwise on purpose are listed with
//! their deviation (section 3.3 of `docs/design/superset-plan.md`).
//!
//! The upstream examples and the `inlines` cases are in
//! `gfmx_reference.rs`; these add the corners between them: what a run
//! wraps, which construct comes first, and math next to other syntax.

#[path = "support/gfmx_norm.rs"]
mod gfmx_norm;

use liminal_commonmark::{Gfmx, Kind, Node, outline, parse_gfm, parse_gfmx};

/// `(markdown, pandoc's normal form)`.
const PANDOC: &[(&str, &str)] = &[
    // A word that starts with `w`, where a `www.` autolink could start,
    // is still one word.
    (
        "wombat{.a}\n",
        r#"[["para", ["span", {"classes": ["a"]}, ["text", "wombat"]]]]"#,
    ),
    (
        "wwword{.a} x\n",
        r#"[["para", ["span", {"classes": ["a"]}, ["text", "wwword"]], ["text", " x"]]]"#,
    ),
    (
        "*wombat{.a}*\n",
        r#"[["para", ["emph", ["span", {"classes": ["a"]}, ["text", "wombat"]]]]]"#,
    ),
    (
        "[wombat{.a}]\n",
        r#"[["para", ["text", "["], ["span", {"classes": ["a"]}, ["text", "wombat"]], ["text", "]"]]]"#,
    ),
    (
        "foo bar{.x}\n",
        r#"[["para", ["text", "foo "], ["span", {"classes": ["x"]}, ["text", "bar"]]]]"#,
    ),
    (
        "foo-bar{.x}\n",
        r#"[["para", ["text", "foo-"], ["span", {"classes": ["x"]}, ["text", "bar"]]]]"#,
    ),
    (
        "foo_bar{.x}\n",
        r#"[["para", ["text", "foo_"], ["span", {"classes": ["x"]}, ["text", "bar"]]]]"#,
    ),
    (
        "a  {.x}\n",
        r#"[["para", ["text", "a"], ["span", {"classes": ["x"]}, ["text", " "]]]]"#,
    ),
    (
        "a.{.x}\n",
        r#"[["para", ["text", "a"], ["span", {"classes": ["x"]}, ["text", "."]]]]"#,
    ),
    (
        "&amp;{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "&"]]]]"#,
    ),
    (
        "\\*{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "*"]]]]"#,
    ),
    (
        "<http://a>{.x}\n",
        r#"[["para", ["link", {"classes": ["x"]}, "http://a", "", ["text", "http://a"]]]]"#,
    ),
    (
        "<b>{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["html", "<b>"]]]]"#,
    ),
    (
        "a*{.x}\n",
        r#"[["para", ["text", "a"], ["span", {"classes": ["x"]}, ["text", "*"]]]]"#,
    ),
    (
        "a\n{.x}\n",
        r#"[["para", ["text", "a"], ["span", {"classes": ["x"]}, ["soft-break"]]]]"#,
    ),
    (
        "$x${.m}\n",
        r#"[["para", ["span", {"classes": ["m"]}, ["math", "inline", "x"]]]]"#,
    ),
    (
        "$$x$${.m}\n",
        r#"[["para", ["span", {"classes": ["m"]}, ["math", "display", "x"]]]]"#,
    ),
    (
        "café{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "café"]]]]"#,
    ),
    (
        "a1b2{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "a1b2"]]]]"#,
    ),
    (
        "a~~b~~{.x}\n",
        r#"[["para", ["text", "a"], ["span", {"classes": ["x"]}, ["strike", ["text", "b"]]]]]"#,
    ),
    (
        "www.a.com{.x}\n",
        r#"[["para", ["link", {}, "http://www.a.com%7B.x%7D", "", ["text", "www.a.com{.x}"]]]]"#,
    ),
    (
        "[^1]{.e}\n",
        r#"[["para", ["span", {"classes": ["e"]}, ["text", "^1"]]]]"#,
    ),
    (
        "a[^1]{.e}\n\n[^1]: n\n",
        r#"[["para", ["text", "a"], ["span", {"classes": ["e"]}, ["note", ["para", ["text", "n"]]]]]]"#,
    ),
    (
        "*a{.x}*\n",
        r#"[["para", ["emph", ["span", {"classes": ["x"]}, ["text", "a"]]]]]"#,
    ),
    (
        "**a*{.x}\n",
        r#"[["para", ["text", "*"], ["span", {"classes": ["x"]}, ["emph", ["text", "a"]]]]]"#,
    ),
    (
        "a{.x}b\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "a"]], ["text", "b"]]]"#,
    ),
    (
        "a{.x} {.y}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "a"]], ["span", {"classes": ["y"]}, ["text", " "]]]]"#,
    ),
    (
        "![a]{.x}\n",
        r#"[["para", ["text", "!"], ["span", {"classes": ["x"]}, ["text", "a"]]]]"#,
    ),
    (
        "[a]{.x}(u)\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "a"]], ["text", "(u)"]]]"#,
    ),
    (
        "[a](u){.x}{#y .z}\n",
        r#"[["para", ["link", {"id": "y", "classes": ["x", "z"]}, "u", "", ["text", "a"]]]]"#,
    ),
    (
        "[a]{.x}\n\n[a]: /u\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "a"]]]]"#,
    ),
    ("$$$$\n", r#"[["para", ["math", "display", ""]]]"#),
    ("$$ $$\n", r#"[["para", ["math", "display", " "]]]"#),
    ("$a\\ $\n", r#"[["para", ["text", "$a\\ $"]]]"#),
    (
        "$a$१\n",
        r#"[["para", ["math", "inline", "a"], ["text", "१"]]]"#,
    ),
    (
        "$a$\nb\n",
        r#"[["para", ["math", "inline", "a"], ["soft-break"], ["text", "b"]]]"#,
    ),
    ("[]{.x}\n", r#"[["para", ["span", {"classes": ["x"]}]]]"#),
    (
        "[ ]{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", " "]]]]"#,
    ),
    (
        "[a [b]{.x}](u)\n",
        r#"[["para", ["link", {}, "u", "", ["text", "a "], ["span", {"classes": ["x"]}, ["text", "b"]]]]]"#,
    ),
    (
        "[a]{.x}[b]\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "a"]], ["text", "[b]"]]]"#,
    ),
    (
        "x [a] {.x}\n",
        r#"[["para", ["text", "x [a]"], ["span", {"classes": ["x"]}, ["text", " "]]]]"#,
    ),
    (
        "a@b.co{.x}\n",
        r#"[["para", ["link", {"classes": ["x"]}, "mailto:a@b.co", "", ["text", "a@b.co"]]]]"#,
    ),
    (
        "*a**{.x}\n",
        r#"[["para", ["emph", ["text", "a"]], ["span", {"classes": ["x"]}, ["text", "*"]]]]"#,
    ),
    (
        "**{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "**"]]]]"#,
    ),
    ("[a]{.x\n", r#"[["para", ["text", "[a]{.x"]]]"#),
    (
        "`a`{.x}{.y} {.z}\n",
        r#"[["para", ["code", {"classes": ["x", "y"]}, "a"], ["span", {"classes": ["z"]}, ["text", " "]]]]"#,
    ),
    (
        "[a]{.x}{#i}\n",
        r#"[["para", ["span", {"id": "i", "classes": ["x"]}, ["text", "a"]]]]"#,
    ),
    (
        "[![i](p)]{.x}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["image", {}, "p", "", ["text", "i"]]]]]"#,
    ),
    (
        "[a]\n{.x}\n",
        r#"[["para", ["text", "[a]"], ["span", {"classes": ["x"]}, ["soft-break"]]]]"#,
    ),
    (
        "$a$ {.x}\n",
        r#"[["para", ["math", "inline", "a"], ["span", {"classes": ["x"]}, ["text", " "]]]]"#,
    ),
    (
        "[a](u \"t\"){title=z}\n",
        r#"[["para", ["link", {"kv": [["title", "z"]]}, "u", "t", ["text", "a"]]]]"#,
    ),
    ("$$a\n$$\n", r#"[["para", ["math", "display", "a\n"]]]"#),
    ("x $y {z} $\n", r#"[["para", ["text", "x $y {z} $"]]]"#),
    ("\\$a$\n", r#"[["para", ["text", "$a$"]]]"#),
    ("$a\\$\n", r#"[["para", ["text", "$a$"]]]"#),
    ("$\\{$\n", r#"[["para", ["math", "inline", "\\{"]]]"#),
    ("$}$\n", r#"[["para", ["text", "$}$"]]]"#),
    ("${}$\n", r#"[["para", ["math", "inline", "{}"]]]"#),
    (
        "*a*{.x}b\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["emph", ["text", "a"]]], ["text", "b"]]]"#,
    ),
    (
        "**a**{.x} __b__{#y}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["strong", ["text", "a"]]], ["text", " "], ["span", {"id": "y"}, ["strong", ["text", "b"]]]]]"#,
    ),
    (
        "a\\*b{.x}\n",
        r#"[["para", ["text", "a*"], ["span", {"classes": ["x"]}, ["text", "b"]]]]"#,
    ),
    (
        "a\\\n{.x}\n",
        r#"[["para", ["text", "a"], ["span", {"classes": ["x"]}, ["hard-break"]]]]"#,
    ),
    (
        "# Head $x$ and *y*{.z}\n",
        r#"[["heading", 1, {}, ["text", "Head "], ["math", "inline", "x"], ["text", " and "], ["span", {"classes": ["z"]}, ["emph", ["text", "y"]]]]]"#,
    ),
    (
        "| a | b |\n|---|---|\n| $x$ | c{.d} |\n",
        r#"[["table", {}, ["none", "none"], [[["text", "a"]], [["text", "b"]]], [[["math", "inline", "x"]], [["span", {"classes": ["d"]}, ["text", "c"]]]]]]"#,
    ),
    (
        "[outer [inner]{.i} text](/u){.o}\n",
        r#"[["para", ["link", {"classes": ["o"]}, "/u", "", ["text", "outer "], ["span", {"classes": ["i"]}, ["text", "inner"]], ["text", " text"]]]]"#,
    ),
    (
        "[a]{.x}{.y} [b]{#c .d k=\"v w\"}\n",
        r#"[["para", ["span", {"classes": ["x", "y"]}, ["text", "a"]], ["text", " "], ["span", {"id": "c", "classes": ["d"], "kv": [["k", "v w"]]}, ["text", "b"]]]]"#,
    ),
    (
        "[*a* `b`]{.s} c\n",
        r#"[["para", ["span", {"classes": ["s"]}, ["emph", ["text", "a"]], ["text", " "], ["code", {}, "b"]], ["text", " c"]]]"#,
    ),
    (
        "![alt *x*{.e}](i.png \"t\"){#img}\n",
        r#"[["para", ["image", {"id": "img"}, "i.png", "t", ["text", "alt "], ["span", {"classes": ["e"]}, ["emph", ["text", "x"]]]]]]"#,
    ),
    (
        "[foo][bar]{.x}\n\n[bar]: /u \"T\"\n",
        r#"[["para", ["link", {"classes": ["x"]}, "/u", "T", ["text", "foo"]]]]"#,
    ),
    (
        "[foo][]{.x}\n\n[foo]: /u\n",
        r#"[["para", ["link", {"classes": ["x"]}, "/u", "", ["text", "foo"]]]]"#,
    ),
    (
        "text <span>raw</span>{.x}\n",
        r#"[["para", ["text", "text "], ["html", "<span>"], ["text", "raw"], ["span", {"classes": ["x"]}, ["html", "</span>"]]]]"#,
    ),
    (
        "a $x$ b $$y$$ c ${z}$ d\n",
        r#"[["para", ["text", "a "], ["math", "inline", "x"], ["text", " b "], ["math", "display", "y"], ["text", " c "], ["math", "inline", "{z}"], ["text", " d"]]]"#,
    ),
    (
        "x~~y~~{.s} ~~z~~\n",
        r#"[["para", ["text", "x"], ["span", {"classes": ["s"]}, ["strike", ["text", "y"]]], ["text", " "], ["strike", ["text", "z"]]]]"#,
    ),
    (
        "$x$ in [a link $y$](u)\n",
        r#"[["para", ["math", "inline", "x"], ["text", " in "], ["link", {}, "u", "", ["text", "a link "], ["math", "inline", "y"]]]]"#,
    ),
    (
        "[a $b]$](u)\n",
        r#"[["para", ["link", {}, "u", "", ["text", "a "], ["math", "inline", "b]"]]]]"#,
    ),
    (
        "`$x$` and $`y`$\n",
        r#"[["para", ["code", {}, "$x$"], ["text", " and "], ["math", "inline", "`y`"]]]"#,
    ),
    (
        "a{.x}{.y}{#z k=v}\n",
        r#"[["para", ["span", {"id": "z", "classes": ["x", "y"], "kv": [["k", "v"]]}, ["text", "a"]]]]"#,
    ),
    (
        "word {.a} word\n",
        r#"[["para", ["text", "word"], ["span", {"classes": ["a"]}, ["text", " "]], ["text", " word"]]]"#,
    ),
    (
        "[[a]{.x}]{.y}\n",
        r#"[["para", ["span", {"classes": ["y"]}, ["span", {"classes": ["x"]}, ["text", "a"]]]]]"#,
    ),
    (
        "x [a]{k=\"b}c\"} y\n",
        r#"[["para", ["text", "x "], ["span", {"kv": [["k", "b}c"]]}, ["text", "a"]], ["text", " y"]]]"#,
    ),
    (
        "a [b]{.c\n.d} e\n",
        r#"[["para", ["text", "a "], ["span", {"classes": ["c", "d"]}, ["text", "b"]], ["text", " e"]]]"#,
    ),
    (
        "1\\. a{.x}\n",
        r#"[["para", ["text", "1. "], ["span", {"classes": ["x"]}, ["text", "a"]]]]"#,
    ),
    (
        "[a](<b c>){.x}\n",
        r#"[["para", ["link", {"classes": ["x"]}, "b%20c", "", ["text", "a"]]]]"#,
    ),
    (
        "**a{.x}**\n",
        r#"[["para", ["strong", ["span", {"classes": ["x"]}, ["text", "a"]]]]]"#,
    ),
    (
        "a_b_{.x}\n",
        r#"[["para", ["text", "a_b"], ["span", {"classes": ["x"]}, ["text", "_"]]]]"#,
    ),
    (
        "é{.x}ü{.y}\n",
        r#"[["para", ["span", {"classes": ["x"]}, ["text", "é"]], ["span", {"classes": ["y"]}, ["text", "ü"]]]]"#,
    ),
    ("a\\$b$ c$\n", r#"[["para", ["text", "a$b$ c$"]]]"#),
    ("$$\na\n$$\n", r#"[["para", ["math", "display", "\na\n"]]]"#),
    (
        "$x$, $y$; $z$.\n",
        r#"[["para", ["math", "inline", "x"], ["text", ", "], ["math", "inline", "y"], ["text", "; "], ["math", "inline", "z"], ["text", "."]]]"#,
    ),
    (
        "$a$-$b$\n",
        r#"[["para", ["math", "inline", "a"], ["text", "-"], ["math", "inline", "b"]]]"#,
    ),
    (
        "www.example.com {.x}\n",
        r#"[["para", ["link", {}, "http://www.example.com", "", ["text", "www.example.com"]], ["span", {"classes": ["x"]}, ["text", " "]]]]"#,
    ),
    (
        "<a@b.co>{.x}\n",
        r#"[["para", ["link", {"classes": ["x"]}, "mailto:a@b.co", "", ["text", "a@b.co"]]]]"#,
    ),
    (
        "see foo@example.org{#m}.\n",
        r#"[["para", ["text", "see "], ["link", {"id": "m"}, "mailto:foo@example.org", "", ["text", "foo@example.org"]], ["text", "."]]]"#,
    ),
    (
        "[x](u){.a} [y](u) {.b}\n",
        r#"[["para", ["link", {"classes": ["a"]}, "u", "", ["text", "x"]], ["text", " "], ["link", {}, "u", "", ["text", "y"]], ["span", {"classes": ["b"]}, ["text", " "]]]]"#,
    ),
    // A link, a reference link, a bracketed span and a reference
    // definition come before a citation.
    (
        "[@a](u) and [@a]{.x}\n",
        r#"[["para", ["link", {}, "u", "", ["text", "@a"]], ["text", " and "], ["span", {"classes": ["x"]}, ["text", "@a"]]]]"#,
    ),
    (
        "[@a][r]\n\n[r]: v\n",
        r#"[["para", ["link", {}, "v", "", ["text", "@a"]]]]"#,
    ),
    ("[@a]: u\n", "[]"),
    // A key in code, after a letter, or a part without one is no
    // citation.
    (
        "[`@a`] [x@a] [@a; c]\n",
        r#"[["para", ["text", "["], ["code", {}, "@a"], ["text", "] [x@a] [@a; c]"]]]"#,
    ),
];

/// `(markdown, lim's normal form, deviation)`: what lim reads otherwise
/// than pandoc, on purpose.
const DEVIATIONS: &[(&str, &str, u32)] = &[
    // A run with nothing before it stays text; pandoc drops it.
    ("*{.x}a*\n", r#"[["para", ["emph", ["text", "{.x}a"]]]]"#, 1),
    ("{.b} c\n", r#"[["para", ["text", "{.b} c"]]]"#, 1),
    // Citations, which pandoc's `markdown` reads and its `commonmark_x`
    // does not.
    (
        "[see @a, p. 3; -@b] and [@{a.b.}].\n",
        r#"[["para", ["cite", ["see", "a", ", p. 3", false], ["", "b", "", true]], ["text", " and "], ["cite", ["", "a.b.", "", false]], ["text", "."]]]"#,
        7,
    ),
    (
        "[*see* @a,\n`p;3`]\n",
        r#"[["para", ["cite", ["*see*", "a", ", `p;3`", false]]]]"#,
        7,
    ),
];

fn lim(markdown: &str) -> String {
    let form = gfmx_norm::normal_form(&Gfmx, markdown).expect("normal form");
    serde_json::to_string(&form).expect("JSON")
}

fn same_json(a: &str, b: &str) -> bool {
    let a: serde_json::Value = serde_json::from_str(a).expect("JSON");
    let b: serde_json::Value = serde_json::from_str(b).expect("JSON");
    a == b
}

#[test]
fn inlines_read_as_pandoc_reads_them() {
    let mut report = Vec::new();
    for &(markdown, pandoc) in PANDOC {
        let ours = lim(markdown);
        if !same_json(&ours, pandoc) {
            report.push(format!("{markdown:?}\n  pandoc {pandoc}\n  lim    {ours}"));
        }
    }
    assert!(
        report.is_empty(),
        "{} of {} cases differ\n\n{}",
        report.len(),
        PANDOC.len(),
        report.join("\n")
    );
}

#[test]
fn deviations_read_as_listed() {
    for &(markdown, expected, deviation) in DEVIATIONS {
        let ours = lim(markdown);
        assert!(
            same_json(&ours, expected),
            "{markdown:?} (deviation {deviation})\n  expected {expected}\n  lim      {ours}"
        );
    }
}

/// Whether `node` or a node under it is a span or math, or has
/// attributes.
fn has_superset(node: &Node) -> bool {
    node.attrs.is_some()
        || matches!(
            node.kind,
            Kind::Span | Kind::Math { .. } | Kind::Citation(_)
        )
        || node.children.iter().any(has_superset)
}

/// None of the cases reads as anything but GFM in `gfm@0.29`: no span,
/// no math and no attributes.
#[test]
fn gfm_reads_none_of_it() {
    for &(markdown, _) in PANDOC {
        assert!(!has_superset(&parse_gfm(markdown)), "{markdown:?}");
    }
}

/// Source ranges: a span that attributes wrap around an inline runs
/// from the inline's start to the run's last `}`; an inline that takes
/// them ends there too; math covers its dollars.
#[test]
fn spans_cover_what_was_written() {
    let cases = [
        (
            "foo bar{.x}\n",
            "document 0..12\n  paragraph 0..11\n    text 0..4 \"foo \"\n    \
             span 4..11 {.x}\n      text 4..7 \"bar\"\n",
        ),
        (
            "*a*{.x}b\n",
            "document 0..9\n  paragraph 0..8\n    span 0..7 {.x}\n      emph 0..3\n        \
             text 1..2 \"a\"\n    text 7..8 \"b\"\n",
        ),
        (
            "[a](u){.x}{#y .z}\n",
            "document 0..18\n  paragraph 0..17\n    \
             link 0..17 destination=\"u\" title=\"\" {#y .x .z}\n      text 1..2 \"a\"\n",
        ),
        (
            "x $y$ $$z$$\n",
            "document 0..12\n  paragraph 0..11\n    text 0..2 \"x \"\n    \
             math 2..5 display=false \"y\"\n    text 5..6 \" \"\n    \
             math 6..11 display=true \"z\"\n",
        ),
        (
            "  [a]{.x} b\nc{#d}\n",
            "document 0..18\n  paragraph 2..17\n    span 2..9 {.x}\n      text 3..4 \"a\"\n    \
             text 9..11 \" b\"\n    soft-break 11..12\n    span 12..17 {#d}\n      \
             text 12..13 \"c\"\n",
        ),
        (
            "![a]{.x}\n",
            "document 0..9\n  paragraph 0..8\n    text 0..1 \"!\"\n    span 1..8 {.x}\n      \
             text 2..3 \"a\"\n",
        ),
        (
            "see a@b.co{#m}.\n",
            "document 0..16\n  paragraph 0..15\n    text 0..4 \"see \"\n    \
             link 4..14 destination=\"mailto:a@b.co\" title=\"\" {#m}\n      \
             text 4..10 \"a@b.co\"\n    text 14..15 \".\"\n",
        ),
    ];
    for (markdown, expected) in cases {
        assert_eq!(outline(&parse_gfmx(markdown)), expected, "{markdown:?}");
    }
}

/// Each attribute spec remembers where it was written in the source,
/// not in the paragraph's text.
#[test]
fn specs_are_source_ranges() {
    let markdown = "> a\n> b{.x}{#y}\n";
    let tree = parse_gfmx(markdown);
    let span = &tree.children[0].children[0].children[2];
    assert_eq!(span.kind, Kind::Span);
    let specs = &span.attrs.as_ref().expect("attributes").specs;
    assert_eq!(specs, &[7..11, 11..15]);
    assert_eq!(&markdown[7..15], "{.x}{#y}");
}
