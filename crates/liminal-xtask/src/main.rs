//! Workspace maintenance binary.

use anyhow::Result;
use clap::{Parser, Subcommand};

/// Dispatch one `haq` subcommand. Kept apart from `main` so adding a
/// subcommand does not push `main` past clippy's function-length limit.
fn run_haq(command: HaqCommand) -> Result<()> {
    match command {
        HaqCommand::Verify => {
            liminal_xtask::haq::verify_qualified_repo(&liminal_xtask::repo_root()?)?;
        }
        HaqCommand::VerifyInventory => {
            liminal_xtask::haq::dormant::verify_dormant_inventory(&liminal_xtask::repo_root()?)?;
        }
        HaqCommand::RunCanaries => {
            liminal_xtask::haq::dormant::run_dormant_canaries(&liminal_xtask::repo_root()?)?;
        }
        HaqCommand::ReviewUnresolved { record } => {
            println!(
                "{}",
                liminal_xtask::haq::effective_unresolved_findings_repo(
                    &liminal_xtask::repo_root()?,
                    &record
                )?
            );
        }
        HaqCommand::ReviewNonBlocking { record } => {
            println!(
                "{}",
                liminal_xtask::haq::effective_non_blocking_findings_repo(
                    &liminal_xtask::repo_root()?,
                    &record
                )?
            );
        }
        HaqCommand::SeedCorpus { target } => {
            liminal_xtask::haq::write_seed_corpus_repo(&liminal_xtask::repo_root()?, &target)?;
        }
        HaqCommand::Concurrency => {
            liminal_xtask::haq::run_concurrency_repo(&liminal_xtask::repo_root()?)?;
        }
        HaqCommand::ScopeDigest {
            kind,
            scope,
            traces,
        } => {
            println!(
                "{}",
                liminal_xtask::haq::scope_trace_digest_repo(
                    &liminal_xtask::repo_root()?,
                    &kind,
                    &traces,
                    &scope
                )?
            );
        }
        HaqCommand::Churn { coordinate } => {
            let root = liminal_xtask::repo_root()?;
            let churn = liminal_xtask::haq::coordinate_is_campaign_churn(&root, &coordinate)?;
            println!(
                "{coordinate}: {}",
                if churn {
                    "campaign churn — recorded under AM-17.11"
                } else {
                    "under qualification — fixed"
                }
            );
        }
        HaqCommand::DeriveKillers => {
            print!(
                "{}",
                liminal_xtask::haq::derive_killers_repo(&liminal_xtask::repo_root()?)?
            );
        }
        HaqCommand::RequirementDigests => {
            for (id, digest) in
                liminal_xtask::haq::requirement_digests(&liminal_xtask::repo_root()?)?
            {
                println!("{id} {digest}");
            }
        }
        HaqCommand::PacketDigest => {
            println!(
                "{}",
                liminal_xtask::haq::packet_digest_repo(&liminal_xtask::repo_root()?)?
            );
        }
        HaqCommand::Hash { path } => {
            let bytes = std::fs::read(&path)?;
            println!("{}", blake3::hash(&bytes).to_hex());
        }
        HaqCommand::Generate { cases } => {
            liminal_xtask::haq::run_generated_repo(&liminal_xtask::repo_root()?, cases)?;
        }
        HaqCommand::Mutants { ids, run_ignored } => {
            liminal_xtask::haq::run_mutants_repo(&liminal_xtask::repo_root()?, &ids, run_ignored)?;
        }
        HaqCommand::ScopeProbe { scope } => {
            liminal_xtask::haq::run_scope_probe_repo(&liminal_xtask::repo_root()?, &scope)?;
        }
        HaqCommand::Baseline { command } => run_baseline(command)?,
    }
    Ok(())
}

