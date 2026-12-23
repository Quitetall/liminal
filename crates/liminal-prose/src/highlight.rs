//! Syntax highlighting of code blocks for the pages of a built site, with
//! syntect's default syntaxes.
//!
//! Code is marked with classes, not inline styles: each scope syntect
//! finds becomes a `<span>` whose classes are the scope's atoms, each
//! after `hl-` (`hl-keyword hl-control`). [`theme_css`] writes the
//! stylesheet for them from two of syntect's default themes:
//! InspiredGitHub when the reader prefers a light scheme and
//! base16-ocean.dark when they prefer a dark one. A span carries only the
//! atoms some rule of either theme names, and a scope with none of them
//! gets no span, so the HTML stays small and every rule matches as it
//! would on syntect's own classes.
//!
//! syntect's default syntaxes have no TOML: a small TOML syntax of our own
//! ([`TOML_SYNTAX`]) is read the first time TOML is highlighted, into a set
//! of its own, which takes about a millisecond.
//!
//! Code in a language no syntax claims, or too long to highlight quickly
//! ([`MAX_CODE`], [`MAX_LINE`]), is left as it is.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::{Mutex, OnceLock, PoisonError};

use liminal_dialect::html::escape_html;
use syntect::highlighting::{Color, FontStyle, Theme, ThemeSet};
use syntect::parsing::{
    BasicScopeStackOp, ParseState, Scope, ScopeStack, SyntaxDefinition, SyntaxSet, SyntaxSetBuilder,
};
use syntect::util::LinesWithEndings;

/// What every class starts with.
const PREFIX: &str = "hl-";

/// The TOML syntax, for languages syntect's defaults do not have.
const TOML_SYNTAX: &str = include_str!("toml.sublime-syntax");

/// The syntaxes of our own, read the first time one is asked for.
fn extra_syntaxes() -> Option<&'static SyntaxSet> {
    static EXTRA: OnceLock<Option<SyntaxSet>> = OnceLock::new();
    EXTRA
        .get_or_init(|| {
            let toml = SyntaxDefinition::load_from_str(TOML_SYNTAX, true, None).ok()?;
            let mut builder = SyntaxSetBuilder::new();
            builder.add(toml);
            Some(builder.build())
        })
        .as_ref()
}

/// The theme for a light scheme, and the colour code is shown on in it:
/// `--panel` in the site's stylesheet.
const LIGHT: (&str, [u8; 3]) = ("InspiredGitHub", [0xf6, 0xf8, 0xfa]);

/// The theme for a dark scheme, and the colour code is shown on in it.
const DARK: (&str, [u8; 3]) = ("base16-ocean.dark", [0x15, 0x1b, 0x23]);

/// The contrast each theme colour is brought to against what it is shown
/// on: WCAG's AA level for text, 4.5, with a margin, so that it still
/// reads at 4.5 on a panel tinted a little darker, as a site's own
/// `--panel` may be (a cream such as `#f6f1e7` costs 6%).
const CONTRAST: f64 = 4.8;

/// Code longer than this many bytes is not highlighted.
const MAX_CODE: usize = 256 * 1024;

/// Code with a line longer than this many bytes is not highlighted:
/// syntect's regular expressions can be slow on very long lines.
const MAX_LINE: usize = 4096;

/// The most scopes a stylesheet selector may chain (`.a .b .c`).
/// InspiredGitHub colours JSON keys with a rule for each level of nesting,
/// up to 22 deep; the shallow ones already match at every depth, and the
/// deep ones would add about 8 KB to every page.
const MAX_SELECTOR_SCOPES: usize = 3;

/// The syntaxes, the atoms the stylesheet's rules name, and the scopes
/// its selectors are made of, each as a set of atoms.
struct Highlighter {
    syntaxes: SyntaxSet,
    atoms: HashSet<String>,
    selectors: Vec<HashSet<String>>,
}

