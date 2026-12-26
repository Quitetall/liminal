//! What frames every page: the head, the bar of breadcrumbs, the sidebar
//! of the page's directory, the links to the previous and next pages, and
//! the footer.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use liminal_dialect::html::{encode_path, escape_html, relative_url};
use liminal_dialect::{Code, Problem};
use liminal_id::ContentHash;

use super::BuildOptions;
use super::links::has_scheme;
use super::render::PageInfo;

/// The built-in stylesheet, written to [`style_path`] unless
/// [`BuildOptions::default_style`] is off.
pub(super) const DEFAULT_STYLE: &str = include_str!("../site.css");

/// The built-in script, written to [`script_path`] unless scripts are off:
/// the search box, copy buttons for code, and the sidebar opened on wide
/// screens where the stylesheet cannot open it.
pub(super) const SCRIPT: &str = include_str!("../site.js");

/// Where the generated page for a missing page is written.
pub(super) const NOT_FOUND: &str = "404.html";

/// How many pages of its own directory a page's sidebar lists; the
/// directory's index lists them all.
const SIDEBAR_PAGES: usize = 100;

/// `_liminal/NAME-HASH.EXT`: a file whose name changes when its bytes do,
/// so that a browser may keep it as long as it likes.
fn hashed(name: &str, extension: &str, bytes: &str) -> String {
    let hash = ContentHash::of(bytes.as_bytes()).to_hex();
    format!("_liminal/{name}-{}.{extension}", &hash[..12])
}

/// Where the built-in stylesheet is written.
pub(super) fn style_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| hashed("site", "css", DEFAULT_STYLE))
}

/// Where the built-in script is written.
pub(super) fn script_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| hashed("site", "js", SCRIPT))
}

/// What every page of the site shares, besides the pages themselves: when
/// any of it changes, every page is written again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct SiteParts {
    /// Stylesheets after the default one: site paths, or URLs as given.
    pub(super) styles: Vec<String>,
    /// The text of `[site] head`, if it names a file.
    pub(super) head: Option<Partial>,
    /// The text of `[site] footer`, if it names a file.
    pub(super) footer: Option<Partial>,
    /// The icon: a site path or a URL. `None` asks the browser for none.
    pub(super) favicon: Option<String>,
    /// The index pages the site writes, by directory (`""` is the root):
    /// where the site has no index or README page and `[site] index` is
    /// not `"off"`.
    pub(super) generated: BTreeMap<String, String>,
    /// Whether the site writes `404.html` itself.
    pub(super) not_found: bool,
    /// Whether the site writes `feed.xml`.
    pub(super) feed: bool,
    /// Whether the site writes `search-index.json` and pages carry the
    /// built-in script.
    pub(super) scripts: bool,
    /// The CSL style `[cite] style` names, if it names one; else pages
    /// format their citations in the citation processor's default style.
    pub(super) cite_style: Option<liminal_cite::Style>,
}

/// The text of a partial, `[site] head` or `[site] footer`, which goes
/// into every page: its links are written from the root of the site, and
/// each page writes them relative to itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Partial {
    /// The text, as written.
    pub(super) text: String,
    /// Each URL of a tag that names a file of the site: where its path is
    /// written in [`Partial::text`], and the site path to write there,
    /// relative to each page. What follows the path, a `?query` or a
    /// `#fragment`, is kept as written.
    pub(super) links: Vec<(std::ops::Range<usize>, String)>,
}

impl Partial {
    /// Write the text on the page at `page`, each link relative to it.
    fn write(&self, out: &mut String, page: &str) {
        let mut at = 0;
        for (range, to) in &self.links {
            out.push_str(&self.text[at..range.start]);
            let mut url = page_url(page, to);
            if url.is_empty() {
                url.push_str("./");
            }
            escape_html(&url, out);
            at = range.end;
        }
        out.push_str(&self.text[at..]);
        if !self.text.ends_with('\n') {
            out.push('\n');
        }
    }
}

