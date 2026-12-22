//! What the fuzz targets share: the dialects, how bytes become a source and
//! a dialect, and the checks more than one target makes.
//!
//! Every check here is a claim the code makes in its own documentation or
//! tests; a failed one is a bug, not a matter of taste.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::OnceLock;

use liminal_cir::ResolveError;
use liminal_cir::view::{GraphView, NodeRef};
use liminal_dialect::emit::{Conversion, Emission, Emitter};
use liminal_dialect::html::{Links, Page, Rendered, SiteOptions, render_into};
use liminal_dialect::line_index::{Encoding, LineCol, LineIndex};
use liminal_dialect::pipeline::{self, Lowered, PipelineError};
use liminal_dialect::{Diagnostic, Dialect, Parsed, Part, Problem, Registry, whole_roots};
use liminal_id::ContentHash;
use liminal_prose::kinds::{HTML_BLOCK, HTML_INLINE};
use liminal_prose::{tagfilter_block, tagfilter_inline};

pub mod ops;
pub mod session;

/// The name a single-file target gives its source.
pub const NAME: &str = "input";

/// Every dialect `lim` knows, as `lim build` and `lim lsp` register them.
pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(liminal_workspace::dialects)
}

/// The text of `data`: the bytes as they are when they are UTF-8, else with
/// each bad sequence as U+FFFD.
pub fn text(data: &[u8]) -> Cow<'_, str> {
    String::from_utf8_lossy(data)
}

/// The byte that starts an input naming its dialect: `\x01`, then a byte
/// that picks one of the [`registry`]'s dialects (`\x00` is the first).
pub const SELECT: u8 = 0x01;

/// The dialect `data` names (see [`SELECT`]) and the rest of it, or
/// `default` and all of it.
pub fn choose<'a>(
    data: &'a [u8],
    default: &'static dyn Dialect,
) -> (&'static dyn Dialect, &'a [u8]) {
    match data {
        [SELECT, pick, rest @ ..] => {
            let all = registry().all();
            (all[usize::from(*pick) % all.len()], rest)
        }
        _ => (default, data),
    }
}

/// `text` parsed and lowered by `dialect`. A dialect accepts every input,
/// so lowering its own parse never fails; each diagnostic is in the text
/// and prints as `lim` prints it.
pub fn lower(dialect: &'static dyn Dialect, text: &str) -> Lowered {
    let lowered = pipeline::lower(registry(), dialect, NAME, text, None)
        .unwrap_or_else(|error| panic!("{} cannot lower its own parse: {error}", dialect.id()));
    check_diagnostics(text, &lowered.diagnostics);
    lowered
}

/// Each diagnostic's range is in `text`, and it prints as `lim` prints it.
pub fn check_diagnostics(text: &str, diagnostics: &[Diagnostic]) {
    let lines = LineIndex::new(text);
    for diagnostic in diagnostics {
        let Range { start, end } = diagnostic.range;
        assert!(
            start <= end && end <= text.len(),
            "diagnostic {diagnostic:?} is outside the text of {} bytes",
            text.len()
        );
        let problem = Problem::of_diagnostic(NAME, &lines, diagnostic);
        std::hint::black_box(problem.to_string());
    }
}

/// Lower `parsed`, the parse of `text`, a part at a time, as `lim compile`
/// and `lim convert` do for a long file: every part lowers.
pub fn lower_parts(dialect: &'static dyn Dialect, text: &str, parsed: &dyn Parsed, size: usize) {
    let parts = pipeline::Parts::new(registry(), dialect, NAME, text, parsed);
    for part in parsed.parts(size) {
        if let Err(error) = parts.lower(&part) {
            panic!("{} cannot lower part {part:?}: {error}", dialect.id());
        }
    }
}

/// `text` through `dialect` to Human IR, whole and in parts: the parse
/// targets' check.
pub fn parse_and_lower(dialect: &'static dyn Dialect, text: &str) {
    let lowered = lower(dialect, text);
    lower_parts(dialect, text, &*lowered.parsed, 0);
    lower_parts(dialect, text, &*lowered.parsed, 64);
}

