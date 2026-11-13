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
    /// Human IR or graph, or rewrite it in canonical form.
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
    /// The file rewritten in its dialect's canonical form.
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

fn main() -> ExitCode {
    let args = Lim::parse();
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
            match liminal_cli::compile_file_with(&file, target, dialect.as_deref(), receipts.as_deref())
            {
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