/// The directory part of a site path, `""` for the root.
pub(super) fn dir_of(page: &str) -> &str {
    page.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The last part of a site path.
pub(super) fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The URL a page is known by under the site's base URL: a directory's
/// `index.html` by its directory.
pub(super) fn canonical(base: &str, page: &str) -> String {
    let path = if page == "index.html" {
        ""
    } else {
        page.strip_suffix("/index.html")
            .map_or(page, |dir| &page[..=dir.len()])
    };
    format!("{base}{}", encode_path(path))
}

/// `[site] base_url`, ending with `/`.
pub(super) fn base_url(options: &BuildOptions) -> Option<String> {
    let base = options.config.site.base_url.as_deref()?;
    Some(if base.ends_with('/') {
        base.to_owned()
    } else {
        format!("{base}/")
    })
}

/// The URL of the page or file `to` on the page `from`, relative to it.
pub(super) fn page_url(from: &str, to: &str) -> String {
    encode_path(&relative_url(from, to))
}

/// A link on the page `from` to the page `to`, marked as the current page
/// when it is that page.
fn link(out: &mut String, from: &str, to: &str, text: &str) {
    out.push_str("<a href=\"");
    escape_html(&page_url(from, to), out);
    if from == to {
        out.push_str("\" aria-current=\"page");
    }
    out.push_str("\">");
    escape_html(text, out);
    out.push_str("</a>");
}

/// A link from the page `from` to the stylesheet at `path` in the site.
fn stylesheet(out: &mut String, from: &str, path: &str) {
    out.push_str("<link rel=\"stylesheet\" href=\"");
    escape_html(&page_url(from, path), out);
    out.push_str("\">\n");
}

/// What the head of one page says about it.
pub(super) struct PageHead<'a> {
    /// Its path in the site.
    pub(super) path: &'a str,
    /// Its title.
    pub(super) title: &'a str,
    /// A sentence about it, for its meta description.
    pub(super) description: Option<&'a str>,
    /// Whether it is an article (a page of the site's own) rather than an
    /// index.
    pub(super) article: bool,
    /// Its table of contents, as HTML, if it has one.
    pub(super) toc: Option<&'a str>,
}

/// What every page's frame is written from: the site's parts and the pages
/// by directory, in the order navigation lists them.
pub(super) struct Frame<'p> {
    options: &'p BuildOptions,
    site: &'p SiteParts,
    /// `[site] base_url`, ending with `/`.
    base: Option<String>,
    /// Output paths of the pages in each directory (`""` is the root), in
    /// navigation order.
    by_dir: BTreeMap<&'p str, Vec<&'p str>>,
    /// The subdirectories of each directory, in navigation order.
    subdirs: BTreeMap<&'p str, Vec<&'p str>>,
    titles: BTreeMap<&'p str, &'p str>,
    /// The page each directory opens on: its index or README page, or the
    /// index the site writes for it.
    landings: BTreeMap<&'p str, &'p str>,
    /// Every page, in navigation order: a directory's pages, then its
    /// subdirectories'.
    sequence: Vec<&'p str>,
    /// Where each page is in [`Frame::sequence`].
    at: BTreeMap<&'p str, usize>,
}

/// Whether `page`, a site path, is its directory's index or README page.
fn is_landing(page: &str) -> bool {
    let name = base_name(page);
    name.eq_ignore_ascii_case("index.html") || name.eq_ignore_ascii_case("README.html")
}