/// The highlighter, made the first time code is highlighted.
fn highlighter() -> &'static Highlighter {
    static HIGHLIGHTER: OnceLock<Highlighter> = OnceLock::new();
    HIGHLIGHTER.get_or_init(|| {
        let themes = ThemeSet::load_defaults();
        let mut selectors = Vec::new();
        for (name, _) in [LIGHT, DARK] {
            for item in themes.themes.get(name).map_or(&[][..], |t| &t.scopes) {
                for selector in &item.scope.selectors {
                    let scopes = selector.extract_scopes();
                    if scopes.len() > MAX_SELECTOR_SCOPES {
                        continue;
                    }
                    let parts: Vec<HashSet<String>> = scopes
                        .into_iter()
                        .filter_map(scope_atoms)
                        .map(|atoms| atoms.into_iter().collect())
                        .collect();
                    // An outer part that a later part includes (`.hl-meta`
                    // before `.hl-meta.hl-structure`) is matched by the
                    // later part's own spans, so it needs no span of its own.
                    for (at, part) in parts.iter().enumerate() {
                        if !parts[at + 1..].iter().any(|later| part.is_subset(later)) {
                            selectors.push(part.clone());
                        }
                    }
                }
            }
        }
        selectors.sort_by_key(|atoms| {
            let mut atoms: Vec<_> = atoms.iter().cloned().collect();
            atoms.sort();
            atoms
        });
        selectors.dedup();
        Highlighter {
            syntaxes: SyntaxSet::load_defaults_newlines(),
            atoms: selectors.iter().flatten().cloned().collect(),
            selectors,
        }
    })
}

