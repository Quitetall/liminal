//! The repository's own Markdown is written back the way `lim fmt` writes
//! it, in each flavor, and reads back to the same HTML.
//!
//! The files are every `.md` file under `docs/`, `examples/` and
//! `dialects/*/`, outside any directory named `conformance` or `target`
//! and any hidden one.

use std::path::{Path, PathBuf};

use liminal_commonmark::{CommonMark, Gfm, Gfmx};
use liminal_dialect::emit::{Loss, LossWhat, convert};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Registry, pipeline};

fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(&CommonMark);
    registry.register(&Gfm);
    registry.register(&Gfmx);
    registry
}

/// `text` read as `dialect`, through the graph and written as it again,
/// with every loss reported.
fn rewrite(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> (String, Vec<Loss>) {
    let resolved = pipeline::graph(registry, dialect, "example.md", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"));
    let view = GraphView::new(&resolved.graph).expect("the graph has a view");
    let document = view.documents().next().expect("one document");
    convert(registry, document, dialect).expect("an emitter")
}

fn html(registry: &Registry, dialect: &'static dyn Dialect, text: &str) -> String {
    pipeline::html(registry, dialect, "example.md", text)
        .unwrap_or_else(|error| panic!("{error} for {text:?}"))
        .html
}

fn notes(losses: &[Loss]) -> Vec<String> {
    losses
        .iter()
        .map(|loss| match &loss.what {
            LossWhat::Note(note) => format!("{}: {note}", loss.kind),
            other => format!("{}: {other:?}", loss.kind),
        })
        .collect()
}

/// The Markdown files of the repository, outside `conformance/`.
fn corpus() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    let mut pending = vec![root.join("docs"), root.join("examples")];
    for dialect in std::fs::read_dir(root.join("dialects")).expect("dialects/ lists") {
        pending.push(dialect.expect("a dialect directory").path());
    }
    while let Some(path) = pending.pop() {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if matches!(name, "conformance" | "target") || name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            for entry in std::fs::read_dir(&path).expect("the directory lists") {
                pending.push(entry.expect("an entry").path());
            }
        } else if path.extension().is_some_and(|extension| extension == "md") {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// Every file, read and written in each flavor, reads back to the same
/// HTML, and written again is the same text. A file the emitter reports
/// a loss for, or that is not read exactly as written, is one `lim fmt`
/// leaves alone; it must say why.
#[test]
fn the_repository_markdown_reads_back_from_its_emitted_text() {
    let registry = registry();
    let files = corpus();
    assert!(files.len() >= 10, "{files:?}");
    let mut failed = Vec::new();
    let mut refused = 0;
    for path in &files {
        let source = std::fs::read_to_string(path).expect("the file reads");
        for dialect in [&CommonMark as &'static dyn Dialect, &Gfm, &Gfmx] {
            let (once, losses) = rewrite(&registry, dialect, &source);
            if !losses.is_empty() || !dialect.parse(&source).diagnostics().is_empty() {
                refused += 1;
                continue;
            }
            let mut problems = Vec::new();
            if html(&registry, dialect, &once) != html(&registry, dialect, &source) {
                problems.push("the HTML differs".to_owned());
            }
            let (twice, again) = rewrite(&registry, dialect, &once);
            if twice != once {
                problems.push("written again, the text differs".to_owned());
            }
            if !again.is_empty() {
                problems.push(format!("written again, losses {:?}", notes(&again)));
            }
            if !problems.is_empty() {
                failed.push(format!(
                    "{} as {}: {problems:?}",
                    path.display(),
                    dialect.id()
                ));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    // Most of the repository's Markdown is formatted, not refused.
    assert!(
        refused * 10 < files.len() * 3,
        "{refused} of {} refused",
        files.len() * 3
    );
}