/// The graph of `hir`, the Human IR of `text`, or `None` if it shares so
/// much that its walk stops on its budget. Any other failure is a bug: the
/// dialect lowered a graph that does not hold together.
pub fn resolve(
    dialect: &'static dyn Dialect,
    text: &str,
    hir: &liminal_dialect::HirDocument,
) -> Option<liminal_cir::ResolvedGraph> {
    let basis = pipeline::workspace_basis([(NAME, ContentHash::of(text.as_bytes()))]);
    match pipeline::resolve(dialect, NAME, hir, &basis) {
        Ok(resolved) => {
            let lines = LineIndex::new(text);
            for diagnostic in &resolved.diagnostics {
                let problem = Problem::of_resolving(NAME, &lines, diagnostic);
                std::hint::black_box(problem.to_string());
            }
            Some(resolved)
        }
        Err(ResolveError::TooLarge { .. }) => None,
        Err(error) => panic!(
            "{} lowered a graph that does not resolve: {error}",
            dialect.id()
        ),
    }
}

/// `text` read as `from` and written as `to` from the graphs of `parts`,
/// in order: the text and each loss, without its node id (node ids differ
/// between a document lowered whole and in parts). `None` if a graph is
/// too large to resolve.
fn written(
    from: &'static dyn Dialect,
    to: &'static dyn Dialect,
    text: &str,
    parsed: &dyn Parsed,
    parts: &[Part],
) -> Option<(String, Vec<String>)> {
    let source = pipeline::Parts::new(registry(), from, NAME, text, parsed);
    let mut conversion = Conversion::new(registry(), to).expect("the dialect has an emitter");
    for part in parts {
        let resolved = match source.graph(part) {
            Ok((resolved, _)) => resolved,
            Err(PipelineError::Resolve(ResolveError::TooLarge { .. })) => return None,
            Err(error) => panic!("{} part {part:?} does not resolve: {error}", from.id()),
        };
        let view = GraphView::new(&resolved.graph).expect("a resolved graph has a view");
        conversion.write(document(&view));
    }
    let (text, losses) = conversion.finish();
    let losses = losses
        .iter()
        .map(|loss| format!("{:?} {} {:?}", loss.range, loss.kind, loss.what))
        .collect();
    Some((text, losses))
}

/// `text` read as `from` and written as `to`, whose emitter writes a part
/// at a time: written from parts of about `size` bytes, it is the text and
/// the losses written from the whole (`tests/parts.rs` in `liminal-cli`).
/// Returns the text and losses, or `None` if a graph is too large.
pub fn emit_in_parts(
    from: &'static dyn Dialect,
    to: &'static dyn Dialect,
    text: &str,
    size: usize,
) -> Option<(String, Vec<String>)> {
    assert!(to.emitter().is_some_and(Emitter::by_parts));
    let parsed = from.parse(text);
    let whole = written(from, to, text, &*parsed, &[Part::whole()])?;
    let parts = written(from, to, text, &*parsed, &whole_roots(parsed.parts(size)))?;
    assert_eq!(
        parts,
        whole,
        "{} to {} written in parts of {size}",
        from.id(),
        to.id()
    );
    Some(whole)
}

/// The document of a view.
pub fn document<'v>(view: &'v GraphView<'_>) -> NodeRef<'v> {
    view.documents()
        .next()
        .expect("a resolved graph has a document")
}

/// `document` rendered as a page of a built site: heading ids and every
/// site option on, with `links`.
pub fn site_page(document: NodeRef<'_>, links: Links<'_>) -> Rendered {
    let mut page = Page::new(registry(), links)
        .with_heading_ids()
        .with_site(SiteOptions::ALL);
    render_into(document, &mut page);
    let rendered = page.finish();
    check_hrefs(&rendered);
    rendered
}

