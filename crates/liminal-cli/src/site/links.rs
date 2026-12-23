//! Links between pages: where a destination points, and every link of the
//! merged graph that names a page, a fragment or nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use liminal_cir::SourceProvenance;
use liminal_cir::view::{GraphView, NodeRef};
use liminal_dialect::Registry;
use liminal_hir::reserved;
use liminal_id::{NodeId, SourceId};

use super::walk::Source;

/// Whether a link destination starts with a URI scheme, such as `https:`.
pub(super) fn has_scheme(destination: &str) -> bool {
    let mut chars = destination.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

/// `%XX` escapes decoded. `None` if the result is not UTF-8.
pub(super) fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// What a link destination points at.
#[derive(Debug, PartialEq, Eq)]
enum Local {
    /// Not a file of the site: a URL with a scheme, a `//host` URL, or a
    /// fragment of the same page.
    Elsewhere,
    /// A root-relative file name.
    File(String),
    /// A local path that cannot name a file of the site.
    Outside,
    /// A local path that leaves the directory being built and does not come
    /// back into it.
    Beyond,
}

/// Whether `destination`, written in an Org file, is Org's search for a
/// heading or other text: `*Heading`, or `file:PATH::search`. It names no
/// file as it stands, and headings have no ids to point at yet, so the site
/// cannot resolve it.
fn is_org_search(source: &Source, destination: &str) -> bool {
    let org = source.dialect.id().split('@').next() == Some("org");
    org && (destination.starts_with('*')
        || destination
            .strip_prefix("file:")
            .is_some_and(|path| path.contains("::")))
}

/// Resolve `destination`, written on the page at `from` (a root-relative
/// name), to a root-relative file name. A leading `/` means the root.
///
/// `root` is the directory being built, as [`lexical`](super::walk::lexical)
/// gives it, so a path that climbs out of it and back in through its own
/// name, such as `../../docs/a.md` from `notes/b.md` when the root is
/// `…/docs`, names `a.md`, as it does on GitHub. A path that stays outside
/// is [`Local::Beyond`].
fn local_target(root: &[String], from: &str, destination: &str) -> Local {
    if has_scheme(destination) || destination.starts_with("//") {
        return Local::Elsewhere;
    }
    let end = destination.find(['?', '#']).unwrap_or(destination.len());
    let path = &destination[..end];
    if path.is_empty() {
        return Local::Elsewhere;
    }
    let Some(path) = percent_decode(path) else {
        return Local::Outside;
    };
    let mut parts: Vec<&str> = root.iter().map(String::as_str).collect();
    let rest = if let Some(rest) = path.strip_prefix('/') {
        rest
    } else {
        if let Some((dir, _)) = from.rsplit_once('/') {
            parts.extend(dir.split('/'));
        }
        path.as_str()
    };
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Local::Beyond;
                }
            }
            other => parts.push(other),
        }
    }
    if parts.len() < root.len() || parts[..root.len()] != *root {
        return Local::Beyond;
    }
    if parts.len() == root.len() {
        return Local::Outside;
    }
    Local::File(parts[root.len()..].join("/"))
}

/// The URL of `target` relative to the page at `from`, both site-relative
/// `/`-separated paths.
pub(super) fn relative_url(from: &str, target: &str) -> String {
    let from_dirs: Vec<&str> = from.split('/').collect();
    let from_dirs = &from_dirs[..from_dirs.len().saturating_sub(1)];
    let target_parts: Vec<&str> = target.split('/').collect();
    let (target_dirs, file) = target_parts.split_at(target_parts.len().saturating_sub(1));
    let common = from_dirs
        .iter()
        .zip(target_dirs)
        .take_while(|(a, b)| a == b)
        .count();
    let mut url = String::new();
    for _ in common..from_dirs.len() {
        url.push_str("../");
    }
    for dir in &target_dirs[common..] {
        url.push_str(dir);
        url.push('/');
    }
    url.push_str(file.first().copied().unwrap_or(""));
    url
}