/// Dispatch one `haq baseline` subcommand (ADR-0023 §3, LIM-SAS-RQ-020).
fn run_baseline(command: BaselineCommand) -> Result<()> {
    let root = liminal_xtask::repo_root()?;
    match command {
        BaselineCommand::Show => liminal_xtask::haq::dormant::baseline_show(&root)?,
        BaselineCommand::Prepare => liminal_xtask::haq::dormant::baseline_prepare(&root)?,
        BaselineCommand::Pin {
            commit,
            receipt,
            supersede,
        } => {
            let pin = liminal_xtask::haq::dormant::baseline_pin(
                &root,
                &commit,
                &receipt,
                supersede.as_deref(),
            )?;
            println!(
                "pinned {} (manifest {}); wrote {}",
                pin.commit,
                pin.materialization.manifest_blake3,
                liminal_xtask::haq::dormant::DORMANT_PIN_RECORD_PATH
            );
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Assurance { command } => command.dispatch_assurance()?,
        Command::Haq { command } => run_haq(command)?,
        Command::Bench { command } => match command {
            BenchCommand::Sample { count } => {
                liminal_xtask::bench::sample_repo(&liminal_xtask::repo_root()?, count)?;
            }
            BenchCommand::BaselineCheck => {
                liminal_xtask::bench::baseline_check_repo(&liminal_xtask::repo_root()?)?;
            }
            BenchCommand::Gate => {
                liminal_xtask::bench::gate_repo(&liminal_xtask::repo_root()?)?;
            }
        },
        Command::Formal { command } => run_formal(&command)?,
    }
    Ok(())
}

fn run_formal(command: &FormalCommand) -> Result<()> {
    match command {
        FormalCommand::Check => {
            liminal_xtask::formal::verify_registry_repo(&liminal_xtask::repo_root()?)?;
            println!("formal registry structurally valid — NOT QUALIFICATION");
            Ok(())
        }
        FormalCommand::Proof => liminal_xtask::formal::proof_unimplemented(),
        FormalCommand::Model => liminal_xtask::formal::model_unimplemented(),
        FormalCommand::Adapters => liminal_xtask::formal::adapters_unimplemented(),
        FormalCommand::Gate { phase } => liminal_xtask::formal::gate_unimplemented(*phase),
    }
}

#[derive(Debug, Parser)]
#[command(author, version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Maintain test classification without granting qualification.
    Assurance {
        #[command(subcommand)]
        command: Box<AssuranceCommand>,
    },
    /// HAQP-1 qualification helpers.
    Haq {
        #[command(subcommand)]
        command: HaqCommand,
    },
    /// Phase 1 benchmark evidence helpers.
    Bench {
        #[command(subcommand)]
        command: BenchCommand,
    },
    /// Candidate formal-safety package helpers.
    Formal {
        #[command(subcommand)]
        command: FormalCommand,
    },
}

#[derive(Debug, Subcommand)]
enum AssuranceCommand {
    /// Prepare reference-maintenance evidence; never grants authority.
    Amend {
        #[command(subcommand)]
        command: Box<AssuranceAmendCommand>,
    },
    /// Explicitly regenerate hosted workflow wiring; does not execute CI.
    GenerateWorkflows,
    /// Check catalog completeness (not a test or qualification run).
    Check,
    /// Execute every command in a profile; never establishes qualification.
    Run {
        /// Registered profile name.
        profile: String,
        /// New absolute receipt directory outside the repository.
        #[arg(long)]
        output: camino::Utf8PathBuf,
        /// Caller-reported cache state: cold, warm or unknown.
        #[arg(long, default_value = "unknown")]
        cache_state: String,
    },
    /// Inspect an existing execution receipt without executing tests.
    Report {
        /// Path to receipt.json.
        receipt: camino::Utf8PathBuf,
    },
}

impl AssuranceCommand {
    fn dispatch_assurance(self) -> Result<()> {
        match self {
            Self::Amend { command } => command.dispatch_amendment(),
            Self::GenerateWorkflows => {
                liminal_xtask::assurance::generate_workflows(&liminal_xtask::repo_root()?)
            }
            Self::Check => liminal_xtask::assurance::check(&liminal_xtask::repo_root()?),
            Self::Run {
                profile,
                output,
                cache_state,
            } => liminal_xtask::assurance::run_profile(
                &liminal_xtask::repo_root()?,
                &profile,
                &output,
                &cache_state,
            ),
            Self::Report { receipt } => liminal_xtask::assurance::report(&receipt),
        }
    }
}

