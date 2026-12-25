//! Fountain (`fountain@1`), a grammar file `lim` carries: a screenplay is
//! prose, so it renders, converts and is checked as Markdown is.

use liminal_dialect::emit::convert;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};

const SCREENPLAY: &str = include_str!("../../../examples/screenplay/the-last-lamp.fountain");

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(liminal_grammar::fountain());
    registry.register(&liminal_commonmark::Gfmx);
    registry
}

/// `source` as HTML, with nothing left unrendered and no problem.
fn html(source: &str) -> String {
    let fountain = liminal_grammar::fountain();
    let parsed = fountain.parse(source);
    assert!(
        parsed.diagnostics().is_empty(),
        "{source:?}: {:?}",
        parsed.diagnostics()
    );
    let page = pipeline::html(&registry(), fountain, "play.fountain", source).expect("html");
    assert!(page.unrendered.is_empty(), "{:?}", page.unrendered);
    page.html
}

#[test]
fn fountain_is_a_language_lim_carries() {
    let fountain = liminal_grammar::fountain();
    assert_eq!(fountain.id(), "fountain@1");
    assert_eq!(fountain.extensions(), ["fountain"]);
}

#[test]
fn each_element_of_a_screenplay_is_read() {
    let cases = [
        // A scene heading, with its number as a pair.
        (
            "INT. KITCHEN - DAY #1A#\n",
            "<h2 class=\"scene\" data-number=\"1A\">INT. KITCHEN - DAY</h2>\n",
        ),
        // A `#` that does not end a number is text of the heading.
        (
            "int. apartment #3 - day\n\nShe waits.\n",
            "<h2 class=\"scene\">int. apartment #3 - day</h2>\n<div class=\"action\">\n<p>She waits.</p>\n</div>\n",
        ),
        // A forced scene heading; a line like one with no blank line
        // after it is action.
        (
            ".FLASHBACK\n\nEST. 1910, the house\nstill stands.\n",
            "<h2 class=\"scene\">FLASHBACK</h2>\n<div class=\"action\">\n<p>EST. 1910, the house<br />\nstill stands.</p>\n</div>\n",
        ),
        // Transitions, forced and not, and centered text.
        (
            "CUT TO:\n\n> FADE OUT.\n\n>THE END<\n",
            "<div class=\"transition\">\n<p>CUT TO:</p>\n</div>\n<div class=\"transition\">\n<p>FADE OUT.</p>\n</div>\n<div class=\"centered\">\n<p>THE END</p>\n</div>\n",
        ),
        // Dialogue: an extension, a parenthetical, a forced name, and the
        // second of two who speak at once.
        (
            "MARA (CONT'D)\n(quietly)\nStill here.\n\n@McCLANE\nYippee.\n\nBRICK ^\nNobody.\n",
            "<div class=\"dialogue\">\n<div class=\"character\">\n<p>MARA (CONT'D)</p>\n</div>\n<div class=\"parenthetical\">\n<p>(quietly)</p>\n</div>\n<div class=\"speech\">\n<p>Still here.</p>\n</div>\n</div>\n<div class=\"dialogue\">\n<div class=\"character\">\n<p>McCLANE</p>\n</div>\n<div class=\"speech\">\n<p>Yippee.</p>\n</div>\n</div>\n<div class=\"dialogue dual\">\n<div class=\"character\">\n<p>BRICK</p>\n</div>\n<div class=\"speech\">\n<p>Nobody.</p>\n</div>\n</div>\n",
        ),
        (
            "~Row, row\n~your boat\n",
            "<div class=\"lyrics\">\n<p>Row, row<br />\nyour boat</p>\n</div>\n",
        ),
        (
            "**Bold**, *italic*, _underline_, ***both*** and \\*stars\\*.\n",
            "<div class=\"action\">\n<p><strong>Bold</strong>, <em>italic</em>, <u>underline</u>, <strong><em>both</em></strong> and *stars*.</p>\n</div>\n",
        ),
        (
            "One.\n\n===\n\nTwo.\n",
            "<div class=\"action\">\n<p>One.</p>\n</div>\n<hr />\n<div class=\"action\">\n<p>Two.</p>\n</div>\n",
        ),
        (
            "# Act One\n\n## The Beach\n\n= She arrives.\n",
            "<h2 class=\"section\">Act One</h2>\n<h3 class=\"section\">The Beach</h3>\n<div class=\"synopsis\">\n<p>She arrives.</p>\n</div>\n",
        ),
        // Notes and the boneyard are no part of the screenplay.
        (
            "A line [[a note]] here.\n\n/* gone\nfor good */\n\nKept.\n",
            "<div class=\"action\">\n<p>A line  here.</p>\n</div>\n<div class=\"action\">\n<p>Kept.</p>\n</div>\n",
        ),
        // The title is the heading, from its indented lines; a `Title:`
        // after the title page is action.
        (
            "Title:\n    _**BRICK & STEEL**_\n    _**FULL RETIRED**_\nAuthor: Stu\n\nTitle: not one\n",
            "<div class=\"title-page\">\n<h1 class=\"title\"><u><strong>BRICK &amp; STEEL</strong></u><br />\n<u><strong>FULL RETIRED</strong></u></h1>\n<div class=\"entry\">\n<p><strong>Author:</strong> Stu</p>\n</div>\n</div>\n<div class=\"action\">\n<p>Title: not one</p>\n</div>\n",
        ),
        // Windows line endings, and names with digits.
        (
            "EXT. ROAD - DAY\r\n\r\nR2D2\r\nBeep.\r\n",
            "<h2 class=\"scene\">EXT. ROAD - DAY</h2>\n<div class=\"dialogue\">\n<div class=\"character\">\n<p>R2D2</p>\n</div>\n<div class=\"speech\">\n<p>Beep.</p>\n</div>\n</div>\n",
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(html(source), expected, "{source:?}");
    }
}

/// The levels of the headings of `html`, with their text, in order.
fn headings(html: &str) -> Vec<(u8, String)> {
    let mut found = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("<h") {
        rest = &rest[at + 2..];
        let Some(level) = rest.chars().next().and_then(|c| c.to_digit(10)) else {
            continue;
        };
        let open = rest.find('>').expect("a tag ends");
        let close = rest.find("</h").expect("a heading ends");
        found.push((
            u8::try_from(level).unwrap(),
            rest[open + 1..close].to_owned(),
        ));
    }
    found
}

#[test]
fn a_screenplay_has_its_title_as_its_heading_and_its_headings_in_order() {
    let found = headings(&html(SCREENPLAY));
    assert_eq!(
        found,
        [
            (1, "The Last Lamp"),
            (2, "Act One"),
            (2, "EXT. LIGHTHOUSE - NIGHT"),
            (2, "INT. LAMP ROOM - CONTINUOUS"),
            (2, "THE HARBOUR FROM ABOVE"),
            (2, "Act Two"),
            (2, "INT. LAMP ROOM - DAWN"),
        ]
        .map(|(level, text)| (level, text.to_owned()))
    );
}

#[test]
fn a_screenplay_is_written_as_markdown() {
    let fountain = liminal_grammar::fountain();
    let registry = registry();
    let resolved =
        pipeline::graph(&registry, fountain, "lamp.fountain", SCREENPLAY).expect("graph");
    let view = GraphView::new(&resolved.graph).expect("view");
    let document = view.documents().next().expect("a document");
    let (text, losses) =
        convert(&registry, document, &liminal_commonmark::Gfmx).expect("an emitter");
    assert!(losses.is_empty(), "{losses:?}");
    assert!(
        text.starts_with(
            ":::: {.title-page}\n# The Last Lamp {.title}\n\n::: {.entry}\n**Credit:** written by\n:::\n"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            ":::: {.dialogue .dual}\n::: {.character}\nMARA\n:::\n\n::: {.speech}\nI always do.\n:::\n::::\n"
        ),
        "{text}"
    );
    // The Markdown reads back as the same headings.
    let page =
        pipeline::html(&registry, &liminal_commonmark::Gfmx, "lamp.md", &text).expect("html");
    assert_eq!(headings(&page.html), headings(&html(SCREENPLAY)));
}

/// Emphasis marks that never close, many to a line, are read, as text.
#[test]
fn marks_that_never_close_are_read() {
    let line = "*a _b **c ***d ".repeat(100);
    let parsed = liminal_grammar::fountain().parse(&format!("{line}\n"));
    assert_eq!(parsed.diagnostics(), []);
}
