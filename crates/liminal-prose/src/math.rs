//! TeX math as MathML, for the pages of a built site, with pulldown-latex.
//!
//! The TeX is parsed whole before anything is written. TeX that does not
//! parse is written as its source in `<code class="math-error">`, with the
//! reason as its title: a page never fails to build for its math. So is
//! TeX the parser is not given:
//!
//! - TeX longer than [`MAX_TEX_BYTES`];
//! - TeX with more than [`MAX_NESTING_TOKENS`] of the characters that can
//!   nest (deep nesting makes the parser slow and can overflow its stack);
//! - TeX that defines a macro ([`DEFINING`]). A macro can expand a
//!   kilobyte of TeX into megabytes of MathML, past both limits.
//!
//! pulldown-latex 0.8.0 panics on some TeX with a non-ASCII character
//! after a command (`\char é`, or `\kern 1em` then a no-break space): it
//! steps one byte past a character. A panic while parsing or rendering is
//! caught, without its message, and the TeX is written as its source.
//!
//! # No TeX reaches the page as markup
//!
//! What pulldown-latex 0.8.0 does with text from the TeX, read in its
//! `src/mathml.rs` and `src/parser/primitives.rs`:
//!
//! - `Content::Text`, the argument of `\text{…}` and its kin, is escaped
//!   by the renderer (`&`, `<`, `>`; with a font set, character by
//!   character). It is passed on as it is, so it is not escaped twice.
//! - `Content::Function`, the argument of `\operatorname{…}` or of
//!   `\mathop{…}` with a group, is written **raw**. It is escaped here
//!   before rendering.
//! - The `annotation` of [`RenderConfig`] is written **raw**. It is given
//!   the TeX escaped here.
//! - `Content::Number` is a run of digits from the lexer; one holding
//!   anything else is not rendered.
//! - Every other content is one character, written just before a closing
//!   tag (so a `<` cannot open a tag), and attribute values are the
//!   renderer's own words and numbers.
//!
//! Then every tag of the MathML is checked ([`only_mathml`]): an element
//! or attribute pulldown-latex does not write, a comment, or a value with
//! `<` or `>` in it, and the math is written as its source instead. So a
//! later version that writes some text raw cannot put markup on a page.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

use liminal_dialect::html::escape_html;
use pulldown_latex::config::DisplayMode;
use pulldown_latex::event::{Content, Event};
use pulldown_latex::{Parser, ParserError, RenderConfig, Storage, push_mathml};

/// The most `\`, `{`, `^` and `_` a TeX source may hold. Each can open a
/// level of nesting; pulldown-latex 0.8 parses 2,000 levels on a 2 MiB
/// stack, and a long display equation holds a few hundred.
const MAX_NESTING_TOKENS: usize = 1000;

/// The longest TeX source rendered, in bytes. A long display equation is
/// a few hundred.
const MAX_TEX_BYTES: usize = 16 * 1024;

/// The control sequences that define macros, refused wherever they are.
/// pulldown-latex 0.8.0 runs `\def`, `\let`, `\futurelet`, `\newcommand`,
/// `\renewcommand` and `\providecommand`; the others are TeX's and LaTeX's
/// other ways to define one, refused in case a later version runs them.
const DEFINING: &[&str] = &[
    "DeclareMathOperator",
    "DeclareRobustCommand",
    "def",
    "edef",
    "futurelet",
    "gdef",
    "let",
    "newcommand",
    "providecommand",
    "renewcommand",
    "xdef",
];

/// The elements pulldown-latex 0.8.0 writes.
const ELEMENTS: &[&str] = &[
    "annotation",
    "math",
    "merror",
    "mfrac",
    "mi",
    "mn",
    "mo",
    "mover",
    "mroot",
    "mrow",
    "mspace",
    "msqrt",
    "msub",
    "msubsup",
    "msup",
    "mtable",
    "mtd",
    "mtext",
    "mtr",
    "munder",
    "munderover",
    "semantics",
];

