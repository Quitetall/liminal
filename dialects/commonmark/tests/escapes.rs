//! Text is written with only the escapes it needs to read back the same.
//!
//! The examples below are prose read as one dialect and written as
//! Markdown. Each shows the text written now; the comment before it shows
//! what was written when every ASCII punctuation character was escaped.
//! Every example also reads back, as the dialect it is written in, to the
//! HTML its source renders to.
//!
//! The corpus test writes every Markdown file under `docs/`, `examples/`
//! and `dialects/*/` in each Markdown flavor, and reads it back.

use std::path::{Path, PathBuf};

use liminal_commonmark::{CommonMark, Gfm, Gfmx};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_org::Org;

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry.register(&Gfmx);
    registry.register(&Org);
    registry
}

/// `text` read as `from`, through the graph and out as `to`, with every
/// loss reported.
fn convert_text(
    registry: &Registry,
    from: &'static dyn Dialect,
    to: &'static dyn Dialect,
    text: &str,
) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, from, "example", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, to).expect("an emitter")
}

fn html(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> String {
    pipeline::html(registry, dialect, "example", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"))
        .html
}

fn notes(losses: &[Loss]) -> Vec<String> {
    losses
        .iter()
        .map(|loss| match &loss.what {
            LossWhat::Note(note) => format!("{}: {note}", loss.kind),
            other => format!("{}: {other:?}", loss.kind),
        })
        .collect()
}

/// `source`, read as `from` and written as `to`, is `written`, with no
/// loss; it reads back as `to` to the HTML `source` renders to as `from`,
/// and writing it again changes nothing.
fn check(from: &'static dyn Dialect, to: &'static dyn Dialect, source: &str, written: &str) {
    let registry = registry();
    let (text, losses) = convert_text(&registry, from, to, source);
    assert_eq!(text, written, "{source:?} written as {}", to.id());
    assert!(losses.is_empty(), "{source:?}: {:?}", notes(&losses));
    assert_eq!(
        html(&registry, to, &text),
        html(&registry, from, source),
        "{text:?} read back as {}",
        to.id()
    );
    let (twice, _) = convert_text(&registry, to, to, &text);
    assert_eq!(twice, text, "{text:?} written again as {}", to.id());
}

/// The example this work began with: Org text with a plain URL and a
/// link. GFM would make a link of the plain URL, so one character of it
/// is escaped there; CommonMark would not, so nothing is.
#[test]
fn an_org_url_and_link_are_written_with_one_escape() {
    let registry = registry();
    let source = "See https://orgmode.org and [[https://orgmode.org][the site]], reads, done.\n";
    // Before: See https\:\/\/orgmode\.org and [the site](<https\:\/\/orgmode\.org>)\, reads\, done\.
    let (gfm, _) = convert_text(&registry, &Org, &Gfm, source);
    assert_eq!(
        gfm,
        "See https\\://orgmode.org and [the site](https://orgmode.org), reads, done.\n"
    );
    let (commonmark, _) = convert_text(&registry, &Org, &CommonMark, source);
    assert_eq!(
        commonmark,
        "See https://orgmode.org and [the site](https://orgmode.org), reads, done.\n"
    );
    for (dialect, text) in [
        (&Gfm as &'static dyn Dialect, &gfm),
        (&CommonMark, &commonmark),
    ] {
        assert!(
            html(&registry, dialect, text).contains(
                "See https://orgmode.org and <a href=\"https://orgmode.org\">the site</a>, reads, done."
            ),
            "{text:?}"
        );
    }
}

#[test]
fn urls_in_prose_are_escaped_only_where_gfm_would_link_them() {
    // Before: See https\:\/\/example\.com\/a\_b and www\.example\.com\, or
    // ftp\:\/\/files\.example\.org\/pub\/\.
    check(
        &CommonMark,
        &Gfm,
        "See https://example.com/a_b and www.example.com, or ftp://files.example.org/pub/.\n",
        "See https\\://example.com/a_b and www\\.example.com, or ftp\\://files.example.org/pub/.\n",
    );
    check(
        &CommonMark,
        &CommonMark,
        "See https://example.com/a_b and www.example.com.\n",
        "See https://example.com/a_b and www.example.com.\n",
    );
    // A link whose text is its URL is written as the URL where GFM links
    // it the same, else as an autolink.
    check(
        &CommonMark,
        &Gfm,
        "Go to <https://example.com>. Or (<https://example.com/a>) or x<https://example.com>\n",
        "Go to https://example.com. Or (https://example.com/a) or x<https://example.com>\n",
    );
    check(
        &Gfm,
        &CommonMark,
        "Go to https://example.com, or www.example.com.\n",
        "Go to <https://example.com>, or [www.example.com](http://www.example.com).\n",
    );
}

#[test]
fn underscores_and_stars_inside_words_and_math_are_left_alone() {
    // Before: Call snake\_case\_name from my\_module\, not \_private\.
    check(
        &CommonMark,
        &Gfm,
        "Call snake\\_case\\_name from my\\_module, not \\_private.\n",
        "Call snake_case_name from my_module, not \\_private.\n",
    );
    // Before: 2\*3 \= 6 and 2 \* 3 \= 6\, a\*b\*c
    check(
        &CommonMark,
        &Gfm,
        "2\\*3 = 6 and 2 * 3 = 6, a\\*b\\*c\n",
        "2\\*3 = 6 and 2 * 3 = 6, a\\*b\\*c\n",
    );
    check(
        &CommonMark,
        &CommonMark,
        "*Note*: \\*not emphasis\\*, a \\_ b\n",
        "*Note*: \\*not emphasis\\*, a _ b\n",
    );
}

#[test]
fn line_starts_are_escaped_only_where_they_would_start_a_block() {
    // Before: Use \#hashtags\; issue \#42 is fixed\.
    check(
        &CommonMark,
        &Gfm,
        "Use #hashtags; issue #42 is fixed.\n",
        "Use #hashtags; issue #42 is fixed.\n",
    );
    // Before: 2024\. A year of change\.
    check(
        &CommonMark,
        &Gfm,
        "2024\\. A year of change.\n",
        "2024\\. A year of change.\n",
    );
    // A paragraph's later line interrupts it only as a list starting at 1.
    check(
        &CommonMark,
        &Gfm,
        "The year was\n2024. A good one, and\n1\\. was first.\n",
        "The year was\n2024. A good one, and\n1\\. was first.\n",
    );
    check(
        &CommonMark,
        &Gfm,
        "\\# not a heading\n\\- not a list, + not either\n\\> not a quote\n#hashtag\n",
        "\\# not a heading\n\\- not a list, + not either\n\\> not a quote\n#hashtag\n",
    );
}

#[test]
fn pipes_are_escaped_in_tables_only() {
    // Before: Pipes \| in prose\, a\|b\.
    check(
        &CommonMark,
        &Gfm,
        "Pipes | in prose, a|b.\n",
        "Pipes | in prose, a|b.\n",
    );
    check(
        &Gfm,
        &Gfm,
        "| a | b |\n| - | - |\n| x \\| y | a\\|b |\n",
        "| a | b |\n| --- | --- |\n| x \\| y | a\\|b |\n",
    );
}

#[test]
fn comparisons_and_ampersands_are_escaped_only_where_they_read_as_markup() {
    // Before: x\<y\, a \< b\, a \<\= b and 3\>2
    check(
        &CommonMark,
        &Gfm,
        "x\\<y, a < b, a <= b and 3>2\n",
        "x\\<y, a < b, a <= b and 3>2\n",
    );
    // Before: Tom \& Jerry\, AT\&T\, and \&amp\; as written\.
    check(
        &CommonMark,
        &Gfm,
        "Tom & Jerry, AT&T, and \\&amp; as written.\n",
        "Tom & Jerry, AT&T, and \\&amp; as written.\n",
    );
}

#[test]
fn backslashes_and_windows_paths_are_escaped_only_before_punctuation() {
    // Before: C\:\\Users\\me and \\\\server\\share\\ end\\
    check(
        &CommonMark,
        &Gfm,
        "C:\\Users\\me and \\\\\\server\\share\\ end\\\\\n",
        "C:\\Users\\me and \\\\\\server\\share\\ end\\\\\n",
    );
}

#[test]
fn link_destinations_and_titles_are_escaped_only_as_needed() {
    // Before: [a](<https\:\/\/example\.com\/a\_\(b\)> "t \"q\"")
    check(
        &CommonMark,
        &Gfm,
        "[a](https://example.com/a_(b) \"t \\\"q\\\"\")\n",
        "[a](https://example.com/a_(b) 't \"q\"')\n",
    );
    check(
        &CommonMark,
        &CommonMark,
        "[a](<x)y> \"it's\") [b](<>) [c](< > 'say \"x\" & it\\'s')\n",
        "[a](x\\)y \"it's\") [b]() [c](%20 \"say \\\"x\\\" & it's\")\n",
    );
}

#[test]
fn gfm_extras_are_escaped_only_in_gfm() {
    // Before: \~\/bin\, \~5 minutes\, \~\~ok\~\~ and \[x\]
    check(
        &CommonMark,
        &Gfm,
        "~/bin, ~5 minutes, ~~ok~~ and [x]\n",
        "\\~/bin, \\~5 minutes, \\~\\~ok\\~\\~ and [x]\n",
    );
    // `[x]` is escaped only where it would check a task, which these are
    // not.
    check(
        &CommonMark,
        &Gfm,
        "- \\[ ] not done, [x] or [X]\n- \\[x] done\n",
        "- \\[ ] not done, [x] or [X]\n- \\[x] done\n",
    );
    check(
        &CommonMark,
        &CommonMark,
        "~/bin, ~~ok~~ and $5 or {x}\n",
        "~/bin, ~~ok~~ and $5 or {x}\n",
    );
    // Any `$` that could open math is escaped, though `$10` has nothing
    // after it to close it; `{x}` is not attributes.
    check(
        &CommonMark,
        &Gfmx,
        "$5 and $10, or a {x} and :smile:\n",
        "\\$5 and \\$10, or a {x} and :smile:\n",
    );
}

/// The Markdown files of the repository, outside `conformance/`.
fn corpus() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    let mut pending = vec![root.join("docs"), root.join("examples")];
    for dialect in std::fs::read_dir(root.join("dialects")).expect("dialects/ lists") {
        pending.push(dialect.expect("a dialect directory").path());
    }
    while let Some(path) = pending.pop() {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if matches!(name, "conformance" | "target") || name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            for entry in std::fs::read_dir(&path).expect("the directory lists") {
                pending.push(entry.expect("an entry").path());
            }
        } else if path.extension().is_some_and(|extension| extension == "md") {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// Every Markdown file under `docs/`, `examples/` and `dialects/*/`, read
/// and written in each flavor, reads back to the same HTML; written
/// again, it is the same text.
#[test]
fn the_repository_markdown_reads_back_from_its_emitted_text() {
    let registry = registry();
    let files = corpus();
    assert!(files.len() >= 10, "{files:?}");
    let mut failed = Vec::new();
    for path in &files {
        let source = std::fs::read_to_string(path).expect("the file reads");
        for dialect in [&CommonMark as &'static dyn Dialect, &Gfm, &Gfmx] {
            let (once, losses) = convert_text(&registry, dialect, dialect, &source);
            let expected = html(&registry, dialect, &source);
            let mut problems = Vec::new();
            if !losses.is_empty() {
                problems.push(format!("losses {:?}", notes(&losses)));
            }
            if html(&registry, dialect, &once) != expected {
                problems.push("the HTML differs".to_owned());
            }
            if convert_text(&registry, dialect, dialect, &once).0 != once {
                problems.push("written again, the text differs".to_owned());
            }
            if !problems.is_empty() {
                failed.push(format!(
                    "{} as {}: {problems:?}",
                    path.display(),
                    dialect.id()
                ));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
