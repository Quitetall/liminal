//! `lim` — the Liminal CLI (v4 §7.9–7.10, §20; R4 §3, §9).
//!
//! Output discipline (conformance-asserted):
//! - A sound workspace produces exit 0 and ZERO bytes of output — no summary
//!   line, no badge (Law 3E; v4 §7.9).
//! - Everyday vocabulary (draft, pending sync, review needed) everywhere
//!   except `lim jurisdiction explain`, the only surface where Jurisdiction /
//!   Holder / Overlay / Promotion may appear (R4 §3).

mod cmd;
mod print;
mod streaming;

use std::process::ExitCode;

use camino::{Utf8Path, Utf8PathBuf};
use clap::{Parser, Subcommand};

use print::note;

#[derive(Parser)]
#[command(
    name = "lim",
    version,
    about = "A compiler for documents: reads Markdown, Org, chess (PGN, FEN), \
             JSON, CSV and plain text into a graph, and writes HTML, a site, \
             or text in another format"
)]
struct Lim {
    /// Workspace root.
    #[arg(long, global = true, default_value = ".")]
    workspace: Utf8PathBuf,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Compile one file through its dialect: to HTML, or show its tree,
    /// Human IR or graph, or rewrite it in its own dialect through the
    /// graph.
    Compile {
        /// The source file. Its extension picks the dialect. `-` reads
        /// standard input, whose dialect --dialect names.
        file: Utf8PathBuf,
        /// What to write to standard output.
        #[arg(long, value_enum, default_value = "html")]
        to: Target,
        /// Read the file as this dialect instead (a name or file extension
        /// from `lim dialects`).
        #[arg(long)]
        dialect: Option<String>,
        /// Record the results in this receipts file (from an effect runner)
        /// in the Human IR and the graph.
        #[arg(long)]
        receipts: Option<Utf8PathBuf>,
        /// Exit 4 if any problem was reported, after writing the output.
        #[arg(long)]
        strict: bool,
        /// With `--to canonical`: write text that reads naturally rather
        /// than text that reads back exactly (Org only).
        #[arg(long)]
        readable: bool,
    },
    /// Rewrite one file in another dialect, through the graph. Anything the
    /// other dialect cannot carry is listed, and the conversion is refused
    /// (exit 3) unless that loss is accepted.
    Convert {
        /// The source file. Its extension picks its dialect. `-` reads
        /// standard input, whose dialect --dialect names.
        file: Utf8PathBuf,
        /// The dialect to write: a name or file extension from
        /// `lim dialects`, such as `commonmark`, `md` or `pgn`.
        #[arg(long)]
        to: String,
        /// Read the file as this dialect instead.
        #[arg(long)]
        dialect: Option<String>,
        /// Write the output even if something is lost.
        #[arg(long)]
        accept_loss: bool,
        /// Exit 4 if reading the file reported any problem, after writing
        /// the output. Accepted loss is not a problem.
        #[arg(long)]
        strict: bool,
        /// Write text that reads naturally rather than text that reads back
        /// exactly (Org only). What is written so is listed, but does not
        /// refuse the conversion.
        #[arg(long)]
        readable: bool,
        /// Write the output to this file instead of standard output. It may
        /// not be the source file. An existing file keeps its permissions,
        /// and a symbolic link is written through. `-` is standard output;
        /// `./-` names a file called `-`.
        #[arg(short = 'o', long = "output")]
        output: Option<Utf8PathBuf>,
    },
    /// Build every file of a directory into one graph and write it as a
    /// site of linked HTML pages.
    Build {
        /// The directory to read.
        dir: Utf8PathBuf,
        /// The directory to write the site to.
        #[arg(long)]
        out: Utf8PathBuf,
        /// Also write the merged graph to `SITE/graph.json`, as compact
        /// JSON. No page refers to it, and its format will change.
        #[arg(long)]
        graph: bool,
        /// Record the results in this receipts file (from an effect runner).
        #[arg(long)]
        receipts: Option<Utf8PathBuf>,
        /// Read `.md` and `.markdown` files as this Markdown.
        #[arg(long, value_enum, default_value = "gfm")]
        markdown: Markdown,
        /// Exit 4 if any problem was reported, after writing the site.
        #[arg(long)]
        strict: bool,
        /// Leave out the files and directories this pattern matches. A
        /// pattern without `/` matches a name at any depth (`*.json`); one
        /// with `/` matches the path from DIR (`**/generated/*.json`).
        /// May be given more than once.
        #[arg(long, value_name = "GLOB")]
        exclude: Vec<String>,
        /// Link this stylesheet from every page, after the default one: a
        /// path from DIR to a `.css` file in it, or a URL. May be given
        /// more than once.
        #[arg(long = "style", value_name = "CSS")]
        styles: Vec<String>,
        /// Leave the default stylesheet out of the pages.
        #[arg(long)]
        no_default_style: bool,
        /// After building, keep watching DIR and build again whenever a
        /// file under it is added, removed or changed, until interrupted.
        #[arg(long, conflicts_with = "strict")]
        watch: bool,
    },
    /// Build a directory as `lim build --watch` does, and serve the site
    /// over HTTP on this machine while it is rebuilt. Served pages reload
    /// themselves after each build.
    Serve {
        /// The directory to read.
        dir: Utf8PathBuf,
        /// The directory to write the site to. Without it, a new directory
        /// in the system's temporary directory.
        #[arg(long)]
        out: Option<Utf8PathBuf>,
        /// The port to listen on. If it is taken, the next free one of the
        /// 19 after it is used.
        #[arg(long, default_value_t = 8000)]
        port: u16,
        /// The address to listen on.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Record the results in this receipts file (from an effect runner).
        #[arg(long)]
        receipts: Option<Utf8PathBuf>,
        /// Read `.md` and `.markdown` files as this Markdown.
        #[arg(long, value_enum, default_value = "gfm")]
        markdown: Markdown,
        /// Leave out the files and directories this pattern matches, as in
        /// `lim build`.
        #[arg(long, value_name = "GLOB")]
        exclude: Vec<String>,
        /// Link this stylesheet from every page, as in `lim build`.
        #[arg(long = "style", value_name = "CSS")]
        styles: Vec<String>,
        /// Leave the default stylesheet out of the pages.
        #[arg(long)]
        no_default_style: bool,
    },
    /// Build the program a document asks for from its code blocks: C, Rust,
    /// Lean 4 and Tessel, linked into one executable. A Markdown document
    /// names its program in its front matter (`program: NAME`); a Tessel
    /// file that defines `main` is a program named after the file.
    Make {
        /// The document.
        file: Utf8PathBuf,
        /// Where to write the program.
        #[arg(long, default_value = ".")]
        out: Utf8PathBuf,
        /// Read the file as this dialect instead.
        #[arg(long)]
        dialect: Option<String>,
    },
    /// List the dialects `lim compile` can read.
    Dialects,
    /// Work a document calls for that Liminal does not do itself, such as
    /// evaluating chess positions.
    Effects {
        #[command(subcommand)]
        cmd: EffectsCmd,
    },
    /// Interpretive Jurisdiction checker. Sound workspace: exit 0, no output.
    #[command(hide = true)]
    Check,
    /// Reconciliation debt: count, age, affected subjects, blockers.
    #[command(hide = true)]
    Overlays {
        /// Include archived (searchable) overlays.
        #[arg(long)]
        all: bool,
    },
    /// Repair records and nonterminal ILRP intents.
    #[command(hide = true)]
    Repairs,
    /// Rewrite every .md file under the workspace into the
    /// `#!liminal-explicit-v1` node syntax, which is no longer Markdown.
    /// Does nothing without --write.
    #[command(hide = true)]
    Fmt {
        /// Rewrite the files.
        #[arg(long)]
        write: bool,
    },
    /// Emit one canonical Phase 1 stable debug-JSON document.
    #[command(hide = true)]
    Expand,
    /// Repair operations.
    #[command(hide = true)]
    Repair {
        #[command(subcommand)]
        cmd: RepairCmd,
    },
    /// Advanced Jurisdiction inspection (the internal-vocabulary ceiling).
    #[command(hide = true)]
    Jurisdiction {
        #[command(subcommand)]
        cmd: JurisdictionCmd,
    },
}

