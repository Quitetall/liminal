//! What frames every page: the stylesheets, the breadcrumbs and the
//! sidebar.

use std::collections::{BTreeMap, BTreeSet};

use liminal_dialect::html::{encode_path, escape_html};
use liminal_dialect::{Code, Problem};

use super::BuildOptions;
use liminal_dialect::html::relative_url;

use super::links::has_scheme;
use super::render::PageInfo;

/// The stylesheet every page carries in a `<style>` element, unless
/// [`BuildOptions::default_style`] is off.
const DEFAULT_STYLE: &str = include_str!("../site.css");

/// How many pages of its own directory a page's sidebar lists; the index
/// lists them all.
const SIDEBAR_PAGES: usize = 100;

/// What every page's frame is written from: the stylesheets and the pages
/// by directory, for the breadcrumbs and the sidebar.
pub(super) struct Frame<'p> {
    /// The site's title, from its settings.
    title: Option<&'p str>,
    default_style: bool,
    /// Stylesheets after the default one: site paths, or URLs as given.
    styles: Vec<String>,
    /// Output paths of the pages in each directory (`""` is the root),
    /// sorted, with the generated index in the root if it is written.
    by_dir: BTreeMap<&'p str, Vec<&'p str>>,
    /// Every directory that holds a page, at any depth, with its parents.
    dirs: BTreeSet<&'p str>,
    titles: BTreeMap<&'p str, &'p str>,
}

/// The directory part of a site path, `""` for the root.
pub(super) fn dir_of(page: &str) -> &str {
    page.rsplit_once('/').map_or("", |(dir, _)| dir)
}

impl<'p> Frame<'p> {
    pub(super) fn new(
        options: &'p BuildOptions,
        styles: Vec<String>,
        pages: &'p BTreeMap<String, PageInfo>,
        generated_index: bool,
    ) -> Self {
        let mut by_dir: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut dirs = BTreeSet::new();
        let mut titles = BTreeMap::new();
        for info in pages.values() {
            by_dir
                .entry(dir_of(&info.page))
                .or_default()
                .push(&info.page);
            titles.insert(info.page.as_str(), info.title.as_str());
            let mut dir = dir_of(&info.page);
            while !dir.is_empty() && dirs.insert(dir) {
                dir = dir_of(dir);
            }
        }
        if generated_index {
            by_dir.entry("").or_default().push("index.html");
            titles.insert("index.html", "Index");
        }
        for list in by_dir.values_mut() {
            list.sort_unstable();
        }
        Frame {
            title: options.config.site.title.as_deref(),
            default_style: options.default_style,
            styles,
            by_dir,
            dirs,
            titles,
        }
    }

    /// Every directory a page's frame can be in: those that hold pages,
    /// those above them, and the root.
    pub(super) fn dirs(&self) -> impl Iterator<Item = &'p str> {
        std::iter::once("")
            .chain(self.by_dir.keys().copied())
            .chain(self.dirs.iter().copied())
    }

    /// What the frame shows on every page in `dir`: its breadcrumbs and
    /// sidebar, as for a page of `dir` that is not one of the site's. Two
    /// frames that show a directory alike frame each of its pages alike.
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

    /// The page a directory opens on: its `index.html`, else the page of its
    /// README, if there is one.
    fn landing(&self, dir: &str) -> Option<&'p str> {
        let pages = self.by_dir.get(dir)?;
        let named = |file: &str| {
            pages.iter().copied().find(|page| {
                page.rsplit('/')
                    .next()
                    .is_some_and(|f| f.eq_ignore_ascii_case(file))
            })
        };
        named("index.html").or_else(|| named("README.html"))
    }

    /// The start of a page, up to and including `<main>`. Its title is
    /// `title`, then the site's title if it has one and it is not the same.
    pub(super) fn start(&self, out: &mut String, page: &str, title: &str) {
        out.push_str(
            "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>",
        );
        escape_html(title, out);
        if let Some(site) = self.title.filter(|site| *site != title) {
            out.push_str(" · ");
            escape_html(site, out);
        }
        out.push_str("</title>\n");
        if self.default_style {
            out.push_str("<style>\n");
            out.push_str(DEFAULT_STYLE);
            out.push_str("</style>\n");
        }
        for style in &self.styles {
            out.push_str("<link rel=\"stylesheet\" href=\"");
            if has_scheme(style) {
                escape_html(style, out);
            } else {
                escape_html(&encode_path(&relative_url(page, style)), out);
            }
            out.push_str("\">\n");
        }
        out.push_str("</head>\n<body>\n");
        self.breadcrumbs(out, page);
        out.push_str("<div class=\"liminal-layout\">\n");
        self.sidebar(out, page);
        out.push_str("<div class=\"liminal-content\">\n<main>\n");
    }

    /// Close what [`Frame::start`] opened, after `</main>` and the page's
    /// own sections.
    pub(super) fn end(out: &mut String) {
        out.push_str("</div>\n</div>\n</body>\n</html>\n");
    }

    fn link(out: &mut String, from: &str, to: &str, text: &str) {
        out.push_str("<a href=\"");
        escape_html(&encode_path(&relative_url(from, to)), out);
        if from == to {
            out.push_str("\" aria-current=\"page");
        }
        out.push_str("\">");
        escape_html(text, out);
        out.push_str("</a>");
    }

    /// `Index › guide › setup`: the index, named for the site if it has a
    /// title, then each directory of `page`, linked to its landing page if
    /// it has one.
    fn breadcrumbs(&self, out: &mut String, page: &str) {
        out.push_str("<nav class=\"liminal-nav\">");
        Self::link(out, page, "index.html", self.title.unwrap_or("Index"));
        let dir = dir_of(page);
        if !dir.is_empty() {
            let mut at = 0;
            for part in dir.split('/') {
                at += part.len();
                let prefix = &dir[..at];
                at += 1;
                out.push_str("<span aria-hidden=\"true\">›</span>");
                match self.landing(prefix) {
                    Some(landing) if landing != page => Self::link(out, page, landing, part),
                    _ => escape_html(part, out),
                }
            }
        }
        out.push_str("</nav>\n");
    }

    /// The pages of `page`'s own directory, then its subdirectories.
    fn sidebar(&self, out: &mut String, page: &str) {
        let dir = dir_of(page);
        out.push_str("<aside class=\"liminal-pages\">\n<h2>");
        escape_html(if dir.is_empty() { "Pages" } else { dir }, out);
        out.push_str("</h2>\n<ul>\n");
        let pages = self.by_dir.get(dir).map_or(&[][..], Vec::as_slice);
        for &other in pages.iter().take(SIDEBAR_PAGES) {
            out.push_str("<li>");
            let title = self.titles.get(other).copied().unwrap_or(other);
            Self::link(out, page, other, title);
            out.push_str("</li>\n");
        }
        if pages.len() > SIDEBAR_PAGES {
            out.push_str("<li>");
            let more = format!("{} more", pages.len() - SIDEBAR_PAGES);
            Self::link(out, page, "index.html", &more);
            out.push_str("</li>\n");
        }
        let children = self
            .dirs
            .iter()
            .copied()
            .filter(|child| dir_of(child) == dir && *child != dir);
        for child in children {
            let name = child.rsplit('/').next().unwrap_or(child);
            out.push_str("<li class=\"liminal-dir\">");
            if let Some(landing) = self.landing(child) {
                Self::link(out, page, landing, &format!("{name}/"));
            } else {
                escape_html(name, out);
                out.push('/');
            }
            out.push_str("</li>\n");
        }
        out.push_str("</ul>\n</aside>\n");
    }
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