/// The attributes pulldown-latex 0.8.0 writes.
const ATTRIBUTES: &[&str] = &[
    "class",
    "depth",
    "display",
    "displaystyle",
    "encoding",
    "height",
    "largeop",
    "linethickness",
    "mathvariant",
    "maxsize",
    "minsize",
    "movablelimits",
    "scriptlevel",
    "stretchy",
    "style",
    "symmetric",
    "width",
    "xmlns",
];

/// Append `tex` as a MathML `<math>` element, `display="block"` for
/// display math, with the TeX as its annotation; or, if it cannot be
/// rendered, the escaped TeX in `<code class="math-error">`, and then why
/// it was not rendered is returned.
pub(crate) fn mathml(tex: &str, display: bool, out: &mut String) -> Option<String> {
    let tokens = tex
        .bytes()
        .filter(|b| matches!(b, b'\\' | b'{' | b'^' | b'_'))
        .count();
    let refused = if tex.len() > MAX_TEX_BYTES {
        Some("TeX too long to render")
    } else if tokens > MAX_NESTING_TOKENS {
        Some("TeX nested too deeply to render")
    } else if defines_a_macro(tex) {
        Some("TeX that defines a macro is not rendered")
    } else {
        None
    };
    if let Some(why) = refused {
        error(tex, why, out);
        return Some(why.to_owned());
    }
    match quietly(|| render(tex, display)) {
        Ok(mathml) => {
            out.push_str(&mathml);
            None
        }
        Err(why) => {
            error(tex, &why, out);
            Some(why)
        }
    }
}

/// Whether `tex` names a control sequence of [`DEFINING`]. A name is read
/// as pulldown-latex reads one: the ASCII letters after a `\`, or the one
/// character after it (`\\def` is a line break, then `def`).
fn defines_a_macro(tex: &str) -> bool {
    let mut rest = tex;
    while let Some(at) = rest.find('\\') {
        let after = &rest[at + 1..];
        let letters = after.bytes().take_while(u8::is_ascii_alphabetic).count();
        if DEFINING.contains(&&after[..letters]) {
            return true;
        }
        let symbol = after.chars().next().map_or(0, char::len_utf8);
        rest = &after[letters.max(symbol)..];
    }
    false
}

thread_local! {
    /// Whether this thread is in [`quietly`], so a panic is not reported.
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Run `work`, and if it panics, return an error instead, without the
/// panic's message. The first call installs a panic hook that hands every
/// panic outside `quietly` to the hook that was there before.
fn quietly(work: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !QUIET.with(Cell::get) {
                previous(info);
            }
        }));
    });
    let was = QUIET.with(|quiet| quiet.replace(true));
    let result = panic::catch_unwind(AssertUnwindSafe(work));
    QUIET.with(|quiet| quiet.set(was));
    result.unwrap_or_else(|_| Err("the TeX could not be read".to_owned()))
}

/// `tex` as MathML, or why it cannot be.
fn render(tex: &str, display: bool) -> Result<String, String> {
    let storage = Storage::new();
    let events = match Parser::new(tex, &storage).collect::<Result<Vec<_>, _>>() {
        Ok(events) => events,
        Err(problem) => {
            let message = problem.to_string();
            return Err(message.lines().next().unwrap_or("").to_owned());
        }
    };
    let number = |n: &str| {
        n.bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
    };
    if events
        .iter()
        .any(|event| matches!(event, Event::Content(Content::Number(n)) if !number(n)))
    {
        return Err("TeX with a number that is not digits".to_owned());
    }
    // Function names are written raw: escape them, once.
    let names: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            Event::Content(Content::Function(name)) => {
                let mut escaped = String::new();
                escape_html(name, &mut escaped);
                Some(escaped)
            }
            _ => None,
        })
        .collect();
    let mut escaped_names = names.iter();
    let events = events.into_iter().map(|event| match event {
        Event::Content(Content::Function(_)) => Ok::<_, ParserError>(Event::Content(
            Content::Function(escaped_names.next().map_or("", String::as_str)),
        )),
        other => Ok(other),
    });
    // The annotation is written raw: give it the TeX escaped, once.
    let mut annotation = String::new();
    escape_html(tex, &mut annotation);
    let config = RenderConfig {
        display_mode: if display {
            DisplayMode::Block
        } else {
            DisplayMode::Inline
        },
        annotation: Some(&annotation),
        ..RenderConfig::default()
    };
    let mut out = String::new();
    if push_mathml(&mut out, events, config).is_ok() && only_mathml(&out) {
        Ok(out)
    } else {
        Err("the MathML could not be written".to_owned())
    }
}

