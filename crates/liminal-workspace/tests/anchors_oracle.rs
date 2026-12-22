//! The anchors the analysis finds are the ids the site renderer gives: for
//! every file under `examples/`, every Markdown file under `docs/` and
//! `dialects/*/` (read as GFM, strict CommonMark and the superset), and a
//! set of tricky pages, the analysis's anchor ids equal the ids of the
//! rendered page body as the site builder used to read them from HTML.

mod common;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use liminal_cir::view::GraphView;
use liminal_dialect::html::{Links, Page, render_into};
use liminal_dialect::{Dialect, Registry, pipeline};
use liminal_id::ContentHash;
use liminal_workspace::{AnalyzeOptions, analyze};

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

/// The oracle: the values of every `id` attribute, and of the `name` of
/// every `a`, of the tags of `html`, as `lim build` read them from rendered
/// pages to check fragments (`liminal-cli`'s `site::anchors::html_ids`,
/// kept here as it was but for two changes that follow what a browser
/// finds: a tag in a comment gives no id, and a `name` only an `a`'s).
fn html_ids(html: &str) -> BTreeSet<String> {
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
        if b[i..].starts_with(b"<!--") {
            i = html[i + 4..]
                .find("-->")
                .map_or(b.len(), |end| i + 4 + end + 3);
            continue;
        }
        if b[i] != b'<' || !b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        i += 1;
        let tag_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'>' | b'/') {
            i += 1;
        }
        let tag = &html[tag_start..i];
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
            if name.eq_ignore_ascii_case("id")
                || (name.eq_ignore_ascii_case("name") && tag.eq_ignore_ascii_case("a"))
            {
                ids.insert(unescape_attribute(value));
            }
        }
    }
    ids
}

