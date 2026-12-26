//! What a page says beyond its own text: its title, its body with links
//! pointing at the site's pages, its backlinks, the nodes it shares and
//! the site index.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;

use camino::Utf8Path;
use liminal_dialect::html::{
    NOWRAP, encode_path, encode_uri, escape_href, escape_html, keep_together, page_path,
    relative_url,
};
use liminal_dialect::{Code, Problem};
use liminal_id::NodeId;
use liminal_workspace::{FileAnalysis, Link, SharedNode, Target, Via, Workspace};

use super::frame::{Frame, PageHead, base_name, dir_of, page_url};

/// The page facts the site's pages and index are written from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PageInfo {
    /// Source name.
    pub(super) name: String,
    /// Output path.
    pub(super) page: String,
    pub(super) title: String,
    /// A sentence about the page: its front matter's `description`, or
    /// else the start of its first paragraph.
    pub(super) description: Option<String>,
    /// Its front matter's `date`, as an RFC 3339 date and time.
    pub(super) date: Option<String>,
    /// Its front matter's `order`.
    pub(super) order: Option<i64>,
    /// Whether its front matter says `draft: true`.
    pub(super) draft: bool,
    /// Its front matter's `toc`.
    pub(super) toc: Option<bool>,
}

/// The most characters of a page's first paragraph its meta description
/// keeps.
const DESCRIPTION_CHARS: usize = 160;

impl PageInfo {
    /// The facts of the page `file` writes to `page`: its title is the one
    /// the file gives itself ([`FileAnalysis::title`]: its front matter's
    /// `title`, an Org `#+TITLE:`, its first heading, a PGN game's `Event`
    /// or a JSON object's `title`), or else one made from its file name
    /// (see [`name_title`]). A front matter value the site cannot read is a
    /// problem in `problems`, in the file `shown`, and left out.
    pub(super) fn of(
        file: &FileAnalysis,
        page: &str,
        shown: &Utf8Path,
        problems: &mut Vec<Problem>,
    ) -> Self {
        let front = &file.front;
        let mut problem = |key: &str, value: &str, wanted: &str, help: &str| {
            let mut said = Problem::new(
                Code::FrontMatterValue,
                format!("front matter `{key}` must be {wanted}, not {value:?}"),
            )
            .in_file(shown)
            .with_help(help);
            if let Some(range) = front_matter_value(&file.text, key) {
                said = said.at(range, &file.lines);
            }
            problems.push(said);
        };
        let mut flag = |key: &str, value: &Option<String>| {
            let value = value.as_deref()?;
            let flag = yaml_bool(value);
            if flag.is_none() {
                problem(
                    key,
                    value,
                    "true or false",
                    &format!("write {key}: true or {key}: false"),
                );
            }
            flag
        };
        let draft = flag("draft", &front.draft).unwrap_or(false);
        let toc = flag("toc", &front.toc);
        let order = front.order.as_deref().and_then(|value| {
            let order = value.parse::<i64>().ok();
            if order.is_none() {
                problem(
                    "order",
                    value,
                    "a whole number",
                    "write order: 1 to list it first",
                );
            }
            order
        });
        let date = front.date.as_deref().and_then(|value| {
            let date = rfc3339(value);
            if date.is_none() {
                problem(
                    "date",
                    value,
                    "a date",
                    "write it like date: 2026-12-22, or 2026-12-22T09:30:00Z with a time",
                );
            }
            date
        });
        let description = front.description.clone().or_else(|| {
            file.summary
                .as_deref()
                .map(|text| cut(text, DESCRIPTION_CHARS))
        });
        Self {
            name: file.name.clone(),
            page: page.to_owned(),
            title: file.title.clone().unwrap_or_else(|| name_title(&file.name)),
            description,
            date,
            order,
            draft,
            toc,
        }
    }

    /// Whether the site lists the page: in sidebars, the previous and next
    /// links, indexes, backlinks, the sitemap, the feed and the search
    /// index. The page for a missing page, `404.html` at the root, is
    /// written but never listed.
    pub(super) fn listed(&self) -> bool {
        self.page != super::frame::NOT_FOUND
    }
}

