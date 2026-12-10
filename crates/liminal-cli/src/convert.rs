//! `lim convert`: one file through its dialect to the graph, and from the
//! graph to text in another dialect, with a report of what the text does
//! not carry.
//!
//! Loss is measured against the graph. Spellings that never reach the
//! graph, such as a CommonMark reference definition or the choice between
//! `*` and `_`, are not reported.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_cir::view::GraphView;
use liminal_dialect::emit::{self, Loss, LossWhat};
use liminal_dialect::{Registry, pipeline};
use liminal_id::ContentHash;

use crate::compile::{
    Positions, choose_dialect, describe, dialect_named, dialects, fallback_diagnostic,
};

/// The result of converting one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// The id of the dialect that read the file.
    pub from: &'static str,
    /// The id of the dialect the text is written in.
    pub to: &'static str,
    /// The text in the target dialect. It is filled in even when the
    /// conversion is refused, so a caller can inspect it.
    pub output: Vec<u8>,
    /// What the text does not carry, one line each, in source order, as
    /// `path:line:col: <kind>[.<attr>] is not carried by <dialect>`, or
    /// `path:line:col: <kind>: <note>` for what the emitter reports itself.
    /// Without a source position the line starts `path: `.
    pub losses: Vec<String>,
    /// The losses counted by what is lost, one line each, sorted, as
    /// `path: <count> lost: <kind>[.<attr>]`.
    pub summary: Vec<String>,
    /// Problems the source dialect found, as `path:line:column: message`.
    pub diagnostics: Vec<String>,
    /// Whether the conversion was refused because something would be lost
    /// and loss was not accepted.
    pub refused: bool,
}

/// Convert the file at `path` to the dialect `to`. The source dialect is
/// `from`, or else the one that claims the file's extension, or else the
/// fallback dialect. Unless `accept_loss` is set, a conversion that loses
/// anything is refused.
///
/// # Errors
///
/// Fails if no dialect is called `to` or `from`, the target dialect has no
/// emitter, the file cannot be read or is not UTF-8, or it cannot be lowered,
/// resolved or viewed as a graph.
pub fn convert_file(
    path: &Utf8Path,
    to: &str,
    from: Option<&str>,
    accept_loss: bool,
) -> Result<Converted> {
    convert_in(&dialects(), Utf8Path::new("."), path, to, from, accept_loss)
}

/// As [`convert_file`], with the dialects of `registry`, in the workspace
/// rooted at `workspace`: the source's identity in the graph is its name
/// relative to that root (see [`liminal_dialect::pipeline::source_name`]).
///
/// # Errors
///
/// As [`convert_file`].
pub fn convert_in(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    to: &str,
    from: Option<&str>,
    accept_loss: bool,
) -> Result<Converted> {
    convert_read(registry, workspace, path, to, from, accept_loss).map(|(converted, _)| converted)
}

/// As [`convert_in`], and the problems reading the file reported, as
/// `path:line:column: message`: those of its dialect and of resolving it,
/// not the note that the fallback dialect read it, nor what the dialects
/// of its embedded regions found. They are also among the diagnostics of
/// the result.
pub(crate) fn convert_read(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    to: &str,
    from: Option<&str>,
    accept_loss: bool,
) -> Result<(Converted, Vec<String>)> {
    let target = dialect_named(registry, to)?;
    if target.emitter().is_none() {
        bail!(
            "{}; it cannot be converted to yet",
            emit::NoEmitter(target.id())
        );
    }
    let chosen = choose_dialect(registry, path, from)?;
    let source = crate::source::read(path)?;
    let source = source.as_str();
    let bytes = source.as_bytes();

    let name = pipeline::source_name(workspace, path);
    let lowered = pipeline::lower(registry, chosen, &name, source, None)
        .with_context(|| format!("lower {path}"))?;
    let mut positions = Positions::new(source);
    // What the dialects of embedded regions found wrong is reported, but
    // it is not in `read`: the region's text is carried as written, so it
    // is not a reason to doubt the file was read as written.
    let own = lowered.parsed.diagnostics();
    let mut read = Vec::with_capacity(own.len());
    let mut shown = Vec::with_capacity(lowered.diagnostics.len());
    let mut own = own.iter().peekable();
    for diagnostic in &lowered.diagnostics {
        let line = describe(path, &mut positions, diagnostic);
        if own.next_if(|&ours| ours == diagnostic).is_some() {
            read.push(line.clone());
        }
        shown.push(line);
    }
    let basis = pipeline::workspace_basis([(name.as_str(), ContentHash::of(bytes))]);
    let resolved = pipeline::resolve(chosen, &name, &lowered.hir, &basis)
        .with_context(|| format!("resolve {path}"))?;
    for diagnostic in &resolved.diagnostics {
        let line = format!("{path}: {}", diagnostic.message);
        read.push(line.clone());
        shown.push(line);
    }
    let diagnostics: Vec<String> = fallback_diagnostic(registry, path, from, chosen)
        .into_iter()
        .chain(shown)
        .collect();
    let view = GraphView::new(&resolved.graph).with_context(|| format!("view {path}"))?;
    let Some(document) = view.documents().next() else {
        bail!("{path}: the graph has no document node");
    };
    let (text, losses) = emit::convert(registry, document, target)?;

    let to = target.id();
    let summary = summarize(path, &losses);
    let losses = losses
        .iter()
        .map(|loss| describe_loss(path, &mut positions, to, loss))
        .collect::<Vec<_>>();
    let converted = Converted {
        from: chosen.id(),
        to,
        output: text.into_bytes(),
        refused: !losses.is_empty() && !accept_loss,
        losses,
        summary,
        diagnostics,
    };
    Ok((converted, read))
}

/// What is lost, without where: `kind`, `kind.attr`, `kind relation name`
/// or `kind: note`.
fn label(loss: &Loss) -> String {
    match &loss.what {
        LossWhat::Kind => loss.kind.clone(),
        LossWhat::Attribute(name) => format!("{}.{name}", loss.kind),
        LossWhat::Relation(name) => format!("{} relation {name}", loss.kind),
        LossWhat::Note(note) => format!("{}: {note}", loss.kind),
    }
}

fn describe_loss(path: &Utf8Path, positions: &mut Positions<'_>, to: &str, loss: &Loss) -> String {
    let at = match loss.range {
        Some(range) => {
            let start = usize::try_from(range.start).unwrap_or(usize::MAX);
            let (line, column) = positions.of(start);
            format!("{path}:{line}:{column}")
        }
        None => path.to_string(),
    };
    match loss.what {
        LossWhat::Note(_) => format!("{at}: {}", label(loss)),
        _ => format!("{at}: {} is not carried by {to}", label(loss)),
    }
}

fn summarize(path: &Utf8Path, losses: &[Loss]) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for loss in losses {
        *counts.entry(label(loss)).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(label, count)| format!("{path}: {count} lost: {label}"))
        .collect()
}
