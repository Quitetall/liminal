//! Where the output of a page's code blocks marked `run` is kept, as `lim
//! run` and `lim compile` find it, and the HTML of a page that shows it.
//! Nothing here runs a block (see `liminal_workspace::run`).

use anyhow::Result;
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::html::{Links, Page, Rendered, render_into};
use liminal_dialect::line_index::LineIndex;
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Problem, Registry, pipeline};
use liminal_hir::HirDocument;
use liminal_id::ContentHash;
use liminal_workspace::run::{self, RunReceipts};

use crate::config::{self, Config, Settings};

/// The workspace root whose `.liminal/receipts` keeps the output of the
/// page `file`, with its settings: `root` if given; else the directory of
/// the nearest `Liminal.toml` at or above the page's directory; else the
/// current directory if the page is in it; else the page's directory.
///
/// # Errors
///
/// Fails if a `Liminal.toml` found cannot be read, is not TOML, or may not
/// be trusted (see [`config::find`]).
pub fn root_of(file: &Utf8Path, root: Option<&Utf8Path>) -> Result<(Utf8PathBuf, Config)> {
    if let Some(root) = root {
        return config::find(Settings::Find(Some(root)));
    }
    let dir = match file.parent() {
        Some(parent) if !parent.as_str().is_empty() => parent.to_owned(),
        _ => Utf8PathBuf::from("."),
    };
    let (found, config) = config::find(Settings::FindAbove(&dir))?;
    if config.file.is_some() {
        return Ok((found, config));
    }
    let inside = std::env::current_dir()
        .and_then(std::fs::canonicalize)
        .is_ok_and(|here| std::fs::canonicalize(file).is_ok_and(|file| file.starts_with(here)));
    let root = if inside { Utf8PathBuf::from(".") } else { dir };
    Ok((root, config))
}

/// The name of `file` from `root`, `/`-separated, if it is inside.
#[must_use]
pub fn name_in(root: &Utf8Path, file: &Utf8Path) -> Option<String> {
    let root = std::fs::canonicalize(root).ok()?;
    let file = std::fs::canonicalize(file).ok()?;
    let rest = file.strip_prefix(&root).ok()?;
    let parts: Option<Vec<&str>> = rest.iter().map(|part| part.to_str()).collect();
    let name = parts?.join("/");
    (!name.is_empty()).then_some(name)
}

/// The receipts the page `path` is shown with, and its name from their
/// root: `None` if it is not a file in one, as standard input is not.
pub(crate) fn receipts_for(path: &Utf8Path) -> Option<(RunReceipts, String)> {
    if crate::source::is_stdin(path) {
        return None;
    }
    let (root, _) = root_of(path, None).ok()?;
    let name = name_in(&root, path)?;
    Some((RunReceipts::open(&root), name))
}

/// The HTML of `hir`, the Human IR of the source `text` of the page
/// `name`, read as `dialect`, as `pipeline::html_of` makes it, with the
/// output `receipts` hold for its blocks marked `run` under each; their
/// problems, placed in `path` by `lines`, are added to `problems`. `key`
/// is the page's name from the receipts' root.
///
/// # Errors
///
/// Fails as `pipeline::html_of` does.
#[allow(clippy::too_many_arguments)]
pub(crate) fn html_with_runs(
    registry: &Registry,
    dialect: &'static dyn Dialect,
    name: &str,
    text: &str,
    hir: HirDocument,
    (receipts, key): (&RunReceipts, &str),
    (path, lines): (&Utf8Path, &LineIndex),
    problems: &mut Vec<Problem>,
) -> Result<Rendered> {
    let basis = pipeline::workspace_basis([(name, ContentHash::of(text.as_bytes()))]);
    let resolved = pipeline::resolve(dialect, name, &hir, &basis)?;
    drop(hir);
    let view = GraphView::new(&resolved.graph)?;
    let Some(document) = view.documents().next() else {
        return Ok(Page::new(registry, Links::Verbatim).finish());
    };
    let blocks = run::blocks(document, key, receipts);
    problems.extend(run::problems(
        path.as_str(),
        &blocks,
        lines,
        receipts.is_present(),
    ));
    let marks = blocks.iter().map(|block| block.range.clone()).collect();
    let mut page = Page::new(registry, Links::Verbatim).with_marks(marks);
    render_into(document, &mut page);
    let mut rendered = page.finish();
    run::insert_outputs(&mut rendered, &blocks);
    Ok(rendered)
}