/// The title of a page that gives itself none, made from the last part of
/// its name: without its extension, with each `-` and `_` a space (but a
/// `-` between two digits, as in a date), and its first letter in upper
/// case.
/// So `reading/reading-list.csv` is "Reading list" and `2026-12-17.txt`
/// is "2026-12-17". A name that leaves nothing is its own title.
pub(super) fn name_title(name: &str) -> String {
    let base = base_name(name);
    let stem = match base.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => base,
    };
    let chars: Vec<char> = stem.chars().collect();
    let mut title = String::with_capacity(stem.len());
    for (at, &c) in chars.iter().enumerate() {
        let in_number = c == '-'
            && at > 0
            && chars[at - 1].is_ascii_digit()
            && chars.get(at + 1).is_some_and(char::is_ascii_digit);
        if matches!(c, '-' | '_') && !in_number {
            title.push(' ');
        } else {
            title.push(c);
        }
    }
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = title.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => base.to_owned(),
    }
}

/// Where the value of `key` is written in the YAML front matter that
/// starts `text`: the rest of its line after the colon, trimmed.
fn front_matter_value(text: &str, key: &str) -> Option<Range<usize>> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" {
        return None;
    }
    let mut at = first.len();
    for line in lines {
        let start = at;
        at += line.len();
        let bare = line.trim_end();
        if bare == "---" || bare == "..." {
            break;
        }
        let Some(rest) = bare.strip_prefix(key) else {
            continue;
        };
        let Some(value) = rest.trim_start().strip_prefix(':') else {
            continue;
        };
        let lead = value.len() - value.trim_start().len();
        let begin = start + (bare.len() - value.len()) + lead;
        return Some(begin..start + bare.len());
    }
    None
}

/// A YAML boolean, as YAML 1.1 and 1.2 spell it.
pub(super) fn yaml_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" => Some(true),
        "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// `text` cut after at most `max` characters, at a space if there is one
/// in its second half, with `…` after it when it was cut.
fn cut(text: &str, max: usize) -> String {
    let text = text.trim_end_matches('…').trim();
    let Some((end, _)) = text.char_indices().nth(max) else {
        return text.to_owned();
    };
    let head = &text[..end];
    let head = match head.rfind(' ') {
        Some(space) if space > end / 2 => &head[..space],
        _ => head,
    };
    format!("{}…", head.trim_end_matches([' ', ',', ';', ':']))
}

/// A front matter date as RFC 3339, the form Atom wants: `2026-12-22`, or
/// one with a time (`2026-12-22T09:30` or `2026-12-22 09:30:00`) and maybe
/// a zone (`Z`, `+01:00`). A date or time without a zone is taken to be in
/// UTC. `None` if it is no such date.
pub(super) fn rfc3339(value: &str) -> Option<String> {
    let value = value.trim();
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let (date, time) = match value.find(['T', 't', ' ']) {
        Some(at) => (&value[..at], Some(value[at + 1..].trim())),
        None => (value, None),
    };
    let mut parts = date.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return None;
    }
    if !(digits(year) && digits(month) && digits(day)) {
        return None;
    }
    let (month_n, day_n): (u32, u32) = (month.parse().ok()?, day.parse().ok()?);
    if !(1..=12).contains(&month_n) || !(1..=31).contains(&day_n) {
        return None;
    }
    let Some(time) = time else {
        return Some(format!("{date}T00:00:00Z"));
    };
    let zone_at = time
        .find(['Z', 'z', '+'])
        .or_else(|| time.rfind('-'))
        .unwrap_or(time.len());
    let (clock, zone) = time.split_at(zone_at);
    let pieces: Vec<&str> = clock.split(':').collect();
    let two = |text: &str, most: u32| {
        text.len() == 2 && digits(text) && text.parse::<u32>().is_ok_and(|n| n <= most)
    };
    // Seconds are two digits, then maybe a `.` and one digit or more, and
    // nothing else.
    let seconds = |text: &str| match text.split_once('.') {
        Some((whole, fraction)) => two(whole, 60) && digits(fraction),
        None => two(text, 60),
    };
    let ok = matches!(pieces.len(), 2 | 3)
        && two(pieces[0], 23)
        && two(pieces[1], 59)
        && pieces.get(2).is_none_or(|text| seconds(text));
    if !ok {
        return None;
    }
    let clock = if pieces.len() == 2 {
        format!("{clock}:00")
    } else {
        clock.to_owned()
    };
    let zone = match zone {
        "" | "Z" | "z" => "Z".to_owned(),
        zone => {
            let (sign, rest) = zone.split_at(1);
            let ok = matches!(sign, "+" | "-")
                && rest.len() == 5
                && rest.as_bytes()[2] == b':'
                && digits(&rest[..2])
                && digits(&rest[3..]);
            if !ok {
                return None;
            }
            zone.to_owned()
        }
    };
    Some(format!("{date}T{clock}{zone}"))
}