/// The atoms of a scope (`comment.line.rust` has `comment`, `line` and
/// `rust`), or `None` if one of them is not a plain CSS class name.
fn scope_atoms(scope: Scope) -> Option<Vec<String>> {
    let name = scope.build_string();
    let atoms: Vec<String> = name.split('.').map(str::to_owned).collect();
    atoms
        .iter()
        .all(|atom| {
            !atom.is_empty()
                && atom
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .then_some(atoms)
}

impl Highlighter {
    /// The `class` of a span for `scope`: its atoms that a theme names,
    /// each after [`PREFIX`]. `None` when no part of a selector would
    /// match the span, as for `meta.block`: most scopes are of that kind,
    /// and a span for each would be most of the page.
    fn class(&self, scope: Scope) -> Option<String> {
        let atoms = scope_atoms(scope)?;
        if !self
            .selectors
            .iter()
            .any(|selector| selector.iter().all(|atom| atoms.contains(atom)))
        {
            return None;
        }
        let mut class = String::new();
        for atom in atoms.iter().filter(|atom| self.atoms.contains(*atom)) {
            if !class.is_empty() {
                class.push(' ');
            }
            class.push_str(PREFIX);
            class.push_str(atom);
        }
        (!class.is_empty()).then_some(class)
    }
}

/// Append `code`, highlighted as `language` (a name or file extension
/// that a syntax claims, as `rust` or `rs`), to `out`, escaped, and say
/// whether it was. When no syntax claims the language, the code is too
/// long or a line cannot be read, nothing is appended.
pub(crate) fn highlight(language: &str, code: &str, out: &mut String) -> bool {
    if code.len() > MAX_CODE || code.split('\n').any(|line| line.len() > MAX_LINE) {
        return false;
    }
    let memo = MEMO.get_or_init(Mutex::default);
    let known = memo
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .by_language
        .get(language)
        .and_then(|codes| codes.get(code))
        .cloned();
    let html = known.unwrap_or_else(|| {
        let html = highlight_new(language, code);
        memo.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(language, code, html.as_deref());
        html
    });
    html.is_some_and(|html| {
        out.push_str(&html);
        true
    })
}

/// Code highlighted before, by language and code, so that a page read
/// again after an edit does not highlight its code blocks again, nor a
/// site the same code twice. Highlighting a short block costs a fraction
/// of a millisecond, many times what the rest of rendering it costs.
static MEMO: OnceLock<Mutex<Memo>> = OnceLock::new();

/// How many bytes of code and highlighted HTML [`MEMO`] holds before it is
/// emptied.
const MEMO_BYTES: usize = 8 << 20;

/// Highlighted code by language, then code: `None` if it could not be.
#[derive(Default)]
struct Memo {
    by_language: HashMap<String, HashMap<String, Option<String>>>,
    bytes: usize,
}

impl Memo {
    fn insert(&mut self, language: &str, code: &str, html: Option<&str>) {
        let bytes = language.len() + code.len() + html.map_or(0, str::len);
        if self.bytes + bytes > MEMO_BYTES {
            self.by_language.clear();
            self.bytes = 0;
        }
        if bytes > MEMO_BYTES {
            return;
        }
        self.bytes += bytes;
        self.by_language
            .entry(language.to_owned())
            .or_default()
            .insert(code.to_owned(), html.map(str::to_owned));
    }
}

/// `code` highlighted as `language`, escaped, or `None` if no syntax
/// claims the language or a line cannot be read.
fn highlight_new(language: &str, code: &str) -> Option<String> {
    let highlighter = highlighter();
    let (syntaxes, syntax) =
        if let Some(syntax) = highlighter.syntaxes.find_syntax_by_token(language) {
            (&highlighter.syntaxes, syntax)
        } else {
            let extra = extra_syntaxes()?;
            (extra, extra.find_syntax_by_token(language)?)
        };
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut classes: HashMap<Scope, Option<String>> = HashMap::new();
    // For each scope on the stack, whether it has a span open.
    let mut open: Vec<bool> = Vec::new();
    let mut html = String::with_capacity(code.len() * 2);
    for line in LinesWithEndings::from(code) {
        let ops = state.parse_line(line, syntaxes).ok()?;
        let mut at = 0;
        for (index, op) in ops {
            let text = line.get(at..index)?;
            escape_html(text, &mut html);
            at = index;
            let applied = stack.apply_with_hook(&op, |op, _| match op {
                BasicScopeStackOp::Push(scope) => {
                    let class = classes
                        .entry(scope)
                        .or_insert_with(|| highlighter.class(scope));
                    if let Some(class) = class {
                        html.push_str("<span class=\"");
                        html.push_str(class);
                        html.push_str("\">");
                    }
                    open.push(class.is_some());
                }
                BasicScopeStackOp::Pop => {
                    if open.pop() == Some(true) {
                        html.push_str("</span>");
                    }
                }
            });
            applied.ok()?;
        }
        escape_html(line.get(at..).unwrap_or(""), &mut html);
    }
    for _ in open.into_iter().filter(|open| *open) {
        html.push_str("</span>");
    }
    Some(html)
}

/// The stylesheet for highlighted code: the light theme's rules under
/// `@media (prefers-color-scheme: light)` and the dark theme's under
/// `@media (prefers-color-scheme: dark)`, one rule a line. A rule's text
/// colour is darkened or lightened until it has a contrast of 4.8 against
/// what it is shown on: the rule's own background, or else the panel code
/// is shown on. The themes' own default colours and backgrounds are
/// left out: code keeps the page's text colour and panel, and so are
/// selectors that chain more than three scopes.
#[must_use]
pub fn theme_css() -> String {
    let themes = ThemeSet::load_defaults();
    let mut css = String::new();
    for ((name, panel), scheme) in [(LIGHT, "light"), (DARK, "dark")] {
        let _ = writeln!(
            css,
            "@media (prefers-color-scheme: {scheme}) {{ /* {name} */"
        );
        if let Some(theme) = themes.themes.get(name) {
            theme_rules(theme, panel, &mut css);
        }
        css.push_str("}\n");
    }
    css
}

/// Write each rule of `theme` that names a class, on a line of its own.
fn theme_rules(theme: &Theme, panel: [u8; 3], css: &mut String) {
    for item in &theme.scopes {
        let selectors: Vec<String> = item
            .scope
            .selectors
            .iter()
            .filter_map(|selector| {
                let scopes = selector.extract_scopes();
                if scopes.len() > MAX_SELECTOR_SCOPES {
                    return None;
                }
                let mut written = Vec::new();
                for scope in scopes {
                    let mut classes = String::new();
                    for atom in scope_atoms(scope)? {
                        classes.push('.');
                        classes.push_str(PREFIX);
                        classes.push_str(&atom);
                    }
                    written.push(classes);
                }
                (!written.is_empty()).then(|| written.join(" "))
            })
            .collect();
        let style = item.style;
        let mut declarations = Vec::new();
        match (style.foreground, style.background) {
            (Some(fg), Some(bg)) => {
                let bg = over(bg, panel);
                declarations.push(format!("color: {}", hex(readable(over(fg, bg), bg))));
                declarations.push(format!("background-color: {}", hex(bg)));
            }
            (Some(fg), None) => {
                let fg = readable(over(fg, panel), panel);
                declarations.push(format!("color: {}", hex(fg)));
            }
            (None, Some(bg)) => {
                declarations.push(format!("background-color: {}", hex(over(bg, panel))));
            }
            (None, None) => {}
        }
        if let Some(font) = style.font_style {
            if font.contains(FontStyle::UNDERLINE) {
                declarations.push("text-decoration: underline".to_owned());
            }
            if font.contains(FontStyle::BOLD) {
                declarations.push("font-weight: bold".to_owned());
            }
            if font.contains(FontStyle::ITALIC) {
                declarations.push("font-style: italic".to_owned());
            }
        }
        if selectors.is_empty() || declarations.is_empty() {
            continue;
        }
        let _ = writeln!(
            css,
            "  {} {{ {}; }}",
            selectors.join(", "),
            declarations.join("; ")
        );
    }
}

/// `color` as it shows over `back`: its alpha blended away.
fn over(color: Color, back: [u8; 3]) -> [u8; 3] {
    let alpha = u16::from(color.a);
    let mix = |c: u8, b: u8| {
        let mixed = (u16::from(c) * alpha + u16::from(b) * (255 - alpha) + 127) / 255;
        u8::try_from(mixed).unwrap_or(u8::MAX)
    };
    [
        mix(color.r, back[0]),
        mix(color.g, back[1]),
        mix(color.b, back[2]),
    ]
}

/// `color`, moved toward black or white, whichever contrasts more with
/// `panel`, in steps of 1/32 until its contrast against `panel` is at
/// least [`CONTRAST`].
fn readable(color: [u8; 3], panel: [u8; 3]) -> [u8; 3] {
    let toward: u16 = if contrast([0; 3], panel) >= contrast([u8::MAX; 3], panel) {
        0
    } else {
        255
    };
    for step in 0..=32u16 {
        let mix = |c: u8| {
            let mixed = (u16::from(c) * (32 - step) + toward * step + 16) / 32;
            u8::try_from(mixed).unwrap_or(u8::MAX)
        };
        let moved = [mix(color[0]), mix(color[1]), mix(color[2])];
        if contrast(moved, panel) >= CONTRAST {
            return moved;
        }
    }
    color
}

/// WCAG's relative luminance of an sRGB colour.
fn luminance(color: [u8; 3]) -> f64 {
    let linear = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
}

/// WCAG's contrast ratio of two colours.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `#rrggbb`.
fn hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(language: &str, code: &str) -> Option<String> {
        let mut out = String::new();
        highlight(language, code, &mut out).then_some(out)
    }

    #[test]
    fn known_languages_get_classed_spans() {
        let html = lit("rust", "fn main() { let x = \"<a>\"; } // done\n").unwrap();
        assert!(html.contains("<span class=\"hl-storage hl-type"), "{html}");
        assert!(html.contains("<span class=\"hl-comment"), "{html}");
        assert!(html.contains("&lt;a&gt;"), "{html}");
        assert!(!html.contains("style="), "{html}");
        assert_eq!(
            html.matches("<span").count(),
            html.matches("</span>").count()
        );
        // A file extension names the language too.
        assert_eq!(lit("rs", "fn main() {}\n"), lit("rust", "fn main() {}\n"));
        assert!(lit("python", "def f():\n    return 1\n").is_some());
    }

    #[test]
    fn the_text_is_kept_byte_for_byte() {
        let code = "let s = 'x' & \"y\" < 3;\n\tno newline at the end";
        let html = lit("js", code).unwrap();
        let mut text = String::new();
        let mut in_tag = false;
        for c in html.chars() {
            match c {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                c if !in_tag => text.push(c),
                _ => {}
            }
        }
        let mut escaped = String::new();
        escape_html(code, &mut escaped);
        assert_eq!(text, escaped);
    }

    #[test]
    fn toml_is_highlighted() {
        let toml = "# settings\n[site]\ntitle = \"My notes\" # name\nfeed = true\n\
                    [[a.b]]\nn = [1, 2.5e3, 1979-05-27, 'x', {k = \"v\"}]\n\
                    s = \"\"\"\nmore\n\"\"\"\n";
        let html = lit("toml", toml).unwrap();
        assert!(html.starts_with("<span class=\"hl-comment\">"), "{html}");
        assert!(
            html.contains("<span class=\"hl-string hl-quoted hl-double\">"),
            "{html}"
        );
        for (class, text) in [
            ("hl-entity hl-name hl-class", "site"),
            ("hl-entity hl-name hl-tag", "title"),
            ("hl-constant hl-language", "true"),
            ("hl-constant hl-numeric", "2.5e3"),
            ("hl-constant hl-other", "1979-05-27"),
            ("hl-entity hl-name hl-tag", "k"),
        ] {
            let span = format!("<span class=\"{class}\">{text}</span>");
            assert!(html.contains(&span), "{span} in {html}");
        }
        assert_eq!(lit("TOML", "a = 1\n"), lit("toml", "a = 1\n"));
        let mut text = String::new();
        let mut inside = false;
        for c in html.chars() {
            match c {
                '<' => inside = true,
                '>' => inside = false,
                _ if !inside => text.push(c),
                _ => {}
            }
        }
        assert_eq!(text.replace("&quot;", "\""), toml);
    }

    #[test]
    fn unknown_languages_and_long_code_are_left_alone() {
        assert_eq!(lit("no-such-language", "x\n"), None);
        assert_eq!(lit("", "x\n"), None);
        assert_eq!(lit("rust", &"x".repeat(MAX_LINE + 1)), None);
        assert_eq!(lit("rust", &"x;\n".repeat(MAX_CODE / 3 + 1)), None);
    }

    #[test]
    fn spans_name_only_atoms_a_theme_uses() {
        let html = lit("rust", "// c\n").unwrap();
        // No theme names the language's own atom, `rust` of
        // `comment.line.double-slash.rust`, nor `line`.
        assert!(html.contains("<span class=\"hl-comment\">"), "{html}");
        assert!(!html.contains("hl-rust"), "{html}");
        assert!(!html.contains("hl-line"), "{html}");
        // No rule of either theme matches a block or its braces.
        let html = lit("rust", "fn f() { 1 }\n").unwrap();
        assert!(!html.contains("hl-block"), "{html}");
        assert!(
            html.contains("<span class=\"hl-constant hl-numeric\">1</span>"),
            "{html}"
        );
    }

    #[test]
    fn the_stylesheet_has_both_schemes_and_readable_colours() {
        let css = theme_css();
        assert!(css.starts_with("@media (prefers-color-scheme: light) { /* InspiredGitHub */\n"));
        assert!(css.contains("}\n@media (prefers-color-scheme: dark) { /* base16-ocean.dark */\n"));
        assert!(css.contains("  .hl-comment {"), "{css}");
        assert!(!css.contains(".hl-code"), "{css}");
        assert!(
            !css.contains(".hl-meta .hl-meta .hl-meta .hl-meta"),
            "{css}"
        );
        for (half, panel) in css.split("@media").skip(1).zip([LIGHT.1, DARK.1]) {
            for line in half
                .lines()
                .filter(|line| !line.contains("background-color"))
            {
                if let Some(at) = line.find("color: #") {
                    let h = &line[at + 8..at + 14];
                    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap();
                    let ratio = contrast([c(0), c(2), c(4)], panel);
                    assert!(ratio >= CONTRAST, "{line}: {ratio}");
                }
            }
        }
    }

    #[test]
    fn colours_are_moved_until_readable() {
        let light = [0xf6, 0xf8, 0xfa];
        let grey = readable([0x96, 0x98, 0x96], light);
        assert!(contrast(grey, light) >= CONTRAST);
        assert!(grey[0] < 0x96);
        // A colour that is already readable is kept.
        assert_eq!(readable([0x18, 0x36, 0x91], light), [0x18, 0x36, 0x91]);
        let dark = [0x15, 0x1b, 0x23];
        let comment = readable([0x65, 0x73, 0x7e], dark);
        assert!(contrast(comment, dark) >= CONTRAST && comment[0] > 0x65);
        // On a mid red, as base16-ocean marks invalid code, white cannot
        // reach the contrast; black can.
        let red = [0xbf, 0x61, 0x6a];
        let text = readable([0x2b, 0x30, 0x3b], red);
        assert!(
            contrast(text, red) >= CONTRAST && text[0] < 0x2b,
            "{text:?}"
        );
        assert_eq!(
            over(
                Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 0
                },
                light
            ),
            light,
            "a transparent colour shows the panel"
        );
    }
}
