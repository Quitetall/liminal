//! `lim compile` and `lim convert` a piece at a time, for a dialect that can
//! read its input so ([`liminal_dialect::Dialect::stream`]): a PGN or FEN
//! file, or standard input, of any length, in memory bounded by its longest
//! game or record.
//!
//! HTML and the canonical form are streamed, and so is a conversion to a
//! dialect whose emitter writes by parts ([`Emitter::by_parts`]): from PGN
//! or FEN to PGN or FEN. The other outputs read the whole file.
//!
//! The output, and the lines for standard error, are those of
//! [`crate::compile_streamed`] and [`crate::convert_in`] as `lim` prints
//! them. So that this holds when a conversion is refused, or the input turns
//! out not to be UTF-8 after all, the first [`HOLD`] bytes of output and
//! messages are held back until the end. Past that they are written as they
//! are made: a refusal or an error then comes after part of the output, and
//! diagnostics, losses and the lines of a refused canonical form are printed
//! as they are found, each kind in source order. A refused output stops
//! being written at the first problem.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use anyhow::anyhow;
use camino::Utf8Path;
use liminal_cir::view::GraphView;
use liminal_dialect::emit::{Conversion, Emitter, Loss, LossWhat};
use liminal_dialect::html::{Links, Page};
use liminal_dialect::pipeline::{self, PipelineError};
use liminal_dialect::stream::{Places, Stream, StreamError};
use liminal_dialect::{Dialect, Part, Registry};

use crate::compile::{CompileTarget, choose_dialect, dialect_named, dialects};
use crate::convert::label;

/// How many bytes of output and of messages are held back before any is
/// written (see the module documentation).
pub const HOLD: usize = 16 << 20;

/// Sizes a streamed command works with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamOptions {
    /// How many bytes of output and of messages are held back.
    pub hold: usize,
    /// About how many bytes of the input a piece holds.
    pub piece: usize,
}

impl Default for StreamOptions {
    fn default() -> Self {
        Self {
            hold: HOLD,
            piece: pipeline::PART_SIZE,
        }
    }
}

/// What a streamed command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamDone {
    /// Whether the output was refused: something would be lost, or the
    /// input was not read exactly as written. Nothing was written then,
    /// unless the output passed [`StreamOptions::hold`].
    pub refused: bool,
    /// How many diagnostics were reported: problems in the input, not
    /// losses.
    pub diagnostics: usize,
}

/// Why a streamed command stopped before its end.
#[derive(Debug)]
pub enum StreamFailed {
    /// The input could not be read or is not UTF-8, or it could not be
    /// lowered or resolved. The message says which, as the whole-file
    /// commands say it.
    Input(anyhow::Error),
    /// The output could not be written.
    Output(std::io::Error),
}

thread_local! {
    /// The most bytes of output and messages held back on this thread.
    static LARGEST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The most bytes of output and messages a streamed command on this thread
/// has held back at once, since the last call. Tests read it to check that
/// a long input is not held.
#[must_use]
pub fn take_largest_held() -> usize {
    LARGEST.with(std::cell::Cell::take)
}

/// `lim compile` a piece at a time: HTML, without receipts, or the
/// canonical form, of a file whose dialect reads so. Writes the output to
/// `out` and each line for standard error to `notes`. `path` `-` is
/// standard input. `None`, with nothing read, when the command is not
/// streamed, or the file cannot be opened: then [`crate::compile_streamed`]
/// does it, or says what is wrong.
pub fn compile_stream(
    workspace: &Utf8Path,
    path: &Utf8Path,
    target: CompileTarget,
    dialect: Option<&str>,
    options: StreamOptions,
    out: &mut dyn Write,
    notes: &mut dyn FnMut(&str),
) -> Option<Result<StreamDone, StreamFailed>> {
    let job = match target {
        CompileTarget::Html => Job::Html,
        CompileTarget::Canonical => Job::Canonical,
        CompileTarget::Tree
        | CompileTarget::Hir
        | CompileTarget::Graph
        | CompileTarget::ReadableCanonical => return None,
    };
    let registry = dialects();
    let chosen = choose_dialect(&registry, path, dialect).ok()?;
    if job == Job::Canonical && !chosen.emitter().is_some_and(Emitter::by_parts) {
        return None;
    }
    let stream = chosen.stream(open(path)?, options.piece)?;
    let source = Source {
        registry: &registry,
        workspace,
        path,
        chosen,
    };
    Some(source.run(stream, chosen, job, options.hold, out, notes))
}

/// `lim convert` a piece at a time, to a dialect whose emitter writes by
/// parts, of a file whose dialect reads so. As [`compile_stream`]; `None`
/// also when the dialects named are not known, which
/// [`crate::convert_in`] reports.
#[allow(clippy::too_many_arguments)] // `convert_in`'s, and where to write
pub fn convert_stream(
    registry: &Registry,
    workspace: &Utf8Path,
    path: &Utf8Path,
    to: &str,
    from: Option<&str>,
    accept_loss: bool,
    options: StreamOptions,
    out: &mut dyn Write,
    notes: &mut dyn FnMut(&str),
) -> Option<Result<StreamDone, StreamFailed>> {
    let target = dialect_named(registry, to).ok()?;
    if !target.emitter().is_some_and(Emitter::by_parts) {
        return None;
    }
    let chosen = choose_dialect(registry, path, from).ok()?;
    let stream = chosen.stream(open(path)?, options.piece)?;
    let source = Source {
        registry,
        workspace,
        path,
        chosen,
    };
    let job = Job::Convert { accept_loss };
    Some(source.run(stream, target, job, options.hold, out, notes))
}

/// The input at `path`, or standard input for `-`. `None` for a directory
/// or a file that cannot be opened, which reading it whole reports.
fn open(path: &Utf8Path) -> Option<Box<dyn Read>> {
    if crate::source::is_stdin(path) {
        return Some(Box::new(std::io::stdin().lock()));
    }
    if path.is_dir() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    Some(Box::new(file))
}

/// What a streamed command writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Html,
    Canonical,
    Convert { accept_loss: bool },
}