/// The destination the site writes for `link`, on the page at `page`, that
/// points at `target`, if it is not the destination as written: a link to
/// a page's source points at the page, a link to a directory whose landing
/// page is a README points at that page, a link to a file with a `:LINE`
/// suffix points at the file, and a link from the root (`/img/a.png`) is
/// made relative, so that the site works under any path. Each keeps its
/// `?query` and `#fragment`.
fn site_href(workspace: &Workspace, page: &str, link: &Link, target: &Target) -> Option<String> {
    let from_root = link.destination.starts_with('/') && !link.destination.starts_with("//");
    let to = match target {
        Target::SiteIndex if from_root => "index.html",
        Target::File { name, via } => match (via, workspace.page_of(name)) {
            (Via::Source | Via::LineSuffix, Some(to)) => to,
            (Via::Directory, Some(to)) if base_name(to) != "index.html" || from_root => to,
            (Via::LineSuffix, None) => name.as_str(),
            (_, to) if from_root => to.unwrap_or(name),
            _ => return None,
        },
        _ => return None,
    };
    let mut url = encode_path(&relative_url(page, to));
    if url.is_empty() {
        url.push_str(base_name(to));
    }
    if let Some(at) = link.destination.find(['?', '#']) {
        url.push_str(&link.destination[at..]);
    }
    Some(url)
}

