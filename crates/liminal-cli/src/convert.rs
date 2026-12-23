//! `lim convert`: one file through its dialect to the graph, and from the
//! graph to text in another dialect, with a report of what the text does
//! not carry.
//!
//! Loss is measured against the graph. Spellings that never reach the
//! graph, such as a CommonMark reference definition or the choice between
//! `*` and `_`, are not reported.

use std::borrow::Cow;
use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use camino::Utf8Path;
use liminal_cir::view::GraphView;
use liminal_dialect::emit::{self, Conversion, Emitter, Loss, LossWhat};
use liminal_dialect::line_index::LineIndex;
use liminal_dialect::pipeline::{self, PipelineError};
use liminal_dialect::{Code, Part, Problem, Registry, in_source_order, whole_roots};

use crate::compile::{choose_dialect, dialect_named, dialects, fallback_diagnostic};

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
    /// What the text does not carry ([`Code::Lost`]), in source order:
    /// `<kind>[.<attr>] is not carried by <dialect>`, or `<kind>: <note>`
    /// for what the emitter reports itself.
    pub losses: Vec<Problem>,
    /// What a readable emitter wrote to read naturally, so that it does not
    /// read back exactly ([`Code::Changed`]), in source order, as
    /// `<kind>: <note>`. Changes do not refuse a conversion.
    pub changes: Vec<Problem>,
    /// The losses counted by what is lost, one line each, sorted, as
    /// `path: <count> lost: <kind>[.<attr>]`, then the changes counted the
    /// same way, as `path: <count> changed: <kind>: <note>`.
    pub summary: Vec<String>,
    /// Problems found in the file: by its dialect, by the dialects of its
    /// embedded regions and in resolving it, and that it was read by the
    /// fallback dialect.
    pub diagnostics: Vec<Problem>,
    /// Those of the diagnostics that say the file was not read exactly as
    /// written, so the graph, and any text written from it, is not exactly
    /// what the file says: the problems its dialect and resolving it
    /// reported. Not the note that the fallback dialect read it, nor what
    /// the dialects of its embedded regions found, whose text is carried as
    /// written.
    pub misread: Vec<Problem>,
    /// Whether the conversion was refused because something would be lost,
    /// or was lost in reading the file, and loss was not accepted.
    pub refused: bool,
}

impl Converted {
    /// Why the conversion of the file at `path` was refused
    /// ([`Code::NotConverted`]), or `None` if it was not.
    #[must_use]
    pub fn refusal(&self, path: &Utf8Path) -> Option<Problem> {
        self.refused.then(|| {
            not_converted(
                path,
                !self.misread.is_empty(),
                (!self.losses.is_empty()).then_some(self.to),
            )
        })
    }
}

/// Why the conversion of the file at `path` was refused: it was not read
/// exactly as written (`misread`), or the dialect `lossy` cannot carry
/// everything in it, or both.
pub(crate) fn not_converted(path: &Utf8Path, misread: bool, lossy: Option<&str>) -> Problem {
    let mut why = Vec::new();
    if misread {
        why.push("it was not read exactly as written".to_owned());
    }
    if let Some(to) = lossy {
        why.push(format!("{to} cannot carry everything in it"));
    }
    Problem::new(
        Code::NotConverted,
        format!("not converted: {}", why.join(", and ")),
    )
    .in_file(path)
}

/// The command that writes the file at `path`, read as the dialect `id`, in
/// `id` again without what it cannot carry, as a shell runs it:
/// `lim convert PATH --to ID --accept-loss`. It adds `--dialect ID` when
/// the file's name would not choose `id`, as for standard input, and puts
/// the path in single quotes when it is not plain (see [`path_word`]).
#[must_use]
pub fn lossy_convert_command(registry: &Registry, path: &Utf8Path, id: &str) -> String {
    let chosen = (!crate::source::is_stdin(path))
        .then(|| registry.for_file_name_or_fallback(path.as_str()))
        .flatten()
        .map(|(dialect, _)| dialect.id());
    let read_as = if chosen == Some(id) {
        String::new()
    } else {
        format!(" --dialect {id}")
    };
    format!(
        "lim convert {}{read_as} --to {id} --accept-loss",
        path_word(&crate::report::slashed(path.as_str()))
    )
}