#[derive(Debug, Subcommand)]
enum AssuranceAmendCommand {
    /// Authenticate batch scope only; does not authorize applying a patch.
    Check(liminal_xtask::assurance::authorization::AuthorizationRequest),
    /// Apply a verified coordinate patch only in a fresh external worktree.
    Apply {
        #[command(flatten)]
        request: liminal_xtask::assurance::authorization::AuthorizationRequest,
        /// New absolute destination outside every repository worktree.
        #[arg(long)]
        output: camino::Utf8PathBuf,
    },
    /// Read-only proposal for a unique, unchanged top-level expression target.
    Propose {
        #[arg(long)]
        base: String,
        #[arg(long)]
        candidate: String,
        #[arg(long)]
        source: camino::Utf8PathBuf,
        #[arg(long)]
        line: usize,
        #[arg(long)]
        anchor: String,
    },
}

impl AssuranceAmendCommand {
    fn dispatch_amendment(self) -> Result<()> {
        match self {
            Self::Check(request) => {
                let summary = liminal_xtask::assurance::authorization::check_authorization(
                    &liminal_xtask::repo_root()?,
                    &request,
                )?;
                println!("{}", serde_json::to_string_pretty(&summary)?);
                Ok(())
            }
            Self::Apply { request, output } => {
                let summary = liminal_xtask::assurance::authorization::apply_isolated(
                    &liminal_xtask::repo_root()?,
                    &request,
                    &output,
                )?;
                println!("{}", serde_json::to_string_pretty(&summary)?);
                Ok(())
            }
            Self::Propose {
                base,
                candidate,
                source,
                line,
                anchor,
            } => {
                let proposal = liminal_xtask::assurance::amendment::propose_coordinate(
                    &liminal_xtask::repo_root()?,
                    &base,
                    &candidate,
                    &source,
                    line,
                    &anchor,
                )?;
                println!("{}", serde_json::to_string_pretty(&proposal)?);
                Ok(())
            }
        }
    }
}

#[derive(Debug, Subcommand)]
enum FormalCommand {
    /// Validate the closed registries. Structural only; never qualification.
    Check,
    /// Run registered implementation proofs (not implemented yet).
    Proof,
    /// Run registered finite models (not implemented yet).
    Model,
    /// Run registered adapter contracts (not implemented yet).
    Adapters,
    /// Aggregate adopted evidence for one phase (not implemented yet).
    Gate {
        /// Phase number, restricted to 0 through 12 by the gate.
        phase: u8,
    },
}

