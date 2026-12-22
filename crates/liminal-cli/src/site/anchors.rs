//! The ids a link's `#fragment` can name, and where an id given twice is.

use std::collections::BTreeSet;

use camino::Utf8Path;
use liminal_cir::view::NodeRef;

use super::walk::Source;
use crate::compile::Positions;

/// `path:line:column` of byte offsets in the sources, under `root`. A
/// leading byte order mark is not a column. A source is read once for a
/// run of its offsets in order, not once per offset.
pub(super) struct Places<'s> {
    root: &'s Utf8Path,
    sources: &'s [Source],
    current: Option<(usize, Positions<'s>)>,
}

impl<'s> Places<'s> {
    pub(super) fn new(root: &'s Utf8Path, sources: &'s [Source]) -> Self {
        Self {
            root,
            sources,
            current: None,
        }
    }

    /// Where byte `at` of the source at index `page` is.
    pub(super) fn of(&mut self, page: usize, at: usize) -> String {
        let source = &self.sources[page];
        let positions = match &mut self.current {
            Some((current, positions)) if *current == page => positions,
            current => &mut current.insert((page, Positions::new(&source.text))).1,
        };
        let (line, column) = positions.of(at);
        format!("{}:{line}:{column}", self.root.join(&source.name))
    }
}

/// Where each content node of `document` whose author's id is one of
/// `duplicates` starts, with the id, in source order.
pub(super) fn duplicate_places<'v>(
    document: NodeRef<'v>,
    duplicates: &BTreeSet<String>,
) -> Vec<(usize, &'v str)> {
    let mut found = Vec::new();
    if duplicates.is_empty() {
        return found;
    }
    let mut stack: Vec<NodeRef<'v>> = document.children().collect();
    while let Some(node) = stack.pop() {
        if node.is_shared() {
            continue;
        }
        if let Some(id) = node.str_attr(liminal_dialect::author::ID)
            && duplicates.contains(id)
        {
            let at = node
                .provenance()
                .map_or(0, |p| usize::try_from(p.range.start).unwrap_or(usize::MAX));
            found.push((at, id));
        }
        stack.extend(node.children());
    }
    found.sort_unstable();
    found
}

/// `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#x27;` or `&#39;` decoded.
fn unescape_attribute(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The values of every `id` and `name` attribute of the tags of `html`: the
/// fragments a link to the page can name.
pub(super) fn html_ids(html: &str) -> BTreeSet<String> {
    let b = html.as_bytes();
    let skip_space = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };
    let mut ids = BTreeSet::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' || !b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        i += 1;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'>' | b'/') {
            i += 1;
        }
        loop {
            while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
                i += 1;
            }
            if i >= b.len() || b[i] == b'>' {
                break;
            }
            let start = i;
            while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/')
            {
                i += 1;
            }
            let name = &html[start..i];
            let mut j = skip_space(i);
            if j >= b.len() || b[j] != b'=' {
                i = j;
                continue;
            }
            j = skip_space(j + 1);
            let value = if j < b.len() && matches!(b[j], b'"' | b'\'') {
                let quote = char::from(b[j]);
                let from = j + 1;
                let end = html[from..].find(quote).map_or(b.len(), |n| from + n);
                i = (end + 1).min(b.len());
                &html[from..end]
            } else {
                let from = j;
                while j < b.len() && !b[j].is_ascii_whitespace() && b[j] != b'>' {
                    j += 1;
                }
                i = j;
                &html[from..j]
            };
            if name.eq_ignore_ascii_case("id") || name.eq_ignore_ascii_case("name") {
                ids.insert(unescape_attribute(value));
            }
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_read_from_tags_only() {
        let ids = html_ids(
            "<h2 id=\"a&amp;b\">x</h2><a name='n' href=\"#q\">id=\"no\"</a>\
             <p>id=&quot;no&quot;</p><span\nID=bare>",
        );
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert_eq!(ids, ["a&b", "bare", "n"]);
        assert!(html_ids("<p id=\"open").contains("open"));
        assert!(html_ids("<").is_empty());
    }
}