/// The Markdown dialects `lim build --markdown` chooses between.
#[derive(Clone, Copy, clap::ValueEnum)]
enum Markdown {
    /// GitHub Flavored Markdown (`gfm@0.29`): tables, task lists,
    /// strikethrough, autolinks, footnotes and front matter.
    Gfm,
    /// Strict CommonMark 0.31.2 (`commonmark@0.31.2`).
    Commonmark,
    /// The Markdown superset (`gfmx@1`): GFM with attributes, fenced divs,
    /// bracketed spans, definition lists, math and alerts.
    Gfmx,
}

impl From<Markdown> for liminal_cli::Markdown {
    fn from(markdown: Markdown) -> Self {
        match markdown {
            Markdown::Commonmark => Self::CommonMark,
            Markdown::Gfm => Self::Gfm,
            Markdown::Gfmx => Self::Gfmx,
        }
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Target {
    /// HTML rendered from the graph: a fragment, without a page around it
    /// (`lim build` writes whole pages). Chess gets board diagrams, CSV a
    /// table.
    Html,
    /// The syntax tree, with source byte ranges.
    Tree,
    /// The Human IR as JSON.
    Hir,
    /// The resolved graph as debug JSON.
    Graph,
    /// The file converted to its own dialect through the graph. Refused if
    /// anything would be lost.
    Canonical,
}

#[derive(Subcommand)]
enum EffectsCmd {
    /// Write the requests file: the work the document calls for.
    Requests {
        /// The source file.
        file: Utf8PathBuf,
        /// Read the file as this dialect instead.
        #[arg(long)]
        dialect: Option<String>,
    },
    /// Write the same work as a BLUT plan, for BLUT to run.
    Plan {
        /// The source file.
        file: Utf8PathBuf,
        /// Read the file as this dialect instead.
        #[arg(long)]
        dialect: Option<String>,
    },
    /// Do the work in a requests file directly and write the receipts file.
    /// One request at a time, no cache: for trying things without a runner.
    Run {
        /// The requests file.
        requests: Utf8PathBuf,
        /// The UCI chess engine program for `chess.eval` requests.
        #[arg(long, default_value = "stockfish")]
        engine: String,
        /// Build the programs of `program.build` requests into this
        /// directory. Building runs compilers on the code in the requests
        /// file (and Lean can run code as it compiles), so it is done only
        /// when asked for; without it those requests fail.
        #[arg(long, value_name = "DIR")]
        build_programs: Option<Utf8PathBuf>,
    },
}

#[derive(Subcommand)]
enum RepairCmd {
    /// One-command revert of an accepted repair. If later edits made direct
    /// reversal unsafe, this becomes a new reviewable RepairPlan — never a
    /// stale-byte overwrite (R4 §6).
    Undo {
        /// The repair id (`repair:<uuid>`).
        repair_id: String,
    },
}

#[derive(Subcommand)]
enum JurisdictionCmd {
    /// Explain which Holder governs a subject, under which Contract, at the
    /// current Basis (R4 §3: the ONLY place internal vocabulary surfaces).
    Explain {
        /// Subject address: `node:<uuid>`, `relation:<uuid>`, or a path.
        subject: String,
    },
}

/// Commands run on a thread with this much stack, the same on every
/// platform.
const STACK: usize = 8 << 20;

/// Exit status of a conversion refused because something would be lost.
/// Exit 2 is clap's, for a bad command line.
const REFUSED: u8 = 3;

/// Exit status of a command that did its work and reported problems,
/// under `--strict`.
const PROBLEMS: u8 = 4;

/// `status`, or [`PROBLEMS`] if it is success and `strict` makes the
/// `problems` reported fail it.
fn strictly(status: ExitCode, strict: bool, problems: &[String]) -> ExitCode {
    if strict && !problems.is_empty() && status == ExitCode::SUCCESS {
        ExitCode::from(PROBLEMS)
    } else {
        status
    }
}

/// Builds once, then again after each change under the root, printing
/// each build's problems, or its error, as `lim build` does, and a line
/// that says it was built. With `site`, raises the site's build counter
/// after each build. Runs until the process is interrupted: it never
/// returns.
fn watch_and_build(
    options: &liminal_cli::BuildOptions,
    site: Option<&liminal_cli::serve::Site>,
) -> ExitCode {
    let mut watcher = liminal_cli::watch::Watcher::new(options);
    loop {
        match liminal_cli::build_site(options) {
            Ok(built) => {
                for diagnostic in &built.diagnostics {
                    note(diagnostic);
                }
                if let Some(summary) = built.summary() {
                    note(summary);
                }
                note(format_args!(
                    "built {} ({} pages, {} files copied); watching {} for changes",
                    options.out,
                    built.pages.len(),
                    built.assets.len(),
                    options.root
                ));
            }
            Err(error) => {
                note(format_args!("{error:#}"));
                note(format_args!("watching {} for changes", options.root));
            }
        }
        if let Some(site) = site {
            site.version
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        watcher.wait(None);
    }
}

/// `lim serve`: listens, then builds and serves until interrupted. The
/// site goes to `out`, or a new temporary directory; `options.out` is
/// replaced by it.
fn serve(
    mut options: liminal_cli::BuildOptions,
    out: Option<Utf8PathBuf>,
    host: &str,
    port: u16,
) -> ExitCode {
    // Removed if this returns early; an interrupt leaves it in the
    // temporary directory, for the system to clear.
    let mut temp = None;
    let out = if let Some(out) = out {
        out
    } else {
        let made = match liminal_cli::serve::TempSite::new() {
            Ok(made) => made,
            Err(error) => {
                note(format_args!("cannot create a temporary directory: {error}"));
                return ExitCode::from(1);
            }
        };
        let Ok(path) = Utf8PathBuf::from_path_buf(made.path().to_owned()) else {
            note("the temporary directory's name is not UTF-8; give --out");
            return ExitCode::from(1);
        };
        temp = Some(made);
        path
    };
    let listener = match liminal_cli::serve::bind(host, port, true) {
        Ok(listener) => listener,
        Err(error) => {
            note(format_args!("cannot listen on {host}:{port}: {error}"));
            return ExitCode::from(1);
        }
    };
    let address = match listener.local_addr() {
        Ok(address) => address,
        Err(error) => {
            note(format_args!("cannot listen on {host}:{port}: {error}"));
            return ExitCode::from(1);
        }
    };
    let site = liminal_cli::serve::Site {
        root: out.clone().into_std_path_buf(),
        version: std::sync::Arc::default(),
        live_reload: true,
    };
    let served = site.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("lim-listen".to_owned())
        .spawn(move || {
            if let Err(error) = liminal_cli::serve::serve(&listener, &served) {
                note(format_args!("stopped serving: {error}"));
            }
        })
    {
        note(format_args!("cannot start the server: {error}"));
        return ExitCode::from(1);
    }
    note(format_args!(
        "serving {out} at http://{address}/ (Ctrl-C to stop)"
    ));
    options.out = out;
    let _temp = temp;
    watch_and_build(&options, Some(&site))
}

fn main() -> ExitCode {
    let args = Lim::parse();
    match std::thread::Builder::new()
        .name("lim".to_owned())
        .stack_size(STACK)
        .spawn(move || run(args))
    {
        Ok(handle) => handle.join().unwrap_or(ExitCode::from(101)),
        Err(error) => {
            note(format_args!("cannot start: {error}"));
            ExitCode::from(1)
        }
    }
}

/// Exit 2, saying why, if `file` is standard input and no dialect is
/// named: it has no extension to choose one by.
fn needs_dialect(file: &Utf8Path, dialect: Option<&str>) -> Option<ExitCode> {
    (file.as_str() == "-" && dialect.is_none()).then(|| {
        note("reading standard input (`-`) needs --dialect: name the dialect (see `lim dialects`)");
        ExitCode::from(2)
    })
}

#[allow(clippy::too_many_lines)]
fn run(args: Lim) -> ExitCode {
    match args.cmd {
        Cmd::Check => {
            if liminal_cli::has_markdown_files(&args.workspace) {
                match liminal_cli::check_workspace(&args.workspace) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        note(error);
                        ExitCode::from(1)
                    }
                }
            } else {
                cmd::check::run(&args.workspace)
            }
        }
        Cmd::Jurisdiction {
            cmd: JurisdictionCmd::Explain { subject },
        } => cmd::jurisdiction::explain(&args.workspace, &subject),
        Cmd::Repairs => cmd::repairs::run(&args.workspace),
        Cmd::Fmt { write: false } => {
            note(format_args!(
                "lim fmt rewrites every .md file under {} into the #!liminal-explicit-v1 \
                 node syntax, which is no longer Markdown; nothing was changed. \
                 Pass --write to rewrite them.",
                args.workspace
            ));
            ExitCode::from(2)
        }
        Cmd::Fmt { write: true } => match liminal_cli::format_workspace(&args.workspace) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                note(error);
                ExitCode::from(1)
            }
        },
        Cmd::Expand => match liminal_cli::expand_workspace(&args.workspace) {
            Ok(bytes) => {
                use std::io::Write as _;
                print::result(|out| out.write_all(&bytes))
            }
            Err(error) => {
                note(error);
                ExitCode::from(1)
            }
        },
        Cmd::Compile {
            file,
            to,
            dialect,
            receipts,
            strict,
            readable,
        } => {
            let target = match to {
                Target::Canonical if readable => liminal_cli::CompileTarget::ReadableCanonical,
                _ if readable => {
                    note("lim compile: --readable needs --to canonical");
                    return ExitCode::from(2);
                }
                Target::Html => liminal_cli::CompileTarget::Html,
                Target::Tree => liminal_cli::CompileTarget::Tree,
                Target::Hir => liminal_cli::CompileTarget::Hir,
                Target::Graph => liminal_cli::CompileTarget::Graph,
                Target::Canonical => liminal_cli::CompileTarget::Canonical,
            };
            if let Some(code) = needs_dialect(&file, dialect.as_deref()) {
                return code;
            }
            if let Some(code) = streaming::compile(
                &args.workspace,
                &file,
                target,
                dialect.as_deref(),
                receipts.as_deref(),
                strict,
            ) {
                return code;
            }
            match liminal_cli::compile_streamed(
                &args.workspace,
                &file,
                target,
                dialect.as_deref(),
                receipts.as_deref(),
            ) {
                Ok(compiled) => {
                    for line in compiled.diagnostics.iter().chain(&compiled.changes) {
                        note(line);
                    }
                    let written = print::result(|out| compiled.output.write_to(out));
                    strictly(written, strict, &compiled.diagnostics)
                }
                Err(error) => {
                    note(format_args!("{error:#}"));
                    // A canonical form refused for loss exits as a refused
                    // conversion does.
                    if error
                        .downcast_ref::<liminal_cli::NoCanonicalForm>()
                        .is_some()
                    {
                        ExitCode::from(REFUSED)
                    } else {
                        ExitCode::from(1)
                    }
                }
            }
        }
        Cmd::Convert {
            file,
            to,
            dialect,
            accept_loss,
            strict,
            readable,
            output,
        } => convert(
            &args.workspace,
            &file,
            &to,
            dialect.as_deref(),
            liminal_cli::ConvertOptions {
                accept_loss,
                readable,
            },
            output.as_deref(),
            strict,
        ),
        Cmd::Build {
            dir,
            out,
            graph,
            receipts,
            markdown,
            strict,
            exclude,
            styles,
            no_default_style,
            watch,
        } => {
            let options = liminal_cli::BuildOptions {
                root: dir,
                out,
                graph,
                receipts,
                markdown: markdown.into(),
                exclude,
                styles,
                default_style: !no_default_style,
            };
            if watch {
                return watch_and_build(&options, None);
            }
            match liminal_cli::build_site(&options) {
                Ok(built) => {
                    for diagnostic in &built.diagnostics {
                        note(diagnostic);
                    }
                    if let Some(summary) = built.summary() {
                        note(summary);
                    }
                    strictly(ExitCode::SUCCESS, strict, &built.diagnostics)
                }
                Err(error) => {
                    note(format_args!("{error:#}"));
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Serve {
            dir,
            out,
            port,
            host,
            receipts,
            markdown,
            exclude,
            styles,
            no_default_style,
        } => serve(
            liminal_cli::BuildOptions {
                root: dir,
                out: Utf8PathBuf::new(),
                graph: false,
                receipts,
                markdown: markdown.into(),
                exclude,
                styles,
                default_style: !no_default_style,
            },
            out,
            &host,
            port,
        ),
        Cmd::Make { file, out, dialect } => make(&file, &out, dialect.as_deref()),
        Cmd::Effects { cmd } => match effects(cmd) {
            Ok(json) => {
                use std::io::Write as _;
                print::result(|out| writeln!(out, "{json}"))
            }
            Err(error) => {
                note(format_args!("{error:#}"));
                ExitCode::from(1)
            }
        },
        Cmd::Dialects => {
            use std::io::Write as _;
            print::result(|out| {
                for dialect in liminal_cli::dialects().all() {
                    let extensions = dialect.extensions();
                    let files = if extensions.is_empty() {
                        "-".to_owned()
                    } else {
                        format!(".{}", extensions.join(" ."))
                    };
                    writeln!(
                        out,
                        "{:<20} {:<15} {}",
                        dialect.id(),
                        files,
                        dialect.summary()
                    )?;
                }
                Ok(())
            })
        }
        Cmd::Repair {
            cmd: RepairCmd::Undo { repair_id },
        } => cmd::repair_undo::run(&args.workspace, &repair_id),
        Cmd::Overlays { all } => cmd::overlays::run(&args.workspace, all),
    }
}

/// `lim convert`: diagnostics, losses, changes (with `--readable`) and the
/// count of each kind of loss and change to standard error, the text to
/// standard output or to `output` (see [`Output`]). Exit 3 when the
/// conversion is refused for loss, in writing the text or already in
/// reading the file; nothing is written then. `output` is checked before
/// anything is read or written. With `strict`, exit 4 after writing the
/// text if reading the file reported any problem.
fn convert(
    workspace: &Utf8Path,
    file: &Utf8Path,
    to: &str,
    dialect: Option<&str>,
    options: liminal_cli::ConvertOptions,
    output: Option<&Utf8Path>,
    strict: bool,
) -> ExitCode {
    use std::io::Write as _;
    if let Some(code) = needs_dialect(file, dialect) {
        return code;
    }
    // `-o -` is standard output, as `-` for the file is standard input.
    let output = output.filter(|path| path.as_str() != "-");
    let target = match output.map(|path| Output::check(file, path)).transpose() {
        Ok(target) => target,
        Err(message) => {
            note(message);
            return ExitCode::from(1);
        }
    };
    // Only targets that have no readable form stream, so `--readable`
    // reads the file whole and is refused there.
    if !options.readable
        && let Some(code) = streaming::convert(
            workspace,
            file,
            to,
            dialect,
            options.accept_loss,
            target.as_ref(),
            strict,
        )
    {
        return code;
    }
    let registry = liminal_cli::dialects();
    let converted =
        match liminal_cli::convert_with(&registry, workspace, file, to, dialect, options) {
            Ok(converted) => converted,
            Err(error) => {
                note(format_args!("{error:#}"));
                return ExitCode::from(1);
            }
        };
    for line in converted
        .diagnostics
        .iter()
        .chain(&converted.losses)
        .chain(&converted.changes)
        .chain(&converted.summary)
    {
        note(line);
    }
    if converted.refused {
        let mut why = Vec::new();
        if !converted.misread.is_empty() {
            why.push("it was not read exactly as written".to_owned());
        }
        if !converted.losses.is_empty() {
            why.push(format!("{} cannot carry everything in it", converted.to));
        }
        note(format_args!(
            "{file}: not converted: {}; pass --accept-loss to convert anyway",
            why.join(", and ")
        ));
        return ExitCode::from(REFUSED);
    }
    let written = match target {
        None => print::result(|out| out.write_all(&converted.output)),
        Some(target) => match target.write(&converted.output) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                note(error);
                ExitCode::from(1)
            }
        },
    };
    strictly(written, strict, &converted.diagnostics)
}