impl<'p> Frame<'p> {
    pub(super) fn new(
        options: &'p BuildOptions,
        site: &'p SiteParts,
        pages: &'p BTreeMap<String, PageInfo>,
    ) -> Self {
        let listed: BTreeMap<&str, usize> = options
            .config
            .nav
            .order
            .iter()
            .enumerate()
            .rev()
            .map(|(at, path)| (path.trim_start_matches("./").trim_end_matches('/'), at))
            .collect();
        let mut by_dir: BTreeMap<&str, Vec<&PageInfo>> = BTreeMap::new();
        let mut dirs: BTreeSet<&str> = BTreeSet::new();
        let mut titles = BTreeMap::new();
        for info in pages.values() {
            titles.insert(info.page.as_str(), info.title.as_str());
            if !info.listed() {
                continue;
            }
            by_dir.entry(dir_of(&info.page)).or_default().push(info);
            let mut dir = dir_of(&info.page);
            while !dir.is_empty() && dirs.insert(dir) {
                dir = dir_of(dir);
            }
        }
        let by_dir: BTreeMap<&str, Vec<&str>> = by_dir
            .into_iter()
            .map(|(dir, mut infos)| {
                infos.sort_by_key(|info| {
                    (
                        listed
                            .get(info.name.as_str())
                            .copied()
                            .unwrap_or(usize::MAX),
                        !(is_landing(&info.page)),
                        info.order.unwrap_or(i64::MAX),
                        info.page.as_str(),
                    )
                });
                (
                    dir,
                    infos.into_iter().map(|info| info.page.as_str()).collect(),
                )
            })
            .collect();
        let mut subdirs: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for dir in &dirs {
            subdirs.entry(dir_of(dir)).or_default().push(dir);
        }
        for list in subdirs.values_mut() {
            list.sort_by_key(|dir| (listed.get(dir).copied().unwrap_or(usize::MAX), *dir));
        }
        let mut landings: BTreeMap<&str, &str> = BTreeMap::new();
        for (dir, list) in &by_dir {
            let named = |file: &str| {
                list.iter()
                    .copied()
                    .find(|page| base_name(page).eq_ignore_ascii_case(file))
            };
            // The root opens on its index, whether the site writes it or
            // not, before a README.
            let readme = if dir.is_empty() && site.generated.contains_key("") {
                None
            } else {
                named("README.html")
            };
            if let Some(landing) = named("index.html").or(readme) {
                landings.insert(dir, landing);
            }
        }
        for (dir, page) in &site.generated {
            landings.entry(dir.as_str()).or_insert(page.as_str());
        }
        let mut sequence = Vec::with_capacity(pages.len());
        let mut stack = vec![""];
        while let Some(dir) = stack.pop() {
            sequence.extend(by_dir.get(dir).into_iter().flatten().copied());
            stack.extend(subdirs.get(dir).into_iter().flatten().rev().copied());
        }
        let at = sequence
            .iter()
            .enumerate()
            .map(|(at, page)| (*page, at))
            .collect();
        Frame {
            options,
            site,
            base: base_url(options),
            by_dir,
            subdirs,
            titles,
            landings,
            sequence,
            at,
        }
    }