/// Whether every tag in `html` is one of [`ELEMENTS`] with only
/// [`ATTRIBUTES`], each with a double-quoted value that holds no `<` or
/// `>`, and `html` holds no comment or other markup declaration. A `<`
/// that opens no tag, such as an operator's, is text.
fn only_mathml(html: &str) -> bool {
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        let after = &rest[at + 1..];
        let closing = after.starts_with('/');
        let name_at = &after[usize::from(closing)..];
        let length = name_at
            .bytes()
            .take_while(u8::is_ascii_alphanumeric)
            .count();
        if length == 0 || !name_at.as_bytes()[0].is_ascii_alphabetic() {
            // `<!`, `<?` and `</` without a name are comments to HTML.
            if closing || after.starts_with(['!', '?']) {
                return false;
            }
            rest = after;
            continue;
        }
        if !ELEMENTS.contains(&&name_at[..length]) {
            return false;
        }
        let mut tag = &name_at[length..];
        loop {
            tag = tag.trim_start_matches(' ');
            if let Some(end) = tag.strip_prefix('>').or_else(|| tag.strip_prefix("/>")) {
                rest = end;
                break;
            }
            let length = tag
                .bytes()
                .take_while(|b| b.is_ascii_lowercase() || *b == b'-')
                .count();
            if closing || !ATTRIBUTES.contains(&&tag[..length]) {
                return false;
            }
            let Some(value) = tag[length..].strip_prefix("=\"") else {
                return false;
            };
            let Some(end) = value.find('"') else {
                return false;
            };
            if value[..end].contains(['<', '>']) {
                return false;
            }
            tag = &value[end + 1..];
        }
    }
    true
}

/// Append math as a site page writes it: in `<span class="math inline">`
/// or `<span class="math display">`, as `lim compile` writes the TeX, with
/// MathML inside. Returns why the TeX was not rendered, if it was not.
pub(crate) fn math_span(tex: &str, display: bool, out: &mut String) -> Option<String> {
    out.push_str(if display {
        "<span class=\"math display\">"
    } else {
        "<span class=\"math inline\">"
    });
    let why = mathml(tex, display, out);
    out.push_str("</span>");
    why
}