/// The input being streamed.
struct Source<'a> {
    registry: &'a Registry,
    workspace: &'a Utf8Path,
    path: &'a Utf8Path,
    chosen: &'static dyn Dialect,
}

impl Source<'_> {
    /// Each piece of `stream` through the graph to `job`'s output, in the
    /// `target` dialect for text.
    fn run(
        &self,
        mut stream: Box<dyn Stream + '_>,
        target: &'static dyn Dialect,
        job: Job,
        hold: usize,
        out: &mut dyn Write,
        notes: &mut dyn FnMut(&str),
    ) -> Result<StreamDone, StreamFailed> {
        let path = self.path;
        let name = crate::source::name(self.workspace, path);
        let mut conversion = match job {
            Job::Html => None,
            Job::Canonical | Job::Convert { .. } => Some(
                Conversion::new(self.registry, target)
                    .map_err(|error| StreamFailed::Input(error.into()))?,
            ),
        };
        let backend = self
            .registry
            .primary_schema(self.chosen)
            .map(|schema| schema.html);
        let mut page = Page::new(self.registry, Links::Verbatim);
        let mut sink = Sink::new(job, path, target.id(), hold, out, notes);
        let mut first = true;
        while let Some(piece) = stream
            .next_piece()
            .map_err(|error| StreamFailed::Input(unreadable(path, error)))?
        {
            let parts = pipeline::Parts::new(
                self.registry,
                self.chosen,
                &name,
                &piece.text,
                &*piece.parsed,
            );
            let (resolved, embedded) = parts
                .graph(&Part::whole())
                .map_err(|error| StreamFailed::Input(failed(job, path, error)))?;
            let mut places = piece.places();
            let mut diagnostics: Vec<String> = piece
                .diagnostics
                .iter()
                .map(|found| {
                    format!(
                        "{path}:{}:{}: {}",
                        found.place.line, found.place.column, found.message
                    )
                })
                .collect();
            // A dialect that streams embeds no other, so there are none.
            diagnostics.extend(embedded.iter().map(|found| {
                let place = places.of(found.range.start);
                format!("{path}:{}:{}: {}", place.line, place.column, found.message)
            }));
            let view = GraphView::new(&resolved.graph).map_err(|error| {
                StreamFailed::Input(anyhow::Error::from(error).context(format!("view {path}")))
            })?;
            let document = view.documents().next();
            let piece_found = piece.found;
            let (text, resolving, losses) = match &mut conversion {
                None => {
                    if let Some(document) = document {
                        let children = page.content_children(document);
                        match backend {
                            Some(backend) if first => backend.region(&children, &mut page),
                            Some(backend) => backend.more(&children, &mut page),
                            None => children.into_iter().for_each(|node| page.node(node)),
                        }
                    }
                    (std::mem::take(&mut page.out), Vec::new(), Vec::new())
                }
                Some(conversion) => {
                    let Some(document) = document else {
                        let error = anyhow!("{path}: the graph has no document node");
                        return Err(StreamFailed::Input(error));
                    };
                    conversion.write(document);
                    let (text, losses) = conversion.take(false);
                    let resolving = resolved
                        .diagnostics
                        .iter()
                        .map(|found| format!("{path}: {}", found.message))
                        .collect();
                    let lines = losses
                        .iter()
                        .map(|loss| {
                            sink.count(label(loss));
                            describe_loss(path, &mut places, target.id(), loss)
                        })
                        .collect();
                    (text, resolving, lines)
                }
            };
            first = false;
            sink.piece(diagnostics, piece_found, resolving, losses, text)?;
        }
        if let Some(conversion) = &mut conversion {
            let (text, _) = conversion.take(true);
            sink.piece(Vec::new(), 0, Vec::new(), Vec::new(), text)?;
        }
        sink.end()
    }
}