    /// Every directory a page's frame can be in: those that hold pages,
    /// those above them, and the root.
    pub(super) fn dirs(&self) -> impl Iterator<Item = &'p str> {
        std::iter::once("")
            .chain(self.by_dir.keys().copied())
            .chain(self.subdirs.values().flatten().copied())
    }

    /// The pages in navigation order.
    pub(super) fn sequence(&self) -> &[&'p str] {
        &self.sequence
    }

    /// The pages of directory `dir`, in navigation order.
    pub(super) fn pages_in(&self, dir: &str) -> &[&'p str] {
        self.by_dir.get(dir).map_or(&[][..], Vec::as_slice)
    }

    /// The subdirectories of `dir`, in navigation order.
    pub(super) fn subdirs_of(&self, dir: &str) -> &[&'p str] {
        self.subdirs.get(dir).map_or(&[][..], Vec::as_slice)
    }

    /// The title of the page at `page`.
    pub(super) fn title(&self, page: &str) -> Option<&'p str> {
        self.titles.get(page).copied()
    }

    /// The page directory `dir` opens on, if it has one.
    pub(super) fn landing(&self, dir: &str) -> Option<&'p str> {
        self.landings.get(dir).copied()
    }

    /// What the frame shows on every page in `dir`: its breadcrumbs and
    /// sidebar, as for a page of `dir` that is not one of the site's. Two
    /// frames that show a directory alike frame each of its pages alike,
    /// but for the links to the previous and next pages ([`Frame::pager`]).
    pub(super) fn dir_frame(&self, dir: &str) -> String {
        let page = if dir.is_empty() {
            "\0".to_owned()
        } else {
            format!("{dir}/\0")
        };
        let mut out = String::new();
        self.breadcrumbs(&mut out, &page);
        self.sidebar(&mut out, &page);
        out
    }

    /// The pages before and after `page` in navigation order, with their
    /// titles.
    pub(super) fn pager(&self, page: &str) -> [Option<(&'p str, &'p str)>; 2] {
        let Some(&at) = self.at.get(page) else {
            return [None, None];
        };
        let titled = |page: &'p str| (page, self.titles.get(page).copied().unwrap_or(page));
        [
            at.checked_sub(1).map(|at| titled(self.sequence[at])),
            self.sequence.get(at + 1).map(|page| titled(page)),
        ]
    }

    /// The start of a page, up to and including `<main>`.
    pub(super) fn start(&self, out: &mut String, page: &PageHead<'_>) {
        let site = &self.options.config.site;
        out.push_str("<!DOCTYPE html>\n<html lang=\"");
        escape_html(site.lang.as_deref().unwrap_or("en"), out);
        out.push_str(
            "\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n",
        );
        // The page for a missing page is shown at any path: its links are
        // made from the root of the site, its base URL if it has one. (`lim
        // serve` puts `<base href="/">` before this, and the first wins.)
        let not_found = page.path == NOT_FOUND;
        if let (true, Some(base)) = (not_found, &self.base) {
            out.push_str("<base href=\"");
            escape_html(base, out);
            out.push_str("\">\n");
        }
        out.push_str("<title>");
        escape_html(page.title, out);
        if let Some(name) = site.title.as_deref().filter(|name| *name != page.title) {
            out.push_str(" · ");
            escape_html(name, out);
        }
        out.push_str("</title>\n");
        let description = page.description.or(site.description.as_deref());
        if let Some(description) = description {
            meta(out, "name", "description", description);
        }
        meta(
            out,
            "name",
            "generator",
            concat!("Liminal ", env!("CARGO_PKG_VERSION")),
        );
        let url = self
            .base
            .as_deref()
            .filter(|_| page.path != NOT_FOUND)
            .map(|base| canonical(base, page.path));
        if let Some(url) = &url {
            out.push_str("<link rel=\"canonical\" href=\"");
            escape_html(url, out);
            out.push_str("\">\n");
        }
        let kind = if page.article { "article" } else { "website" };
        meta(out, "property", "og:type", kind);
        meta(out, "property", "og:title", page.title);
        if let Some(description) = description {
            meta(out, "property", "og:description", description);
        }
        if let Some(name) = site.title.as_deref() {
            meta(out, "property", "og:site_name", name);
        }
        if let Some(url) = &url {
            meta(out, "property", "og:url", url);
        }
        self.links(out, page.path);
        out.push_str("</head>\n<body>\n");
        // Under a base URL a link to `#liminal-main` would leave the page.
        if !not_found {
            out.push_str("<a class=\"liminal-skip\" href=\"#liminal-main\">Skip to content</a>\n");
        }
        out.push_str("<header class=\"liminal-header\">\n");
        self.breadcrumbs(out, page.path);
        out.push_str("</header>\n<div class=\"liminal-layout\">\n");
        self.sidebar(out, page.path);
        out.push_str("<div class=\"liminal-content");
        if page.toc.is_some() {
            out.push_str(" liminal-has-toc");
        }
        out.push_str("\">\n");
        if let Some(toc) = page.toc {
            out.push_str(toc);
        }
        out.push_str("<div class=\"liminal-article\">\n<main id=\"liminal-main\">\n");
    }

    /// The icon, stylesheets, feed, script and head partial of the page at
    /// `path`, in its head.
    fn links(&self, out: &mut String, path: &str) {
        out.push_str("<link rel=\"icon\" href=\"");
        match &self.site.favicon {
            Some(icon) if has_scheme(icon) || icon.starts_with("//") => escape_html(icon, out),
            Some(icon) => escape_html(&page_url(path, icon), out),
            None => out.push_str("data:,"),
        }
        out.push_str("\">\n");
        if self.options.default_style {
            stylesheet(out, path, style_path());
        }
        for style in &self.site.styles {
            if has_scheme(style) || style.starts_with("//") {
                out.push_str("<link rel=\"stylesheet\" href=\"");
                escape_html(style, out);
                out.push_str("\">\n");
            } else {
                stylesheet(out, path, style);
            }
        }
        if self.site.feed {
            out.push_str("<link rel=\"alternate\" type=\"application/atom+xml\" href=\"");
            escape_html(&page_url(path, super::files::FEED), out);
            out.push_str("\" title=\"");
            escape_html(
                self.options.config.site.title.as_deref().unwrap_or("Feed"),
                out,
            );
            out.push_str("\">\n");
        }
        if self.site.scripts {
            out.push_str("<script src=\"");
            escape_html(&page_url(path, script_path()), out);
            out.push_str("\" defer></script>\n");
        }
        if let Some(head) = &self.site.head {
            head.write(out, path);
        }
    }

    /// Close what [`Frame::start`] opened, from `</main>`: the links to the
    /// previous and next pages, then the footer.
    pub(super) fn end(&self, out: &mut String, page: &str) {
        out.push_str("</main>\n");
        let [previous, next] = self.pager(page);
        if previous.is_some() || next.is_some() {
            out.push_str("<nav class=\"liminal-pager\" aria-label=\"Previous and next pages\">\n");
            for (to, rel, word) in [(previous, "prev", "Previous"), (next, "next", "Next")] {
                if let Some((to, title)) = to {
                    out.push_str("<a rel=\"");
                    out.push_str(rel);
                    out.push_str("\" href=\"");
                    escape_html(&page_url(page, to), out);
                    out.push_str("\"><span>");
                    out.push_str(word);
                    out.push_str("</span> ");
                    escape_html(title, out);
                    out.push_str("</a>\n");
                }
            }
            out.push_str("</nav>\n");
        }
        out.push_str("</div>\n</div>\n</div>\n");
        if let Some(footer) = &self.site.footer {
            out.push_str("<footer class=\"liminal-footer\">\n");
            footer.write(out, page);
            out.push_str("</footer>\n");
        }
        out.push_str("</body>\n</html>\n");
    }

    /// `Index › guide › setup`, as a list: the site's landing page, named
    /// for the site if it has a title, then each directory of `page`,
    /// linked to its landing page if it has one.
    fn breadcrumbs(&self, out: &mut String, page: &str) {
        out.push_str("<nav class=\"liminal-nav\" aria-label=\"Breadcrumbs\">\n<ol>\n<li>");
        let name = self.options.config.site.title.as_deref().unwrap_or("Index");
        match self.landing("") {
            Some(landing) => link(out, page, landing, name),
            None => escape_html(name, out),
        }
        out.push_str("</li>\n");
        let dir = dir_of(page);
        if !dir.is_empty() {
            let mut at = 0;
            for part in dir.split('/') {
                at += part.len();
                let prefix = &dir[..at];
                at += 1;
                out.push_str("<li>");
                match self.landing(prefix) {
                    Some(landing) => link(out, page, landing, part),
                    None => escape_html(part, out),
                }
                out.push_str("</li>\n");
            }
        }
        out.push_str("</ol>\n</nav>\n");
    }

    /// The pages of `page`'s own directory, then its subdirectories, in a
    /// list that a narrow screen folds away.
    fn sidebar(&self, out: &mut String, page: &str) {
        let dir = dir_of(page);
        out.push_str("<nav class=\"liminal-pages\" aria-label=\"Pages\">\n<details>\n<summary>");
        let label = if dir.is_empty() { "Pages" } else { dir };
        escape_html(label, out);
        // Shown in the summary's place where a wide screen keeps the list
        // open, as a label that is not a control.
        out.push_str("</summary>\n<p class=\"liminal-label\" aria-hidden=\"true\">");
        escape_html(label, out);
        out.push_str("</p>\n<ul>\n");
        let pages = self.pages_in(dir);
        for &other in pages.iter().take(SIDEBAR_PAGES) {
            out.push_str("<li>");
            let title = self.titles.get(other).copied().unwrap_or(other);
            link(out, page, other, title);
            out.push_str("</li>\n");
        }
        if pages.len() > SIDEBAR_PAGES
            && let Some(landing) = self.landing(dir)
        {
            out.push_str("<li>");
            let more = format!("{} more", pages.len() - SIDEBAR_PAGES);
            link(out, page, landing, &more);
            out.push_str("</li>\n");
        }
        for child in self.subdirs_of(dir) {
            let name = base_name(child);
            out.push_str("<li class=\"liminal-dir\">");
            if let Some(landing) = self.landing(child) {
                link(out, page, landing, &format!("{name}/"));
            } else {
                escape_html(name, out);
                out.push('/');
            }
            out.push_str("</li>\n");
        }
        out.push_str("</ul>\n</details>\n</nav>\n");
    }
}