/// The fallback for TeX that cannot be rendered: its source, escaped.
fn error(tex: &str, why: &str, out: &mut String) {
    out.push_str("<code class=\"math-error\" title=\"");
    escape_html(why, out);
    out.push_str("\">");
    escape_html(tex, out);
    out.push_str("</code>");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(tex: &str, display: bool) -> String {
        let mut out = String::new();
        mathml(tex, display, &mut out);
        out
    }

    #[test]
    fn tex_becomes_mathml_with_its_source_as_annotation() {
        let inline = render(r"\frac{a}{b}", false);
        assert!(inline.starts_with("<math"), "{inline}");
        assert!(inline.contains("<mfrac>"), "{inline}");
        assert!(!inline.contains("display=\"block\""), "{inline}");
        assert!(
            inline.contains("<annotation encoding=\"application/x-tex\">\\frac{a}{b}</annotation>"),
            "{inline}"
        );
        let display = render(r"\sum_{i=1}^n i", true);
        assert!(display.starts_with("<math display=\"block\">"), "{display}");
        assert!(display.contains("<munderover>"), "{display}");
    }

    #[test]
    fn aligned_matrices_and_fonts_render() {
        for tex in [
            r"\begin{aligned} a &= b \\ c &= d \end{aligned}",
            r"\begin{pmatrix} 1 & 0 \\ 0 & 1 \end{pmatrix}",
            r"|x| = \begin{cases} x & x \ge 0 \\ -x & x < 0 \end{cases}",
            r"\mathbb{R}^n \alpha \hat{x} \operatorname{argmax}_x \text{if } 1.5",
            r"x < y \& z",
            r"{\color{red} x} \not= \mathrm{d}x",
            r"\fcolorbox{red}{blue}{x} \colorbox{blue}{y}",
        ] {
            let out = render(tex, true);
            assert!(out.starts_with("<math"), "{tex}: {out}");
            assert!(!out.contains("math-error"), "{tex}: {out}");
        }
        assert!(render(r"\mathbb{R}", false).contains('\u{211d}'));
    }

    #[test]
    fn malformed_tex_is_its_escaped_source() {
        for tex in [
            r"\frac{a}{",
            r"\notacommand{x}",
            "x^",
            "}",
            r"\left( x",
            "a_b_c",
        ] {
            let out = render(tex, false);
            assert!(
                out.starts_with("<code class=\"math-error\" title=\""),
                "{tex}: {out}"
            );
            assert!(!out.contains("<math"), "{tex}: {out}");
        }
        assert_eq!(
            render("<b>{", false),
            "<code class=\"math-error\" title=\"parsing error: unbalanced group found, expected it to be closed with `}`\">&lt;b&gt;{</code>"
        );
    }

    #[test]
    fn deep_nesting_is_not_parsed() {
        let deep = format!("{}x", r"\sqrt".repeat(3000));
        let out = render(&deep, true);
        assert!(
            out.starts_with(
                "<code class=\"math-error\" title=\"TeX nested too deeply to render\">"
            )
        );
        let braces = format!(
            "{}x{}",
            "{".repeat(MAX_NESTING_TOKENS),
            "}".repeat(MAX_NESTING_TOKENS)
        );
        assert!(render(&braces, false).starts_with("<math"));
    }

    #[test]
    fn spans_wrap_the_math() {
        let mut out = String::new();
        math_span("x", false, &mut out);
        assert!(
            out.starts_with("<span class=\"math inline\"><math display=\"inline\">"),
            "{out}"
        );
        assert!(out.ends_with("</math></span>"), "{out}");
        out.clear();
        math_span("x", true, &mut out);
        assert!(
            out.starts_with("<span class=\"math display\"><math display=\"block\">"),
            "{out}"
        );
    }

    /// The names of the tags in `html`, and of their attributes, as a
    /// browser would read them: `<` then a letter opens a tag.
    fn tags_and_attributes(html: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            rest = &rest[at + 1..];
            let name = rest.trim_start_matches('/');
            if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let end = name.find('>').unwrap_or(name.len());
            let mut inside = &name[..end];
            let length = inside.find([' ', '/']).unwrap_or(inside.len());
            found.push(inside[..length].to_ascii_lowercase());
            inside = &inside[length..];
            // Attribute names: what precedes each `=` outside quotes.
            let mut quoted = false;
            let mut word = String::new();
            for c in inside.chars() {
                match c {
                    '"' => quoted = !quoted,
                    '=' if !quoted => found.push(format!("@{}", word.to_ascii_lowercase())),
                    c if !quoted && (c.is_ascii_whitespace() || c == '/') => word.clear(),
                    c if !quoted => word.push(c),
                    _ => {}
                }
            }
        }
        found
    }

    /// TeX written to put markup on the page: as text, as an operator's
    /// name, closing the annotation, or breaking out of an attribute.
    const HOSTILE: [&str; 4] = [
        r"\text{<img src=x onerror=alert(1)>}",
        r"\operatorname{<script>}",
        r"x</annotation><img src=x>",
        r#"a"onmouseover="b"#,
    ];

    fn assert_no_markup(tex: &str, out: &str) {
        // Text such as `onerror=` may show, escaped; no tag or attribute
        // may be made of it.
        let lower = out.to_ascii_lowercase();
        for needle in ["<img", "<script"] {
            assert!(!lower.contains(needle), "{tex}: {needle} in {out}");
        }
        for name in tags_and_attributes(out) {
            match name.strip_prefix('@') {
                Some(attribute) => assert!(
                    ATTRIBUTES.contains(&attribute) || attribute == "title",
                    "{tex}: attribute {attribute} in {out}"
                ),
                None => assert!(
                    ELEMENTS.contains(&name.as_str()) || matches!(name.as_str(), "code" | "span"),
                    "{tex}: element {name} in {out}"
                ),
            }
        }
    }

    #[test]
    fn tex_never_writes_markup() {
        for tex in HOSTILE {
            for display in [false, true] {
                let mut out = String::new();
                math_span(tex, display, &mut out);
                assert_no_markup(tex, &out);
            }
        }
        // Each is escaped once: in the text, the operator and the
        // annotation.
        let text = render(r"\text{<img src=x onerror=alert(1)>}", false);
        assert!(
            text.contains("<mtext>&lt;img src=x onerror=alert(1)&gt;</mtext>"),
            "{text}"
        );
        assert!(
            text.contains(
                "<annotation encoding=\"application/x-tex\">\\text{&lt;img src=x onerror=alert(1)&gt;}</annotation>"
            ),
            "{text}"
        );
        let name = render(r"\operatorname{<script>}", true);
        assert!(name.contains("<mi>&lt;script&gt;</mi>"), "{name}");
        assert!(!name.contains("&amp;lt;"), "{name}");
        let quote = render(r#"\text{a"b} \operatorname{c"d}"#, false);
        assert!(quote.contains("<mtext>a\"b</mtext>"), "{quote}");
        assert!(quote.contains("<mi>c&quot;d</mi>"), "{quote}");
        assert!(quote.contains("\\text{a&quot;b}"), "{quote}");
        let amp = render(r"\text{a & b} \operatorname{x&y}", false);
        assert!(amp.contains("<mtext>a &amp; b</mtext>"), "{amp}");
        assert!(amp.contains("<mi>x&amp;y</mi>"), "{amp}");
    }

    #[test]
    fn malformed_hostile_tex_is_escaped_source() {
        for tex in [
            r"\text{<img src=x onerror=alert(1)>",
            r"\operatorname{<script>",
            r#"\frac{a"onmouseover="b}{"#,
            r"x</annotation><img src=x>}",
        ] {
            for display in [false, true] {
                let mut out = String::new();
                math_span(tex, display, &mut out);
                assert!(out.contains("<code class=\"math-error\""), "{tex}: {out}");
                assert!(!out.contains("<math"), "{tex}: {out}");
                assert_no_markup(tex, &out);
            }
        }
    }

    #[test]
    fn only_mathml_passes_only_mathml() {
        assert!(only_mathml(
            "<math display=\"block\"><mrow><mo>&lt;</mo><mo><</mo><mspace width=\"1em\" /></mrow></math>"
        ));
        assert!(only_mathml("<mtext>a\"b</mtext>"));
        for html in [
            "<math><img src=x></math>",
            "<IMG src=x>",
            "<mi onclick=\"x\">a</mi>",
            "<mi class=\"a\"onclick=\"x\">a</mi>",
            "<mi class=\"<b>\">a</mi>",
            "<mi class=x>a</mi>",
            "<!-- x -->",
            "</ x>",
            "<?x>",
            "</mi class=\"a\">",
            "<mi class=\"a",
        ] {
            assert!(!only_mathml(html), "{html}");
        }
    }

    /// The title of a math error, or `None` for MathML.
    fn refusal(out: &str) -> Option<&str> {
        let title = out.strip_prefix("<code class=\"math-error\" title=\"")?;
        title.split('"').next()
    }

    #[test]
    fn macro_definitions_are_refused() {
        for tex in [
            r"\def\a{x}\a",
            r"\def\a#1{#1#1}\a{y}",
            r"\let\a=\alpha \a",
            r"\futurelet\a\b\c",
            r"\newcommand{\a}{x}\a",
            r"\renewcommand{\a}{x}",
            r"\providecommand{\a}{x}",
            r"\gdef\a{x}",
            r"x + {\def\a{y}\a}",
        ] {
            let out = render(tex, false);
            assert_eq!(
                refusal(&out),
                Some("TeX that defines a macro is not rendered"),
                "{tex}: {out}"
            );
        }
        // Whole names only: \left is not \let, and \\def is a line
        // break and three letters.
        for tex in [
            r"\left( x \right)",
            r"\leftarrow \leq \default",
            r"\begin{aligned} a \\def \end{aligned}",
        ] {
            let out = render(tex, false);
            assert_ne!(
                refusal(&out),
                Some("TeX that defines a macro is not rendered"),
                "{tex}: {out}"
            );
        }
        assert!(render(r"\left( x \right)", false).starts_with("<math"));
    }

    /// TeX that would expand past every limit is refused at once.
    #[test]
    fn expanding_tex_is_refused_quickly() {
        use std::fmt::Write as _;
        // `\a` doubles its argument and each later macro applies the one
        // before it twice, squaring the copies of `x`: 4^(2^19) of them.
        let mut chain = String::from(r"\def\a#1{#1#1}");
        let mut previous = "a".to_owned();
        for depth in 0..20 {
            let name = format!("b{}", "y".repeat(depth));
            write!(chain, r"\def\{name}#1{{\{previous}{{\{previous}{{#1}}}}}}").unwrap();
            previous = name;
        }
        write!(chain, r"\{previous}{{x}}").unwrap();
        // A kilobyte argument repeated 512 times: 5 MB of MathML when
        // macros were expanded.
        let argument = format!(
            r"\def\a#1{{#1#1#1#1#1#1#1#1}}\def\b#1{{\a{{\a{{\a{{#1}}}}}}}}\b{{{}}}",
            "x".repeat(1000)
        );
        for tex in [chain, argument] {
            let started = std::time::Instant::now();
            let out = render(&tex, true);
            let took = started.elapsed();
            assert!(took < std::time::Duration::from_millis(250), "{took:?}");
            assert!(out.len() < 2 * tex.len() + 200, "{}", out.len());
            assert_eq!(
                refusal(&out),
                Some("TeX that defines a macro is not rendered")
            );
        }
    }

    #[test]
    fn long_tex_is_refused() {
        let long = "x".repeat(MAX_TEX_BYTES + 1);
        assert_eq!(
            refusal(&render(&long, true)),
            Some("TeX too long to render")
        );
        let fits = "x".repeat(MAX_TEX_BYTES);
        assert!(render(&fits, true).starts_with("<math"));
    }

    /// pulldown-latex 0.8.0 panicked on all but the last two of these.
    #[test]
    fn non_ascii_after_a_command_is_its_source_not_a_panic() {
        for tex in [
            "\\char é",
            "\\charé",
            "\\kern 1em\u{a0}x",
            "\\kern1em\u{a0}",
            "\\hskip 2pt\u{a0}x",
            "\\mkern 3mu\u{a0}x",
            "\\mskip 3mu\u{2003}x",
            "\\char 65\u{3000}x",
            "\\kern 1em\u{3000}x",
            "\\char`é",
            "\\char\u{a0}x",
        ] {
            for display in [false, true] {
                let out = render(tex, display);
                let mut source = String::new();
                escape_html(tex, &mut source);
                let fallback =
                    refusal(&out).is_some() && out.ends_with(&format!("\">{source}</code>"));
                assert!(out.starts_with("<math") || fallback, "{tex:?}: {out}");
            }
        }
        // The panics are caught, not avoided.
        assert_eq!(
            refusal(&render("\\char é", false)),
            Some("the TeX could not be read")
        );
        assert_eq!(
            refusal(&render("\\kern 1em\u{a0}x", true)),
            Some("the TeX could not be read")
        );
        assert!(render(r"\text{é} + \mathrm{ü}", false).starts_with("<math"));
    }

    #[test]
    fn a_caught_panic_is_an_error_and_later_panics_are_reported() {
        let caught = quietly(|| panic!("inside"));
        assert_eq!(caught, Err("the TeX could not be read".to_owned()));
        assert!(!QUIET.with(Cell::get));
        assert_eq!(quietly(|| Ok("fine".to_owned())), Ok("fine".to_owned()));
        // Outside `quietly`, a panic still unwinds as before.
        assert!(panic::catch_unwind(|| panic!("outside")).is_err());
    }
}