/// What `lim` says of an input it cannot read, as it says it of a file
/// read whole.
fn unreadable(path: &Utf8Path, error: StreamError) -> anyhow::Error {
    match error {
        StreamError::Read(error) => anyhow::Error::from(error).context(format!("read {path}")),
        StreamError::Utf16 => anyhow!("{path} is UTF-16; lim reads UTF-8 only, re-encode it"),
        StreamError::NotUtf8 { place, byte } => anyhow!(
            "{path}:{}:{}: not UTF-8 (byte 0x{byte:02X}); lim reads UTF-8 only",
            place.line,
            place.column
        ),
    }
}

/// What `lim` says when a piece cannot be lowered or resolved, as it says
/// it of a whole file.
fn failed(job: Job, path: &Utf8Path, error: PipelineError) -> anyhow::Error {
    let step = match (&error, job) {
        (_, Job::Html) => "render",
        (PipelineError::Lower(_), _) => "lower",
        (PipelineError::Resolve(_) | PipelineError::View(_), _) => "resolve",
    };
    anyhow::Error::from(error).context(format!("{step} {path}"))
}

/// A loss as `lim convert` lists it.
fn describe_loss(path: &Utf8Path, places: &mut Places<'_>, to: &str, loss: &Loss) -> String {
    let at = match loss.range {
        Some(range) => {
            let place = places.of(usize::try_from(range.start).unwrap_or(usize::MAX));
            format!("{path}:{}:{}", place.line, place.column)
        }
        None => path.to_string(),
    };
    match loss.what {
        LossWhat::Note(_) => format!("{at}: {}", label(loss)),
        _ => format!("{at}: {} is not carried by {to}", label(loss)),
    }
}

/// Output and lines held back, while they are.
#[derive(Debug, Default)]
struct Held {
    text: Vec<u8>,
    diagnostics: Vec<String>,
    resolving: Vec<String>,
    losses: Vec<String>,
    /// The bytes of the lines.
    lines: usize,
}

impl Held {
    fn bytes(&self) -> usize {
        self.text.len() + self.lines
    }
}

/// The kinds of problem that refuse an output.
#[derive(Debug, Default, Clone, Copy)]
struct Problems {
    /// The input was not read exactly as written.
    misread: bool,
    /// Something is lost.
    lossy: bool,
}

/// Where a streamed command's output and lines go: held back, or written.
struct Sink<'a> {
    job: Job,
    path: &'a Utf8Path,
    to: &'static str,
    hold: usize,
    out: &'a mut dyn Write,
    notes: &'a mut dyn FnMut(&str),
    /// Whether output and lines are written as they come.
    live: bool,
    held: Held,
    /// Whether the input was not read exactly as written, and whether
    /// anything is lost.
    found: Problems,
    /// Each kind of loss, counted.
    counts: BTreeMap<String, usize>,
    /// Whether any text has been taken, so the start of the text is known.
    begun: bool,
    /// Whether the reason for a refused canonical form has been said, for
    /// each kind of problem.
    said: Problems,
    diagnostics: usize,
}

impl<'a> Sink<'a> {
    fn new(
        job: Job,
        path: &'a Utf8Path,
        to: &'static str,
        hold: usize,
        out: &'a mut dyn Write,
        notes: &'a mut dyn FnMut(&str),
    ) -> Self {
        Self {
            job,
            path,
            to,
            hold,
            out,
            notes,
            live: false,
            held: Held::default(),
            found: Problems::default(),
            counts: BTreeMap::new(),
            begun: false,
            said: Problems::default(),
            diagnostics: 0,
        }
    }

    fn count(&mut self, label: String) {
        *self.counts.entry(label).or_default() += 1;
    }

    /// Whether the output is refused, whatever comes later.
    fn refused(&self) -> bool {
        match self.job {
            Job::Html => false,
            Job::Canonical => self.found.misread || self.found.lossy,
            Job::Convert { accept_loss } => {
                !accept_loss && (self.found.misread || self.found.lossy)
            }
        }
    }

    fn note(&mut self, line: &str) {
        (self.notes)(line);
    }

    fn notes(&mut self, lines: &[String]) {
        for line in lines {
            (self.notes)(line);
        }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), StreamFailed> {
        self.out.write_all(bytes).map_err(StreamFailed::Output)
    }