/// `path` as one word of a command to paste into a shell: quoted by
/// [`shell_word`], after `./` when it would otherwise read as an option
/// (standard input's `-` excepted). A path with a control character, which
/// a terminal may act on or a paste may split, is written `FILE` instead.
fn path_word(path: &str) -> Cow<'_, str> {
    if path.chars().any(char::is_control) {
        Cow::Borrowed("FILE")
    } else if path.starts_with('-') && path != "-" {
        Cow::Owned(format!("./{}", shell_word(path)))
    } else {
        shell_word(path)
    }
}

/// `word` as a shell reads it back: as it is if that is safe, else in
/// single quotes, with each `'` in it written `'\''`. The language server
/// quotes a page's name in `lim run` the same way.
fn shell_word(word: &str) -> Cow<'_, str> {
    let plain = |c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '-' | '_' | '+' | ':' | '@' | ',')
    };
    if !word.is_empty() && word.chars().all(plain) {
        Cow::Borrowed(word)
    } else {
        Cow::Owned(format!("'{}'", word.replace('\'', r"'\''")))
    }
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
            resolving.extend(resolved.diagnostics.iter().cloned());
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

    let lines = LineIndex::new(source);
    let mut misread = Vec::with_capacity(own.len());
    let mut shown = Vec::with_capacity(own.len() + embedded.len());
    let mut ours = own.clone().into_iter().peekable();
    for diagnostic in in_source_order(own, embedded) {
        let problem = Problem::of_diagnostic(path, &lines, &diagnostic);
        if ours.next_if(|ours| *ours == diagnostic).is_some() {
            misread.push(problem.clone());
        }
        shown.push(problem);
    }
    let resolving: Vec<Problem> = resolving
        .iter()
        .map(|diagnostic| Problem::of_resolving(path, &lines, diagnostic))
        .collect();
    misread.extend(resolving.iter().cloned());
    let diagnostics: Vec<Problem> = fallback_diagnostic(registry, path, from, chosen)
        .into_iter()
        .chain(shown)
        .chain(resolving)
        .collect();

    let to = target.id();
    let mut summary = summarize(path, "lost", &losses);
    summary.extend(summarize(path, "changed", &changes));
    let losses = losses
        .iter()
        .map(|loss| describe_loss(path, &lines, to, loss, Code::Lost))
        .collect::<Vec<_>>();
    let changes = changes
        .iter()
        .map(|change| describe_loss(path, &lines, to, change, Code::Changed))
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

/// What a loss or a change says: `<label> is not carried by <to>`, or the
/// label alone for what the emitter says itself.
pub(crate) fn loss_message(to: &str, loss: &Loss) -> String {
    match loss.what {
        LossWhat::Note(_) => label(loss),
        _ => format!("{} is not carried by {to}", label(loss)),
    }
}

/// A loss, or with [`Code::Changed`] a change, at its place in the file
/// at `path`, whose lines `lines` indexes.
fn describe_loss(path: &Utf8Path, lines: &LineIndex, to: &str, loss: &Loss, code: Code) -> Problem {
    let problem = Problem::new(code, loss_message(to, loss)).in_file(path);
    match loss.range {
        Some(range) => problem.at(
            usize::try_from(range.start).unwrap_or(usize::MAX)
                ..usize::try_from(range.end).unwrap_or(usize::MAX),
            lines,
        ),
        None => problem,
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
    let path = crate::report::slashed(path.as_str());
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

#[cfg(test)]
mod tests {
    use super::path_word;

    #[test]
    fn a_path_is_written_as_one_safe_word() {
        assert_eq!(path_word("notes/a.md"), "notes/a.md");
        assert_eq!(path_word("my notes.org"), "'my notes.org'");
        assert_eq!(path_word("don't.org"), r"'don'\''t.org'");
        assert_eq!(path_word("-rf.org"), "./-rf.org");
        assert_eq!(path_word("-a b.org"), "./'-a b.org'");
        assert_eq!(path_word("-"), "-");
        assert_eq!(path_word("a\nb.org"), "FILE");
        assert_eq!(path_word("\u{1b}[2Ja.org"), "FILE");
    }
}
