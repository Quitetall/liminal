//! `lim` — the Liminal CLI (v4 §7.9–7.10, §20; R4 §3, §9).
//!
//! Output discipline (conformance-asserted):
//! - A sound workspace produces exit 0 and ZERO bytes of output — no summary
//!   line, no badge (Law 3E; v4 §7.9).
//! - Everyday vocabulary (draft, pending sync, review needed) everywhere
//!   except `lim jurisdiction explain`, the only surface where Jurisdiction /
//!   Holder / Overlay / Promotion may appear (R4 §3).

mod cmd;

use std::process::ExitCode;

use camino::Utf8PathBuf;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "lim",
    version,
    about = "Liminal workspace tool (Phase -1 toy surface)"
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
    /// Interpretive Jurisdiction checker. Sound workspace: exit 0, no output.
    Check,
    /// Reconciliation debt: count, age, affected subjects, blockers.
    Overlays {
        /// Include archived (searchable) overlays.
        #[arg(long)]
        all: bool,
    },
    /// Repair records and nonterminal ILRP intents.
    Repairs,
    /// Format governed Markdown source files atomically through the Phase 1
    /// formatter.
    Fmt,
    /// Emit one canonical Phase 1 stable debug-JSON document.
    Expand,
    /// Compile one file through its dialect: to HTML, or show its tree,
    /// Human IR or graph, or rewrite it in its own dialect through the
    /// graph.
    Compile {
        /// The source file. Its extension picks the dialect.
        file: Utf8PathBuf,
        /// What to write to standard output.
        #[arg(long, value_enum, default_value = "html")]
        to: Target,
        /// Read the file as this dialect instead (see `lim dialects`).
        #[arg(long)]
        dialect: Option<String>,
        /// Record the results in this receipts file (from an effect runner)
        /// in the Human IR and the graph.
        #[arg(long)]
        receipts: Option<Utf8PathBuf>,
    },
    /// Rewrite one file in another dialect, through the graph. Anything the
    /// other dialect cannot carry is listed, and the conversion is refused
    /// (exit 2) unless that loss is accepted.
    Convert {
        /// The source file. Its extension picks its dialect.
        file: Utf8PathBuf,
        /// The dialect to write (see `lim dialects`).
        #[arg(long)]
        to: String,
        /// Read the file as this dialect instead.
        #[arg(long)]
        dialect: Option<String>,
        /// Write the output even if something is lost.
        #[arg(long)]
        accept_loss: bool,
        /// Write the output to this file instead of standard output.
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
        /// Record the results in this receipts file (from an effect runner).
        #[arg(long)]
        receipts: Option<Utf8PathBuf>,
    },
    /// List the dialects `lim compile` can read.
    Dialects,
    /// Work a document calls for that Liminal does not do itself, such as
    /// evaluating chess positions.
    Effects {
        #[command(subcommand)]
        cmd: EffectsCmd,
    },
    /// Repair operations.
    Repair {
        #[command(subcommand)]
        cmd: RepairCmd,
    },
    /// Advanced Jurisdiction inspection (the internal-vocabulary ceiling).
    Jurisdiction {
        #[command(subcommand)]
        cmd: JurisdictionCmd,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Target {
    /// HTML, as the CommonMark specification renders it.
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

fn main() -> ExitCode {
    let args = Lim::parse();
    match std::thread::Builder::new()
        .name("lim".to_owned())
        .stack_size(STACK)
        .spawn(move || run(args))
    {
        Ok(handle) => handle.join().unwrap_or(ExitCode::from(101)),
        Err(error) => {
            eprintln!("cannot start: {error}");
            ExitCode::from(1)
        }
    }
}

#[allow(clippy::too_many_lines)]
fn run(args: Lim) -> ExitCode {
    match args.cmd {
        Cmd::Check => {
            if liminal_cli::has_markdown_files(&args.workspace) {
                match liminal_cli::check_workspace(&args.workspace) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("{error}");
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
        Cmd::Fmt => match liminal_cli::format_workspace(&args.workspace) {
            Ok(_) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::from(1)
            }
        },
        Cmd::Expand => match liminal_cli::expand_workspace(&args.workspace) {
            Ok(bytes) => {
                use std::io::Write as _;
                if std::io::stdout().write_all(&bytes).is_ok() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::from(1)
            }
        },
        Cmd::Compile {
            file,
            to,
            dialect,
            receipts,
        } => {
            let target = match to {
                Target::Html => liminal_cli::CompileTarget::Html,
                Target::Tree => liminal_cli::CompileTarget::Tree,
                Target::Hir => liminal_cli::CompileTarget::Hir,
                Target::Graph => liminal_cli::CompileTarget::Graph,
                Target::Canonical => liminal_cli::CompileTarget::Canonical,
            };
            match liminal_cli::compile_in(
                &args.workspace,
                &file,
                target,
                dialect.as_deref(),
                receipts.as_deref(),
            ) {
                Ok(compiled) => {
                    use std::io::Write as _;
                    for diagnostic in &compiled.diagnostics {
                        eprintln!("{diagnostic}");
                    }
                    if std::io::stdout().write_all(&compiled.output).is_ok() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(error) => {
                    eprintln!("{error:#}");
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Convert {
            file,
            to,
            dialect,
            accept_loss,
            output,
        } => convert(
            &args.workspace,
            &file,
            &to,
            dialect.as_deref(),
            accept_loss,
            output.as_deref(),
        ),
        Cmd::Build { dir, out, receipts } => {
            let options = liminal_cli::BuildOptions {
                root: dir,
                out,
                receipts,
            };
            match liminal_cli::build_site(&options) {
                Ok(built) => {
                    for diagnostic in &built.diagnostics {
                        eprintln!("{diagnostic}");
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error:#}");
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Effects { cmd } => match effects(cmd) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error:#}");
                ExitCode::from(1)
            }
        },
        Cmd::Dialects => {
            for dialect in liminal_cli::dialects().all() {
                println!(
                    "{:<20} .{:<14} {}",
                    dialect.id(),
                    dialect.extensions().join(" ."),
                    dialect.summary()
                );
            }
            ExitCode::SUCCESS
        }
        Cmd::Repair {
            cmd: RepairCmd::Undo { repair_id },
        } => cmd::repair_undo::run(&args.workspace, &repair_id),
        Cmd::Overlays { all } => cmd::overlays::run(&args.workspace, all),
    }
}

/// `lim convert`: diagnostics, losses and the count of each kind of loss
/// to standard error, the text to standard output or to `output` (written
/// to a temporary file beside it, then renamed). Exit 2 when the conversion
/// is refused for loss; nothing is written then.
fn convert(
    workspace: &camino::Utf8Path,
    file: &camino::Utf8Path,
    to: &str,
    dialect: Option<&str>,
    accept_loss: bool,
    output: Option<&camino::Utf8Path>,
) -> ExitCode {
    use std::io::Write as _;
    let registry = liminal_cli::dialects();
    let converted =
        match liminal_cli::convert_in(&registry, workspace, file, to, dialect, accept_loss) {
            Ok(converted) => converted,
            Err(error) => {
                eprintln!("{error:#}");
                return ExitCode::from(1);
            }
        };
    for line in converted
        .diagnostics
        .iter()
        .chain(&converted.losses)
        .chain(&converted.summary)
    {
        eprintln!("{line}");
    }
    if converted.refused {
        eprintln!(
            "{file}: not converted: {} cannot carry everything in it; \
             pass --accept-loss to convert anyway",
            converted.to
        );
        return ExitCode::from(2);
    }
    let written = match output {
        None => std::io::stdout().write_all(&converted.output),
        Some(path) => {
            let temporary = Utf8PathBuf::from(format!("{path}.lim-tmp"));
            let written = std::fs::write(&temporary, &converted.output)
                .and_then(|()| std::fs::rename(&temporary, path));
            if written.is_err() {
                let _ = std::fs::remove_file(&temporary);
            }
            written.map_err(|error| std::io::Error::new(error.kind(), format!("{path}: {error}")))
        }
    };
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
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
        EffectsCmd::Run { requests, engine } => {
            let text =
                std::fs::read_to_string(&requests).with_context(|| format!("read {requests}"))?;
            let requests: liminal_effect::Requests =
                serde_json::from_str(&text).with_context(|| format!("parse {requests}"))?;
            serde_json::to_string_pretty(&liminal_cli::run_directly(&requests.requests, &engine)?)?
        }
    };
    Ok(json)
}