/// Where `lim convert -o PATH` writes: the file `PATH` names, through any
/// symbolic links, so a link is kept and the file it names is replaced. The
/// text is written to a temporary file beside that file, given its
/// permissions, then renamed onto it.
struct Output {
    /// `-o` as given, for messages.
    given: Utf8PathBuf,
    /// The file it names, links followed.
    file: std::path::PathBuf,
    /// The permissions of the file, if it exists.
    permissions: Option<std::fs::Permissions>,
}

impl Output {
    /// The output `path` for the source `source`, refused with a message if
    /// it is the source file, however spelled or linked, if it exists and
    /// is not a regular file, or if it may not be written.
    fn check(source: &Utf8Path, path: &Utf8Path) -> Result<Self, String> {
        let file = follow_links(path.as_std_path()).map_err(|error| format!("{path}: {error}"))?;
        let permissions = match std::fs::metadata(&file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("{path}: {error}")),
            Ok(metadata) => {
                if same_file(source.as_std_path(), &file) {
                    return Err(format!(
                        "{source}: -o names the input file; write the output elsewhere"
                    ));
                }
                if !metadata.is_file() {
                    return Err(format!(
                        "{path}: not a regular file; -o replaces only a regular file"
                    ));
                }
                // Opening for writing, without truncating, changes nothing.
                if let Err(error) = std::fs::OpenOptions::new().write(true).open(&file) {
                    return Err(if error.kind() == std::io::ErrorKind::PermissionDenied {
                        format!("{path}: not writable; lim will not replace it")
                    } else {
                        format!("{path}: {error}")
                    });
                }
                Some(metadata.permissions())
            }
        };
        Ok(Self {
            given: path.to_owned(),
            file,
            permissions,
        })
    }

    /// The temporary file the text is written to before it is renamed.
    fn temporary(&self) -> std::path::PathBuf {
        let mut name = self.file.file_name().unwrap_or_default().to_os_string();
        name.push(".lim-tmp");
        self.file.with_file_name(name)
    }

    fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let temporary = self.temporary();
        let written = std::fs::write(&temporary, bytes)
            .and_then(|()| match &self.permissions {
                Some(permissions) => std::fs::set_permissions(&temporary, permissions.clone()),
                None => Ok(()),
            })
            .and_then(|()| std::fs::rename(&temporary, &self.file));
        if written.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        written.map_err(|error| format!("{}: {error}", self.given))
    }
}