/// The body of the page `name` writes to `page`, with each link that
/// points at a page of the site written as the site has it (see
/// [`site_href`]), each `lim-query` block whose query parses written as a
/// table of what it finds among `pages`, the pages the site writes (see
/// [`query_table`]), and, with its citations `formatted`, each citation as
/// its style writes it and the bibliography (see [`bibliography`]).
pub(super) fn body(
    workspace: &Workspace,
    name: &str,
    page: &str,
    pages: &BTreeMap<String, PageInfo>,
    formatted: Option<&liminal_cite::Formatted>,
) -> String {
    let Some(file) = workspace.file(name) else {
        return String::new();
    };
    let Some(body) = &file.body else {
        return String::new();
    };
    let mut edits: Vec<(Range<usize>, Edit)> = body
        .hrefs
        .iter()
        .map(|(range, link)| (range.clone(), Edit::Href(*link)))
        .chain(
            body.queries
                .iter()
                .map(|(range, block)| (range.clone(), Edit::Query(*block))),
        )
        .collect();
    if formatted.is_some() {
        edits.extend(
            body.citations
                .iter()
                .map(|(range, citation)| (range.clone(), Edit::Citation(*citation))),
        );
        // The bibliography goes at the end of the div `refs`, before its
        // end tag.
        if let Some(refs) = &body.refs
            && let Some(end) = body.html[refs.clone()].rfind("</div>")
        {
            let at = refs.start + end;
            edits.push((at..at, Edit::Bibliography));
        }
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let mut html = String::with_capacity(body.html.len() + 64);
    let mut at = 0;
    for (range, edit) in edits {
        // A code block holds no link or citation, nor a citation a link.
        if range.start < at {
            continue;
        }
        html.push_str(&body.html[at..range.start]);
        at = range.start;
        match edit {
            Edit::Href(link) => {
                let Some(target) = workspace.target(name, link) else {
                    continue;
                };
                let Some(href) = site_href(workspace, page, &file.links[link], target) else {
                    continue;
                };
                escape_href(&href, &mut html);
            }
            Edit::Query(block) => {
                query_table(&mut html, workspace, page, &file.query_blocks[block], pages);
            }
            Edit::Citation(index) => {
                let Some(formatted) = formatted else {
                    continue;
                };
                if let Some(end) = citation(&mut html, &body.html, range, formatted, index) {
                    at = end;
                }
                continue;
            }
            Edit::Bibliography => {
                if let Some(entries) = formatted.and_then(|formatted| formatted.bibliography(None))
                {
                    html.push_str(&entries);
                }
                continue;
            }
        }
        at = range.end;
    }
    html.push_str(&body.html[at..]);
    if let Some(formatted) = formatted {
        bibliography(&mut html, file, formatted);
    }
    html
}

/// Write citation `index` of `formatted`, which `body` holds at `range`,
/// after `html`, the body so far. A reference to a note is written as
/// Pandoc writes one: the white space before it goes, and the punctuation
/// after it comes before it. Where the body goes on after it, or `None`
/// if `formatted` does not have it.
fn citation(
    html: &mut String,
    body: &str,
    range: Range<usize>,
    formatted: &liminal_cite::Formatted,
    index: usize,
) -> Option<usize> {
    let citation = formatted.citations.get(index)?;
    if formatted.noted.get(index) != Some(&true) {
        html.push_str(citation);
        return Some(range.end);
    }
    html.truncate(html.trim_end_matches([' ', '\n']).len());
    let after = &body[range.end..];
    let moved = after.len()
        - after
            .trim_start_matches(['.', ',', ';', ':', '!', '?'])
            .len();
    html.push_str(&after[..moved]);
    html.push_str(citation);
    Some(range.end + moved)
}

/// What a site writes into a page's body in place of what it was
/// rendered with.
enum Edit {
    /// A link's destination, by its index in [`FileAnalysis::links`].
    Href(usize),
    /// A query block's results, by its index in
    /// [`FileAnalysis::query_blocks`].
    Query(usize),
    /// A citation formatted, by its index in [`FileAnalysis::citations`].
    Citation(usize),
    /// The bibliography, at the end of the div `refs`.
    Bibliography,
}

/// Append to the body `html` of the page of `file` what its citations,
/// `formatted`, add after it: the notes a note style writes them in, and
/// the bibliography if the page has no div `refs` for it, with the id
/// `refs` unless something else of the page has it.
fn bibliography(html: &mut String, file: &FileAnalysis, formatted: &liminal_cite::Formatted) {
    let mut add = |part: String| {
        if !html.is_empty() && !html.ends_with('\n') {
            html.push('\n');
        }
        html.push_str(&part);
    };
    if let Some(notes) = formatted.notes_html() {
        add(notes);
    }
    if file.refs.is_none() {
        let taken = file.anchors.iter().any(|anchor| anchor.id == "refs");
        if let Some(entries) = formatted.bibliography((!taken).then_some("refs")) {
            add(entries);
        }
    }
}

/// The most attribute columns a query block's table has.
const QUERY_COLUMNS: usize = 6;

/// Write what the query of `block` finds among `pages` as a table, on the
/// page `page`: a row for each element, with a link to it (to its id, or
/// else its page), a link to its page, and a column for each attribute the
/// elements have, the first [`QUERY_COLUMNS`] in order of first use. With
/// nothing found, a paragraph says so. A block whose query does not parse
/// writes nothing (its body keeps the code block).
fn query_table(
    out: &mut String,
    workspace: &Workspace,
    page: &str,
    block: &liminal_workspace::QueryBlock,
    pages: &BTreeMap<String, PageInfo>,
) {
    let Ok(query) = &block.query else {
        return;
    };
    let found = query.run_where(workspace, |file| pages.contains_key(&file.name));
    let mut classes = vec![std::borrow::Cow::Borrowed("liminal-query")];
    classes.extend(
        block
            .classes
            .iter()
            .map(|class| std::borrow::Cow::Borrowed(class.as_str())),
    );
    let mut attributes = liminal_dialect::html::HtmlAttributes {
        id: block.id.as_deref().map(std::borrow::Cow::Borrowed),
        classes,
        pairs: block
            .attributes
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect(),
    };
    if found.is_empty() {
        out.push_str("<p");
        attributes.write(out);
        out.push_str(">No matches</p>\n");
        return;
    }
    attributes
        .classes
        .insert(0, std::borrow::Cow::Borrowed("liminal-table"));
    let mut columns: Vec<&str> = Vec::new();
    for found in &found {
        for (key, _) in &found.element.attributes {
            if columns.len() < QUERY_COLUMNS && !columns.contains(&key.as_str()) {
                columns.push(key);
            }
        }
    }
    out.push_str("<div");
    attributes.write(out);
    out.push_str(">\n<table>\n");
    if let Some(title) = &block.title {
        out.push_str("<caption>");
        escape_html(title, out);
        out.push_str("</caption>\n");
    }
    out.push_str("<thead>\n<tr>\n<th>Item</th>\n<th>Page</th>\n");
    for column in &columns {
        out.push_str("<th>");
        escape_html(column, out);
        out.push_str("</th>\n");
    }
    out.push_str("</tr>\n</thead>\n<tbody>\n");
    for found in &found {
        let element = found.element;
        let name = &found.file.name;
        let target = pages
            .get(name)
            .map_or_else(|| page_path(name), |info| info.page.clone());
        let mut href = encode_path(&relative_url(page, &target));
        if href.is_empty() {
            href.push_str(&encode_path(base_name(&target)));
        }
        if let Some(id) = &element.id {
            href.push('#');
            href.push_str(&encode_uri(id));
        }
        out.push_str("<tr>\n<td><a href=\"");
        escape_href(&href, out);
        out.push_str("\">");
        let text = if element.text.is_empty() {
            element.id.as_deref().unwrap_or(element.kind.name())
        } else {
            &element.text
        };
        escape_html(text, out);
        out.push_str("</a></td>\n<td>");
        page_link(out, page, name, pages);
        out.push_str("</td>\n");
        for column in &columns {
            let value = element.attribute(column);
            if value.is_some_and(keep_together) {
                let _ = write!(out, "<td class=\"{NOWRAP}\">");
            } else {
                out.push_str("<td>");
            }
            if let Some(value) = value {
                escape_html(value, out);
            }
            out.push_str("</td>\n");
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n</div>\n");
}

/// Write `<a href="…">title</a>` for the page of source `name`, relative to
/// `from`.
fn page_link(out: &mut String, from: &str, name: &str, pages: &BTreeMap<String, PageInfo>) {
    let (target, title) = pages.get(name).map_or((page_path(name), name), |info| {
        (info.page.clone(), info.title.as_str())
    });
    out.push_str("<a href=\"");
    escape_html(&encode_path(&relative_url(from, &target)), out);
    out.push_str("\">");
    escape_html(title, out);
    out.push_str("</a>");
}

/// How many of the other pages that have a shared node a page lists under
/// it. The index lists them all, once; if every page did, N pages sharing a
/// node would hold N² links.
const LISTED_PAGES: usize = 20;

/// The nodes shared across pages: for each, what the site calls it, and
/// the pages that hold it directly, by name.
#[derive(Debug, Default)]
pub(super) struct Shared {
    nodes: BTreeMap<NodeId, (String, String, BTreeSet<String>)>,
}

impl Shared {
    /// The shared nodes of the pages of `workspace` that the site writes,
    /// as `pages` has them.
    pub(super) fn of(workspace: &Workspace, pages: &BTreeMap<String, PageInfo>) -> Self {
        let mut shared = Self::default();
        for file in workspace
            .files()
            .filter(|file| pages.contains_key(&file.name))
        {
            for node in file.shared.iter().filter(|node| node.top) {
                shared
                    .nodes
                    .entry(node.id)
                    .or_insert_with(|| (sort_key(node), label(node), BTreeSet::new()))
                    .2
                    .insert(file.name.clone());
            }
        }
        shared.nodes.retain(|_, (_, _, pages)| pages.len() > 1);
        shared
    }

    /// The pages other than `name` that hold a node `name` holds.
    pub(super) fn partners(&self, name: &str) -> BTreeSet<String> {
        let mut partners = BTreeSet::new();
        for (_, _, pages) in self.nodes.values() {
            if pages.contains(name) {
                partners.extend(pages.iter().filter(|page| *page != name).cloned());
            }
        }
        partners
    }

    /// Whether any node is shared.
    fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// How the index orders a shared node: by its `id`, then by its node id.
fn sort_key(node: &SharedNode) -> String {
    node.name.clone().unwrap_or_default()
}

/// What the site calls a shared node: its `id`, or else its kind.
fn label(node: &SharedNode) -> String {
    node.name.clone().unwrap_or_else(|| node.kind.clone())
}

/// A list item naming a shared node and the pages it appears in; `more`
/// counts those left out, which the site's index lists if it has one, at
/// `index`.
fn shared_item(
    out: &mut String,
    from: &str,
    label: &str,
    names: &[&str],
    (more, index): (usize, Option<&str>),
    pages: &BTreeMap<String, PageInfo>,
) {
    out.push_str("<li><code>");
    escape_html(label, out);
    out.push_str("</code>: ");
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        page_link(out, from, name, pages);
    }
    match index {
        _ if more == 0 => {}
        Some(index) => {
            out.push_str(" and <a href=\"");
            escape_html(&encode_path(&relative_url(from, index)), out);
            let _ = write!(out, "\">{more} more</a>");
        }
        None => {
            let _ = write!(out, " and {more} more");
        }
    }
    out.push_str("</li>\n");
}

/// The nodes shared across files, every one, as the site's index lists
/// them.
fn shared_section(
    out: &mut String,
    from: &str,
    shared: &Shared,
    pages: &BTreeMap<String, PageInfo>,
) {
    let mut listed: Vec<(&str, NodeId, &str, &BTreeSet<String>)> = shared
        .nodes
        .iter()
        .map(|(id, (key, label, names))| (key.as_str(), *id, label.as_str(), names))
        .collect();
    listed.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    out.push_str("<h2 id=\"shared-across-files\">Shared across files</h2>\n<ul>\n");
    for (_, _, label, names) in listed {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        shared_item(out, from, label, &names, (0, None), pages);
    }
    out.push_str("</ul>\n");
}

/// The list of the pages of `dir`, then its subdirectories, as an index
/// page shows them, on the page `from`.
fn dir_list(out: &mut String, from: &str, dir: &str, frame: &Frame<'_>) {
    let pages = frame.pages_in(dir);
    let subdirs = frame.subdirs_of(dir);
    if pages.is_empty() && subdirs.is_empty() {
        return;
    }
    out.push_str("<ul class=\"liminal-list\">\n");
    for page in pages {
        out.push_str("<li><a href=\"");
        escape_html(&page_url(from, page), out);
        out.push_str("\">");
        escape_html(frame.title(page).unwrap_or(page), out);
        out.push_str("</a></li>\n");
    }
    for child in subdirs {
        out.push_str("<li class=\"liminal-dir\">");
        let name = format!("{}/", base_name(child));
        match frame.landing(child) {
            Some(landing) => {
                out.push_str("<a href=\"");
                escape_html(&page_url(from, landing), out);
                out.push_str("\">");
                escape_html(&name, out);
                out.push_str("</a>");
            }
            None => escape_html(&name, out),
        }
        out.push_str("</li>\n");
    }
    out.push_str("</ul>\n");
}

/// The body of the index the site writes for directory `dir` at `page`
/// (`index.html` for the root), inside `<main>`: a heading, and the pages
/// of the directory by title, then its subdirectories. The site's own
/// index lists every page, by folder, then every node shared across
/// files.
pub(super) fn index_page(
    out: &mut String,
    head: &PageHead<'_>,
    dir: &str,
    frame: &Frame<'_>,
    shared: &Shared,
    pages: &BTreeMap<String, PageInfo>,
) {
    let page = head.path;
    out.push_str("<h1>");
    escape_html(head.title, out);
    out.push_str("</h1>\n");
    if let Some(description) = head.description {
        out.push_str("<p>");
        escape_html(description, out);
        out.push_str("</p>\n");
    }
    if !dir.is_empty() {
        dir_list(out, page, dir, frame);
        return;
    }
    out.push_str("<section class=\"liminal-index\" aria-labelledby=\"pages\">\n");
    out.push_str("<h2 id=\"pages\">Pages</h2>\n");
    let mut dirs: Vec<&str> = Vec::new();
    for page in frame.sequence() {
        let dir = dir_of(page);
        if dirs.last() != Some(&dir) {
            dirs.push(dir);
        }
    }
    if pages.is_empty() {
        out.push_str("<p>This site has no pages yet.</p>\n");
    }
    for dir in dirs {
        if !dir.is_empty() {
            out.push_str("<h3>");
            if let Some(landing) = frame.landing(dir) {
                out.push_str("<a href=\"");
                escape_html(&page_url(page, landing), out);
                out.push_str("\">");
                escape_html(dir, out);
                out.push_str("/</a>");
            } else {
                escape_html(dir, out);
                out.push('/');
            }
            out.push_str("</h3>\n");
        }
        out.push_str("<ul class=\"liminal-list\">\n");
        for other in frame.pages_in(dir) {
            out.push_str("<li><a href=\"");
            escape_html(&page_url(page, other), out);
            out.push_str("\">");
            escape_html(frame.title(other).unwrap_or(other), out);
            out.push_str("</a></li>\n");
        }
        out.push_str("</ul>\n");
    }
    out.push_str("</section>\n");
    if !shared.is_empty() {
        out.push_str("<section class=\"liminal-index\" aria-labelledby=\"shared-across-files\">\n");
        shared_section(out, page, shared, pages);
        out.push_str("</section>\n");
    }
}

/// Backlinks and shared nodes of the page of `file`, inside `<main>`, after
/// its text: only pages the site writes are named.
pub(super) fn page_sections(
    out: &mut String,
    workspace: &Workspace,
    file: &FileAnalysis,
    info: &PageInfo,
    shared: &Shared,
    pages: &BTreeMap<String, PageInfo>,
    index: Option<&str>,
) {
    let from: Vec<&str> = workspace
        .backlinks(&file.name)
        .into_iter()
        .filter(|name| *name != file.name && pages.get(*name).is_some_and(PageInfo::listed))
        .collect();
    if !from.is_empty() {
        out.push_str(
            "<section class=\"liminal-backlinks\" aria-labelledby=\"liminal-linked-from\">\n\
             <h2 id=\"liminal-linked-from\">Linked from</h2>\n<ul>\n",
        );
        for name in from {
            out.push_str("<li>");
            page_link(out, &info.page, name, pages);
            out.push_str("</li>\n");
        }
        out.push_str("</ul>\n</section>\n");
    }
    let listed: Vec<(&str, Vec<&str>)> = file
        .shared
        .iter()
        .filter(|node| node.top)
        .filter_map(|node| {
            let (_, label, names) = shared.nodes.get(&node.id)?;
            let others: Vec<&str> = names
                .iter()
                .map(String::as_str)
                .filter(|name| *name != file.name)
                .collect();
            Some((label.as_str(), others))
        })
        .collect();
    if !listed.is_empty() {
        out.push_str(
            "<section class=\"liminal-shared\" aria-labelledby=\"liminal-shared\">\n\
             <h2 id=\"liminal-shared\">Shared with other pages</h2>\n<ul>\n",
        );
        for (label, others) in &listed {
            let shown = &others[..others.len().min(LISTED_PAGES)];
            let more = others.len() - shown.len();
            shared_item(out, &info.page, label, shown, (more, index), pages);
        }
        out.push_str("</ul>\n</section>\n");
    }
}

/// The table of contents of the page of `file`, as a list of links to its
/// headings in a `<nav>`, or `None`. A page has one when its front matter
/// says `toc: true` and it has headings to list, or, unless it says
/// `toc: false`, when it has [`TOC_HEADINGS`] headings or more. The first
/// heading is left out when it is the only one of its level, the page's
/// title; then the two highest levels left are listed.
pub(super) fn toc(file: &FileAnalysis, info: &PageInfo) -> Option<String> {
    let mut headings: Vec<_> = file
        .headings
        .iter()
        .filter_map(|heading| Some((heading.level, heading.id.as_deref()?, &heading.text)))
        .collect();
    if !info.toc.unwrap_or(headings.len() >= TOC_HEADINGS) {
        return None;
    }
    if let Some(&(level, ..)) = headings.first()
        && headings.iter().filter(|(l, ..)| *l <= level).count() == 1
    {
        headings.remove(0);
    }
    let top = headings.iter().map(|(level, ..)| *level).min()?;
    headings.retain(|(level, ..)| *level <= top + 1);
    let mut out = String::from(
        "<nav class=\"liminal-toc\" aria-label=\"On this page\">\n<details>\n\
         <summary>On this page</summary>\n\
         <p class=\"liminal-label\" aria-hidden=\"true\">On this page</p>\n<ul>\n",
    );
    let mut depth = 0;
    for (at, (level, id, text)) in headings.iter().enumerate() {
        let want = usize::from(*level > top);
        if at > 0 {
            if want > depth {
                out.push_str("\n<ul>\n");
                depth += 1;
            } else {
                out.push_str("</li>\n");
                while depth > want {
                    out.push_str("</ul>\n</li>\n");
                    depth -= 1;
                }
            }
        }
        out.push_str("<li><a href=\"#");
        escape_href(&encode_uri(id), &mut out);
        out.push_str("\">");
        escape_html(text, &mut out);
        out.push_str("</a>");
    }
    out.push_str("</li>\n");
    while depth > 0 {
        out.push_str("</ul>\n</li>\n");
        depth -= 1;
    }
    out.push_str("</ul>\n</details>\n</nav>\n");
    Some(out)
}

/// How many headings a page needs to show a table of contents when its
/// front matter does not say.
pub(super) const TOC_HEADINGS: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_strictly() {
        for (value, date) in [
            ("2026-12-22", Some("2026-12-22T00:00:00Z")),
            ("2026-12-22T09:30", Some("2026-12-22T09:30:00Z")),
            (
                "2026-12-22 09:30:15.25+01:00",
                Some("2026-12-22T09:30:15.25+01:00"),
            ),
            (
                "2026-12-22T09:30:15-05:00",
                Some("2026-12-22T09:30:15-05:00"),
            ),
            ("2026-01-01T10:00:00.1</updated><x>", None),
            ("2026-01-01T10:00:00.</updated>", None),
            ("2026-01-01T10:00:00.", None),
            ("2026-01-01T10:00:00Z<x>", None),
            ("2026-01-01T10:00:00+01:00<x>", None),
            ("2026-01-01T24:00", None),
            ("2026-01-01T10:60", None),
            ("2026-13-01", None),
            ("yesterday", None),
            ("2026-01-01T10:00:00+é:00", None),
        ] {
            assert_eq!(rfc3339(value).as_deref(), date, "{value}");
        }
    }

    #[test]
    fn a_page_without_a_title_is_named_for_its_file() {
        for (name, title) in [
            ("reading/reading-list.csv", "Reading list"),
            ("people.json", "People"),
            ("chess/opera.pgn", "Opera"),
            ("daily/2026-12-17.txt", "2026-12-17"),
            ("q3_2026-report.csv", "Q3 2026 report"),
            ("README", "README"),
            ("a/archive.tar.gz", "Archive.tar"),
            ("élan_vital.txt", "\u{c9}lan vital"),
            ("--.csv", "--.csv"),
            ("notes.d/x", "X"),
        ] {
            assert_eq!(name_title(name), title, "{name}");
        }
    }

    #[test]
    fn front_matter_values_are_found_on_their_line() {
        let text = "---\ntitle: T\ndate:  yesterday \n---\ndate: no\n";
        assert_eq!(front_matter_value(text, "date"), Some(20..29));
        assert_eq!(&text[20..29], "yesterday");
        assert_eq!(front_matter_value(text, "draft"), None);
        assert_eq!(front_matter_value("date: x\n", "date"), None);
    }
}