/// The body of the page `lim build` renders for `text`, with heading ids.
fn rendered(registry: &Registry, name: &str, text: &str, dialect: &'static dyn Dialect) -> String {
    let lowered = pipeline::lower(registry, dialect, name, text, None).expect("lowers");
    let basis = pipeline::workspace_basis([(name, ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(dialect, name, &lowered.hir, &basis).expect("resolves");
    let view = GraphView::new(&resolved.graph).expect("views");
    let document = view.document_at(name).expect("has a document");
    let mut page = Page::new(registry, Links::Verbatim).with_heading_ids();
    render_into(document, &mut page);
    page.finish().html
}

/// Where the two disagree for one page, if they do.
fn compare(
    registry: &Registry,
    name: &str,
    text: &str,
    dialect: &'static dyn Dialect,
) -> Result<usize, String> {
    let html = rendered(registry, name, text, dialect);
    let expected = html_ids(&html);
    let analysis = analyze(
        registry,
        name,
        Arc::from(text),
        dialect,
        &AnalyzeOptions::default(),
    );
    let found: BTreeSet<String> = analysis.anchors.iter().map(|a| a.id.clone()).collect();
    if found == expected {
        Ok(found.len())
    } else {
        Err(format!(
            "{name} as {}: only in the HTML {:?}, only in the analysis {:?}",
            dialect.id(),
            expected.difference(&found).collect::<Vec<_>>(),
            found.difference(&expected).collect::<Vec<_>>(),
        ))
    }
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every file under `dir`, recursively, sorted.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.components().any(|c| c.as_os_str() == "conformance") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The dialects to read a file with: the registry's, and for Markdown
/// each of the three.
fn dialects_for(registry: &Registry, name: &str) -> Vec<&'static dyn Dialect> {
    let Some((dialect, _)) = registry.for_file_name_or_fallback(name) else {
        return Vec::new();
    };
    if dialect.id() == liminal_commonmark::Gfm.id() {
        vec![
            &liminal_commonmark::Gfm,
            &liminal_commonmark::CommonMark,
            &liminal_commonmark::Gfmx,
        ]
    } else {
        vec![dialect]
    }
}

#[test]
fn anchors_are_the_ids_of_the_rendered_html_of_the_repository_pages() {
    let registry = common::registry();
    let root = repo();
    let mut paths = files_under(&root.join("examples"));
    for dir in ["docs", "dialects"] {
        paths.extend(
            files_under(&root.join(dir))
                .into_iter()
                .filter(|path| path.extension().is_some_and(|e| e == "md")),
        );
    }
    let mut failures = Vec::new();
    let mut pages = 0;
    let mut anchors = 0;
    for path in &paths {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let name = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        for dialect in dialects_for(&registry, &name) {
            pages += 1;
            match compare(&registry, &name, &text, dialect) {
                Ok(count) => anchors += count,
                Err(failure) => failures.push(failure),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(pages >= 30, "only {pages} pages read");
    assert!(anchors >= 100, "only {anchors} anchors checked");
}

#[test]
fn anchors_are_the_ids_of_the_rendered_html_of_tricky_pages() {
    let registry = common::registry();
    let markdown = [
        // Duplicate headings, an empty slug, and headings a later slug
        // collides with.
        "# A\n\n# A\n\n# A-1\n\n# !!!\n\n# ?\n\n## A\n",
        // Code, emphasis, a footnote reference and an image in a heading.
        "# `lim build` *and* Caf\u{e9}[^n] ![img](x.png) end\n\n[^n]: Note.\n",
        // Footnotes referenced more than once, and one with a heading in
        // it.
        "Text[^a] and[^a] and[^b].\n\n[^a]: One.\n[^b]: # Inside\n\n    more\n",
        // A footnote referred to first from a definition nothing refers
        // to, which the page leaves out: the first reference it shows is
        // its second.
        "Text[^b].\n\n[^x]: u[^a]\n[^b]: B[^a]\n[^a]: A\n",
        // Footnote labels that need encoding.
        "Text[^caf\u{e9} \"x\"] and[^it's].\n\n[^caf\u{e9} \"x\"]: A.\n[^it's]: B.\n",
        // Raw HTML ids and names, in blocks and inline, in a quote, in a
        // comment, and filtered by GFM's tag filter.
        "<div id=\"a\">\n\nx <span name=\"b\">y</span> <a name=\"an\" id=\"an\">z</a>\n\n</div>\n\n\
         > <p id=\"q\"\n> class=\"c\">\n\n\
         <!-- <span id=\"c\"> -->\n\n<iframe id=\"filtered\"></iframe>\n\n<textarea id='t'>\n",
        // A heading slug that a footnote id would take.
        "# fn-1\n\nText[^1]\n\n[^1]: Note.\n",
        // Headings in lists, quotes and tables.
        "- # In a list\n\n> ## In a quote\n\n| # not a heading |\n|---|\n| x |\n",
        // A pgn region, whose nodes are another dialect's.
        "# Game\n\n```pgn\n1. e4 e5 *\n```\n\n# Game\n",
        // Setext headings and line breaks.
        "Two\nlines\n===\n\nHard  \nbreak\n---\n",
    ];
    let gfmx = [
        "# B\n\n# X {#b}\n\n::: {#choice .decision status=done}\nText[^1]\n:::\n\n\
         [d]{#twice} and [e]{#twice} and [f]{#fn-1}\n\n[^1]: Note.\n",
        "# Title {#t .c}\n\n## Title\n\n```rust {#code}\nfn x() {}\n```\n\n\
         [link](a.md){#l} ![i](x.png){#im} `c`{#cs}\n\n> [!NOTE] {#n}\n> Alert.\n",
        "{#para}\nA paragraph with an attribute line.\n\n| a |\n|---|\n| b |\n{#table}\n",
        "# A {#}\n\n# A\n\n$x$ and $$y$$\n",
    ];
    let org = [
        "* Org heading\n** TODO Second :tag:\n* Org heading\n",
        "* A\n#+begin_export html\n<a id=\"org-raw\"></a>\n#+end_export\n* A\n",
    ];
    let mut failures = Vec::new();
    let mut anchors = 0;
    let pages = markdown
        .iter()
        .map(|text| (*text, &liminal_commonmark::Gfm as &'static dyn Dialect))
        .chain(markdown.iter().map(|text| {
            (
                *text,
                &liminal_commonmark::CommonMark as &'static dyn Dialect,
            )
        }))
        .chain(
            markdown
                .iter()
                .chain(&gfmx)
                .map(|text| (*text, &liminal_commonmark::Gfmx as &'static dyn Dialect)),
        );
    let mut check = |name: &str, text: &str, dialect: &'static dyn Dialect| match compare(
        &registry, name, text, dialect,
    ) {
        Ok(count) => anchors += count,
        Err(failure) => failures.push(format!("{failure}\n  in {text:?}")),
    };
    for (text, dialect) in pages {
        check("page.md", text, dialect);
    }
    for text in org {
        check("page.org", text, &liminal_org::Org);
    }
    check(
        "page.tsl",
        "fn add(a, b) = a + b\nfn twice(x) = add(x, x)\n",
        &liminal_tessel::Tessel,
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(anchors >= 80, "only {anchors} anchors checked");
}