/// Where the links of a page are written ([`Rendered::hrefs`]) is in its
/// HTML, in order, without overlap: the site builder splices each link's
/// destination there, from the first to the last.
pub fn check_hrefs(rendered: &Rendered) {
    let mut at = 0;
    for (range, _) in &rendered.hrefs {
        assert!(
            at <= range.start && range.start <= range.end && range.end <= rendered.html.len(),
            "href {range:?} out of order or outside the HTML of {} bytes (previous ended at {at})",
            rendered.html.len()
        );
        assert!(
            rendered.html.is_char_boundary(range.start)
                && rendered.html.is_char_boundary(range.end),
            "href {range:?} splits a character"
        );
        at = range.end;
    }
}

/// The HTML of each raw HTML node of `view` that has a tag GFM's tag
/// filter disables live: by the block rule for an HTML block, the inline
/// rule for inline HTML (the check of the dialects' safety tests, law L8).
pub fn live_raw_html(view: &GraphView<'_>) -> Vec<String> {
    let emission = Emission::new(registry());
    let mut live = Vec::new();
    for node in view.nodes() {
        let block = node.is(HTML_BLOCK);
        if !block && !node.is(HTML_INLINE) {
            continue;
        }
        let html = emission.render_html(node);
        let filtered = if block {
            tagfilter_block(&html)
        } else {
            tagfilter_inline(&html)
        };
        if matches!(filtered, Cow::Owned(_)) {
            live.push(html);
        }
    }
    live
}

/// The tags GFM's tag filter disables in raw HTML.
const FILTERED: [&str; 9] = [
    "title",
    "textarea",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "script",
    "plaintext",
];

/// The first tag of `html` that GFM's tag filter disables and that is
/// live: `<script` and its kin followed by a space, `>`, `/` or the end.
pub fn live_filtered_tag(html: &str) -> Option<&'static str> {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(at) = lower[from..].find('<') {
        let start = from + at + 1;
        from = start;
        for tag in FILTERED {
            if lower[start..].starts_with(tag)
                && matches!(
                    bytes.get(start + tag.len()),
                    None | Some(b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'>' | b'/')
                )
            {
                return Some(tag);
            }
        }
    }
    None
}

/// The attributes of the tags of `html`, each name lower-cased with its
/// value as written, read as the site builder once read ids from pages:
/// text between tags is not looked at.
pub fn attributes(html: &str) -> Vec<(String, &str)> {
    let space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c');
    let mut found = Vec::new();
    let bytes = html.as_bytes();
    let mut at = 0;
    while let Some(open) = html[at..].find('<') {
        at += open + 1;
        // A tag starts with a letter; `</x` ends one and has no attributes.
        if !bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        while at < bytes.len() && !space(bytes[at]) && !matches!(bytes[at], b'>' | b'/') {
            at += 1;
        }
        loop {
            while at < bytes.len() && (space(bytes[at]) || bytes[at] == b'/') {
                at += 1;
            }
            if at >= bytes.len() || bytes[at] == b'>' {
                break;
            }
            let start = at;
            while at < bytes.len() && !space(bytes[at]) && !matches!(bytes[at], b'/' | b'>' | b'=')
            {
                at += 1;
            }
            let name = html[start..at].to_ascii_lowercase();
            let mut value = "";
            if bytes.get(at) == Some(&b'=') {
                at += 1;
                match bytes.get(at) {
                    Some(&quote @ (b'"' | b'\'')) => {
                        let end = html[at + 1..]
                            .find(char::from(quote))
                            .map_or(bytes.len(), |end| at + 1 + end);
                        value = &html[at + 1..end];
                        at = (end + 1).min(bytes.len());
                    }
                    _ => {
                        let start = at;
                        while at < bytes.len() && !space(bytes[at]) && bytes[at] != b'>' {
                            at += 1;
                        }
                        value = &html[start..at];
                    }
                }
            }
            found.push((name, value));
        }
    }
    found
}