/// The attribute holding the URI a node points at, if its kind declares
/// one.
fn href_attribute(registry: &Registry, node: NodeRef<'_>) -> Option<&'static str> {
    registry
        .schema_for_kind(node.kind())?
        .kind(node.kind())?
        .href
}

/// A `liminal.links-to` relation to add, a broken link to report, or a
/// `#fragment` to look for among the ids of a page.
pub(super) enum LinkOutcome {
    To {
        link: NodeId,
        target: NodeId,
        provenance: SourceProvenance,
    },
    Broken {
        page: usize,
        range: Range<usize>,
        destination: String,
        /// Whether the path leaves the directory being built.
        beyond: bool,
    },
    /// An Org heading link or other search, left as written (see
    /// [`is_org_search`]).
    Search {
        page: usize,
        range: Range<usize>,
        destination: String,
    },
    Fragment {
        /// The page the link is on.
        page: usize,
        range: Range<usize>,
        /// The page the fragment is looked for in.
        target: usize,
        /// The fragment as written, without its `#`.
        fragment: String,
    },
}

/// Whether a link's fragment needs no element to match: it is empty, or
/// `top`, which a browser takes as the top of the page.
fn needs_no_match(fragment: &str) -> bool {
    fragment.is_empty() || fragment.eq_ignore_ascii_case("top")
}

/// Find every link from one page to another, every local link that names no
/// file of the site, and every Org search.
pub(super) fn find_links(
    registry: &Registry,
    view: &GraphView<'_>,
    sources: &[Source],
    by_name: &BTreeMap<&str, usize>,
    assets: &BTreeSet<&str>,
    root: &[String],
) -> Vec<LinkOutcome> {
    let mut found = Vec::new();
    for node in view.nodes() {
        let Some(attribute) = href_attribute(registry, node) else {
            continue;
        };
        let Some(destination) = node.str_attr(attribute) else {
            continue;
        };
        let Some(document) = node.document() else {
            continue;
        };
        let Some(&page) = document
            .str_attr(reserved::PATH)
            .and_then(|path| by_name.get(path))
        else {
            continue;
        };
        let range = super::node_range(node);
        if is_org_search(&sources[page], destination) {
            found.push(LinkOutcome::Search {
                page,
                range: range.clone(),
                destination: destination.to_owned(),
            });
            continue;
        }
        let fragment = destination
            .split_once('#')
            .map(|(_, fragment)| fragment)
            .filter(|fragment| !needs_no_match(fragment));
        match local_target(root, &sources[page].name, destination) {
            Local::Elsewhere => {
                if destination.starts_with('#')
                    && let Some(fragment) = fragment
                {
                    found.push(LinkOutcome::Fragment {
                        page,
                        range: range.clone(),
                        target: page,
                        fragment: fragment.to_owned(),
                    });
                }
            }
            Local::File(name) if assets.contains(name.as_str()) => {}
            Local::File(name) if by_name.contains_key(name.as_str()) => {
                if let Some(fragment) = fragment {
                    found.push(LinkOutcome::Fragment {
                        page,
                        range: range.clone(),
                        target: by_name[name.as_str()],
                        fragment: fragment.to_owned(),
                    });
                }
                let target = liminal_cir::document_node_id(SourceId::from_name(&name));
                let provenance = node.provenance().or_else(|| document.provenance());
                if let Some(provenance) = provenance {
                    found.push(LinkOutcome::To {
                        link: node.id(),
                        target,
                        provenance,
                    });
                }
            }
            local @ (Local::File(_) | Local::Outside | Local::Beyond) => {
                found.push(LinkOutcome::Broken {
                    page,
                    range: range.clone(),
                    destination: destination.to_owned(),
                    beyond: local == Local::Beyond,
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_and_network_paths_are_not_local() {
        for destination in [
            "https://example.com/a.md",
            "mailto:a@b",
            "//example.com/a",
            "#top",
            "?q=1",
        ] {
            assert_eq!(
                local_target(&[], "a.md", destination),
                Local::Elsewhere,
                "{destination}"
            );
        }
    }

    #[test]
    fn local_paths_resolve_against_the_page_directory() {
        let root = ["/", "repo", "docs"].map(str::to_owned);
        let at = |from: &str, destination: &str| local_target(&root, from, destination);
        let file = |s: &str| Local::File(s.to_owned());
        assert_eq!(at("notes/a.md", "b.md"), file("notes/b.md"));
        assert_eq!(at("notes/a.md", "../index.md#x"), file("index.md"));
        assert_eq!(at("notes/a.md", "/games/g.pgn?x"), file("games/g.pgn"));
        assert_eq!(at("notes/a.md", "./c%20d.md"), file("notes/c d.md"));
        assert_eq!(at("a.md", "x/../y.md"), file("y.md"));
        assert_eq!(at("a.md", "/"), Local::Outside);
        assert_eq!(at("a.md", "%ff.md"), Local::Outside);
    }

    /// A path out of the root comes back in through the root's own name,
    /// as it does on GitHub; any other path out of it is beyond the site.
    #[test]
    fn local_paths_may_climb_out_of_the_root_and_back() {
        let root = ["/", "repo", "docs"].map(str::to_owned);
        let at = |from: &str, destination: &str| local_target(&root, from, destination);
        let file = |s: &str| Local::File(s.to_owned());
        assert_eq!(at("notes/a.md", "../../docs/b.md"), file("b.md"));
        assert_eq!(at("a.md", "../docs/notes/c.md#x"), file("notes/c.md"));
        assert_eq!(at("a.md", "../docs"), Local::Outside);
        assert_eq!(at("notes/a.md", "../../up.md"), Local::Beyond);
        assert_eq!(at("a.md", "../other/docs/b.md"), Local::Beyond);
        assert_eq!(at("a.md", "../../../../../b.md"), Local::Beyond);
        assert_eq!(local_target(&[], "a.md", "../b.md"), Local::Beyond);
    }

    #[test]
    fn percent_decoding_leaves_stray_percents() {
        assert_eq!(percent_decode("a%2Fb").as_deref(), Some("a/b"));
        assert_eq!(percent_decode("100%").as_deref(), Some("100%"));
        assert_eq!(percent_decode("%zz%4").as_deref(), Some("%zz%4"));
        assert_eq!(percent_decode("%C3%A9").as_deref(), Some("é"));
    }

    #[test]
    fn relative_urls_climb_and_descend() {
        assert_eq!(relative_url("index.html", "notes/a.html"), "notes/a.html");
        assert_eq!(relative_url("notes/a.html", "index.html"), "../index.html");
        assert_eq!(relative_url("a/b/c.html", "a/d/e.html"), "../d/e.html");
    }
}
