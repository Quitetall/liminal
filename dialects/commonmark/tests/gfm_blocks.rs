//! cmark-gfm's behaviour in GFM tables, task list items and footnote
//! definitions, quirks included, which `gfm@0.29` matches (track `blocks`
//! of `docs/design/gfm-plan.md`).
//!
//! Each case in [`CASES`] renders as cmark-gfm 0.29.0.gfm.14 renders it
//! (`--unsafe` with all six extensions), byte for byte, through the syntax
//! tree and through the graph. cmark-gfm wrote the expected HTML. The
//! footnote definitions in these cases have no references, so cmark-gfm
//! drops them, and what shows is where each one ends.
//!
//! The cases in [`HTML_BLOCK_ENDS`] show the blank lines an HTML block
//! keeps at its end, which cmark-gfm writes and CommonMark here does not.

use liminal_commonmark::{Gfm, Kind, Node, outline, parse_gfm, to_html_gfm};
use liminal_dialect::schema::check;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Registry, pipeline};
use liminal_prose::PROSE;

/// (what the case shows, Markdown, cmark-gfm's HTML)
const CASES: &[(&str, &str, &str)] = &[
    (
        "a table with no body rows ends with a blank line, so its list is loose",
        "- a | b\n  -|-\n- x\n",
        "<ul>\n<li>\n<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n</li>\n<li>\n<p>x</p>\n</li>\n</ul>\n",
    ),
    (
        "whitespace before a lazy line's `|` is a cell of its own",
        "- foo\n | a |\n  |-|\n",
        "<ul>\n<li>foo\n| a |\n|-|</li>\n</ul>\n",
    ),
    (
        "a lazy line without it is a header",
        "- foo\n| a |\n  |-|\n",
        "<ul>\n<li>foo\n<table>\n<thead>\n<tr>\n<th>a</th>\n</tr>\n</thead>\n</table>\n</li>\n</ul>\n",
    ),
    (
        "a paragraph that fails as a header is not tried again",
        "a\n-|-\nb | c\n-|-\n",
        "<p>a\n-|-\nb | c\n-|-</p>\n",
    ),
    (
        "the paragraph before a header keeps no link reference definitions",
        "[a]: /u\n| a | b |\n|---|---|\n\n[a]\n",
        "<p>[a]: /u</p>\n<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n<p>[a]</p>\n",
    ),
    (
        "the paragraph before a header loses the backslash of `\\|`, even in code",
        "a \\| `b\\|c` \\\\| d\n| x |\n|-|\n",
        "<p>a | <code>b|c</code> | d</p>\n<table>\n<thead>\n<tr>\n<th>x</th>\n</tr>\n</thead>\n</table>\n",
    ),
    (
        "a list item starts before a delimiter row is tried",
        "a | b\n- | -\n",
        "<p>a | b</p>\n<ul>\n<li>| -</li>\n</ul>\n",
    ),
    (
        "one-column delimiter rows",
        "a\n-|\n\nb\n:-\n\nc\n|-:\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n</tr>\n</thead>\n</table>\n<table>\n<thead>\n<tr>\n<th align=\"left\">b</th>\n</tr>\n</thead>\n</table>\n<table>\n<thead>\n<tr>\n<th align=\"right\">c</th>\n</tr>\n</thead>\n</table>\n",
    ),
    (
        "an indented line ends a table as code",
        "a|b\n-|-\n    c|d\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n<pre><code>c|d\n</code></pre>\n",
    ),
    (
        "a block quote, a heading, a fence, a thematic break or a list ends a table",
        "a|b\n-|-\n> c\n\nd|e\n-|-\n# f\n\ng|h\n-|-\n```\ni\n```\n\nj|k\n-|-\n***\n\nl|m\n-|-\n- n\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n<blockquote>\n<p>c</p>\n</blockquote>\n<table>\n<thead>\n<tr>\n<th>d</th>\n<th>e</th>\n</tr>\n</thead>\n</table>\n<h1>f</h1>\n<table>\n<thead>\n<tr>\n<th>g</th>\n<th>h</th>\n</tr>\n</thead>\n</table>\n<pre><code>i\n</code></pre>\n<table>\n<thead>\n<tr>\n<th>j</th>\n<th>k</th>\n</tr>\n</thead>\n</table>\n<hr />\n<table>\n<thead>\n<tr>\n<th>l</th>\n<th>m</th>\n</tr>\n</thead>\n</table>\n<ul>\n<li>n</li>\n</ul>\n",
    ),
    (
        "a footnote definition ends a table",
        "a|b\n-|-\n[^1]: c\nd\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n",
    ),
    (
        "a table takes no lazy rows",
        "> a|b\n> -|-\nc|d\n",
        "<blockquote>\n<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n</blockquote>\n<p>c|d</p>\n",
    ),
    (
        "CR and CRLF line endings",
        "a|b\r-|-\rc|d\r\ne|f\r\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td>c</td>\n<td>d</td>\n</tr>\n<tr>\n<td>e</td>\n<td>f</td>\n</tr>\n</tbody>\n</table>\n",
    ),
    (
        "a line of `|` alone is not a row",
        "| a |\n| - |\n|\n| b |\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n</tr>\n</thead>\n</table>\n<p>|\n| b |</p>\n",
    ),
    (
        "a setext underline wins over a delimiter row",
        "a|b\n---\n",
        "<h2>a|b</h2>\n",
    ),
    (
        "a setext underline under link reference definitions is no delimiter row",
        "[l]: /u\n- \n| - |\n| b |\n",
        "<table>\n<thead>\n<tr>\n<th>-</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td>b</td>\n</tr>\n</tbody>\n</table>\n",
    ),
    (
        "cells keep backslashes before other characters",
        "| \\a | \\\\ | \\` |\n|-|-|-|\n| `\\\\|` | a\\\\\\|b | \\\\\\\\| |\n",
        "<table>\n<thead>\n<tr>\n<th>\\a</th>\n<th>\\</th>\n<th>`</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td><code>\\|</code></td>\n<td>a\\|b</td>\n<td>\\|</td>\n</tr>\n</tbody>\n</table>\n",
    ),
    (
        "a table in a block quote and in a list item",
        "> a | b\n> --|--\n> c | d\n\n- e | f\n  --|--\n  g\n",
        "<blockquote>\n<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td>c</td>\n<td>d</td>\n</tr>\n</tbody>\n</table>\n</blockquote>\n<ul>\n<li>\n<table>\n<thead>\n<tr>\n<th>e</th>\n<th>f</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td>g</td>\n<td></td>\n</tr>\n</tbody>\n</table>\n</li>\n</ul>\n",
    ),
    (
        "tabs, vertical tabs and form feeds after a pipe",
        "a\t|\u{b}b\n|-\t|\t-|\n c\t|\u{c} d \n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td>c</td>\n<td>d</td>\n</tr>\n</tbody>\n</table>\n",
    ),
    (
        "a delimiter row that is also a list item",
        "a\t|\tb\n-\t|\t-\n",
        "<p>a\t|\tb</p>\n<ul>\n<li>|\t-</li>\n</ul>\n",
    ),
    (
        "a row with only an empty cell",
        "a|b\n-|-\n||\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td></td>\n<td></td>\n</tr>\n</tbody>\n</table>\n",
    ),
    (
        "leading spaces before a header and a row",
        "  a | b\n   -|-\n c | d\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n<tbody>\n<tr>\n<td>c</td>\n<td>d</td>\n</tr>\n</tbody>\n</table>\n",
    ),
    (
        "a table interrupts no paragraph but ends one",
        "p\na|b\n-|-\n",
        "<p>p</p>\n<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n",
    ),
    (
        "a delimiter row with more cells than the header",
        "a|b\n-|-|-\n",
        "<p>a|b\n-|-|-</p>\n",
    ),
    (
        "a header with a trailing backslash",
        "a|b\\\n-|-\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b\\</th>\n</tr>\n</thead>\n</table>\n",
    ),
    (
        "an HTML block of type 7 ends a table",
        "a|b\n-|-\n<x-y>\n",
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n<x-y>\n",
    ),
    (
        "a task item inside a block quote on the same line is an ordinary item",
        "> - [ ] foo\n",
        "<blockquote>\n<ul>\n<li>[ ] foo</li>\n</ul>\n</blockquote>\n",
    ),
    (
        "[X] checks a box",
        "- [X] foo\n",
        "<ul>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> foo</li>\n</ul>\n",
    ),
    (
        "[x] anywhere on the line checks the box",
        "- [ ] a [x]\n- [ ] b [X]\n",
        "<ul>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> a [x]</li>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> b [X]</li>\n</ul>\n",
    ),
    (
        "a box needs a space after it",
        "- [ ]\n- [x]\n- [ ]a\n",
        "<ul>\n<li>[ ]</li>\n<li>[x]</li>\n<li>[ ]a</li>\n</ul>\n",
    ),
    (
        "a box with only spaces after it is an empty task",
        "- [ ] \n- [x]  \n",
        "<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> </li>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> </li>\n</ul>\n",
    ),
    (
        "ordered task items",
        "1. [ ] a\n2) [x] b\n10. [ ] c\n",
        "<ol>\n<li><input type=\"checkbox\" disabled=\"\" /> a</li>\n</ol>\n<ol start=\"2\">\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> b</li>\n</ol>\n<ol start=\"10\">\n<li><input type=\"checkbox\" disabled=\"\" /> c</li>\n</ol>\n",
    ),
    (
        "an item opened after another list marker is not a task",
        "- - [ ] a\n",
        "<ul>\n<li>\n<ul>\n<li>[ ] a</li>\n</ul>\n</li>\n</ul>\n",
    ),
    (
        "tabs around the box",
        "-\t[ ]\tfoo\n",
        "<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> foo</li>\n</ul>\n",
    ),
    (
        "the text after the box starts no block",
        "- [ ] # foo\n- [ ] > bar\n",
        "<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> # foo</li>\n<li><input type=\"checkbox\" disabled=\"\" /> &gt; bar</li>\n</ul>\n",
    ),
    (
        "five spaces after the marker make indented code, not a task",
        "-     [ ] foo\n",
        "<ul>\n<li>\n<pre><code>[ ] foo\n</code></pre>\n</li>\n</ul>\n",
    ),
    (
        "a loose task list",
        "- [ ] a\n\n- [x] b\n",
        "<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> \n<p>a</p>\n</li>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> \n<p>b</p>\n</li>\n</ul>\n",
    ),
    (
        "a box that is not ` `, `x` or `X`",
        "- [y] a\n- [  ] b\n- [] c\n",
        "<ul>\n<li>[y] a</li>\n<li>[  ] b</li>\n<li>[] c</li>\n</ul>\n",
    ),
    (
        "a continuation line read as a task line",
        "- ```\n  ```\n  1234567890. [ ] x\n",
        "<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> \n<pre><code></code></pre>\n4567890. [ ] x</li>\n</ul>\n",
    ),
    (
        "task items in a nested list",
        "- a\n  - [x] b\n  * [ ] c\n",
        "<ul>\n<li>a\n<ul>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> b</li>\n</ul>\n<ul>\n<li><input type=\"checkbox\" disabled=\"\" /> c</li>\n</ul>\n</li>\n</ul>\n",
    ),
    (
        "a footnote definition interrupts a paragraph",
        "a\n[^1]: b\n",
        "<p>a</p>\n",
    ),
    (
        "a line of spaces ends a footnote definition",
        "[^1]: a\n  \n    b\n",
        "<pre><code>b\n</code></pre>\n",
    ),
    (
        "an empty line continues a footnote definition",
        "[^1]: a\n\n    b\n",
        "",
    ),
    (
        "in a block quote, a `>` line is not empty",
        "> [^1]: a\n>\n>     b\n",
        "<blockquote>\n<pre><code>b\n</code></pre>\n</blockquote>\n",
    ),
    (
        "an empty footnote definition takes the next indented line",
        "[^1]:\n    a\n",
        "",
    ),
    (
        "lazy continuation inside a footnote definition",
        "[^1]: a\nb\n\nc\n",
        "<p>c</p>\n",
    ),
    (
        "not footnote definitions",
        "[^a b]: x\n\n[^]: y\n\n    [^1]: z\n\n[^1] : w\n",
        "<pre><code>[^1]: z\n</code></pre>\n<p>[^1] : w</p>\n",
    ),
    (
        "a footnote definition needs no space after its colon",
        "[^1]:v\n\nw\n",
        "<p>w</p>\n",
    ),
    (
        "a footnote definition in a list item",
        "- [^1]: x\n- y\n",
        "<ul>\n<li></li>\n<li>y</li>\n</ul>\n",
    ),
    (
        "nested footnote definitions",
        "[^a]: [^b]: x\n\ny\n",
        "<p>y</p>\n",
    ),
];

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&Gfm);
    registry
}