/// The attributes of the tags of `html` that could run script: an event
/// handler (`on…`), or a `javascript:` URL in any attribute, its value
/// read as a browser reads a URL from it.
pub fn scripted_attributes(html: &str) -> Vec<String> {
    attributes(html)
        .into_iter()
        .filter(|(name, value)| {
            let url: String = decode_entities(value)
                .chars()
                .filter(|c| !c.is_ascii_whitespace() && !c.is_ascii_control())
                .collect::<String>()
                .to_ascii_lowercase();
            name.starts_with("on") || url.starts_with("javascript:")
        })
        .map(|(name, value)| format!("{name}={value:?}"))
        .collect()
}

/// The values of the `id` and `name` attributes of `html`, unescaped: the
/// ids a page has, as `lim build` read them (the oracle of
/// `liminal-workspace`'s `tests/anchors_oracle.rs`).
pub fn html_ids(html: &str) -> std::collections::BTreeSet<String> {
    attributes(html)
        .into_iter()
        .filter(|(name, _)| name == "id" || name == "name")
        .map(|(_, value)| {
            value
                .replace("&quot;", "\"")
                .replace("&#x27;", "'")
                .replace("&#39;", "'")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        })
        .collect()
}

/// The numeric character references of `value` decoded, as a browser
/// decodes an attribute value before it reads a URL from it. Named ones
/// other than the few that spell a URL's punctuation are kept as written.
fn decode_entities(value: &str) -> Cow<'_, str> {
    if !value.contains('&') {
        return Cow::Borrowed(value);
    }
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').unwrap_or(rest.len());
        let entity = &rest[1..end];
        let decoded = if let Some(hex) = entity
            .strip_prefix("#x")
            .or_else(|| entity.strip_prefix("#X"))
        {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else if let Some(decimal) = entity.strip_prefix('#') {
            decimal.parse().ok().and_then(char::from_u32)
        } else {
            match entity {
                "colon" => Some(':'),
                "tab" => Some('\t'),
                "newline" => Some('\n'),
                _ => None,
            }
        };
        match decoded {
            Some(c) if end < rest.len() => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Each range is in `text` on character boundaries: what slices `text`
/// with it (a rename, an editor's position) can.
pub fn check_range(text: &str, range: &Range<usize>, what: &str) {
    assert!(
        text.get(range.clone()).is_some(),
        "{what} {range:?} is not a slice of the text of {} bytes",
        text.len()
    );
}

/// Line and column, and back, give the same offset in every encoding, for
/// an offset on a character boundary that is not inside a leading byte
/// order mark or between the `\r` and `\n` of a line ending.
pub fn check_line_index(text: &str, lines: &LineIndex, offset: usize) {
    let offset = offset.min(text.len());
    let bom = if text.starts_with('\u{feff}') { 3 } else { 0 };
    if !text.is_char_boundary(offset)
        || offset < bom
        || (text[..offset].ends_with('\r') && text[offset..].starts_with('\n'))
    {
        return;
    }
    for encoding in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
        let at: LineCol = lines.line_col(offset, encoding);
        let back = lines.offset(at, encoding);
        assert_eq!(
            back, offset,
            "offset {offset} is {at:?} in {encoding:?}, which is {back}"
        );
    }
}

/// Edits sorted by range, without overlap, each a slice of the text it
/// edits, as [`liminal_workspace::Edits`] says.
pub fn check_edits(texts: &BTreeMap<String, String>, edits: &liminal_workspace::Edits) {
    for (file, edits) in edits {
        let text = texts
            .get(file)
            .unwrap_or_else(|| panic!("an edit to {file:?}, which is no page"));
        let mut at = 0;
        for edit in edits {
            assert!(
                at <= edit.range.start,
                "edits to {file} overlap or are out of order at {:?}",
                edit.range
            );
            check_range(text, &edit.range, "an edit");
            at = edit.range.end;
        }
    }
}

/// `text` with `edits` made, from the last to the first.
pub fn apply(text: &str, edits: &[liminal_workspace::TextEdit]) -> String {
    let mut out = text.to_owned();
    for edit in edits.iter().rev() {
        out.replace_range(edit.range.clone(), &edit.new_text);
    }
    out
}