#[derive(Debug, Subcommand)]
enum HaqCommand {
    /// Verify completed HAQP qualification evidence.
    Verify,
    /// Verify the committed HAQP inventory at the pinned dormant baseline
    /// (ADR-0023 §3, LIM-SAS-RQ-020).
    ///
    /// Every check judges the verified copy of the pinned commit; only the
    /// held-out alias scan reads HEAD. A pass writes
    /// target/haqp/dormant/inventory.json.
    VerifyInventory,
    /// Replay every disposable canary at the pinned dormant baseline
    /// (ADR-0023 §3, LIM-SAS-RQ-020).
    ///
    /// The replay must equal the pin's committed canaries.json byte for byte.
    /// It is written to target/haqp/dormant/canaries.json, never to tracked
    /// evidence.
    RunCanaries,
    /// BLAKE3 of one file, for the fuzz campaign's `log_blake3` (M17.5 F-17).
    ///
    /// The campaign shells out here rather than to `b3sum`, which is not
    /// installed on this machine and would be an undeclared build dependency of
    /// the evidence lane.
    Hash {
        /// File to digest.
        path: camino::Utf8PathBuf,
    },
    /// A review record's unresolved verified findings after standing signed
    /// rulings (grilling decision 6; M17.5 F-48).
    ReviewUnresolved {
        /// The record JSON.
        record: camino::Utf8PathBuf,
    },
    /// A review record's unresolved S2/S3 findings after standing signed
    /// rulings: recorded, not blocking (AM-17.20).
    ReviewNonBlocking {
        /// The record JSON.
        record: camino::Utf8PathBuf,
    },
    /// Write a fuzz target's classed seed set (ADR-0020 §4; M17.5 F-46).
    SeedCorpus {
        /// `graph_interchange_codec` or `ilrp_recovery`.
        target: String,
    },
    /// Re-attest the not-applicable concurrency declaration at this base.
    Concurrency,
    /// Digest a captured scope trace with the gate's own code (`paths` or `resolved`).
    ScopeDigest {
        /// `paths` or `resolved`.
        kind: String,
        /// The scope name, which decides whether corpus access is required.
        scope: String,
        /// The captured strace files, `.zst` accepted: the stage remainder and,
        /// for `fuzz`, every carved per-target trace (F-43). Digests are over
        /// the union.
        #[arg(required = true)]
        traces: Vec<camino::Utf8PathBuf>,
    },
    /// Print `id digest` for every requirement's bound wording (AM-17.17).
    ///
    /// Rebinding is deliberate: a changed digest means a requirement's text
    /// changed, and the packet should say so only after someone decides the
    /// suite still covers the new wording.
    RequirementDigests,
    /// The packet digest the markdown surface must carry.
    ///
    /// The flip shells out here rather than recomputing it: the gate hashes
    /// `serde_json::to_vec(packet)`, which serializes in STRUCT field order,
    /// not the order the keys happen to sit in the file. A reimplementation
    /// that got that wrong would disagree only sometimes, which is worse than
    /// disagreeing always.
    PacketDigest,
    /// Print the killing tests AM-17.10 derives for every mutant.
    DeriveKillers,
    /// Say whether a finding's coordinate names a line this campaign wrote
    /// (AM-17.11): `churn crates/liminal-xtask/src/haq.rs:123`.
    Churn {
        /// The `file:line` coordinate a finding names.
        coordinate: String,
    },
    /// Run deterministic generated evidence for all five HAQP families.
    Generate {
        /// Accepted cases per family (qualification uses 100000).
        #[arg(long, default_value_t = 100_000)]
        cases: u64,
    },
    /// Run declared source patches in isolated git worktrees and record results.
    Mutants {
        /// Restrict run to one or more mutant IDs; default runs all declared rows.
        #[arg(long = "id")]
        ids: Vec<String>,
        /// Include tests marked `#[ignore]` in the runnable set.
        #[arg(long)]
        run_ignored: bool,
    },
    /// Read only the committed files assigned to one corpus-audit scope.
    ScopeProbe {
        /// Closed qualification scope name (for example `generated`).
        scope: String,
    },
    /// The dormant HAQP baseline the instrument is pinned to while Liminal is
    /// built (ADR-0023 §3, LIM-SAS-RQ-020, LIM-WAR-0014).
    Baseline {
        #[command(subcommand)]
        command: BaselineCommand,
    },
}

#[derive(Debug, Subcommand)]
enum BaselineCommand {
    /// Print the committed pin and where its copy lives.
    Show,
    /// Build, if absent, and verify the pinned baseline copy.
    Prepare,
    /// Derive the pin record for COMMIT from git objects, prove the dormant
    /// gates pass at the copy, and write the record.
    Pin {
        /// The full id of the commit to pin.
        commit: String,
        /// The repository-relative merge-profile receipt of a clean run of
        /// COMMIT that passed the inventory and canaries gates.
        #[arg(long)]
        receipt: String,
        /// The accepted ADR that re-pins, as ADR-NNNN; required to overwrite
        /// an existing record.
        #[arg(long)]
        supersede: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum BenchCommand {
    /// Capture exactly 30 raw samples for each frozen benchmark.
    Sample {
        #[arg(default_value_t = 30)]
        count: usize,
    },
    /// Validate committed baseline schema and derived statistics.
    BaselineCheck,
    /// Compare candidate against accepted baseline.
    Gate,
}