/// What renders differently from `expected`, through the tree or through
/// the graph, described for a failure message. The graph must also match
/// `prose@1` and leave nothing unrendered.
fn failure(registry: &Registry, name: &str, markdown: &str, expected: &str) -> Option<String> {
    let tree = to_html_gfm(&parse_gfm(markdown));
    let resolved = pipeline::graph(registry, &Gfm, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    let view = GraphView::new(&resolved.graph).unwrap();
    let problems = check(&view, &[&PROSE]);
    let graph = pipeline::html(registry, &Gfm, "example.md", markdown)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    (tree != expected
        || graph.html != expected
        || !problems.is_empty()
        || !graph.unrendered.is_empty())
    .then(|| {
        format!(
            "{name}\n--- markdown\n{markdown:?}\n--- expected\n{expected:?}\n--- tree\n{tree:?}\n\
                 --- graph\n{:?}\n--- schema problems {problems:?}, unrendered {:?}\n",
            graph.html, graph.unrendered
        )
    })
}

#[test]
fn quirks_render_as_cmark_gfm_renders_them() {
    let registry = registry();
    let failed: Vec<String> = CASES
        .iter()
        .filter_map(|(name, markdown, expected)| failure(&registry, name, markdown, expected))
        .collect();
    assert!(
        failed.is_empty(),
        "{} of {} cases failed\n\n{}",
        failed.len(),
        CASES.len(),
        failed.join("\n")
    );
}

/// The syntax tree of a table: the paragraph before its header, rows that
/// keep the cells written, alignments on the table, and spans that point
/// at each cell's text, past removed backslashes.
#[test]
fn a_table_tree() {
    let source = "p \\| q\n| a | b\\|c |\n|:-|-:|\n| d |\n";
    let expected = "\
document 0..34
  paragraph 0..6
    text 0..6 \"p | q\"
  table 7..33 align=left,right
    table-row 7..19 header=true
      table-cell 9..10
        text 9..10 \"a\"
      table-cell 13..17
        text 13..17 \"b|c\"
    table-row 28..33 header=false
      table-cell 30..31
        text 30..31 \"d\"
";
    let tree = parse_gfm(source);
    assert_eq!(outline(&tree), expected);
    assert_eq!(&source[13..17], "b\\|c");
}

/// A cell's text is trimmed of spaces, tabs and line endings, as cmark
/// trims it, but keeps vertical tabs and form feeds at its edges, which
/// cmark-gfm writes out (and `lim`, like every control character, as
/// U+FFFD).
#[test]
fn cells_keep_vertical_tabs_and_form_feeds() {
    let tree = parse_gfm("a|b\n-|-\n\u{b}c\u{c} |d\n");
    let row = &tree.children[0].children[1];
    assert_eq!(
        row.children[0].children[0].kind,
        Kind::Text("\u{b}c\u{c}".to_owned())
    );
}

/// A task list item is its own kind in the tree; other items stay items.
#[test]
fn task_items_in_the_tree() {
    let tree = parse_gfm("- [ ] a\n- [x] b\n- c\n");
    let list = &tree.children[0];
    let kinds: Vec<&Kind> = list.children.iter().map(|item| &item.kind).collect();
    assert_eq!(
        kinds,
        [
            &Kind::TaskItem { checked: false },
            &Kind::TaskItem { checked: true },
            &Kind::Item
        ]
    );
    // CommonMark reads the same text as plain items.
    let tree = liminal_commonmark::parse("- [ ] a\n");
    assert_eq!(tree.children[0].children[0].kind, Kind::Item);
}

/// Every count of a Kind in a tree.
fn count(node: &Node, kind: &str) -> usize {
    usize::from(node.kind.name() == kind)
        + node
            .children
            .iter()
            .map(|child| count(child, kind))
            .sum::<usize>()
}

/// A table stops taking rows once it has padded more than 0x80000 missing
/// cells, as cmark-gfm stops: under a header of 100 columns, rows of one
/// cell pad 99 each, so the table takes 5296 of them, and the next line
/// starts a paragraph. cmark-gfm renders 5297 `<tr>` for this text.
#[test]
fn padded_cells_stop_a_table_where_cmark_gfm_stops_it() {
    let mut text = vec!["h"; 100].join("|");
    text.push('\n');
    text.push_str(&vec!["-"; 100].join("|"));
    text.push('\n');
    text.push_str(&"x\n".repeat(5400));
    let tree = parse_gfm(&text);
    assert_eq!(count(&tree, "table-row"), 5297);
    assert_eq!(count(&tree, "paragraph"), 1);
    let html = to_html_gfm(&tree);
    assert_eq!(html.matches("<tr>").count(), 5297);
    assert_eq!(html.matches("<td>").count(), 5296 * 100);
    let rest = "x\n".repeat(5400 - 5296);
    assert!(html.ends_with(&format!("</table>\n<p>{}</p>\n", rest.trim_end())));
}

/// Tables, task items and footnote definitions are GFM's: CommonMark reads
/// the same text as it always has.
#[test]
fn commonmark_reads_none_of_them() {
    let text = "a | b\n-|-\n\n- [x] c\n\n[^1]: d e\n";
    assert_eq!(
        liminal_commonmark::to_html(&liminal_commonmark::parse(text)),
        "<p>a | b\n-|-</p>\n<ul>\n<li>[x] c</li>\n</ul>\n<p>[^1]: d e</p>\n"
    );
    assert_eq!(
        to_html_gfm(&parse_gfm(text)),
        "<table>\n<thead>\n<tr>\n<th>a</th>\n<th>b</th>\n</tr>\n</thead>\n</table>\n<ul>\n<li><input type=\"checkbox\" checked=\"\" disabled=\"\" /> c</li>\n</ul>\n"
    );
}

/// HTML blocks of kinds 1 to 5 (`<script`, `<pre`, `<style` and
/// `<textarea`, comments, processing instructions, declarations and CDATA
/// sections) run until their end condition or their container's end, blank
/// lines included. cmark-gfm writes every line they took in, a last blank
/// line too. (name, Markdown, cmark-gfm's HTML)
const HTML_BLOCK_ENDS: &[(&str, &str, &str)] = &[
    (
        "a `<script` block at the end of the document",
        "<script\nx\n\n",
        "&lt;script\nx\n\n",
    ),
    (
        "several blank lines at the end of the document",
        "<script\nx\n\n\n\n",
        "&lt;script\nx\n\n\n\n",
    ),
    ("a block with only its first line", "<pre\n\n", "<pre\n\n"),
    (
        "a `<style` block that takes in a heading",
        "<style\n\n# h\n\n",
        "&lt;style\n\n# h\n\n",
    ),
    ("a comment", "<!-- a\n\n", "<!-- a\n\n"),
    ("a processing instruction", "<?x\n\n", "<?x\n\n"),
    ("a declaration", "<!X\n\n", "<!X\n\n"),
    ("a CDATA section", "<![CDATA[\n\n", "<![CDATA[\n\n"),
    (
        "CRLF line endings",
        "<script\r\nx\r\n\r\n",
        "&lt;script\nx\n\n",
    ),
    (
        "in a list item, before the next item",
        "- <pre\n  x\n\n\n- b\n",
        "<ul>\n<li>\n<pre\nx\n\n\n</li>\n<li>\n<p>b</p>\n</li>\n</ul>\n",
    ),
    (
        "in the last list item",
        "- <pre\n  x\n\n",
        "<ul>\n<li>\n<pre\nx\n\n</li>\n</ul>\n",
    ),
    (
        "in a list item, before a paragraph",
        "- <pre\n  x\n\nfoo\n",
        "<ul>\n<li>\n<pre\nx\n\n</li>\n</ul>\n<p>foo</p>\n",
    ),
    (
        "in a list item, a blank line of the item's indent",
        "- <pre\n  x\n  \n- b\n",
        "<ul>\n<li>\n<pre\nx\n\n</li>\n<li>\n<p>b</p>\n</li>\n</ul>\n",
    ),
    (
        "in a list item, spaces past the item's indent are kept",
        "- <pre\n  x\n     \n- b\n",
        "<ul>\n<li>\n<pre\nx\n   \n</li>\n<li>\n<p>b</p>\n</li>\n</ul>\n",
    ),
    (
        "in a list item that holds nothing else",
        "- <pre\n\n\n",
        "<ul>\n<li>\n<pre\n\n\n</li>\n</ul>\n",
    ),
    (
        "in a block quote",
        "> <pre\n> x\n>\n",
        "<blockquote>\n<pre\nx\n\n</blockquote>\n",
    ),
    (
        "in a block quote, before a paragraph",
        "> <pre\n> x\n>\nfoo\n",
        "<blockquote>\n<pre\nx\n\n</blockquote>\n<p>foo</p>\n",
    ),
    (
        "in a list in a block quote",
        "> - <pre\n>   x\n>\n> - b\n",
        "<blockquote>\n<ul>\n<li>\n<pre\nx\n\n</li>\n<li>\n<p>b</p>\n</li>\n</ul>\n</blockquote>\n",
    ),
    (
        "in a footnote definition",
        "a[^1]\n\n[^1]: <pre\n    x\n\n",
        "<p>a<sup class=\"footnote-ref\"><a href=\"#fn-1\" id=\"fnref-1\" data-footnote-ref>1</a></sup></p>\n<section class=\"footnotes\" data-footnotes>\n<ol>\n<li id=\"fn-1\">\n<pre\nx\n\n<a href=\"#fnref-1\" class=\"footnote-backref\" data-footnote-backref data-footnote-backref-idx=\"1\" aria-label=\"Back to reference 1\">\u{21a9}</a>\n</li>\n</ol>\n</section>\n",
    ),
    (
        "in a footnote definition, before a paragraph",
        "a[^1]\n\n[^1]: <pre\n    x\n\n\nb\n",
        "<p>a<sup class=\"footnote-ref\"><a href=\"#fn-1\" id=\"fnref-1\" data-footnote-ref>1</a></sup></p>\n<p>b</p>\n<section class=\"footnotes\" data-footnotes>\n<ol>\n<li id=\"fn-1\">\n<pre\nx\n\n\n<a href=\"#fnref-1\" class=\"footnote-backref\" data-footnote-backref data-footnote-backref-idx=\"1\" aria-label=\"Back to reference 1\">\u{21a9}</a>\n</li>\n</ol>\n</section>\n",
    ),
    (
        "a block of kind 6 ends at a blank line and keeps none",
        "<div>\nx\n\n",
        "<div>\nx\n",
    ),
    (
        "nor does a block of kind 7",
        "- <a>\n\n\n- b\n",
        "<ul>\n<li>\n<a>\n</li>\n<li>\n<p>b</p>\n</li>\n</ul>\n",
    ),
];

#[test]
fn html_blocks_keep_their_last_blank_lines() {
    let registry = registry();
    let failed: Vec<String> = HTML_BLOCK_ENDS
        .iter()
        .filter_map(|(name, markdown, expected)| failure(&registry, name, markdown, expected))
        .collect();
    assert!(
        failed.is_empty(),
        "{} of {} cases failed\n\n{}",
        failed.len(),
        HTML_BLOCK_ENDS.len(),
        failed.join("\n")
    );
}

/// CommonMark renders an HTML block that ends with a blank line as it
/// always has, one line ending short of `cmark`: its behaviour does not
/// change with GFM's.
#[test]
fn commonmark_keeps_its_html_block_ends() {
    let mut registry = Registry::new();
    registry.register(&liminal_commonmark::CommonMark);
    for (markdown, expected) in [
        ("<pre\nx\n\n", "<pre\nx\n"),
        (
            "- <pre\n  x\n\n\n- b\n",
            "<ul>\n<li>\n<pre\nx\n\n</li>\n<li>\n<p>b</p>\n</li>\n</ul>\n",
        ),
    ] {
        let tree = liminal_commonmark::parse(markdown);
        assert_eq!(liminal_commonmark::to_html(&tree), expected, "{markdown:?}");
        let graph = pipeline::html(&registry, &liminal_commonmark::CommonMark, "a.md", markdown)
            .unwrap_or_else(|error| panic!("{markdown:?}: {error}"));
        assert_eq!(graph.html, expected, "{markdown:?}");
    }
}
