//! Each page's graph, and what a page says beyond its own text: its title,
//! its backlinks, the nodes it shares and the site index.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use anyhow::{Context, Result};
use camino::Utf8Path;
use liminal_cir::view::{GraphView, NodeRef};
use liminal_cir::{DerivedGraph, ResolveDiagnosticCode};
use liminal_dialect::html::{encode_path, escape_html, page_path};
use liminal_dialect::{Registry, pipeline};
use liminal_hir::reserved;
use liminal_id::{ContentHash, NodeId};

use super::links::relative_url;
use super::walk::Source;
use crate::compile::{CONFLICTING, Positions, describe};

/// The text of a heading: its literals in order, a soft or hard line break
/// as a space and raw inline HTML left out (the text between tags is
/// kept), with runs of white space collapsed to one space.
fn heading_text(heading: NodeRef<'_>) -> String {
    let mut text = String::new();
    let mut stack = vec![heading];
    while let Some(node) = stack.pop() {
        if node.is("html-inline") {
            continue;
        }
        if node.is("soft-break") || node.is("hard-break") {
            text.push(' ');
            continue;
        }
        if let Some(literal) = node.literal() {
            text.push_str(literal);
        }
        stack.extend(node.children().rev());
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text of the first heading of a document, in reading order.
pub(super) fn first_heading(document: NodeRef<'_>) -> Option<String> {
    let mut stack: Vec<NodeRef<'_>> = document.children().rev().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if node.is("heading") {
            let text = heading_text(node);
            if !text.is_empty() {
                return Some(text);
            }
        }
        stack.extend(node.children().rev());
    }
    None
}

/// The page facts the site's pages and index are written from.
pub(super) struct PageInfo {
    /// Source name.
    pub(super) name: String,
    /// Output path.
    pub(super) page: String,
    pub(super) dialect: &'static str,
    pub(super) title: String,
}