    /// One piece's diagnostics, the number of problems found in it,
    /// problems in resolving it, losses and text.
    fn piece(
        &mut self,
        diagnostics: Vec<String>,
        found: usize,
        resolving: Vec<String>,
        losses: Vec<String>,
        text: String,
    ) -> Result<(), StreamFailed> {
        self.diagnostics += diagnostics.len() + resolving.len();
        self.found.misread |= found > 0 || !resolving.is_empty();
        self.found.lossy |= !losses.is_empty();
        // The text read back must start as written (see `marked`).
        let text = if self.job != Job::Html && !self.begun && !text.is_empty() {
            self.begun = true;
            liminal_dialect::marked(text)
        } else {
            text
        };
        let refused = self.refused();
        if self.live {
            self.say(&diagnostics, &resolving, &losses);
            if !refused {
                self.write(text.as_bytes())?;
            }
            return Ok(());
        }
        let held = &mut self.held;
        held.lines += [&diagnostics, &resolving, &losses]
            .iter()
            .flat_map(|lines| lines.iter())
            .map(|line| line.len() + 1)
            .sum::<usize>();
        held.diagnostics.extend(diagnostics);
        held.resolving.extend(resolving);
        held.losses.extend(losses);
        if refused {
            held.text = Vec::new();
        } else {
            held.text.extend_from_slice(text.as_bytes());
        }
        let bytes = held.bytes();
        LARGEST.with(|largest| largest.set(largest.get().max(bytes)));
        if bytes > self.hold {
            self.live = true;
            let held = std::mem::take(&mut self.held);
            self.say(&held.diagnostics, &held.resolving, &held.losses);
            if !self.refused() {
                self.write(&held.text)?;
            }
        }
        Ok(())
    }

    /// Lines as they are found, once output is written as it comes.
    fn say(&mut self, diagnostics: &[String], resolving: &[String], losses: &[String]) {
        if self.job != Job::Canonical {
            self.notes(diagnostics);
            self.notes(resolving);
            self.notes(losses);
            return;
        }
        if !(diagnostics.is_empty() && resolving.is_empty()) {
            if !self.said.misread {
                self.said.misread = true;
                let line = self.misread_line();
                self.note(&line);
            }
            self.notes(diagnostics);
            self.notes(resolving);
        }
        if !losses.is_empty() {
            if !self.said.lossy {
                self.said.lossy = true;
                let line = self.lossy_line();
                self.note(&line);
            }
            self.notes(losses);
        }
    }

    /// The first line of a canonical form refused because the file was
    /// not read exactly as written, as `compile` says it.
    fn misread_line(&self) -> String {
        format!(
            "{}: no canonical form: it was not read exactly as written, \
             so its canonical form would not be faithful:",
            self.path
        )
    }

    /// The first line of a canonical form refused because something would
    /// be lost, as `compile` says it.
    fn lossy_line(&self) -> String {
        format!(
            "{}: no canonical form: {} cannot carry everything in it:",
            self.path, self.to
        )
    }

    /// Write what is held, and the lines that end the command.
    fn end(mut self) -> Result<StreamDone, StreamFailed> {
        let refused = self.refused();
        let summary: Vec<String> = self
            .counts
            .iter()
            .map(|(label, count)| format!("{}: {count} lost: {label}", self.path))
            .collect();
        let held = std::mem::take(&mut self.held);
        match self.job {
            Job::Html if !self.live => {
                self.notes(&held.diagnostics);
                self.write(&held.text)?;
            }
            Job::Canonical if !self.live => {
                if self.found.misread {
                    let line = self.misread_line();
                    self.note(&line);
                    self.notes(&held.diagnostics);
                    self.notes(&held.resolving);
                } else if self.found.lossy {
                    let line = self.lossy_line();
                    self.note(&line);
                    self.notes(&held.losses);
                } else {
                    self.notes(&held.diagnostics);
                    self.write(&held.text)?;
                }
            }
            Job::Convert { .. } => {
                self.notes(&held.diagnostics);
                self.notes(&held.resolving);
                self.notes(&held.losses);
                self.notes(&summary);
                if refused {
                    let mut why = Vec::new();
                    if self.found.misread {
                        why.push("it was not read exactly as written".to_owned());
                    }
                    if self.found.lossy {
                        why.push(format!("{} cannot carry everything in it", self.to));
                    }
                    let line = format!(
                        "{}: not converted: {}; pass --accept-loss to convert anyway",
                        self.path,
                        why.join(", and ")
                    );
                    self.note(&line);
                } else {
                    self.write(&held.text)?;
                }
            }
            Job::Html | Job::Canonical => {}
        }
        self.out.flush().map_err(StreamFailed::Output)?;
        Ok(StreamDone {
            refused,
            diagnostics: self.diagnostics,
        })
    }
}