/// `path` with symbolic links followed until it names something that is not
/// a link, or does not exist. A relative link is relative to its directory.
fn follow_links(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let mut path = path.to_path_buf();
    // As many links as Linux follows.
    for _ in 0..40 {
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let target = std::fs::read_link(&path)?;
                path = match path.parent() {
                    Some(parent) if target.is_relative() => parent.join(target),
                    _ => target,
                };
            }
            _ => return Ok(path),
        }
    }
    Err(std::io::Error::other("too many levels of symbolic links"))
}

/// Whether `a` and `b` are the same file: the same device and inode, so a
/// hard link or a symbolic link to the file counts.
#[cfg(unix)]
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// Whether `a` and `b` are the same file, by their canonical paths.
#[cfg(not(unix))]
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// `lim make`: build the programs `file` asks for into `out`, and say
/// where each one is.
fn make(file: &Utf8Path, out: &Utf8Path, dialect: Option<&str>) -> ExitCode {
    use std::io::Write as _;
    let requests = match liminal_cli::requests_for(file, dialect) {
        Ok(requests) => requests,
        Err(error) => {
            note(format_args!("{error:#}"));
            return ExitCode::from(1);
        }
    };
    let programs: Vec<_> = requests
        .requests
        .into_iter()
        .filter(|r| r.kind == liminal_cli::PROGRAM_BUILD)
        .collect();
    if programs.is_empty() {
        note(format_args!(
            "{file} asks for no program: give a Markdown document `program: NAME` in its \
             front matter and C, Rust, Lean or Tessel code blocks, or give a Tessel file a \
             `main`"
        ));
        return ExitCode::from(1);
    }
    let receipts = match liminal_cli::run_directly(&programs, "", Some(out)) {
        Ok(receipts) => receipts,
        Err(error) => {
            note(format_args!("{error:#}"));
            return ExitCode::from(1);
        }
    };
    let mut failed = false;
    let mut lines = Vec::new();
    for receipt in &receipts.receipts {
        let field = |key: &str| {
            receipt
                .output
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
        };
        if receipt.status == liminal_effect::Status::Ok {
            let languages: Vec<&str> = receipt
                .output
                .get("languages")
                .and_then(serde_json::Value::as_array)
                .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
                .unwrap_or_default();
            let bytes = receipt
                .output
                .get("bytes")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            lines.push(format!(
                "built {} ({bytes} bytes; {})",
                field("binary"),
                languages.join(", ")
            ));
        } else {
            failed = true;
            note(format_args!(
                "{file}: {} ({})",
                field("reason"),
                field("step")
            ));
            let log = field("log");
            if !log.is_empty() {
                note(format_args!("{}", log.trim_end()));
            }
        }
    }
    let printed = print::result(|stdout| {
        for line in &lines {
            writeln!(stdout, "{line}")?;
        }
        Ok(())
    });
    if failed { ExitCode::from(1) } else { printed }
}

fn effects(cmd: EffectsCmd) -> anyhow::Result<String> {
    use anyhow::Context as _;
    let json = match cmd {
        EffectsCmd::Requests { file, dialect } => {
            serde_json::to_string_pretty(&liminal_cli::requests_for(&file, dialect.as_deref())?)?
        }
        EffectsCmd::Plan { file, dialect } => {
            let requests = liminal_cli::requests_for(&file, dialect.as_deref())?;
            let name = file.file_stem().unwrap_or("liminal");
            let plan = liminal_effect::blut_plan(&format!("liminal-{name}"), &requests.requests)
                .map_err(|error| anyhow::anyhow!(error))?;
            serde_json::to_string_pretty(&plan)?
        }
        EffectsCmd::Run {
            requests,
            engine,
            build_programs,
        } => {
            let text =
                std::fs::read_to_string(&requests).with_context(|| format!("read {requests}"))?;
            let requests: liminal_effect::Requests =
                serde_json::from_str(&text).with_context(|| format!("parse {requests}"))?;
            serde_json::to_string_pretty(&liminal_cli::run_directly(
                &requests.requests,
                &engine,
                build_programs.as_deref(),
            )?)?
        }
    };
    Ok(json)
}
