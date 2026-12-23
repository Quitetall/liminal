//! `blut-liminal`: BLUT with the Liminal cookbook.
//!
//! `blut-liminal run-liminal PLAN.json [--job-dir DIR]` runs a plan written
//! by `lim effects plan` and prints the receipts file. The job directory
//! defaults to `blut-liminal` in the user's cache directory. Anything else
//! goes to the ordinary BLUT command line.

use std::path::PathBuf;

const USAGE: &str = "usage: blut-liminal run-liminal PLAN.json [--job-dir DIR]";

/// The job directory when there is no `--job-dir`: `blut-liminal` in the
/// user's cache directory. That is `$XDG_CACHE_HOME` or `~/.cache` on Linux,
/// `~/Library/Caches` on macOS and `%LOCALAPPDATA%` on Windows.
fn default_job_dir() -> anyhow::Result<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let cache = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|home| home.join(".cache")))
    };
    cache
        .map(|dir| dir.join("blut-liminal"))
        .ok_or_else(|| anyhow::anyhow!("no cache directory for the job: pass --job-dir DIR"))
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    if args.first().map(String::as_str) != Some("run-liminal") {
        return runtime.block_on(blut::cli::run(blut_cookbook_liminal::registry()));
    }
    let (plan_path, job_dir) = match &args[1..] {
        [plan] => (PathBuf::from(plan), default_job_dir()?),
        [plan, flag, dir] if flag == "--job-dir" => (PathBuf::from(plan), PathBuf::from(dir)),
        _ => anyhow::bail!(USAGE),
    };
    let text = std::fs::read_to_string(&plan_path)
        .map_err(|error| anyhow::anyhow!("read {}: {error}", plan_path.display()))?;
    let plan: serde_json::Value = serde_json::from_str(&text)?;
    let registry = blut_cookbook_liminal::registry();
    let (receipts, summary) = runtime.block_on(blut_cookbook_liminal::receipts::run_plan(
        &registry, &plan, &job_dir,
    ))?;
    println!("{}", serde_json::to_string_pretty(&receipts)?);
    eprintln!(
        "{} requests: {} from BLUT's cache, {} failed",
        summary.requests, summary.cached, summary.failed
    );
    Ok(())
}
