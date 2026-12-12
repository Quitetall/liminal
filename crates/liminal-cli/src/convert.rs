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
use liminal_dialect::emit::{self, Conversion, Emitter, Loss, LossWhat};
use liminal_dialect::pipeline::{self, PipelineError};
use liminal_dialect::{Part, Registry, in_source_order, whole_roots};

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
    /// What a readable emitter wrote to read naturally, so that it does not
    /// read back exactly, one line each, in source order, as
    /// `path:line:col: <kind>: <note>`. Changes do not refuse a conversion.
    pub changes: Vec<String>,
    /// The losses counted by what is lost, one line each, sorted, as
    /// `path: <count> lost: <kind>[.<attr>]`, then the changes counted the
    /// same way, as `path: <count> changed: <kind>: <note>`.
    pub summary: Vec<String>,
    /// Problems the source dialect found, as `path:line:column: message`.
    pub diagnostics: Vec<String>,
    /// Those of the diagnostics that say the file was not read exactly as
    /// written, so the graph, and any text written from it, is not exactly
    /// what the file says: the problems its dialect and resolving it
    /// reported. Not the note that the fallback dialect read it, nor what
    /// the dialects of its embedded regions found, whose text is carried as
    /// written.
    pub misread: Vec<String>,
    /// Whether the conversion was refused because something would be lost,
    /// or was lost in reading the file, and loss was not accepted.
    pub refused: bool,
}

/// Convert the file at `path` to the dialect `to`. The source dialect is
/// `from`, or else the one that claims the file's extension, or else the
/// fallback dialect. Unless `accept_loss` is set, a conversion that loses
/// anything is refused, and so is one of a file that was not read exactly
/// as written (see [`Converted::misread`]).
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
    let options = ConvertOptions {
        accept_loss,
        readable: false,
    };
    convert_with(registry, workspace, path, to, from, options)
}

/// How [`convert_with`] writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConvertOptions {
    /// Write the text even if something is lost (`--accept-loss`).
    pub accept_loss: bool,
    /// Write with the target dialect's readable emitter (`--readable`),
    /// whose changes are listed in [`Converted::changes`].
    pub readable: bool,
}

/// As [`convert_in`], with `options`.
///
/// # Errors
///
/// As [`convert_file`], or if `options.readable` is set and the target
/// dialect has no readable emitter.
pub fn convert_with(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    to: &str,
    from: Option<&str>,
    options: ConvertOptions,
) -> Result<Converted> {
    let ConvertOptions {
        accept_loss,
        readable,
    } = options;
    let target = dialect_named(registry, to)?;
    if target.emitter().is_none() {
        bail!(
            "{}; it cannot be converted to yet",
            emit::NoEmitter(target.id())
        );
    }
    if readable && target.readable_emitter().is_none() {
        bail!("{}", no_readable_form(registry, target.id()));
    }
    let chosen = choose_dialect(registry, path, from)?;
    let source = crate::source::read(path)?;
    let source = source.as_str();

    let name = crate::source::name(workspace, path);
    let parsed = chosen.parse(source);
    let (mut conversion, by_parts) = start(registry, target, readable)?;
    // What the dialects of embedded regions found wrong is reported, but
    // it is not in `misread`: the region's text is carried as written, so it
    // is not a reason to doubt the file was read as written.
    let mut embedded = Vec::new();
    let mut resolving = Vec::new();
    {
        let parts = pipeline::Parts::new(registry, chosen, &name, source, &*parsed);
        // A part at a time, so that the Human IR and the graph of a long
        // file are never in memory whole, if the emitter can write so.
        let list = if by_parts {
            whole_roots(parsed.parts(pipeline::PART_SIZE))
        } else {
            vec![Part::whole()]
        };
        for part in &list {
            let (resolved, found) = parts.graph(part).map_err(|error| {
                let step = match &error {
                    PipelineError::Lower(_) => "lower",
                    PipelineError::Resolve(_) | PipelineError::View(_) => "resolve",
                };
                anyhow::Error::from(error).context(format!("{step} {path}"))
            })?;
            embedded.extend(found);
            resolving.extend(
                resolved
                    .diagnostics
                    .iter()
                    .map(|diagnostic| format!("{path}: {}", diagnostic.message)),
            );
            let view = GraphView::new(&resolved.graph).with_context(|| format!("view {path}"))?;
            let Some(document) = view.documents().next() else {
                bail!("{path}: the graph has no document node");
            };
            conversion.write(document);
        }
    }
    let own = parsed.diagnostics();
    drop(parsed);
    let changes = conversion.take_changes();
    let (text, losses) = conversion.finish();

    let mut positions = Positions::new(source);
    let mut misread = Vec::with_capacity(own.len());
    let mut shown = Vec::with_capacity(own.len() + embedded.len());
    let mut ours = own.clone().into_iter().peekable();
    for diagnostic in in_source_order(own, embedded) {
        let line = describe(path, &mut positions, &diagnostic);
        if ours.next_if(|ours| *ours == diagnostic).is_some() {
            misread.push(line.clone());
        }
        shown.push(line);
    }
    misread.extend(resolving.iter().cloned());
    let diagnostics: Vec<String> = fallback_diagnostic(registry, path, from, chosen)
        .into_iter()
        .chain(shown)
        .chain(resolving)
        .collect();

    let to = target.id();
    let mut summary = summarize(path, "lost", &losses);
    summary.extend(summarize(path, "changed", &changes));
    let losses = losses
        .iter()
        .map(|loss| describe_loss(path, &mut positions, to, loss))
        .collect::<Vec<_>>();
    let changes = changes
        .iter()
        .map(|change| describe_loss(path, &mut positions, to, change))
        .collect::<Vec<_>>();
    let lossy = !losses.is_empty() || !misread.is_empty();
    let converted = Converted {
        from: chosen.id(),
        to,
        output: text.into_bytes(),
        refused: !accept_loss && lossy,
        losses,
        changes,
        summary,
        diagnostics,
        misread,
    };
    Ok(converted)
}

/// What is lost, without where: `kind`, `kind.attr`, `kind relation name`
/// or `kind: note`.
pub(crate) fn label(loss: &Loss) -> String {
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

/// Start writing in `target`, with its readable emitter if `readable`,
/// and say whether that emitter writes a part at a time.
fn start<'r>(
    registry: &'r Registry,
    target: &dyn liminal_dialect::Dialect,
    readable: bool,
) -> Result<(Conversion<'r>, bool)> {
    let (conversion, emitter) = if readable {
        (
            Conversion::readable(registry, target)?,
            target.readable_emitter(),
        )
    } else {
        (Conversion::new(registry, target)?, target.emitter())
    };
    Ok((conversion, emitter.is_some_and(Emitter::by_parts)))
}

/// `losses` counted by what is lost, one line each, sorted, as
/// `path: <count> <verb>: <label>`.
fn summarize(path: &Utf8Path, verb: &str, losses: &[Loss]) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for loss in losses {
        *counts.entry(label(loss)).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(label, count)| format!("{path}: {count} {verb}: {label}"))
        .collect()
}

/// Why `--readable` is refused for dialect `id`, naming the dialects it
/// can be used with.
pub(crate) fn no_readable_form(registry: &Registry, id: &'static str) -> String {
    let readable: Vec<&str> = registry
        .all()
        .iter()
        .filter(|dialect| dialect.readable_emitter().is_some())
        .map(|dialect| dialect.id())
        .collect();
    format!(
        "{}; --readable is for {}",
        emit::NoReadableForm(id),
        readable.join(", ")
    )
}