/// The documents, other than `except`, that are parents of the shared node
/// `node`.
fn other_documents(node: NodeRef<'_>, except: Option<NodeId>) -> impl Iterator<Item = NodeRef<'_>> {
    node.parents()
        .filter(move |parent| parent.is(reserved::DOCUMENT) && Some(parent.id()) != except)
}

/// Write `<a href="…">title</a>` for the page of `document`, relative to
/// `from`.
fn page_link(
    out: &mut String,
    from: &str,
    document: NodeRef<'_>,
    pages: &BTreeMap<String, PageInfo>,
) {
    let name = document.str_attr(reserved::PATH).unwrap_or("");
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

/// The number of documents each shared node is in, if more than one.
pub(super) type SharedCounts = HashMap<NodeId, usize>;

pub(super) fn shared_counts(view: &GraphView<'_>) -> SharedCounts {
    view.nodes()
        .filter(|node| node.is_shared())
        .map(|node| (node.id(), other_documents(node, None).count()))
        .filter(|&(_, count)| count > 1)
        .collect()
}

/// A list item naming a shared node and the pages it appears in; `more`
/// counts those left out, which the index lists.
fn shared_item(
    out: &mut String,
    from: &str,
    node: NodeRef<'_>,
    documents: &[NodeRef<'_>],
    more: usize,
    pages: &BTreeMap<String, PageInfo>,
) {
    out.push_str("<li><code>");
    escape_html(node.str_attr("id").unwrap_or(node.kind()), out);
    out.push_str("</code>: ");
    for (i, document) in documents.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        page_link(out, from, *document, pages);
    }
    if more > 0 {
        out.push_str(" and <a href=\"");
        escape_html(&encode_path(&relative_url(from, "index.html")), out);
        let _ = write!(out, "\">{more} more</a>");
    }
    out.push_str("</li>\n");
}

/// The site index: every page, then every node shared across files.
pub(super) fn index_section(
    out: &mut String,
    view: &GraphView<'_>,
    pages: &BTreeMap<String, PageInfo>,
) {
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
    let mut shared: Vec<(&str, NodeRef<'_>, Vec<NodeRef<'_>>)> = view
        .nodes()
        .filter(|node| node.is_shared())
        .filter_map(|node| {
            let documents: Vec<_> = other_documents(node, None).collect();
            (documents.len() >= 2).then(|| (node.str_attr("id").unwrap_or(""), node, documents))
        })
        .collect();
    shared.sort_by(|a, b| (a.0, a.1.id()).cmp(&(b.0, b.1.id())));
    if !shared.is_empty() {
        out.push_str("<h2>Shared across files</h2>\n<ul>\n");
        for (_, node, documents) in &shared {
            shared_item(out, "index.html", *node, documents, 0, pages);
        }
        out.push_str("</ul>\n");
    }
    out.push_str("</section>\n");
}

/// Backlinks and shared nodes of one page.
pub(super) fn page_sections(
    out: &mut String,
    document: NodeRef<'_>,
    info: &PageInfo,
    counts: &SharedCounts,
    pages: &BTreeMap<String, PageInfo>,
) {
    let mut from: Vec<NodeRef<'_>> = document
        .incoming(reserved::LINKS_TO)
        .filter_map(|relation| relation.source().document())
        .filter(|source| source.id() != document.id())
        .collect();
    from.sort_by(|a, b| {
        (a.str_attr(reserved::PATH), a.id()).cmp(&(b.str_attr(reserved::PATH), b.id()))
    });
    from.dedup_by_key(|d| d.id());
    if !from.is_empty() {
        out.push_str("<nav class=\"liminal-backlinks\">\n<h2>Linked from</h2>\n<ul>\n");
        for source in from {
            out.push_str("<li>");
            page_link(out, &info.page, source, pages);
            out.push_str("</li>\n");
        }
        out.push_str("</ul>\n</nav>\n");
    }
    let shared: Vec<(NodeRef<'_>, usize)> = document
        .children()
        .filter_map(|node| Some((node, counts.get(&node.id())? - 1)))
        .collect();
    if !shared.is_empty() {
        out.push_str(
            "<section class=\"liminal-shared\">\n<h2>Shared with other pages</h2>\n<ul>\n",
        );
        for &(node, count) in &shared {
            let others: Vec<_> = other_documents(node, Some(document.id()))
                .take(LISTED_PAGES)
                .collect();
            let more = count - others.len();
            shared_item(out, &info.page, node, &others, more, pages);
        }
        out.push_str("</ul>\n</section>\n");
    }
}

/// Lower and resolve one page against the basis of its own source. The
/// merge puts the workspace basis of every source on the merged graph, so
/// a page's graph need not carry it: with N pages, that would be N² basis
/// entries held until the merge.
pub(super) fn resolve_page(
    registry: &Registry,
    root: &Utf8Path,
    source: &Source,
    receipts: Option<&[liminal_effect::Receipt]>,
    asked: &mut BTreeSet<String>,
    diagnostics: &mut Vec<String>,
) -> Result<DerivedGraph> {
    let display = root.join(&source.name);
    let parsed = source.dialect.parse(&source.text);
    let requests = receipts.map(|_| {
        let mut seen = HashSet::new();
        parsed
            .requests(&|name, text| registry.requests_embedded(name, text))
            .into_iter()
            .filter(|request| seen.insert(request.id.clone()))
            .collect::<Vec<_>>()
    });
    if let Some(requests) = &requests {
        asked.extend(requests.iter().map(|request| request.id.clone()));
    }
    let answered = requests.as_deref().zip(receipts);
    // The syntax tree is lowered once and dropped before the page is
    // resolved, so a long file's tree and graph are not held together.
    let pipeline::Lowered {
        parsed,
        hir,
        diagnostics: found,
        effects,
    } = pipeline::lower_parsed(registry, parsed, &source.name, &source.text, answered)
        .with_context(|| format!("lower {display}"))?;
    drop(parsed);
    let mut positions = Positions::new(&source.text);
    for diagnostic in &found {
        diagnostics.push(describe(&display, &mut positions, diagnostic));
    }
    drop(found);
    if let Some(outcome) = effects {
        for (count, what) in [
            (outcome.missing, "requests with no receipt yet"),
            (outcome.failed, "receipts that report a failure"),
            (outcome.conflicting, CONFLICTING),
        ] {
            if count > 0 {
                diagnostics.push(format!("{display}: {what}: {count}"));
            }
        }
    }
    let basis = pipeline::workspace_basis([(
        source.name.as_str(),
        ContentHash::of(source.text.as_bytes()),
    )]);
    let resolved = pipeline::resolve(source.dialect, &source.name, &hir, &basis)
        .with_context(|| format!("resolve {display}"))?;
    // An author's id given twice is reported where the page is rendered,
    // with the place of each element that has it.
    let shared = |subject: Option<liminal_hir::HirId>| {
        subject
            .and_then(|id| {
                let items = &hir.items;
                items
                    .binary_search_by_key(&id, |item| item.id)
                    .ok()
                    .map(|at| &items[at])
            })
            .is_some_and(|item| {
                matches!(
                    item.attributes.get(reserved::SHARED),
                    Some(liminal_hir::HirValue::Bool(true))
                )
            })
    };
    diagnostics.extend(
        resolved
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                diagnostic.code != ResolveDiagnosticCode::DuplicateExplicitId
                    || shared(diagnostic.subject)
            })
            .map(|diagnostic| format!("{display}: {}", diagnostic.message)),
    );
    Ok(resolved.graph)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::dialects;

    /// Finding 95: a page's graph carries the basis of its own source, not
    /// of every source of the site, so N pages hold N basis entries before
    /// the merge and not N².
    #[test]
    fn a_page_graph_holds_only_its_own_basis() {
        let registry = dialects();
        let sources: Vec<Source> = ["a.md", "b.md", "c.md"]
            .into_iter()
            .map(|name| Source {
                name: name.to_owned(),
                text: format!("# {name}\n"),
                dialect: registry.for_file_name(name).unwrap(),
                page: page_path(name),
                document: true,
            })
            .collect();
        let graph = resolve_page(
            &registry,
            Utf8Path::new("/w"),
            &sources[1],
            None,
            &mut BTreeSet::new(),
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(graph.basis.components.len(), 1);
    }
}