/// `<meta NAME="KEY" content="VALUE">`.
fn meta(out: &mut String, name: &str, key: &str, value: &str) {
    out.push_str("<meta ");
    out.push_str(name);
    out.push_str("=\"");
    out.push_str(key);
    out.push_str("\" content=\"");
    escape_html(value, out);
    out.push_str("\">\n");
}

/// The stylesheets of `[style] css` and [`BuildOptions::styles`] as pages
/// link them: a URL as it is, a path as a site path, which must name a file
/// the site copies.
pub(super) fn site_styles(
    options: &BuildOptions,
    assets: &BTreeSet<&str>,
    diagnostics: &mut Vec<Problem>,
) -> Vec<String> {
    let mut styles = Vec::new();
    let configured = options.config.style.css.iter().map(|style| (style, true));
    let given = options.styles.iter().map(|style| (style, false));
    for (style, configured) in configured.chain(given) {
        if has_scheme(style) || style.starts_with("//") {
            styles.push(style.clone());
            continue;
        }
        let path = style.trim_start_matches("./").replace('\\', "/");
        if assets.contains(path.as_str()) {
            styles.push(path);
        } else if let (true, Some(file)) = (configured, &options.config.file) {
            let says = format!("`[style] css` names {style}, which is no file the site copies");
            diagnostics.push(Problem::new(Code::StyleNotFound, says).in_file(file));
        } else {
            let says = format!("--style {style} names no file the site copies");
            diagnostics.push(Problem::new(Code::StyleNotFound, says).in_file(&options.root));
        }
    }
    styles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_pages_are_known_by_their_directory() {
        let base = "https://e.com/n/";
        assert_eq!(canonical(base, "index.html"), "https://e.com/n/");
        assert_eq!(canonical(base, "a/index.html"), "https://e.com/n/a/");
        assert_eq!(
            canonical(base, "a/b c.html"),
            "https://e.com/n/a/b%20c.html"
        );
        assert_eq!(
            canonical(base, "a/xindex.html"),
            "https://e.com/n/a/xindex.html"
        );
    }

    #[test]
    fn hashed_files_are_named_for_their_bytes() {
        assert!(style_path().starts_with("_liminal/site-"));
        assert_eq!(
            style_path().rsplit_once('.').map(|(_, kind)| kind),
            Some("css")
        );
        assert_eq!(
            script_path().rsplit_once('.').map(|(_, kind)| kind),
            Some("js")
        );
        assert_ne!(hashed("a", "css", "x"), hashed("a", "css", "y"));
        assert_eq!(hashed("a", "css", "x").len(), "_liminal/a-.css".len() + 12);
    }
}
