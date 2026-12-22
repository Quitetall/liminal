//! What a page says beyond its own text: its title, its body with links
//! pointing at the site's pages, its backlinks, the nodes it shares and
//! the site index.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;

use liminal_dialect::html::{encode_path, escape_href, escape_html, page_path, relative_url};
use liminal_id::NodeId;
use liminal_workspace::{FileAnalysis, Link, SharedNode, Target, Via, Workspace};

/// The page facts the site's pages and index are written from.
pub(super) struct PageInfo {
    /// Source name.
    pub(super) name: String,
    /// Output path.
    pub(super) page: String,
    pub(super) dialect: &'static str,
    pub(super) title: String,
}

impl PageInfo {
    /// The facts of the page `file` writes to `page`: its title is the
    /// `title` of its front matter, or else the text of its first heading,
    /// or else its name.
    pub(super) fn of(file: &FileAnalysis, page: &str) -> Self {
        Self {
            name: file.name.clone(),
            page: page.to_owned(),
            dialect: file.dialect,
            title: file.title.clone().unwrap_or_else(|| file.name.clone()),
        }
    }
}

/// The destination the site writes for `link`, on the page at `page`, that
/// points at `target`, if it is not the destination as written: a link to
/// a page's source points at the page, a link to a directory whose landing
/// page is a README points at that page, and a link to a file with a
/// `:LINE` suffix points at the file. Each keeps its `?query` and
/// `#fragment`.
fn site_href(workspace: &Workspace, page: &str, link: &Link, target: &Target) -> Option<String> {
    let Target::File { name, via } = target else {
        return None;
    };
    let to = match (via, workspace.page_of(name)) {
        (Via::Source | Via::LineSuffix, Some(to)) => to,
        (Via::Directory, Some(to)) if to.rsplit('/').next().is_none_or(|f| f != "index.html") => to,
        (Via::LineSuffix, None) => name.as_str(),
        _ => return None,
    };
    let mut url = encode_path(&relative_url(page, to));
    if let Some(at) = link.destination.find(['?', '#']) {
        url.push_str(&link.destination[at..]);
    }
    Some(url)
}

/// The body of the page `name` writes to `page`, with each link that
/// points at a page of the site written as the site has it (see
/// [`site_href`]).
pub(super) fn body(workspace: &Workspace, name: &str, page: &str) -> String {
    let Some(file) = workspace.file(name) else {
        return String::new();
    };
    let Some(body) = &file.body else {
        return String::new();
    };
    let mut html = String::with_capacity(body.html.len() + 64);
    let mut at = 0;
    for (range, link) in &body.hrefs {
        let Some(target) = workspace.target(name, *link) else {
            continue;
        };
        let Some(href) = site_href(workspace, page, &file.links[*link], target) else {
            continue;
        };
        let Range { start, end } = range.clone();
        html.push_str(&body.html[at..start]);
        escape_href(&href, &mut html);
        at = end;
    }
    html.push_str(&body.html[at..]);
    html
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
    /// The shared nodes of every page of `workspace`.
    pub(super) fn of(workspace: &Workspace) -> Self {
        let mut shared = Self::default();
        for file in workspace.files() {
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
    pub(super) fn partners(&self, file: &FileAnalysis) -> BTreeSet<String> {
        let mut partners = BTreeSet::new();
        for node in &file.shared {
            if let Some((_, _, pages)) = self.nodes.get(&node.id) {
                partners.extend(pages.iter().filter(|page| **page != file.name).cloned());
            }
        }
        partners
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
/// counts those left out, which the index lists.
fn shared_item(
    out: &mut String,
    from: &str,
    label: &str,
    names: &[&str],
    more: usize,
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
    if more > 0 {
        out.push_str(" and <a href=\"");
        escape_html(&encode_path(&relative_url(from, "index.html")), out);
        let _ = write!(out, "\">{more} more</a>");
    }
    out.push_str("</li>\n");
}

/// The site index: every page, then every node shared across files.
pub(super) fn index_section(out: &mut String, shared: &Shared, pages: &BTreeMap<String, PageInfo>) {
    out.push_str("<section class=\"liminal-index\">\n<h2>Pages</h2>\n<table>\n");
    out.push_str("<thead><tr><th>Path</th><th>Dialect</th><th>Title</th></tr></thead>\n<tbody>\n");
    for info in pages.values() {
        out.push_str("<tr><td><a href=\"");
        escape_html(&encode_path(&relative_url("index.html", &info.page)), out);
        out.push_str("\">");
        escape_html(&info.name, out);
        out.push_str("</a></td><td>");
        escape_html(info.dialect, out);
        out.push_str("</td><td>");
        escape_html(&info.title, out);
        out.push_str("</td></tr>\n");
    }
    out.push_str("</tbody>\n</table>\n");
    let mut listed: Vec<(&str, NodeId, &str, &BTreeSet<String>)> = shared
        .nodes
        .iter()
        .map(|(id, (key, label, names))| (key.as_str(), *id, label.as_str(), names))
        .collect();
    listed.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    if !listed.is_empty() {
        out.push_str("<h2>Shared across files</h2>\n<ul>\n");
        for (_, _, label, names) in listed {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            shared_item(out, "index.html", label, &names, 0, pages);
        }
        out.push_str("</ul>\n");
    }
    out.push_str("</section>\n");
}

/// Backlinks and shared nodes of the page of `file`.
pub(super) fn page_sections(
    out: &mut String,
    workspace: &Workspace,
    file: &FileAnalysis,
    info: &PageInfo,
    shared: &Shared,
    pages: &BTreeMap<String, PageInfo>,
) {
    let from: Vec<&str> = workspace
        .backlinks(&file.name)
        .into_iter()
        .filter(|name| *name != file.name && workspace.file(name).is_some())
        .collect();
    if !from.is_empty() {
        out.push_str("<nav class=\"liminal-backlinks\">\n<h2>Linked from</h2>\n<ul>\n");
        for name in from {
            out.push_str("<li>");
            page_link(out, &info.page, name, pages);
            out.push_str("</li>\n");
        }
        out.push_str("</ul>\n</nav>\n");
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
            "<section class=\"liminal-shared\">\n<h2>Shared with other pages</h2>\n<ul>\n",
        );
        for (label, others) in &listed {
            let shown = &others[..others.len().min(LISTED_PAGES)];
            shared_item(
                out,
                &info.page,
                label,
                shown,
                others.len() - shown.len(),
                pages,
            );
        }
        out.push_str("</ul>\n</section>\n");
    }
}
