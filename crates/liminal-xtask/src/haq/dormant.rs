//! The dormant HAQP baseline: packet v2 judged at a pinned commit rather than
//! at HEAD (ADR-0023 §3; LIM-SAS-RQ-020; LIM-WAR-0014 STAGE-001).
//!
//! While HAQP is dormant the instrument keeps running, but what it judges is
//! the commit P that the M17.7 merge receipt shows green, not whatever HEAD
//! has become. This module holds the pieces that make that safe:
//!
//! - [`DormantPin`], the pin record, and [`Authority`], the compiled second key
//!   the record must agree with;
//! - [`dormant_open_for_gate`], which binds the record to git objects and to
//!   HEAD's frozen surface, then returns the verified copy B of P;
//! - the materializer, which builds B from git objects without ever opening
//!   `conformance/corpora`. The root tree and the `conformance` tree are
//!   listed one level each, the single `corpora` entry is dropped unopened,
//!   and the pruned tree T' is written with `mktree` into B's own object
//!   store, which borrows every other object from the live repository through
//!   `alternates`. B's HEAD is a parentless commit C' of T', so no held-out
//!   name exists in B's tree, index or history;
//! - [`dormant_canary_replay_matches`], the byte-exact canary comparison;
//! - [`verify_dormant_inventory`] and [`run_dormant_canaries`], the gates
//!   `haq verify-inventory` and `haq run-canaries` dispatch to. They write
//!   their reports under [`DORMANT_REPORT_DIR`] and never tracked evidence.
//!
//! Naming: every function here carries a `dormant_` prefix or another name
//! found nowhere else in the crate. `verify_oracle_independence` follows
//! functions BY NAME across the whole of `liminal-xtask/src`, so a generic
//! name would pull these bodies, and the one call into the jurisdiction crate
//! among them, into an independent oracle's closure.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail, ensure};
use camino::{Utf8Component, Utf8Path, Utf8PathBuf};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Packet, hex_digest, is_locked_acceptance_path, packet_digest, require_eq};

/// Schema tag every pin record carries.
pub const DORMANT_PIN_SCHEMA: &str = "liminal-haqp-dormant-baseline-v1";

/// The one object format a pin record admits: every pinned id is a full SHA-1.
pub const DORMANT_OBJECT_FORMAT: &str = "sha1";

/// The subtree a baseline copy never holds and the materializer never opens.
pub const DORMANT_EXCLUDED: &str = "conformance/corpora";

/// Packet v2's path in the pinned tree.
pub const DORMANT_PACKET_PATH: &str = "conformance/haqp/packet.json";

/// The surface HEAD must keep byte-identical to the pin while HAQP is dormant:
/// packet v2 and its evidence, the review markdown, the rulings, and the
/// `scripts/haqp_*` files (Brian's T1 decision of 2026-10-20). These are
/// exactly the keys of the pin record's `frozen` object.
pub const FROZEN_PATHS: [&str; 10] = [
    "conformance/haqp",
    "docs/execution/phase1-suite-review.md",
    "docs/execution/rulings",
    "scripts/haqp_blind_review.py",
    "scripts/haqp_campaign_clock.sh",
    "scripts/haqp_flip_packet.py",
    "scripts/haqp_fuzz_campaign.sh",
    "scripts/haqp_paths.py",
    "scripts/haqp_qualify.sh",
    "scripts/haqp_scope_row.py",
];

/// Variables that point git at another repository, work tree, index or object
/// store, or inject configuration. This module's own git calls strip every
/// `GIT_*` variable, but the unchanged verifiers that later run inside the
/// baseline copy inherit the environment and would query the wrong
/// repository, so these are refused rather than stripped.
pub const DORMANT_REDIRECTING_GIT_VARIABLES: [&str; 9] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
];

/// Overrides the base directory of the baseline cache, for example to put it
/// on a faster disk. The per-checkout and per-pin directories still go below
/// it, and it is held to the same rules as the default.
pub const DORMANT_CACHE_ENV: &str = "LIMINAL_HAQP_BASELINE_DIR";

/// An explicit environment, so the checks that depend on it stay pure: edition
/// 2024 makes `std::env::set_var` unsafe and the workspace forbids unsafe code,
/// so a test cannot set a variable, only pass one.
pub type DormantEnv = BTreeMap<OsString, OsString>;

const DORMANT_IDENTITY_NAME: &str = "Liminal dormant baseline";
const DORMANT_IDENTITY_EMAIL: &str = "dormant-baseline@liminal.invalid";
/// 2026-10-20T00:00:00Z, the day the pin was chosen, as git is given it.
const DORMANT_IDENTITY_DATE: &str = "@1792454400 +0000";

/// The fixed author and committer of C'. With the fixed date and message they
/// make C' a pure function of the pin, so the record can carry its id. They
/// are `GIT_*` variables, so they are set after the environment is stripped.
const DORMANT_IDENTITY: [(&str, &str); 6] = [
    ("GIT_AUTHOR_NAME", DORMANT_IDENTITY_NAME),
    ("GIT_AUTHOR_EMAIL", DORMANT_IDENTITY_EMAIL),
    ("GIT_AUTHOR_DATE", DORMANT_IDENTITY_DATE),
    ("GIT_COMMITTER_NAME", DORMANT_IDENTITY_NAME),
    ("GIT_COMMITTER_EMAIL", DORMANT_IDENTITY_EMAIL),
    ("GIT_COMMITTER_DATE", DORMANT_IDENTITY_DATE),
];

/// The compiled second key a pin record must agree with (ADR-0023 §3). A
/// re-pin changes both the record and the instrument, so neither can move the
/// baseline alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Authority<'a> {
    /// The pinned commit P, as a full object id.
    pub commit: &'a str,
    /// BLAKE3 of packet v2's bytes at P.
    pub packet_blake3: &'a str,
    /// `packet_digest` of packet v2 parsed at P.
    pub packet_typed_digest: &'a str,
}

/// The pin record (verdict §3.1). Every field is checked against its source
/// before a baseline copy is trusted; see [`dormant_open_for_gate`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormantPin {
    /// Always [`DORMANT_PIN_SCHEMA`].
    pub schema: String,
    /// The decisions that put the baseline in force, for example "ADR-0023 §3".
    pub authority: Vec<String>,
    /// Always [`DORMANT_OBJECT_FORMAT`].
    pub object_format: String,
    /// The pinned commit P.
    pub commit: String,
    /// P's root tree T.
    pub tree: String,
    /// Always [`DORMANT_EXCLUDED`].
    pub excluded: String,
    /// Packet v2 at P.
    pub packet: DormantPinPacket,
    /// Object id at P of each of [`FROZEN_PATHS`], keyed by path.
    #[serde(deserialize_with = "dormant_unique_frozen")]
    pub frozen: BTreeMap<String, String>,
    /// What the baseline copy of P must be.
    pub materialization: DormantPinMaterialization,
    /// The toolchain channel P's `rust-toolchain.toml` names.
    pub toolchain: String,
    /// The compiled surface the instrument shares with HEAD's production code.
    pub compatibility: DormantPinCompatibility,
    /// The receipt that shows P green with inventory and canaries run live.
    pub attestation: DormantPinAttestation,
}

/// Packet v2 as it is at the pinned commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormantPinPacket {
    /// Always [`DORMANT_PACKET_PATH`].
    pub path: String,
    /// The packet's blob id at P.
    pub blob: String,
    /// SHA-256 of the packet's bytes.
    pub sha256: String,
    /// BLAKE3 of the packet's bytes, the review markdown's "machine inventory
    /// BLAKE3".
    pub blake3: String,
    /// `packet_digest` of the parsed packet, the review markdown's "packet
    /// digest". It also moves when HEAD's `Packet` struct reads v2 differently.
    pub typed_digest: String,
}

/// The baseline copy B: P's tree without [`DORMANT_EXCLUDED`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormantPinMaterialization {
    /// The pruned tree T'.
    pub pruned_tree: String,
    /// The parentless commit C' of T' that is B's HEAD.
    pub commit: String,
    /// Regular files in T'.
    pub files: u64,
    /// Executable files in T'.
    pub executables: u64,
    /// Total bytes of every file in T'.
    pub bytes: u64,
    /// BLAKE3 over the path-sorted lines `mode size blake3 path` of every file.
    pub manifest_blake3: String,
}

/// The compiled surface the dormant instrument shares with HEAD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormantPinCompatibility {
    /// `CrashPoint::all()` names, sorted.
    pub crash_points: Vec<String>,
}

/// The receipt that put P in force.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormantPinAttestation {
    /// Repository-relative path of the receipt.
    pub receipt: String,
    /// SHA-256 of the receipt's bytes.
    pub sha256: String,
}

/// Parse a pin record: unknown fields and a repeated frozen path are refused
/// by the parser, then every field must have its closed shape.
pub fn dormant_parse_pin(bytes: &[u8]) -> Result<DormantPin> {
    let pin: DormantPin =
        serde_json::from_slice(bytes).context("parse the dormant baseline pin record")?;
    pin.dormant_check_shape()?;
    Ok(pin)
}

/// A JSON object maps a key once only in spirit: a repeated key silently keeps
/// the last value, and the record would then say two things about one path.
fn dormant_unique_frozen<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct UniqueFrozen;
    impl<'de> serde::de::Visitor<'de> for UniqueFrozen {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("frozen paths with unique keys")
        }

        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut frozen = BTreeMap::new();
            while let Some((path, oid)) = map.next_entry::<String, String>()? {
                if frozen.contains_key(&path) {
                    return Err(serde::de::Error::custom(format!(
                        "frozen path {path:?} appears twice"
                    )));
                }
                frozen.insert(path, oid);
            }
            Ok(frozen)
        }
    }
    deserializer.deserialize_map(UniqueFrozen)
}

impl DormantPin {
    /// Refuse a record whose fields do not have their closed shapes: the
    /// constant fields, every object id a full lowercase SHA-1, every digest
    /// 64 lowercase hex, and the frozen keys exactly [`FROZEN_PATHS`].
    pub fn dormant_check_shape(&self) -> Result<()> {
        require_eq("pin schema", &self.schema, DORMANT_PIN_SCHEMA)?;
        ensure!(
            !self.authority.is_empty() && self.authority.iter().all(|c| !c.trim().is_empty()),
            "pin authority must cite at least one decision, none of them blank"
        );
        require_eq(
            "pin object_format",
            &self.object_format,
            DORMANT_OBJECT_FORMAT,
        )?;
        dormant_require_object_id("pin commit", &self.commit)?;
        dormant_require_object_id("pin tree", &self.tree)?;
        require_eq("pin excluded", &self.excluded, DORMANT_EXCLUDED)?;
        require_eq("pin packet.path", &self.packet.path, DORMANT_PACKET_PATH)?;
        dormant_require_object_id("pin packet.blob", &self.packet.blob)?;
        dormant_require_digest("pin packet.sha256", &self.packet.sha256)?;
        dormant_require_digest("pin packet.blake3", &self.packet.blake3)?;
        dormant_require_digest("pin packet.typed_digest", &self.packet.typed_digest)?;
        let keys = self
            .frozen
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        ensure!(
            keys == FROZEN_PATHS.into_iter().collect::<BTreeSet<_>>(),
            "pin frozen paths must be exactly {FROZEN_PATHS:?}, got {keys:?}"
        );
        for (path, oid) in &self.frozen {
            dormant_require_object_id(&format!("pin frozen {path}"), oid)?;
        }
        let made = &self.materialization;
        dormant_require_object_id("pin materialization.pruned_tree", &made.pruned_tree)?;
        dormant_require_object_id("pin materialization.commit", &made.commit)?;
        dormant_require_digest("pin materialization.manifest_blake3", &made.manifest_blake3)?;
        ensure!(
            !self.toolchain.trim().is_empty(),
            "pin toolchain must name the channel P's rust-toolchain.toml selects"
        );
        let points = &self.compatibility.crash_points;
        ensure!(
            !points.is_empty() && points.windows(2).all(|pair| pair[0] < pair[1]),
            "pin compatibility.crash_points must be a non-empty, strictly sorted list, got \
             {points:?}"
        );
        let receipt = &self.attestation.receipt;
        ensure!(
            !receipt.is_empty()
                && Utf8Path::new(receipt)
                    .components()
                    .all(|part| matches!(part, Utf8Component::Normal(_)))
                && !is_locked_acceptance_path(receipt),
            "pin attestation.receipt must be a repository-relative path, got {receipt:?}"
        );
        dormant_require_digest("pin attestation.sha256", &self.attestation.sha256)?;
        Ok(())
    }
}

fn dormant_is_lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// A full SHA-1 object id. An abbreviation, a symbolic name and uppercase hex
/// all resolve in git, so each is refused here rather than trusted there.
fn dormant_require_object_id(label: &str, value: &str) -> Result<()> {
    ensure!(
        dormant_is_lower_hex(value, 40),
        "{label} must be a full 40-hex lowercase SHA-1 object id, got {value:?}"
    );
    Ok(())
}

fn dormant_require_digest(label: &str, value: &str) -> Result<()> {
    ensure!(
        dormant_is_lower_hex(value, 64),
        "{label} must be a 64-hex lowercase digest, got {value:?}"
    );
    Ok(())
}

/// A `git` command that ignores everything the caller's environment and
/// configuration could say about which repository, objects or hooks to use.
///
/// Every `GIT_*` variable is stripped (the `auth_git_apply` precedent in
/// `assurance/authorization.rs`), replacement objects are off, system and
/// global configuration are not read, and fsmonitor and hooks are disabled.
/// The user's and the system's attributes and ignore files are not read
/// either (`GIT_CONFIG_GLOBAL` alone leaves `$XDG_CONFIG_HOME/git/attributes`
/// and `.../git/ignore` in force), and stat comparison uses git's defaults, so
/// a repo-local `core.checkStat=minimal` cannot hide an edit. A pinned id
/// therefore names the same object, and a checkout the same bytes, for every
/// caller.
fn dormant_git_command(dir: &Utf8Path) -> Command {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(key);
        }
    }
    command
        .current_dir(dir)
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.attributesFile=/dev/null",
            "-c",
            "core.excludesFile=/dev/null",
            "-c",
            "core.checkStat=default",
            "-c",
            "core.trustctime=true",
        ])
        .stdin(Stdio::null());
    command
}

/// Run `command`, feeding it `input` when there is some.
fn dormant_run(mut command: Command, input: Option<&[u8]>) -> Result<Output> {
    let Some(input) = input else {
        return Ok(command.output()?);
    };
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // The inputs are a one-level tree listing or a commit text, far below a
    // pipe buffer, and git reads all of its input before it writes.
    let written = child
        .stdin
        .take()
        .context("git stdin is not piped")?
        .write_all(input);
    let output = child.wait_with_output()?;
    written.with_context(|| {
        format!(
            "write git's input: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    })?;
    Ok(output)
}

/// Sanitized git in `dir`, whatever its exit status.
fn dormant_git_output(dir: &Utf8Path, args: &[&str], input: Option<&[u8]>) -> Result<Output> {
    let mut command = dormant_git_command(dir);
    command.args(args);
    dormant_run(command, input).with_context(|| format!("run git {args:?} in {dir}"))
}

/// Sanitized git that must succeed; its raw standard output.
fn dormant_git_checked(dir: &Utf8Path, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
    let output = dormant_git_output(dir, args, input)?;
    ensure!(
        output.status.success(),
        "git {args:?} in {dir} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

fn dormant_git_bytes(dir: &Utf8Path, args: &[&str]) -> Result<Vec<u8>> {
    dormant_git_checked(dir, args, None)
}

/// Sanitized git that must succeed; its standard output, trimmed.
fn dormant_git_text(dir: &Utf8Path, args: &[&str]) -> Result<String> {
    let stdout = dormant_git_bytes(dir, args)?;
    Ok(String::from_utf8(stdout)
        .with_context(|| format!("git {args:?} printed non-UTF-8"))?
        .trim()
        .to_owned())
}

/// The plumbing that answers by exit status: 0 is yes, 1 is no, and anything
/// else is a failure rather than a no.
fn dormant_git_answers(dir: &Utf8Path, args: &[&str]) -> Result<bool> {
    let output = dormant_git_output(dir, args, None)?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => bail!(
            "git {args:?} in {dir} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
    }
}

/// Refuse an environment that would point git somewhere other than the
/// repository being judged (verdict §3.3 step 1). Presence is refusal, empty
/// values included: git treats several of these as set when they are empty.
pub fn refuse_git_redirection(env: &DormantEnv) -> Result<()> {
    for name in DORMANT_REDIRECTING_GIT_VARIABLES {
        ensure!(
            !env.contains_key(OsStr::new(name)),
            "{name} is set: it points git at another repository, index, object store or \
             configuration, and the verifiers that run inside the dormant baseline inherit it \
             (ADR-0023 §3); unset it"
        );
    }
    Ok(())
}

/// Where this checkout keeps its baseline copies (verdict §3.2):
/// `/var/tmp/liminal-haqp-baseline-<uid>/<first 16 hex of blake3(git common
/// dir)>`, or the same per-checkout directory under [`DORMANT_CACHE_ENV`]. The
/// base directory is created mode 0700 and must be owned by this user, and a
/// cache inside the checkout is refused.
pub fn dormant_cache_dir(live: &Utf8Path, env: &DormantEnv) -> Result<Utf8PathBuf> {
    let uid = dormant_effective_uid()?;
    let base = match env.get(OsStr::new(DORMANT_CACHE_ENV)) {
        Some(value) => dormant_cache_override(value)?,
        None => dormant_default_cache_base(uid),
    };
    dormant_refuse_cache_inside_checkout(live, &base)?;
    dormant_secure_base(&base, uid)?;
    let common = dormant_git_common_dir(live)?;
    let key = blake3::hash(common.as_str().as_bytes()).to_hex();
    Ok(base.join(&key.as_str()[..16]))
}

/// The `/var/tmp` base, as the sanitizer replay's `liminal-haqp-build` is:
/// persistent across reboots, outside every checkout, one per user.
fn dormant_default_cache_base(uid: u32) -> Utf8PathBuf {
    Utf8PathBuf::from(format!("/var/tmp/liminal-haqp-baseline-{uid}"))
}

fn dormant_cache_override(value: &OsStr) -> Result<Utf8PathBuf> {
    let text = value
        .to_str()
        .with_context(|| format!("{DORMANT_CACHE_ENV} is not UTF-8: {}", value.display()))?;
    let path = Utf8PathBuf::from(text);
    ensure!(
        path.is_absolute(),
        "{DORMANT_CACHE_ENV}={text:?} must be an absolute path"
    );
    Ok(path)
}

/// No `std` API names the effective uid, and `/proc/self` is Linux-only.
fn dormant_effective_uid() -> Result<u32> {
    let output = Command::new("id")
        .arg("-u")
        .stdin(Stdio::null())
        .output()
        .context("run `id -u`")?;
    ensure!(
        output.status.success(),
        "`id -u` failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    String::from_utf8(output.stdout)?
        .trim()
        .parse()
        .context("parse the output of `id -u`")
}

/// Create the cache base mode 0700 if it is absent, then require that it is a
/// real directory, owned by `uid`, that no other user can write into: anyone
/// who can write there can plant a baseline.
fn dormant_secure_base(base: &Utf8Path, uid: u32) -> Result<()> {
    if let Some(parent) = base.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .create(parent)
            .with_context(|| format!("create {parent}"))?;
    }
    // Only the final component is created here, non-recursively: an entry
    // another user planted (a symlink included) makes this fail with
    // AlreadyExists, and nothing is chmodded through it. The checks below then
    // refuse it.
    match fs::DirBuilder::new().mode(0o700).create(base) {
        Ok(()) => fs::set_permissions(base, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("make {base} private"))?,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => {
            return Err(error)
                .with_context(|| format!("create the dormant baseline cache base {base}"));
        }
    }
    let meta = fs::symlink_metadata(base).with_context(|| format!("inspect {base}"))?;
    ensure!(
        !meta.file_type().is_symlink(),
        "the dormant baseline cache base {base} is a symlink; it must be a directory this user owns"
    );
    ensure!(
        meta.is_dir(),
        "the dormant baseline cache base {base} is not a directory"
    );
    ensure!(
        meta.uid() == uid,
        "the dormant baseline cache base {base} is owned by uid {}, not by this user (uid {uid})",
        meta.uid()
    );
    let mode = meta.mode() & 0o777;
    ensure!(
        mode == 0o700,
        "the dormant baseline cache base {base} has mode {mode:o}; it must be 700 so no other \
         user can plant a baseline in it"
    );
    Ok(())
}

/// Refuse a cache inside the checkout: cargo merges every ancestor's
/// `.cargo/config.toml` into the builds the baseline's crash replay runs, and
/// `cargo clean` would delete it (verdict §2 item 2).
fn dormant_refuse_cache_inside_checkout(live: &Utf8Path, cache: &Utf8Path) -> Result<()> {
    ensure!(
        cache.is_absolute()
            && cache
                .components()
                .all(|part| !matches!(part, Utf8Component::ParentDir)),
        "the dormant baseline cache {cache} must be an absolute path without `..`"
    );
    let checkout =
        fs::canonicalize(live).with_context(|| format!("resolve the checkout {live}"))?;
    let resolved = dormant_resolve_existing_prefix(cache)?;
    ensure!(
        !resolved.starts_with(&checkout),
        "the dormant baseline cache {cache} is inside the checkout {live}: cargo would merge the \
         checkout's .cargo/config.toml into baseline builds and `cargo clean` would delete it \
         (ADR-0023 §3)"
    );
    Ok(())
}

/// `path` with its longest existing prefix resolved through symlinks, so a
/// link into the checkout cannot hide a cache inside it.
fn dormant_resolve_existing_prefix(path: &Utf8Path) -> Result<PathBuf> {
    let mut existing = path.to_owned();
    let mut missing = Vec::new();
    loop {
        match fs::canonicalize(&existing) {
            Ok(mut resolved) => {
                resolved.extend(missing.iter().rev());
                return Ok(resolved);
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let name = existing
                    .file_name()
                    .with_context(|| format!("no existing ancestor of {path}"))?
                    .to_owned();
                missing.push(name);
                existing.pop();
            }
            Err(error) => return Err(error).with_context(|| format!("resolve {existing}")),
        }
    }
}

/// The live repository's common directory, absolute and resolved.
fn dormant_git_common_dir(live: &Utf8Path) -> Result<Utf8PathBuf> {
    let common = dormant_git_text(
        live,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let resolved =
        fs::canonicalize(&common).with_context(|| format!("resolve git common dir {common}"))?;
    Utf8PathBuf::from_path_buf(resolved)
        .map_err(|path| anyhow::anyhow!("git common dir is not UTF-8: {}", path.display()))
}

/// Whether anything, a dangling symlink included, exists at `path`.
fn dormant_exists(path: impl AsRef<std::path::Path>) -> Result<bool> {
    let path = path.as_ref();
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("inspect {}", path.display())),
    }
}

/// A verified baseline copy B: P's tree without [`DORMANT_EXCLUDED`].
///
/// It holds a shared lock on its cache for as long as it lives, so a rebuild,
/// which takes the lock exclusively, cannot delete the copy from under a run.
/// Drop it before opening a different pin in the same cache from the same
/// process: that open may need the lock exclusively.
#[derive(Debug)]
pub struct DormantBaseline {
    root: Utf8PathBuf,
    pin: DormantPin,
    _shared: fs::File,
}

impl DormantBaseline {
    /// The copy's root, to hand to the unchanged root-taking verifiers.
    pub fn dormant_root(&self) -> &Utf8Path {
        &self.root
    }

    /// The pin record the copy was verified against.
    pub fn dormant_pin(&self) -> &DormantPin {
        &self.pin
    }
}

/// Open the dormant baseline for a gate (verdict §3.3): every field of `pin`
/// is bound to its source before the copy in `cache` is trusted.
///
/// `authority` is the compiled second key and `env` the process environment,
/// both passed in so the checks stay pure over their inputs.
pub fn dormant_open_for_gate(
    live: &Utf8Path,
    pin: &DormantPin,
    authority: &Authority<'_>,
    cache: &Utf8Path,
    env: &DormantEnv,
) -> Result<DormantBaseline> {
    // 1. Nothing may point git, or the verifiers that inherit the
    //    environment, at another repository; and git is new enough to honour
    //    every flag and variable the checks below rely on.
    refuse_git_redirection(env)?;
    dormant_require_git_version(live)?;
    // 2. The record's shapes, and its agreement with the compiled authority.
    dormant_verify_pin_record(pin, authority)?;
    // 3 and 4. The pin names a commit by its full id, with the record's tree.
    dormant_verify_pin_commit(live, pin)?;
    // 5. Full history, no grafts, and the pin is an ancestor of HEAD.
    dormant_verify_pin_history(live, pin)?;
    // 6. Packet v2, the toolchain and the frozen oids at P, read from objects.
    dormant_verify_pin_inputs(live, pin)?;
    dormant_verify_pin_frozen(live, pin)?;
    // 7. HEAD still carries P's frozen surface.
    verify_frozen_surface(live, pin, authority)?;
    // 8. The compiled compatibility surface is the pinned one.
    verify_compatibility_surface(pin)?;
    // 9. The copy: built if absent, then verified in full.
    dormant_open_copy(live, pin, cache)
}

/// The oldest git that honours `GIT_CONFIG_GLOBAL` (2.32) also has every flag
/// the dormant baseline uses (`--path-format`, `--object-format`, `mktree -z`).
const DORMANT_MIN_GIT: (u32, u32) = (2, 32);

fn dormant_require_git_version(live: &Utf8Path) -> Result<()> {
    let text = dormant_git_text(live, &["version"])?;
    dormant_check_git_version(&text)
}

/// Parse `git version X.Y...` and require at least [`DORMANT_MIN_GIT`].
fn dormant_check_git_version(text: &str) -> Result<()> {
    let number = text
        .strip_prefix("git version ")
        .with_context(|| format!("unrecognised `git version` output {text:?}"))?;
    let mut parts = number.split(|c: char| !c.is_ascii_digit());
    let major: u32 = parts
        .next()
        .and_then(|part| part.parse().ok())
        .with_context(|| format!("unrecognised git version {number:?}"))?;
    let minor: u32 = parts
        .next()
        .and_then(|part| part.parse().ok())
        .with_context(|| format!("unrecognised git version {number:?}"))?;
    ensure!(
        (major, minor) >= DORMANT_MIN_GIT,
        "git {major}.{minor} is too old for the dormant baseline; it needs {}.{} or newer, which \
         honours GIT_CONFIG_GLOBAL and --path-format",
        DORMANT_MIN_GIT.0,
        DORMANT_MIN_GIT.1
    );
    Ok(())
}

fn dormant_verify_pin_record(pin: &DormantPin, authority: &Authority<'_>) -> Result<()> {
    pin.dormant_check_shape()?;
    ensure!(
        pin.commit == authority.commit,
        "the pin record names commit {} but the compiled authority names {}; a re-pin changes \
         both keys (ADR-0023 §3)",
        pin.commit,
        authority.commit
    );
    ensure!(
        pin.packet.blake3 == authority.packet_blake3,
        "the pin record's packet blake3 {} differs from the compiled authority's {}",
        pin.packet.blake3,
        authority.packet_blake3
    );
    ensure!(
        pin.packet.typed_digest == authority.packet_typed_digest,
        "the pin record's packet typed digest {} differs from the compiled authority's {}",
        pin.packet.typed_digest,
        authority.packet_typed_digest
    );
    Ok(())
}

/// The pin must name a commit, by exactly the id it is recorded under. A
/// missing commit, an abbreviation, a symbolic name, a tree and a blob all
/// fail `<c>^{commit}` or come back as another string.
fn dormant_verify_pin_commit(live: &Utf8Path, pin: &DormantPin) -> Result<()> {
    let spec = format!("{}^{{commit}}", pin.commit);
    let output = dormant_git_output(live, &["rev-parse", "--verify", "--quiet", &spec], None)?;
    let found = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    ensure!(
        output.status.success() && found == pin.commit,
        "pin commit {} names no commit in {live}: it must be the full id of a commit this \
         repository holds (a shallow clone may lack it)",
        pin.commit
    );
    let tree = dormant_git_text(
        live,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{}^{{tree}}", pin.commit),
        ],
    )?;
    ensure!(
        tree == pin.tree,
        "pin tree: commit {} has tree {tree}, the record says {}",
        pin.commit,
        pin.tree
    );
    Ok(())
}

/// Ancestry is trusted only over complete, unrewritten history: a shallow
/// boundary or a graft can make `merge-base` answer for a history that is not
/// the repository's.
fn dormant_verify_pin_history(live: &Utf8Path, pin: &DormantPin) -> Result<()> {
    let shallow = dormant_git_text(live, &["rev-parse", "--is-shallow-repository"])?;
    ensure!(
        shallow == "false",
        "{live} is a shallow repository; the dormant baseline needs full history before \
         ancestry can be trusted (fetch-depth: 0)"
    );
    let grafts = dormant_git_text(
        live,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "info/grafts",
        ],
    )?;
    // An old git echoes an option it does not know and still exits 0; a
    // relative or multi-line answer would make the check below vacuous.
    ensure!(
        !grafts.contains('\n') && Utf8Path::new(&grafts).is_absolute(),
        "git answered {grafts:?} for the grafts path; the dormant baseline needs one absolute \
         path (git 2.32 or newer)"
    );
    ensure!(
        !dormant_exists(&grafts)?,
        "{grafts} exists; info/grafts rewrites ancestry, so the dormant baseline cannot trust \
         merge-base until it is removed"
    );
    ensure!(
        dormant_git_answers(live, &["merge-base", "--is-ancestor", &pin.commit, "HEAD"])?,
        "pin commit {} is not an ancestor of HEAD; the dormant baseline must stay on HEAD's \
         history (ADR-0023 §3)",
        pin.commit
    );
    Ok(())
}

/// Packet v2 and the toolchain as P holds them, read from objects with
/// replacement off: neither the working tree nor a replace ref can stand in.
fn dormant_verify_pin_inputs(live: &Utf8Path, pin: &DormantPin) -> Result<()> {
    let spec = format!("{}:{DORMANT_PACKET_PATH}", pin.commit);
    let blob = dormant_git_text(live, &["rev-parse", "--verify", "--quiet", &spec])
        .with_context(|| format!("the pin commit holds no {DORMANT_PACKET_PATH}"))?;
    ensure!(
        blob == pin.packet.blob,
        "packet blob: {spec} is {blob}, the record says {}",
        pin.packet.blob
    );
    let bytes = dormant_git_bytes(live, &["cat-file", "blob", &blob])?;
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    ensure!(
        sha256 == pin.packet.sha256,
        "packet sha256: {spec} hashes to {sha256}, the record says {}",
        pin.packet.sha256
    );
    let blake3 = hex_digest(&bytes);
    ensure!(
        blake3 == pin.packet.blake3,
        "packet blake3: {spec} hashes to {blake3}, the record says {}",
        pin.packet.blake3
    );
    let packet: Packet =
        serde_json::from_slice(&bytes).with_context(|| format!("parse packet v2 at {spec}"))?;
    let typed = packet_digest(&packet)?;
    ensure!(
        typed == pin.packet.typed_digest,
        "packet typed digest: {spec} reads as {typed}, the record says {}; a change to the \
         instrument's Packet struct moves this too",
        pin.packet.typed_digest
    );
    let toolchain_spec = format!("{}:rust-toolchain.toml", pin.commit);
    let text = String::from_utf8(dormant_git_bytes(
        live,
        &["cat-file", "blob", &toolchain_spec],
    )?)
    .with_context(|| format!("{toolchain_spec} is not UTF-8"))?;
    let manifest: toml::Value =
        toml::from_str(&text).with_context(|| format!("parse {toolchain_spec}"))?;
    let channel = manifest
        .get("toolchain")
        .and_then(|table| table.get("channel"))
        .and_then(toml::Value::as_str)
        .with_context(|| format!("{toolchain_spec} names no toolchain.channel"))?;
    ensure!(
        channel == pin.toolchain,
        "toolchain: {toolchain_spec} selects {channel:?}, the record says {:?}",
        pin.toolchain
    );
    Ok(())
}

/// Step 6's half of the frozen surface: every recorded frozen oid is the one P
/// holds, derived from P's objects rather than trusted from the record.
fn dormant_verify_pin_frozen(live: &Utf8Path, pin: &DormantPin) -> Result<()> {
    for path in FROZEN_PATHS {
        let at_pin = dormant_git_text(
            live,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{}:{path}", pin.commit),
            ],
        )
        .with_context(|| format!("frozen {path}: the pin commit {} lacks it", pin.commit))?;
        let recorded = pin
            .frozen
            .get(path)
            .with_context(|| format!("pin frozen paths lack {path}"))?;
        ensure!(
            &at_pin == recorded,
            "frozen {path}: the pin commit holds {at_pin}, the record says {recorded}"
        );
    }
    Ok(())
}

/// HEAD must still carry P's frozen surface (verdict §3.3 step 7).
///
/// It needs no object from P, so a depth-1 clone can run it: every frozen
/// path's object at HEAD is the record's (which the gate's step 6 binds to P),
/// every tracked file under those paths has exactly HEAD's content and mode on
/// disk (hashed directly, so index flags such as assume-unchanged or
/// skip-worktree and stat settings cannot hide an edit), nothing untracked or
/// ignored sits under them, and the packet on disk hashes to the compiled
/// authority's digest. The working-tree reads are limited to the frozen
/// pathspecs; they never enumerate `conformance/corpora`.
pub fn verify_frozen_surface(
    live: &Utf8Path,
    pin: &DormantPin,
    authority: &Authority<'_>,
) -> Result<()> {
    for path in FROZEN_PATHS {
        let recorded = pin
            .frozen
            .get(path)
            .with_context(|| format!("pin frozen paths lack {path}"))?;
        let at_head = dormant_git_text(
            live,
            &["rev-parse", "--verify", "--quiet", &format!("HEAD:{path}")],
        )
        .with_context(|| format!("ADR-0023 §3 byte-freeze: HEAD no longer holds {path}"))?;
        ensure!(
            &at_head == recorded,
            "ADR-0023 §3 byte-freeze: HEAD:{path} is {at_head}, the pin holds {recorded}; the \
             frozen surface may not change while HAQP is dormant (LIM-WAR-0014)"
        );
    }
    dormant_verify_frozen_content(live)?;
    let pathspecs = FROZEN_PATHS
        .iter()
        .map(|path| format!(":(top,literal){path}"))
        .collect::<Vec<_>>();
    let mut args = vec![
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignored=matching",
        "--",
    ];
    args.extend(pathspecs.iter().map(String::as_str));
    let dirty = dormant_git_bytes(live, &args)?;
    ensure!(
        dirty.is_empty(),
        "ADR-0023 §3 byte-freeze: the working tree differs from HEAD under the frozen surface: \
         {}",
        String::from_utf8_lossy(&dirty).replace('\0', "; ")
    );
    let on_disk_path = live.join(DORMANT_PACKET_PATH);
    let on_disk = fs::read(&on_disk_path).with_context(|| format!("read {on_disk_path}"))?;
    let digest = hex_digest(&on_disk);
    ensure!(
        digest == authority.packet_blake3,
        "ADR-0023 §3 byte-freeze: {DORMANT_PACKET_PATH} on disk hashes to {digest}, the \
         compiled authority holds {}",
        authority.packet_blake3
    );
    Ok(())
}

/// Every tracked file under the frozen paths, hashed from disk with no filters
/// and compared with HEAD's blob, mode included.
fn dormant_verify_frozen_content(live: &Utf8Path) -> Result<()> {
    let mut args = vec!["ls-tree", "-r", "-z", "--full-tree", "HEAD", "--"];
    args.extend(FROZEN_PATHS.iter().copied());
    let listing = dormant_git_bytes(live, &args)?;
    let mut expected = Vec::new();
    for entry in listing.split(|byte| *byte == 0).filter(|e| !e.is_empty()) {
        let entry = std::str::from_utf8(entry).context("non-UTF-8 frozen tree entry")?;
        let (meta, path) = entry
            .split_once('\t')
            .with_context(|| format!("malformed ls-tree entry {entry:?}"))?;
        let mut fields = meta.split(' ');
        let (Some(mode), Some(kind), Some(id)) = (fields.next(), fields.next(), fields.next())
        else {
            bail!("malformed ls-tree entry {entry:?}");
        };
        ensure!(
            kind == "blob" && (mode == "100644" || mode == "100755"),
            "ADR-0023 §3 byte-freeze: {path} is a {kind} with mode {mode}; the frozen surface \
             holds regular files only"
        );
        ensure!(
            !is_locked_acceptance_path(path),
            "the frozen surface lists a locked acceptance path {path}"
        );
        expected.push((mode.to_owned(), id.to_owned(), path.to_owned()));
    }
    ensure!(
        !expected.is_empty(),
        "ADR-0023 §3 byte-freeze: HEAD holds no file under the frozen surface"
    );
    let mut paths = String::new();
    for (_, _, path) in &expected {
        paths.push_str(path);
        paths.push('\n');
    }
    let hashed = dormant_git_output(
        live,
        &["hash-object", "--no-filters", "--stdin-paths"],
        Some(paths.as_bytes()),
    )?;
    ensure!(
        hashed.status.success(),
        "ADR-0023 §3 byte-freeze: a frozen file is missing or unreadable on disk: {}",
        String::from_utf8_lossy(&hashed.stderr).trim()
    );
    let ids = String::from_utf8(hashed.stdout).context("hash-object output is not UTF-8")?;
    let ids = ids.lines().collect::<Vec<_>>();
    ensure!(
        ids.len() == expected.len(),
        "hash-object returned {} ids for {} frozen files",
        ids.len(),
        expected.len()
    );
    for ((mode, id, path), on_disk) in expected.iter().zip(ids) {
        ensure!(
            on_disk == id,
            "ADR-0023 §3 byte-freeze: {path} on disk is {on_disk}, HEAD holds {id}"
        );
        let meta =
            fs::symlink_metadata(live.join(path)).with_context(|| format!("inspect {path}"))?;
        ensure!(
            meta.file_type().is_file(),
            "ADR-0023 §3 byte-freeze: {path} on disk is not a regular file"
        );
        let executable = meta.mode() & 0o111 != 0;
        ensure!(
            executable == (mode == "100755"),
            "ADR-0023 §3 byte-freeze: {path} on disk has exec bit {executable}, HEAD's mode is \
             {mode}"
        );
    }
    Ok(())
}

/// The compiled crash points are the pinned ones (verdict §3.3 step 8). This
/// is the module's only call into the jurisdiction crate: the instrument links
/// HEAD's production code, and this is the surface it must not see move.
pub fn verify_compatibility_surface(pin: &DormantPin) -> Result<()> {
    let compiled = liminal_jurisdiction::CrashPoint::all()
        .iter()
        .map(|point| point.name().to_owned())
        .collect::<BTreeSet<_>>();
    let pinned = pin
        .compatibility
        .crash_points
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    ensure!(
        compiled == pinned,
        "ADR-0023 §3 compatibility surface changed; escalate (LIM-WAR-0014): the compiled crash \
         points are {compiled:?}, the pin holds {pinned:?}"
    );
    Ok(())
}

/// Step 9: open the copy of `pin` under `cache`, materializing it under an
/// exclusive lock when it is absent, then verify it in full under a shared
/// lock. A copy that fails verification is never repaired in place.
fn dormant_open_copy(
    live: &Utf8Path,
    pin: &DormantPin,
    cache: &Utf8Path,
) -> Result<DormantBaseline> {
    dormant_refuse_cache_inside_checkout(live, cache)?;
    fs::create_dir_all(cache)
        .with_context(|| format!("create the dormant baseline cache {cache}"))?;
    // Two locks, so a build never queues behind long-lived readers: flock lets
    // new shared holders in ahead of a waiting exclusive request, so a single
    // lock would keep a process that waits during a cold build blocked until
    // no baseline is open anywhere. `.build.lock` serializes builds only;
    // `.lock` is held shared by every open baseline and is reserved for a
    // future in-place rebuild, which would take it exclusively.
    let open_lock = |name: &str| -> Result<(fs::File, Utf8PathBuf)> {
        let path = cache.join(name);
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("open {path}"))?;
        Ok((file, path))
    };
    let root = cache.join(&pin.commit);
    if !dormant_exists(&root)? {
        let (build, build_path) = open_lock(".build.lock")?;
        build
            .lock()
            .with_context(|| format!("lock {build_path} exclusively"))?;
        // Another process may have built it while this one waited.
        if !dormant_exists(&root)? {
            dormant_materialize(live, pin, cache, &root)
                .with_context(|| format!("build the dormant baseline copy {root}"))?;
        }
        build
            .unlock()
            .with_context(|| format!("unlock {build_path}"))?;
    }
    let (lock, lock_path) = open_lock(".lock")?;
    lock.lock_shared()
        .with_context(|| format!("lock {lock_path} shared"))?;
    dormant_verify_copy(&root, pin).with_context(|| {
        format!(
            "the dormant baseline copy {root} is refused; it is never repaired in place: delete \
             it to rebuild it from git objects"
        )
    })?;
    Ok(DormantBaseline {
        root,
        pin: pin.clone(),
        _shared: lock,
    })
}

/// Build the copy in a temporary directory and rename it into place only
/// once it verifies; the temporary directory goes on any failure. The caller
/// holds the cache's lock exclusively, so any older temporary is stale.
fn dormant_materialize(
    live: &Utf8Path,
    pin: &DormantPin,
    cache: &Utf8Path,
    root: &Utf8Path,
) -> Result<()> {
    for entry in fs::read_dir(cache).with_context(|| format!("list {cache}"))? {
        let entry = entry?;
        if entry.file_name().as_encoded_bytes().starts_with(b".tmp-") {
            fs::remove_dir_all(entry.path())
                .with_context(|| format!("remove a stale build in {cache}"))?;
        }
    }
    let staging = cache.join(format!(".tmp-{}-{}", pin.commit, std::process::id()));
    let built = dormant_build_copy(live, pin, cache, &staging).and_then(|()| {
        fs::rename(&staging, root).with_context(|| format!("move the verified copy to {root}"))
    });
    if built.is_err() && dormant_exists(&staging).unwrap_or(true) {
        // Best effort: the build already failed, and its error is the one
        // worth reporting. A leftover is removed by the next build.
        let _ = fs::remove_dir_all(&staging);
    }
    built
}

/// verdict §3.2 construction, steps 1-7: steps 1-6 build the copy, and its
/// T' and C' must be the record's; step 7 is the verification every later
/// open repeats.
fn dormant_build_copy(
    live: &Utf8Path,
    pin: &DormantPin,
    cache: &Utf8Path,
    staging: &Utf8Path,
) -> Result<()> {
    let (pruned, commit) = dormant_construct(live, &pin.commit, &pin.tree, cache, staging)?;
    ensure!(
        pruned == pin.materialization.pruned_tree,
        "pruned tree: {} without {DORMANT_EXCLUDED} is {pruned}, the record says {}",
        pin.tree,
        pin.materialization.pruned_tree
    );
    ensure!(
        commit == pin.materialization.commit,
        "materialized commit: C' of {pruned} is {commit}, the record says {}",
        pin.materialization.commit
    );
    dormant_verify_copy(staging, pin)
}

/// verdict §3.2 steps 1-6 for commit `commit` with tree `tree`: build the
/// held-out-free copy in `staging` and return (T', C'). Shared by every open
/// and by the pin writer, which records what it returns.
fn dormant_construct(
    live: &Utf8Path,
    commit: &str,
    tree: &str,
    cache: &Utf8Path,
    staging: &Utf8Path,
) -> Result<(String, String)> {
    // 1. An empty repository: no template, so no hooks and no excludes.
    dormant_git_text(
        cache,
        &[
            "init",
            "--quiet",
            "--template=",
            "--object-format=sha1",
            "--initial-branch=dormant",
            staging.as_str(),
        ],
    )?;
    // 2. Every object but the two new trees and C' is borrowed from the live
    //    repository; nothing is copied.
    let objects = dormant_git_common_dir(live)?.join("objects");
    fs::write(
        staging.join(".git/objects/info/alternates"),
        format!("{objects}\n"),
    )
    .with_context(|| format!("point {staging} at {objects}"))?;
    // 3. T', written into the copy's own store.
    let pruned = dormant_pruned_tree(live, tree, staging)?;
    // T' holds no corpora, so listing it whole names no held-out file; a
    // locked name elsewhere is refused before any byte reaches the disk.
    let names = dormant_git_bytes(staging, &["ls-tree", "-r", "-z", "--name-only", &pruned])?;
    for name in names
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
    {
        let name = String::from_utf8_lossy(name);
        ensure!(
            !is_locked_acceptance_path(&name),
            "the pruned tree names a locked path {name}; nothing was materialized"
        );
    }
    // 4. C': no parent, fixed identity and date, no signature.
    let message =
        format!("dormant HAQP baseline {commit} (tree {tree}) without {DORMANT_EXCLUDED}");
    let mut command = dormant_git_command(staging);
    command
        .args(["commit-tree", "--no-gpg-sign", "-m", &message, &pruned])
        .envs(DORMANT_IDENTITY);
    let output = dormant_run(command, None).context("run git commit-tree")?;
    ensure!(
        output.status.success(),
        "git commit-tree failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let made = String::from_utf8(output.stdout)?.trim().to_owned();
    // 5 and 6. The working tree and index of T', and HEAD detached at C'.
    dormant_git_text(staging, &["read-tree", "--reset", "-u", &pruned])?;
    dormant_git_text(staging, &["update-ref", "--no-deref", "HEAD", &made])?;
    Ok((pruned, made))
}

/// One entry of a one-level `ls-tree -z` listing. The name stays bytes: it is
/// handed back to `mktree` exactly as git printed it.
struct DormantTreeEntry {
    mode: String,
    kind: String,
    oid: String,
    name: Vec<u8>,
}

/// One level of `tree`, never more.
fn dormant_tree_entries(live: &Utf8Path, tree: &str) -> Result<Vec<DormantTreeEntry>> {
    let listing = dormant_git_bytes(live, &["ls-tree", "-z", tree])?;
    listing
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            let tab = record
                .iter()
                .position(|byte| *byte == b'\t')
                .with_context(|| format!("ls-tree {tree}: an entry has no name"))?;
            let meta = std::str::from_utf8(&record[..tab])?;
            let mut fields = meta.split(' ');
            let (Some(mode), Some(kind), Some(oid), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                bail!("ls-tree {tree}: malformed entry {meta:?}");
            };
            Ok(DormantTreeEntry {
                mode: mode.to_owned(),
                kind: kind.to_owned(),
                oid: oid.to_owned(),
                name: record[tab + 1..].to_vec(),
            })
        })
        .collect()
}

/// `mktree -z` of `entries` in `store`'s object store; the new tree's id.
fn dormant_mktree(store: &Utf8Path, entries: &[DormantTreeEntry]) -> Result<String> {
    let mut input = Vec::new();
    for entry in entries {
        input
            .extend_from_slice(format!("{} {} {}\t", entry.mode, entry.kind, entry.oid).as_bytes());
        input.extend_from_slice(&entry.name);
        input.push(0);
    }
    let stdout = dormant_git_checked(store, &["mktree", "-z"], Some(&input))?;
    Ok(String::from_utf8(stdout)?.trim().to_owned())
}

/// T' (verdict §3.2 step 3): `tree` with its `conformance/corpora` entry
/// dropped. Only the root tree and the `conformance` tree are listed, one
/// level each; the `corpora` tree's id is seen and never opened.
fn dormant_pruned_tree(live: &Utf8Path, tree: &str, store: &Utf8Path) -> Result<String> {
    let root = dormant_tree_entries(live, tree)?;
    let conformance = root
        .iter()
        .filter(|entry| entry.name == b"conformance")
        .collect::<Vec<_>>();
    let [conformance] = conformance.as_slice() else {
        bail!("tree {tree} has no single conformance entry to prune");
    };
    ensure!(
        conformance.kind == "tree",
        "tree {tree}: conformance is a {}, not a tree",
        conformance.kind
    );
    let (excluded, kept): (Vec<_>, Vec<_>) = dormant_tree_entries(live, &conformance.oid)?
        .into_iter()
        .partition(|entry| entry.name == b"corpora");
    let found = excluded
        .iter()
        .map(|entry| entry.kind.as_str())
        .collect::<Vec<_>>();
    ensure!(
        matches!(found.as_slice(), ["tree"]),
        "tree {tree}: {DORMANT_EXCLUDED} must be exactly one tree to exclude, found {}",
        if found.is_empty() {
            "none".to_owned()
        } else {
            found.join(", ")
        }
    );
    let pruned_conformance = dormant_mktree(store, &kept)?;
    let entries = root
        .into_iter()
        .map(|entry| {
            if entry.name == b"conformance" {
                DormantTreeEntry {
                    oid: pruned_conformance.clone(),
                    ..entry
                }
            } else {
                entry
            }
        })
        .collect::<Vec<_>>();
    dormant_mktree(store, &entries)
}

/// What the content manifest of a baseline copy measured.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DormantManifest {
    files: u64,
    executables: u64,
    bytes: u64,
    digest: String,
}

/// Verify a copy (verdict §3.2, on every open). Content is hashed rather than
/// trusted to git's stat data, and the walk of the disk is checked against the
/// index rather than against git's view of the disk.
fn dormant_verify_copy(root: &Utf8Path, pin: &DormantPin) -> Result<()> {
    let meta = fs::symlink_metadata(root).with_context(|| format!("inspect {root}"))?;
    ensure!(
        meta.is_dir(),
        "baseline copy {root} is not a directory (a symlink is not a copy)"
    );
    dormant_verify_copy_commit(root, pin)?;
    ensure!(
        !dormant_exists(root.join(DORMANT_EXCLUDED))?,
        "baseline copy {root} holds {DORMANT_EXCLUDED}; the copy never holds the locked corpus"
    );
    let indexed = dormant_index_paths(root)?;
    ensure!(
        dormant_git_answers(root, &["diff-index", "--cached", "--quiet", "HEAD"])?,
        "baseline copy {root} index differs from its commit"
    );
    dormant_check_disk_against_index(root, &indexed)?;
    let measured = dormant_manifest(root, &indexed)?;
    dormant_compare_manifest(root, &measured, &pin.materialization)?;
    dormant_check_copy_status(root)
}

/// HEAD is C', and the object under C' is a parentless commit of T'.
fn dormant_verify_copy_commit(root: &Utf8Path, pin: &DormantPin) -> Result<()> {
    let expected = &pin.materialization.commit;
    let head = dormant_git_output(root, &["rev-parse", "--verify", "--quiet", "HEAD"], None)?;
    let head = String::from_utf8_lossy(&head.stdout).trim().to_owned();
    ensure!(
        &head == expected,
        "baseline copy {root}: HEAD is {head:?}, not the pinned materialized commit {expected}"
    );
    let object = String::from_utf8(dormant_git_bytes(root, &["cat-file", "commit", expected])?)
        .with_context(|| format!("commit {expected} is not UTF-8"))?;
    let headers = object.split("\n\n").next().unwrap_or_default();
    ensure!(
        !headers.lines().any(|line| line.starts_with("parent ")),
        "baseline copy {root}: commit {expected} has a parent; the materialized baseline \
         carries no history"
    );
    let tree = headers
        .lines()
        .find_map(|line| line.strip_prefix("tree "))
        .unwrap_or_default();
    ensure!(
        tree == pin.materialization.pruned_tree,
        "baseline copy {root}: commit {expected} records tree {tree}, not the pinned pruned \
         tree {}",
        pin.materialization.pruned_tree
    );
    Ok(())
}

/// Every index path: no locked name, regular files only, no conflict stage.
fn dormant_index_paths(root: &Utf8Path) -> Result<BTreeSet<String>> {
    let listing = dormant_git_bytes(root, &["ls-files", "-s", "-z"])?;
    let mut paths = BTreeSet::new();
    for record in listing
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        let record = std::str::from_utf8(record)
            .with_context(|| format!("baseline copy {root} index holds a non-UTF-8 path"))?;
        let (meta, path) = record
            .split_once('\t')
            .with_context(|| format!("baseline copy {root}: malformed index entry {record:?}"))?;
        ensure!(
            !is_locked_acceptance_path(path),
            "baseline copy {root} index names a locked path {path}"
        );
        let fields = meta.split(' ').collect::<Vec<_>>();
        ensure!(
            matches!(fields.as_slice(), ["100644" | "100755", _, "0"]),
            "baseline copy {root} index holds {path} as {meta:?}; a baseline holds regular \
             files only, unconflicted"
        );
        paths.insert(path.to_owned());
    }
    Ok(paths)
}

/// Walk the disk, not git's view of it: no symlink or special file, no file
/// outside the index, every indexed file present, and no directory that holds
/// no indexed file. Top-level `.git` and `target/` are not the copy's tree.
fn dormant_check_disk_against_index(root: &Utf8Path, indexed: &BTreeSet<String>) -> Result<()> {
    let mut files = BTreeSet::new();
    let mut dirs = BTreeSet::new();
    let mut pending = vec![String::new()];
    while let Some(relative) = pending.pop() {
        let dir = root.join(&relative);
        for entry in fs::read_dir(&dir).with_context(|| format!("list {dir}"))? {
            let entry = entry?;
            let name = entry.file_name().into_string().map_err(|name| {
                anyhow::anyhow!(
                    "baseline copy {root} holds a non-UTF-8 name {}",
                    name.display()
                )
            })?;
            let path = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            let kind = entry.file_type()?;
            if relative.is_empty() && kind.is_dir() && (name == ".git" || name == "target") {
                continue;
            }
            if kind.is_dir() {
                dirs.insert(path.clone());
                pending.push(path);
            } else if kind.is_file() {
                files.insert(path);
            } else {
                bail!(
                    "baseline copy {root} holds a symlink or special file at {path}; a baseline \
                     holds regular files only"
                );
            }
        }
    }
    let outside = files.difference(indexed).collect::<Vec<_>>();
    ensure!(
        outside.is_empty(),
        "baseline copy {root} holds files outside its index: {outside:?}"
    );
    let missing = indexed.difference(&files).collect::<Vec<_>>();
    ensure!(
        missing.is_empty(),
        "baseline copy {root} is missing indexed files: {missing:?}"
    );
    let needed = indexed
        .iter()
        .flat_map(|path| {
            path.match_indices('/')
                .map(|(at, _)| path[..at].to_owned())
                .collect::<Vec<_>>()
        })
        .collect::<BTreeSet<_>>();
    let empty = dirs.difference(&needed).collect::<Vec<_>>();
    ensure!(
        empty.is_empty(),
        "baseline copy {root} holds directories with no indexed file: {empty:?}"
    );
    Ok(())
}

/// The content manifest: BLAKE3 over the path-sorted lines `mode size blake3
/// path`, hashing each file's bytes as they are on disk.
fn dormant_manifest(root: &Utf8Path, indexed: &BTreeSet<String>) -> Result<DormantManifest> {
    let mut lines = String::new();
    let mut measured = DormantManifest {
        files: 0,
        executables: 0,
        bytes: 0,
        digest: String::new(),
    };
    for path in indexed {
        let full = root.join(path);
        let mut file = fs::File::open(&full).with_context(|| format!("open {full}"))?;
        let executable = file.metadata()?.permissions().mode() & 0o100 != 0;
        let mut hasher = blake3::Hasher::new();
        let size = std::io::copy(&mut file, &mut hasher).with_context(|| format!("read {full}"))?;
        let mode = if executable { "100755" } else { "100644" };
        writeln!(lines, "{mode} {size} {} {path}", hasher.finalize().to_hex())?;
        measured.files += 1;
        measured.executables += u64::from(executable);
        measured.bytes += size;
    }
    measured.digest = blake3::hash(lines.as_bytes()).to_hex().to_string();
    Ok(measured)
}

fn dormant_compare_manifest(
    root: &Utf8Path,
    measured: &DormantManifest,
    pinned: &DormantPinMaterialization,
) -> Result<()> {
    ensure!(
        measured.files == pinned.files,
        "baseline copy {root} holds {} files, the record says {}",
        measured.files,
        pinned.files
    );
    ensure!(
        measured.executables == pinned.executables,
        "baseline copy {root} holds {} executable files, the record says {}",
        measured.executables,
        pinned.executables
    );
    ensure!(
        measured.bytes == pinned.bytes,
        "baseline copy {root} holds {} bytes, the record says {}",
        measured.bytes,
        pinned.bytes
    );
    ensure!(
        measured.digest == pinned.manifest_blake3,
        "baseline copy {root} content manifest {} differs from the record's {}: some file's bytes \
         changed (content is hashed, not stat data)",
        measured.digest,
        pinned.manifest_blake3
    );
    Ok(())
}

/// git's own view, untracked and ignored files included, must be clean except
/// for the top-level `target/` that builds of P write.
fn dormant_check_copy_status(root: &Utf8Path) -> Result<()> {
    let status = dormant_git_bytes(
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignored=matching",
        ],
    )?;
    let mut records = status
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let mut unexpected = Vec::new();
    while let Some(record) = records.next() {
        let record = String::from_utf8_lossy(record).into_owned();
        let code = record.get(..2).unwrap_or_default();
        if code.contains(['R', 'C']) {
            // A rename or copy carries its origin as the next record.
            records.next();
        }
        let path = record.get(3..).unwrap_or_default();
        let build_output = matches!(code, "!!" | "??") && path.starts_with("target/");
        if !build_output {
            unexpected.push(record);
        }
    }
    ensure!(
        unexpected.is_empty(),
        "baseline copy {root} working tree differs from its index: {unexpected:?}"
    );
    Ok(())
}

/// Byte-exact canary replay (verdict §3.4 step 5): the replay must equal the
/// recorded evidence byte for byte, which is strictly stronger than comparing
/// parsed records. A mismatch names the first canary that differs, or says
/// that every record parses equal and only the bytes moved.
pub fn dormant_canary_replay_matches(replayed: &[u8], recorded: &[u8]) -> Result<()> {
    if replayed == recorded {
        return Ok(());
    }
    let replay: Vec<serde_json::Value> =
        serde_json::from_slice(replayed).context("the canary replay is not a JSON array")?;
    let record: Vec<serde_json::Value> = serde_json::from_slice(recorded)
        .context("the recorded canary evidence is not a JSON array")?;
    for index in 0..replay.len().max(record.len()) {
        let (replayed_row, recorded_row) = (replay.get(index), record.get(index));
        if replayed_row != recorded_row {
            let id = recorded_row
                .or(replayed_row)
                .and_then(|row| row.get("id"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("<no id>");
            bail!(
                "canary replay differs from the recorded evidence at canary {id} (row {}); the \
                 dormant baseline must replay its committed canaries exactly",
                index + 1
            );
        }
    }
    let offset = replayed
        .iter()
        .zip(recorded)
        .position(|(left, right)| left != right)
        .unwrap_or_else(|| replayed.len().min(recorded.len()));
    bail!(
        "canary replay differs from the recorded evidence at byte {offset} although every canary \
         record parses equal: the committed bytes, not their parse, are what the pin froze"
    )
}

/// Where the pin record lives (verdict §3.1). It is read at run time, so the
/// code that opens a baseline does not depend on the record existing.
pub const DORMANT_PIN_RECORD_PATH: &str = "verification/assurance/haqp-dormant-baseline.json";

/// The compiled second key (verdict §3.1). Brian chose P on 2026-10-20 (stage
/// index, S0 step 3). A re-pin changes both this and the record, so neither can
/// move the baseline alone.
pub const DORMANT_AUTHORITY: Authority<'static> = Authority {
    commit: "68b629c82ddd54988d24187c7174f7beee3610f8",
    packet_blake3: "534b97436ea6dd97f14bcc359918e9a4068d7dbd3fa7047c3b237dbcc1aab7b6",
    packet_typed_digest: "3f946eca82139f2c8468a19f2db775487ba8a47c1105db719309f73bb1c3c297",
};

/// The packet state the dormant baseline freezes (ADR-0023 §3, §5).
const DORMANT_PACKET_STATE: [(&str, &str); 4] = [
    ("status", "proposed"),
    ("ratification", "unratified"),
    ("qualification_state", "not-run"),
    ("qualification_stage", "1a"),
];

/// The committed pin record of the checkout at `live`.
pub fn dormant_read_pin(live: &Utf8Path) -> Result<DormantPin> {
    let path = live.join(DORMANT_PIN_RECORD_PATH);
    let bytes = fs::read(&path).with_context(|| {
        format!("read the dormant pin record {path}; `haq baseline pin` writes it")
    })?;
    dormant_parse_pin(&bytes).with_context(|| format!("parse {path}"))
}

fn dormant_process_env() -> DormantEnv {
    std::env::vars_os().collect()
}

/// Open the committed pin's baseline with the compiled authority, building
/// the copy if it is absent (verdict §3.3).
pub fn baseline_open(live: &Utf8Path) -> Result<DormantBaseline> {
    let pin = dormant_read_pin(live)?;
    let env = dormant_process_env();
    let cache = dormant_cache_dir(live, &env)?;
    dormant_open_for_gate(live, &pin, &DORMANT_AUTHORITY, &cache, &env)
}

/// P's binaries that tests run inside the baseline copy, each built with the
/// exact argv of the code that runs it (verdict §4):
/// - `verify_crash_replay` does `cargo run -q -p liminal-conformance --bin
///   crash-evidence`;
/// - that binary's harness, `ensure_built_this_run` in
///   `conformance/src/harness.rs`, does `cargo build --quiet --workspace
///   --all-features --bin lim-toy`.
///
/// Built once here, before any test, those commands find every unit fresh and
/// compile and link nothing. A link inside a test is what failed with "Text
/// file busy" when another test was executing the binary it replaced. Cargo
/// still rewrites a fresh binary in `target/` when `build.build-dir` sits on
/// another filesystem, since it then copies where it would hard-link, so
/// `verify_crash_replay` also runs one replay per process at a time.
///
/// First, `cargo fetch --locked` downloads every package the copy's own
/// `Cargo.lock` names, for every platform. Tests later read the copy's
/// metadata with `--offline` (vstd admission), and a build downloads only
/// what it compiles: once the live lockfile moves past a version the pin
/// still names (`bit-set 0.8.0`, a dev-dependency), nothing else fetches it.
const DORMANT_PREBUILDS: [&[&str]; 3] = [
    &["fetch", "--locked"],
    &[
        "build",
        "-q",
        "-p",
        "liminal-conformance",
        "--bin",
        "crash-evidence",
    ],
    &[
        "build",
        "--quiet",
        "--workspace",
        "--all-features",
        "--bin",
        "lim-toy",
    ],
];

/// `haq baseline prepare`: open, and so build and verify, the baseline copy,
/// then fetch its packages and build P's binaries in it with P's toolchain into the copy's own
/// `target/`, the one untracked path its verification admits.
pub fn baseline_prepare(live: &Utf8Path) -> Result<()> {
    let baseline = baseline_open(live)?;
    let root = baseline.dormant_root();
    for args in DORMANT_PREBUILDS {
        let command = format!("cargo {}", args.join(" "));
        // The same environment `verify_crash_replay` gives its replay: the
        // rustup proxy's RUSTUP_TOOLCHAIN would outrank P's
        // rust-toolchain.toml, and the target is the copy's own.
        let status = Command::new("cargo")
            .current_dir(root)
            .env_remove("RUSTUP_TOOLCHAIN")
            .env("CARGO_TARGET_DIR", root.join("target"))
            .args(args)
            .stdin(Stdio::null())
            .status()
            .with_context(|| format!("run `{command}` in {root}"))?;
        ensure!(
            status.success(),
            "`{command}` failed in the dormant baseline {root} ({status})"
        );
    }
    // A build that wrote anywhere but `target/` (a rewritten Cargo.lock, say)
    // would leave a copy every later open refuses; say so now.
    dormant_verify_copy(root, baseline.dormant_pin()).with_context(|| {
        format!("the dormant baseline copy {root} no longer verifies after building P's binaries")
    })?;
    println!(
        "dormant baseline {} ready at {}",
        baseline.dormant_pin().commit,
        baseline.dormant_root()
    );
    Ok(())
}

/// `haq baseline show`: the committed pin and where its copy lives.
pub fn baseline_show(live: &Utf8Path) -> Result<()> {
    let pin = dormant_read_pin(live)?;
    let cache = dormant_cache_dir(live, &dormant_process_env())?;
    let root = cache.join(&pin.commit);
    let made = &pin.materialization;
    println!(
        "pin {} (tree {})\npacket blake3 {}\ncopy T' {} C' {}: {} files, {} executables, {} bytes, \
         manifest {}\ncache {root} ({})",
        pin.commit,
        pin.tree,
        pin.packet.blake3,
        made.pruned_tree,
        made.commit,
        made.files,
        made.executables,
        made.bytes,
        made.manifest_blake3,
        if dormant_exists(&root)? {
            "present"
        } else {
            "absent"
        }
    );
    Ok(())
}

/// The dormant inventory gate's body: every check judges the baseline copy,
/// and only the held-out alias scan reads the live checkout (verdict §3.4).
pub fn dormant_inventory(live: &Utf8Path, baseline: &DormantBaseline) -> Result<()> {
    super::verify_inventory_repo(baseline.dormant_root(), live)
}

/// Replay every canary at the baseline copy and require the replay to be
/// byte-identical to the copy's committed `canaries.json` (verdict §3.4).
/// Tracked evidence is never written; the replay bytes are returned.
pub fn dormant_canaries(live: &Utf8Path, baseline: &DormantBaseline) -> Result<Vec<u8>> {
    dormant_inventory(live, baseline)?;
    let root = baseline.dormant_root();
    let packet = super::read_packet(root)?;
    let markdown = fs::read_to_string(root.join("docs/execution/phase1-suite-review.md"))
        .with_context(|| format!("read the review markdown in {root}"))?;
    let records = super::run_canary_suite(root, &packet, &markdown)?;
    let replay = serde_json::to_vec_pretty(&records)?;
    let recorded_path = root.join("conformance/haqp/evidence/canaries.json");
    let recorded = fs::read(&recorded_path).with_context(|| format!("read {recorded_path}"))?;
    dormant_canary_replay_matches(&replay, &recorded)?;
    Ok(replay)
}

/// Where the dormant gates write their reports, relative to the live checkout
/// (verdict §3.4). It is build output under `target/`: while HAQP is dormant
/// no gate writes `conformance/haqp/evidence`, which is frozen at the pin.
pub const DORMANT_REPORT_DIR: &str = "target/haqp/dormant";

/// The dormant inventory gate's report, under [`DORMANT_REPORT_DIR`].
pub const DORMANT_INVENTORY_REPORT: &str = "inventory.json";

/// The dormant canaries gate's replay, under [`DORMANT_REPORT_DIR`].
pub const DORMANT_CANARIES_REPORT: &str = "canaries.json";

/// Schema tag every dormant inventory report carries.
pub const DORMANT_INVENTORY_REPORT_SCHEMA: &str = "liminal-haqp-dormant-inventory-v1";

/// What the dormant inventory gate judged, and its verdict (verdict §3.4). It
/// holds object ids and digests only, never a filesystem path, so every
/// checkout that judges one pin writes the same bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormantInventoryReport {
    /// Always [`DORMANT_INVENTORY_REPORT_SCHEMA`].
    pub schema: String,
    /// The decisions the gate runs under.
    pub authority: Vec<String>,
    /// The pinned commit P.
    pub commit: String,
    /// P's root tree T.
    pub tree: String,
    /// Packet v2 at P, by id and digest.
    pub packet: DormantReportPacket,
    /// The content manifest of the verified copy of P.
    pub manifest_blake3: String,
    /// `passed`: a refused gate writes no report.
    pub verdict: String,
}

/// Packet v2's identity in a dormant report: the pin's fields without the path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DormantReportPacket {
    /// The packet's blob id at P.
    pub blob: String,
    /// SHA-256 of the packet's bytes.
    pub sha256: String,
    /// BLAKE3 of the packet's bytes.
    pub blake3: String,
    /// `packet_digest` of the parsed packet.
    pub typed_digest: String,
}

/// Run the dormant inventory at `baseline` and return its report's bytes.
/// Every value comes from the pin the open path has just bound to git objects,
/// HEAD's frozen surface and the verified copy.
pub fn dormant_inventory_report(live: &Utf8Path, baseline: &DormantBaseline) -> Result<Vec<u8>> {
    dormant_inventory(live, baseline)?;
    let pin = baseline.dormant_pin();
    let report = DormantInventoryReport {
        schema: DORMANT_INVENTORY_REPORT_SCHEMA.to_owned(),
        authority: vec!["ADR-0023 §3".to_owned(), "LIM-SAS-RQ-020".to_owned()],
        commit: pin.commit.clone(),
        tree: pin.tree.clone(),
        packet: DormantReportPacket {
            blob: pin.packet.blob.clone(),
            sha256: pin.packet.sha256.clone(),
            blake3: pin.packet.blake3.clone(),
            typed_digest: pin.packet.typed_digest.clone(),
        },
        manifest_blake3: pin.materialization.manifest_blake3.clone(),
        verdict: "passed".to_owned(),
    };
    let mut bytes = serde_json::to_vec_pretty(&report)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// A dormant gate's report path in the live checkout.
pub fn dormant_report_path(live: &Utf8Path, name: &str) -> Utf8PathBuf {
    live.join(DORMANT_REPORT_DIR).join(name)
}

/// A staging file for one write of a report, shared with no other writer:
/// the process id keeps processes apart and a sequence number keeps the
/// threads of one process apart, so no writer renames another's file away.
fn dormant_staging_path(dir: &Utf8Path, name: &str) -> Utf8PathBuf {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".{name}.{}.{sequence}.tmp", std::process::id()))
}

/// Write a report whole: into a staging sibling of its own first, then
/// renamed over the old one, so a reader never sees half a report.
fn dormant_write_report(live: &Utf8Path, name: &str, bytes: &[u8]) -> Result<Utf8PathBuf> {
    let path = dormant_report_path(live, name);
    let dir = path
        .parent()
        .with_context(|| format!("{path} has no parent"))?;
    fs::create_dir_all(dir).with_context(|| format!("create {dir}"))?;
    let staging = dormant_staging_path(dir, name);
    let published = fs::write(&staging, bytes)
        .with_context(|| format!("write {staging}"))
        .and_then(|()| {
            fs::rename(&staging, &path).with_context(|| format!("move {staging} to {path}"))
        });
    if published.is_err() {
        // The staging file is this write's alone, so a failed publish removes
        // it; the publish error is the one returned.
        let _ = fs::remove_file(&staging);
    }
    published.map(|()| path)
}

/// Remove a report a refused run leaves stale, so the file stands only for a
/// run that passed.
fn dormant_withdraw_report(live: &Utf8Path, name: &str) -> Result<()> {
    let path = dormant_report_path(live, name);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("remove the stale report {path}")),
    }
}

/// Publish a gate's outcome: a pass writes its report, a refusal withdraws
/// the old one and returns the refusal.
fn dormant_publish_report(
    live: &Utf8Path,
    name: &str,
    outcome: Result<Vec<u8>>,
) -> Result<(Utf8PathBuf, Vec<u8>)> {
    match outcome {
        Ok(bytes) => Ok((dormant_write_report(live, name, &bytes)?, bytes)),
        Err(refusal) => {
            if let Err(error) = dormant_withdraw_report(live, name) {
                return Err(refusal.context(format!("{error:#}")));
            }
            Err(refusal)
        }
    }
}

/// `haq verify-inventory` (ADR-0023 §3, LIM-SAS-RQ-020): the inventory gate
/// at the pinned dormant baseline. The committed pin is opened with the
/// compiled authority, every check judges the verified copy of P, and only the
/// held-out alias scan reads the live checkout. A pass writes
/// [`DORMANT_INVENTORY_REPORT`] under [`DORMANT_REPORT_DIR`].
pub fn verify_dormant_inventory(live: &Utf8Path) -> Result<()> {
    let outcome =
        baseline_open(live).and_then(|baseline| dormant_inventory_report(live, &baseline));
    let (path, _) = dormant_publish_report(live, DORMANT_INVENTORY_REPORT, outcome)?;
    println!("dormant inventory passed at the pinned baseline; report {path}");
    Ok(())
}

/// `haq run-canaries` (ADR-0023 §3, LIM-SAS-RQ-020): every canary replayed at
/// the pinned dormant baseline, byte for byte against P's committed
/// `canaries.json`. A mismatch names the first canary that differs. The
/// replay is written to [`DORMANT_CANARIES_REPORT`] under
/// [`DORMANT_REPORT_DIR`]; tracked evidence is never written.
pub fn run_dormant_canaries(live: &Utf8Path) -> Result<()> {
    let outcome = baseline_open(live).and_then(|baseline| dormant_canaries(live, &baseline));
    let (path, replay) = dormant_publish_report(live, DORMANT_CANARIES_REPORT, outcome)?;
    let count = serde_json::from_slice::<Vec<serde_json::Value>>(&replay)?.len();
    println!(
        "all {count} canaries replayed byte for byte at the pinned baseline; replay {path}; \
         blake3={}",
        blake3::hash(&replay).to_hex()
    );
    Ok(())
}

/// The receipt a pin is bound to: a clean, passing merge run of P that ran
/// the inventory and canaries gates live.
fn dormant_check_receipt(live: &Utf8Path, commit: &str, receipt: &str) -> Result<String> {
    let path = live.join(receipt);
    let bytes = fs::read(&path).with_context(|| format!("read the receipt {path}"))?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).with_context(|| format!("parse the receipt {path}"))?;
    let field = |key: &str| value.get(key).cloned().unwrap_or(serde_json::Value::Null);
    ensure!(
        field("source_commit") == commit,
        "the receipt {receipt} is for {}, not the pin {commit}",
        field("source_commit")
    );
    ensure!(
        field("source_dirty") == serde_json::Value::Bool(false),
        "the receipt {receipt} records a dirty source; the pin needs a clean run"
    );
    ensure!(
        field("state") == "passed",
        "the receipt {receipt} did not pass: state {}",
        field("state")
    );
    ensure!(
        field("profile") == "merge",
        "the receipt {receipt} is not a merge-profile run"
    );
    let commands = value
        .get("commands")
        .and_then(serde_json::Value::as_array)
        .with_context(|| format!("the receipt {receipt} lists no commands"))?;
    for gate in ["inventory", "canaries"] {
        ensure!(
            commands.iter().any(|command| {
                command.get("id") == Some(&serde_json::Value::from(gate))
                    && command.get("state") == Some(&serde_json::Value::from("passed"))
            }),
            "the receipt {receipt} has no passing {gate} gate run live at the pin"
        );
    }
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

/// Measure T', C' and the manifest of `commit` by building the copy once in a
/// scratch directory under `cache`, with the same code every open uses.
fn dormant_measure_materialization(
    live: &Utf8Path,
    commit: &str,
    tree: &str,
    cache: &Utf8Path,
) -> Result<DormantPinMaterialization> {
    fs::create_dir_all(cache).with_context(|| format!("create {cache}"))?;
    let staging = cache.join(format!(".tmp-measure-{commit}-{}", std::process::id()));
    let measured =
        dormant_construct(live, commit, tree, cache, &staging).and_then(|(pruned_tree, made)| {
            let indexed = dormant_index_paths(&staging)?;
            let manifest = dormant_manifest(&staging, &indexed)?;
            Ok(DormantPinMaterialization {
                pruned_tree,
                commit: made,
                files: manifest.files,
                executables: manifest.executables,
                bytes: manifest.bytes,
                manifest_blake3: manifest.digest,
            })
        });
    if dormant_exists(&staging)? {
        fs::remove_dir_all(&staging).with_context(|| format!("remove {staging}"))?;
    }
    measured
}

/// Every field of the pin record for `commit`, derived from git objects, the
/// receipt and the compiled crash points; the copy is built once in scratch
/// to measure T', C' and the manifest. Nothing is written.
pub fn dormant_derive_pin(live: &Utf8Path, commit: &str, receipt: &str) -> Result<DormantPin> {
    let env = dormant_process_env();
    let attestation_sha256 = dormant_check_receipt(live, commit, receipt)?;
    let tree = dormant_git_text(
        live,
        &["rev-parse", "--verify", &format!("{commit}^{{tree}}")],
    )?;
    let spec = format!("{commit}:{DORMANT_PACKET_PATH}");
    let blob = dormant_git_text(live, &["rev-parse", "--verify", &spec])?;
    let bytes = dormant_git_bytes(live, &["cat-file", "blob", &blob])?;
    let packet: Packet = serde_json::from_slice(&bytes).with_context(|| format!("parse {spec}"))?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)?;
    for (key, expected) in DORMANT_PACKET_STATE {
        ensure!(
            value.get(key) == Some(&serde_json::Value::from(expected)),
            "{spec} has {key} {}, the dormant baseline freezes {expected:?}",
            value.get(key).cloned().unwrap_or(serde_json::Value::Null)
        );
    }
    let frozen = FROZEN_PATHS
        .iter()
        .map(|path| {
            dormant_git_text(
                live,
                &["rev-parse", "--verify", &format!("{commit}:{path}")],
            )
            .map(|oid| ((*path).to_owned(), oid))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let toolchain_spec = format!("{commit}:rust-toolchain.toml");
    let toolchain_text = String::from_utf8(dormant_git_bytes(
        live,
        &["cat-file", "blob", &toolchain_spec],
    )?)?;
    let toolchain = toml::from_str::<toml::Value>(&toolchain_text)?
        .get("toolchain")
        .and_then(|table| table.get("channel"))
        .and_then(toml::Value::as_str)
        .with_context(|| format!("{toolchain_spec} names no toolchain.channel"))?
        .to_owned();
    let mut crash_points = liminal_jurisdiction::CrashPoint::all()
        .iter()
        .map(|point| point.name().to_owned())
        .collect::<Vec<_>>();
    crash_points.sort();
    let cache = dormant_cache_dir(live, &env)?;
    let materialization = dormant_measure_materialization(live, commit, &tree, &cache)?;
    let pin = DormantPin {
        schema: DORMANT_PIN_SCHEMA.to_owned(),
        authority: vec![
            "ADR-0023 §3".to_owned(),
            "LIM-SAS-RQ-020".to_owned(),
            "LIM-WAR-0014 STAGE-001".to_owned(),
        ],
        object_format: DORMANT_OBJECT_FORMAT.to_owned(),
        commit: commit.to_owned(),
        tree,
        excluded: DORMANT_EXCLUDED.to_owned(),
        packet: DormantPinPacket {
            path: DORMANT_PACKET_PATH.to_owned(),
            blob,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            blake3: hex_digest(&bytes),
            typed_digest: packet_digest(&packet)?,
        },
        frozen,
        materialization,
        toolchain,
        compatibility: DormantPinCompatibility { crash_points },
        attestation: DormantPinAttestation {
            receipt: receipt.to_owned(),
            sha256: attestation_sha256,
        },
    };
    Ok(pin)
}

/// `haq baseline pin`: derive every field of the record for `commit` from git
/// objects, prove the dormant gates pass at the freshly built copy, and write
/// the record (verdict §3.1). It refuses to overwrite a record unless
/// `supersede` names the accepted ADR that re-pins.
pub fn baseline_pin(
    live: &Utf8Path,
    commit: &str,
    receipt: &str,
    supersede: Option<&str>,
) -> Result<DormantPin> {
    let env = dormant_process_env();
    refuse_git_redirection(&env)?;
    dormant_require_git_version(live)?;
    dormant_require_object_id("pin commit", commit)?;
    ensure!(
        commit == DORMANT_AUTHORITY.commit,
        "the compiled authority pins {}, not {commit}; a re-pin changes DORMANT_AUTHORITY first \
         (ADR-0023 §3)",
        DORMANT_AUTHORITY.commit
    );
    let record_path = live.join(DORMANT_PIN_RECORD_PATH);
    if dormant_exists(&record_path)? {
        let adr = supersede.with_context(|| {
            format!("{record_path} exists; a re-pin needs --supersede <ADR-NNNN>")
        })?;
        let number = adr
            .strip_prefix("ADR-")
            .filter(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()))
            .with_context(|| format!("--supersede must name an ADR as ADR-NNNN, got {adr:?}"))?;
        let accepted = fs::read_dir(live.join("docs/adr"))?
            .filter_map(Result::ok)
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{number}-"))
            });
        ensure!(
            accepted,
            "--supersede names {adr}, which docs/adr does not hold"
        );
    }
    let pin = dormant_derive_pin(live, commit, receipt)?;
    let cache = dormant_cache_dir(live, &env)?;
    let baseline = dormant_open_for_gate(live, &pin, &DORMANT_AUTHORITY, &cache, &env)?;
    dormant_canaries(live, &baseline)
        .context("the dormant gates must pass at the freshly built copy before it is pinned")?;
    drop(baseline);
    let mut text = serde_json::to_string_pretty(&pin)?;
    text.push('\n');
    fs::create_dir_all(record_path.parent().expect("record parent"))?;
    fs::write(&record_path, text).with_context(|| format!("write {record_path}"))?;
    Ok(pin)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::haq::CanaryEvidence;

    /// The fabricated tree every fixture starts from, besides packet v2. The
    /// corpora files are synthetic: nothing here reads, lists or hashes the
    /// real locked corpus. Every file is written by absolute path.
    const DORMANT_FIXTURE_FILES: [(&str, &str); 18] = [
        (".gitignore", "/target\n*.log\n"),
        ("rust-toolchain.toml", "[toolchain]\nchannel = \"1.97.1\"\n"),
        ("crates/demo/Cargo.toml", "[package]\nname = \"demo\"\n"),
        (
            "crates/demo/src/lib.rs",
            "pub fn demo() -> u8 {\n    1\n}\n",
        ),
        ("conformance/src/lib.rs", "pub fn harness() {}\n"),
        ("conformance/haqp/evidence/canaries.json", "[]"),
        (
            "conformance/corpora/heldout/case-1.md",
            "fabricated held-out case one\n",
        ),
        (
            "conformance/corpora/heldout/nested/case-2.md",
            "fabricated held-out case two\n",
        ),
        (
            "conformance/corpora/regression/seed-1.md",
            "fabricated regression seed\n",
        ),
        (
            "docs/execution/phase1-suite-review.md",
            "# fixture review\n",
        ),
        (
            "docs/execution/rulings/R-001-fixture.md",
            "fixture ruling\n",
        ),
        ("scripts/haqp_blind_review.py", "# fixture blind review\n"),
        (
            "scripts/haqp_campaign_clock.sh",
            "#!/bin/sh\n# fixture campaign clock\n",
        ),
        ("scripts/haqp_flip_packet.py", "# fixture flip\n"),
        (
            "scripts/haqp_fuzz_campaign.sh",
            "#!/bin/sh\n# fixture fuzz campaign\n",
        ),
        ("scripts/haqp_paths.py", "# fixture paths\n"),
        ("scripts/haqp_qualify.sh", "#!/bin/sh\n# fixture qualify\n"),
        ("scripts/haqp_scope_row.py", "# fixture scope row\n"),
    ];

    /// The verdict §3.1 record's crash points, which the compiled
    /// `CrashPoint::all()` must still name.
    const DORMANT_FIXTURE_CRASH_POINTS: [&str; 8] = [
        "ilrp/after_ack",
        "ilrp/after_external_apply",
        "ilrp/after_finalize_before_notify",
        "ilrp/after_intent_commit",
        "ilrp/before_ack",
        "ilrp/before_external_apply",
        "ilrp/before_finalize",
        "ilrp/before_intent_commit",
    ];

    /// One way to get a pin record wrong.
    type DormantPinEdit<'a> = &'a dyn Fn(&mut DormantPin);

    /// A scratch repository: P, then a HEAD that drifts outside the frozen
    /// surface the way the real tree did after the pin.
    struct DormantFixture {
        scratch: liminal_scratch::ScratchDir,
        live: Utf8PathBuf,
        pin_commit: String,
        /// P's files outside the locked subtree: exactly what a copy holds.
        files: BTreeSet<String>,
    }

    impl DormantFixture {
        /// A cache directory nothing has touched yet, beside the checkout.
        fn dormant_fresh_cache(&self, label: &str) -> Utf8PathBuf {
            self.scratch.path().join(format!("cache-{label}"))
        }
    }

    /// Sanitized git with a fixed identity, for building fixture history.
    fn dormant_fixture_git_raw(
        dir: &Utf8Path,
        args: &[&str],
        env: &[(&str, &str)],
        input: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut command = dormant_git_command(dir);
        command
            .args(args)
            .envs(DORMANT_IDENTITY)
            .envs(env.iter().copied());
        let output = dormant_run(command, input).expect("run fixture git");
        assert!(
            output.status.success(),
            "fixture git {args:?} in {dir} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    fn dormant_fixture_git(dir: &Utf8Path, args: &[&str]) -> String {
        String::from_utf8(dormant_fixture_git_raw(dir, args, &[], None))
            .expect("fixture git prints UTF-8")
            .trim()
            .to_owned()
    }

    fn dormant_fixture_write(root: &Utf8Path, relative: &str, contents: &[u8]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("fixture path has a parent"))
            .expect("create fixture directories");
        fs::write(&path, contents).expect("write fixture file");
    }

    fn dormant_fixture_commit(live: &Utf8Path, message: &str) {
        dormant_fixture_git(live, &["add", "--all"]);
        dormant_fixture_git(live, &["commit", "--quiet", "--no-gpg-sign", "-m", message]);
    }

    /// Packet v2's bytes, so the fixture packet parses as the instrument's
    /// `Packet`. Read, never written.
    fn dormant_fixture_packet() -> Vec<u8> {
        let path =
            Utf8Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/haqp/packet.json");
        fs::read(&path).expect("read packet v2 for the fixture")
    }

    fn dormant_fixture_repo(label: &str, adjust: impl FnOnce(&Utf8Path)) -> DormantFixture {
        let scratch =
            liminal_scratch::ScratchDir::new(&format!("dormant-{label}")).expect("scratch dir");
        let live = scratch.path().join("live");
        fs::create_dir_all(&live).expect("create the fixture checkout");
        dormant_fixture_git(
            &live,
            &[
                "init",
                "--quiet",
                "--template=",
                "--initial-branch=main",
                "--object-format=sha1",
            ],
        );
        dormant_fixture_write(&live, DORMANT_PACKET_PATH, &dormant_fixture_packet());
        for (path, contents) in DORMANT_FIXTURE_FILES {
            dormant_fixture_write(&live, path, contents.as_bytes());
            if Utf8Path::new(path).extension() == Some("sh") {
                fs::set_permissions(live.join(path), fs::Permissions::from_mode(0o755))
                    .expect("make the fixture script executable");
            }
        }
        adjust(&live);
        dormant_fixture_commit(&live, "pin");
        let pin_commit = dormant_fixture_git(&live, &["rev-parse", "HEAD"]);
        dormant_fixture_write(
            &live,
            "crates/demo/src/lib.rs",
            b"pub fn demo() -> u8 {\n    2\n}\n",
        );
        dormant_fixture_write(&live, "crates/demo/src/drift.rs", b"pub fn drift() {}\n");
        dormant_fixture_commit(&live, "drift");
        let listing = dormant_fixture_git_raw(
            &live,
            &["ls-tree", "-r", "-z", "--name-only", &pin_commit],
            &[],
            None,
        );
        let files = listing
            .split(|byte| *byte == 0)
            .filter(|name| !name.is_empty())
            .map(|name| String::from_utf8(name.to_vec()).expect("UTF-8 fixture path"))
            .filter(|path| {
                !path.starts_with("conformance/corpora/") && path != "conformance/corpora"
            })
            .collect();
        DormantFixture {
            scratch,
            live,
            pin_commit,
            files,
        }
    }

    /// T' the long way round: P's tree in a scratch index with the locked
    /// subtree deleted from it. It shares no code with the materializer.
    fn dormant_fixture_pruned_tree(live: &Utf8Path, commit: &str) -> String {
        let index = live.join(".git/dormant-fixture-index");
        let env = [("GIT_INDEX_FILE", index.as_str())];
        dormant_fixture_git_raw(live, &["read-tree", commit], &env, None);
        dormant_fixture_git_raw(
            live,
            &[
                "rm",
                "-r",
                "-q",
                "-f",
                "--cached",
                "--ignore-unmatch",
                "conformance/corpora",
            ],
            &env,
            None,
        );
        let tree = dormant_fixture_git_raw(live, &["write-tree"], &env, None);
        fs::remove_file(&index).expect("drop the scratch index");
        String::from_utf8(tree).expect("tree id").trim().to_owned()
    }

    /// The manifest from blobs rather than from a working tree.
    fn dormant_fixture_manifest(
        live: &Utf8Path,
        pruned_tree: &str,
        commit: &str,
    ) -> DormantPinMaterialization {
        let listing =
            dormant_fixture_git_raw(live, &["ls-tree", "-r", "-z", pruned_tree], &[], None);
        let mut lines = BTreeMap::new();
        let (mut executables, mut bytes) = (0, 0);
        for record in listing
            .split(|byte| *byte == 0)
            .filter(|record| !record.is_empty())
        {
            let record = std::str::from_utf8(record).expect("UTF-8 listing");
            let (meta, path) = record.split_once('\t').expect("an ls-tree entry");
            let fields = meta.split(' ').collect::<Vec<_>>();
            let content =
                dormant_fixture_git_raw(live, &["cat-file", "blob", fields[2]], &[], None);
            let size = u64::try_from(content.len()).expect("file size");
            executables += u64::from(fields[0] == "100755");
            bytes += size;
            lines.insert(
                path.to_owned(),
                format!(
                    "{} {size} {} {path}\n",
                    fields[0],
                    blake3::hash(&content).to_hex()
                ),
            );
        }
        DormantPinMaterialization {
            pruned_tree: pruned_tree.to_owned(),
            commit: commit.to_owned(),
            files: u64::try_from(lines.len()).expect("file count"),
            executables,
            bytes,
            manifest_blake3: blake3::hash(lines.into_values().collect::<String>().as_bytes())
                .to_hex()
                .to_string(),
        }
    }

    /// Every field of a pin for `commit`, derived independently of the code
    /// under test: C' by hashing the commit text the record promises, T' and
    /// the manifest as above. The untouched pin opening is the cross-check.
    fn dormant_fixture_pin(live: &Utf8Path, commit: &str) -> DormantPin {
        let git = |args: &[&str]| dormant_fixture_git(live, args);
        let tree = git(&["rev-parse", &format!("{commit}^{{tree}}")]);
        let blob = git(&[
            "rev-parse",
            &format!("{commit}:conformance/haqp/packet.json"),
        ]);
        let bytes = dormant_fixture_git_raw(live, &["cat-file", "blob", &blob], &[], None);
        let packet: Packet = serde_json::from_slice(&bytes).expect("the fixture packet parses");
        let frozen = FROZEN_PATHS
            .iter()
            .map(|path| {
                (
                    (*path).to_owned(),
                    git(&["rev-parse", &format!("{commit}:{path}")]),
                )
            })
            .collect();
        let pruned_tree = dormant_fixture_pruned_tree(live, commit);
        let identity =
            "Liminal dormant baseline <dormant-baseline@liminal.invalid> 1792454400 +0000";
        let text = format!(
            "tree {pruned_tree}\nauthor {identity}\ncommitter {identity}\n\ndormant HAQP baseline \
             {commit} (tree {tree}) without conformance/corpora\n"
        );
        let materialized = dormant_fixture_git_raw(
            live,
            &["hash-object", "-t", "commit", "--stdin"],
            &[],
            Some(text.as_bytes()),
        );
        let materialized = String::from_utf8(materialized)
            .expect("commit id")
            .trim()
            .to_owned();
        DormantPin {
            schema: "liminal-haqp-dormant-baseline-v1".to_owned(),
            authority: vec![
                "ADR-0023 §3".to_owned(),
                "LIM-SAS-RQ-020".to_owned(),
                "LIM-WAR-0014 STAGE-001".to_owned(),
            ],
            object_format: "sha1".to_owned(),
            commit: commit.to_owned(),
            tree,
            excluded: "conformance/corpora".to_owned(),
            packet: DormantPinPacket {
                path: "conformance/haqp/packet.json".to_owned(),
                blob,
                sha256: format!("{:x}", Sha256::digest(&bytes)),
                blake3: blake3::hash(&bytes).to_hex().to_string(),
                typed_digest: packet_digest(&packet).expect("typed digest"),
            },
            frozen,
            materialization: dormant_fixture_manifest(live, &pruned_tree, &materialized),
            toolchain: "1.97.1".to_owned(),
            compatibility: DormantPinCompatibility {
                crash_points: DORMANT_FIXTURE_CRASH_POINTS.map(str::to_owned).to_vec(),
            },
            attestation: DormantPinAttestation {
                receipt: "docs/execution/reviews/fixture/receipt.json".to_owned(),
                sha256: "0".repeat(64),
            },
        }
    }

    fn dormant_fixture_authority(pin: &DormantPin) -> Authority<'_> {
        Authority {
            commit: &pin.commit,
            packet_blake3: &pin.packet.blake3,
            packet_typed_digest: &pin.packet.typed_digest,
        }
    }

    /// The gate entry with the record as its own authority and a clean
    /// environment, so only the record and the repository decide.
    fn dormant_fixture_open(
        live: &Utf8Path,
        pin: &DormantPin,
        cache: &Utf8Path,
    ) -> Result<DormantBaseline> {
        dormant_open_for_gate(
            live,
            pin,
            &dormant_fixture_authority(pin),
            cache,
            &DormantEnv::new(),
        )
    }

    /// The whole error chain of a refusal. An acceptance fails the test at
    /// the caller's line.
    #[track_caller]
    fn dormant_refusal<T>(result: Result<T>) -> String {
        dormant_refusal_of("this case", result)
    }

    /// As [`dormant_refusal`], naming the case an acceptance broke.
    #[track_caller]
    fn dormant_refusal_of<T>(case: &str, result: Result<T>) -> String {
        match result {
            Ok(_) => panic!("{case}: the dormant baseline accepted what it must refuse"),
            Err(error) => format!("{error:#}"),
        }
    }

    /// Still well-formed, no longer the right value.
    fn dormant_flip_hex(value: &str) -> String {
        let (head, last) = value.split_at(value.len() - 1);
        format!("{head}{}", if last == "0" { "1" } else { "0" })
    }

    /// A refused build keeps neither its copy nor its staging directory.
    fn dormant_assert_nothing_kept(cache: &Utf8Path, commit: &str, label: &str) {
        assert!(
            !dormant_exists(cache.join(commit)).expect("inspect the cache"),
            "{label}: a refused build kept its copy"
        );
        if let Ok(entries) = fs::read_dir(cache) {
            let staging = entries
                .map(|entry| {
                    entry
                        .expect("cache entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .filter(|name| name.starts_with(".tmp-"))
                .collect::<Vec<_>>();
            assert!(
                staging.is_empty(),
                "{label}: a refused build left {staging:?}"
            );
        }
    }

    /// Every entry under `dir` except the lock, with its kind, mode, size,
    /// content hash and mtime: any change at all, a repair included, shows.
    fn dormant_snapshot(dir: &Utf8Path) -> BTreeMap<String, String> {
        let mut seen = BTreeMap::new();
        let mut pending = vec![dir.to_owned()];
        while let Some(current) = pending.pop() {
            for entry in fs::read_dir(&current).expect("list the cache") {
                let path = Utf8PathBuf::from_path_buf(entry.expect("cache entry").path())
                    .expect("UTF-8 cache path");
                let relative = path
                    .strip_prefix(dir)
                    .expect("inside the cache")
                    .to_string();
                if relative == ".lock" || relative == ".build.lock" {
                    continue;
                }
                let meta = fs::symlink_metadata(&path).expect("inspect a cache entry");
                let description = if meta.file_type().is_symlink() {
                    format!(
                        "link {}",
                        fs::read_link(&path).expect("read link").display()
                    )
                } else if meta.is_dir() {
                    pending.push(path.clone());
                    format!("dir {:o}", meta.mode())
                } else {
                    let content = fs::read(&path).expect("read a cache file");
                    format!(
                        "file {:o} {} {} {:?}",
                        meta.mode(),
                        meta.len(),
                        blake3::hash(&content).to_hex(),
                        meta.modified().expect("mtime")
                    )
                };
                seen.insert(relative, description);
            }
        }
        seen
    }

    /// Plant `source`'s loose object file under `target`'s id: a valid object
    /// with the wrong content, which git hands out without re-hashing it.
    fn dormant_replace_loose_object(repo: &Utf8Path, target: &str, source: &str) {
        let objects = repo.join(".git/objects");
        let target_path = objects.join(&target[..2]).join(&target[2..]);
        let source_path = objects.join(&source[..2]).join(&source[2..]);
        assert!(
            target_path.is_file(),
            "{target} must be a loose object, or substituting it proves nothing"
        );
        let bytes = fs::read(&source_path).expect("read the impostor object");
        fs::set_permissions(&target_path, fs::Permissions::from_mode(0o644))
            .expect("make the object writable");
        fs::write(&target_path, bytes).expect("plant the impostor object");
        fs::set_permissions(&target_path, fs::Permissions::from_mode(0o444))
            .expect("make the object read-only again");
    }

    /// OBL-001's "names no commit": each is refused before the cache is
    /// touched, with the record as its own authority so only the id decides.
    #[test]
    fn a_pin_naming_no_commit_is_refused() {
        let fixture = dormant_fixture_repo("no-commit", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        assert_ne!(
            pin.commit.to_ascii_uppercase(),
            pin.commit,
            "the uppercase case needs a commit id with a hex letter in it"
        );
        let shape = "pin commit must be a full 40-hex lowercase SHA-1 object id";
        let absent = "names no commit in";
        // An annotated tag peels to P under `^{commit}`, so only the check that
        // the answer is the id itself refuses it.
        dormant_fixture_git(
            &fixture.live,
            &[
                "tag",
                "-a",
                "--no-sign",
                "-m",
                "pin tag",
                "pin-tag",
                &pin.commit,
            ],
        );
        let tag = dormant_fixture_git(&fixture.live, &["rev-parse", "pin-tag"]);
        assert_ne!(tag, pin.commit, "the tag must be its own object");
        let cases = [
            ("annotated-tag", tag, absent),
            ("zeros", "0".repeat(40), absent),
            ("thirty-nine", pin.commit[..39].to_owned(), shape),
            ("abbreviation", pin.commit[..8].to_owned(), shape),
            ("symbolic", "HEAD".to_owned(), shape),
            ("uppercase", pin.commit.to_ascii_uppercase(), shape),
            ("tree", pin.tree.clone(), absent),
            ("blob", pin.packet.blob.clone(), absent),
        ];
        for (label, commit, expected) in cases {
            let mut candidate = pin.clone();
            candidate.commit.clone_from(&commit);
            let cache = fixture.dormant_fresh_cache(label);
            let refusal = dormant_refusal_of(
                label,
                dormant_fixture_open(&fixture.live, &candidate, &cache),
            );
            assert!(refusal.contains(expected), "{label} ({commit}): {refusal}");
            assert!(
                !cache.exists(),
                "{label}: refused only after the cache was touched"
            );
        }
        let cache = fixture.dormant_fresh_cache("untouched");
        drop(dormant_fixture_open(&fixture.live, &pin, &cache).expect("the fixture pin opens"));
    }

    fn dormant_assert_field_refused(
        fixture: &DormantFixture,
        pin: &DormantPin,
        label: &str,
        edit: impl FnOnce(&mut DormantPin),
        expected: &str,
    ) {
        let mut candidate = pin.clone();
        edit(&mut candidate);
        let cache = fixture.dormant_fresh_cache(label);
        let refusal = dormant_refusal_of(
            label,
            dormant_fixture_open(&fixture.live, &candidate, &cache),
        );
        assert!(
            refusal.contains(expected),
            "{label}: expected {expected:?} in {refusal}"
        );
        dormant_assert_nothing_kept(&cache, &candidate.commit, label);
    }

    /// Fields read from P's objects and from the compiled surface.
    fn dormant_assert_source_bindings(fixture: &DormantFixture, pin: &DormantPin) {
        let head_tree = dormant_fixture_git(&fixture.live, &["rev-parse", "HEAD^{tree}"]);
        let refuse = |label, edit: &dyn Fn(&mut DormantPin), expected| {
            dormant_assert_field_refused(fixture, pin, label, edit, expected);
        };
        refuse(
            "tree",
            &|p| p.tree.clone_from(&head_tree),
            "pin tree: commit",
        );
        refuse(
            "packet-blob",
            &|p| p.packet.blob = dormant_flip_hex(&p.packet.blob),
            "packet blob: ",
        );
        refuse(
            "packet-sha256",
            &|p| p.packet.sha256 = dormant_flip_hex(&p.packet.sha256),
            "packet sha256: ",
        );
        refuse(
            "packet-blake3",
            &|p| p.packet.blake3 = dormant_flip_hex(&p.packet.blake3),
            "packet blake3: ",
        );
        refuse(
            "packet-typed",
            &|p| p.packet.typed_digest = dormant_flip_hex(&p.packet.typed_digest),
            "packet typed digest: ",
        );
        refuse(
            "frozen-oid",
            &|p| {
                let oid = p
                    .frozen
                    .get_mut("scripts/haqp_paths.py")
                    .expect("frozen key");
                *oid = dormant_flip_hex(oid);
            },
            "frozen scripts/haqp_paths.py: the pin commit holds",
        );
        refuse(
            "toolchain",
            &|p| p.toolchain = "1.96.0".to_owned(),
            "toolchain: ",
        );
        refuse(
            "crash-points",
            &|p| {
                p.compatibility.crash_points.pop();
            },
            "ADR-0023 §3 compatibility surface changed; escalate (LIM-WAR-0014)",
        );
    }

    /// Fields only a materialization can check: refused before anything is
    /// kept, from a cache that held nothing.
    fn dormant_assert_materialization_bindings(fixture: &DormantFixture, pin: &DormantPin) {
        let refuse = |label, edit: &dyn Fn(&mut DormantPin), expected| {
            dormant_assert_field_refused(fixture, pin, label, edit, expected);
        };
        refuse(
            "pruned-tree",
            &|p| p.materialization.pruned_tree = dormant_flip_hex(&p.materialization.pruned_tree),
            "pruned tree: ",
        );
        refuse(
            "materialized-commit",
            &|p| p.materialization.commit = dormant_flip_hex(&p.materialization.commit),
            "materialized commit: ",
        );
        refuse(
            "manifest-files",
            &|p| p.materialization.files += 1,
            "files, the record says",
        );
        refuse(
            "manifest-executables",
            &|p| p.materialization.executables += 1,
            "executable files, the record says",
        );
        refuse(
            "manifest-bytes",
            &|p| p.materialization.bytes += 1,
            "bytes, the record says",
        );
        refuse(
            "manifest-digest",
            &|p| {
                p.materialization.manifest_blake3 =
                    dormant_flip_hex(&p.materialization.manifest_blake3);
            },
            "content manifest",
        );
    }

    /// The record disagreeing with the compiled authority, one key at a time.
    fn dormant_assert_authority_bindings(fixture: &DormantFixture, pin: &DormantPin) {
        let head = dormant_fixture_git(&fixture.live, &["rev-parse", "HEAD"]);
        let blake3 = dormant_flip_hex(&pin.packet.blake3);
        let typed = dormant_flip_hex(&pin.packet.typed_digest);
        let agreed = dormant_fixture_authority(pin);
        let cases = [
            (
                "authority-commit",
                Authority {
                    commit: &head,
                    ..agreed
                },
                "but the compiled authority names",
            ),
            (
                "authority-blake3",
                Authority {
                    packet_blake3: &blake3,
                    ..agreed
                },
                "the pin record's packet blake3",
            ),
            (
                "authority-typed",
                Authority {
                    packet_typed_digest: &typed,
                    ..agreed
                },
                "the pin record's packet typed digest",
            ),
        ];
        for (label, authority, expected) in cases {
            let cache = fixture.dormant_fresh_cache(label);
            let refusal = dormant_refusal_of(
                label,
                dormant_open_for_gate(&fixture.live, pin, &authority, &cache, &DormantEnv::new()),
            );
            assert!(refusal.contains(expected), "{label}: {refusal}");
            assert!(
                !cache.exists(),
                "{label}: refused only after the cache was touched"
            );
        }
    }

    /// What the parser itself refuses: unknown fields at any depth, a frozen
    /// path given twice, and, after serde, every closed shape.
    fn dormant_assert_parser_refusals(pin: &DormantPin) {
        let parse = |value: &serde_json::Value| {
            dormant_parse_pin(&serde_json::to_vec(value).expect("record as JSON"))
        };
        let mut value = serde_json::to_value(pin).expect("record as JSON");
        value["surprise"] = serde_json::Value::Bool(true);
        let refusal = dormant_refusal(parse(&value));
        assert!(refusal.contains("unknown field `surprise`"), "{refusal}");
        for nested in ["packet", "materialization", "compatibility", "attestation"] {
            let mut value = serde_json::to_value(pin).expect("record as JSON");
            value[nested]["surprise"] = serde_json::Value::Bool(true);
            let refusal = dormant_refusal_of(nested, parse(&value));
            assert!(
                refusal.contains("unknown field `surprise`"),
                "{nested}: {refusal}"
            );
        }
        let mut value = serde_json::to_value(pin).expect("record as JSON");
        value["schema"] = serde_json::Value::from("liminal-haqp-dormant-baseline-v0");
        let refusal = dormant_refusal(parse(&value));
        assert!(refusal.contains("pin schema: expected"), "{refusal}");
        let text = serde_json::to_string(pin).expect("record as JSON").replacen(
            "\"frozen\":{",
            "\"frozen\":{\"scripts/haqp_paths.py\":\"0000000000000000000000000000000000000000\",",
            1,
        );
        let refusal = dormant_refusal(dormant_parse_pin(text.as_bytes()));
        assert!(
            refusal.contains("frozen path \"scripts/haqp_paths.py\" appears twice"),
            "{refusal}"
        );
    }

    /// Every hex field, malformed one at a time, is refused by its own shape
    /// check naming the field, before anything is read from git.
    fn dormant_assert_hex_shapes(fixture: &DormantFixture, pin: &DormantPin) {
        const OBJECT: &str = "must be a full 40-hex lowercase SHA-1 object id";
        const DIGEST: &str = "must be a 64-hex lowercase digest";
        let cases: [(&str, DormantPinEdit<'_>, &str); 10] = [
            ("pin tree", &|p| p.tree.truncate(39), OBJECT),
            ("pin packet.blob", &|p| p.packet.blob.push('0'), OBJECT),
            (
                "pin packet.sha256",
                &|p| p.packet.sha256.truncate(63),
                DIGEST,
            ),
            (
                "pin packet.blake3",
                &|p| p.packet.blake3 = "Z".repeat(64),
                DIGEST,
            ),
            (
                "pin packet.typed_digest",
                &|p| p.packet.typed_digest.push('0'),
                DIGEST,
            ),
            (
                "pin frozen scripts/haqp_paths.py",
                &|p| {
                    p.frozen
                        .insert("scripts/haqp_paths.py".to_owned(), "HEAD".to_owned());
                },
                OBJECT,
            ),
            (
                "pin materialization.pruned_tree",
                &|p| p.materialization.pruned_tree.truncate(8),
                OBJECT,
            ),
            (
                "pin materialization.commit",
                &|p| p.materialization.commit = "HEAD".to_owned(),
                OBJECT,
            ),
            (
                "pin materialization.manifest_blake3",
                &|p| p.materialization.manifest_blake3.clear(),
                DIGEST,
            ),
            (
                "pin attestation.sha256",
                &|p| p.attestation.sha256 = "z".repeat(64),
                DIGEST,
            ),
        ];
        for (label, edit, shape) in cases {
            let slug = label.replace([' ', '.', '/'], "-");
            let expected = format!("{label} {shape}");
            dormant_assert_field_refused(fixture, pin, &slug, edit, &expected);
        }
    }

    /// The constant and closed fields, one at a time.
    fn dormant_assert_record_shapes(fixture: &DormantFixture, pin: &DormantPin) {
        let refuse = |label, edit: &dyn Fn(&mut DormantPin), expected| {
            dormant_assert_field_refused(fixture, pin, label, edit, expected);
        };
        refuse(
            "schema",
            &|p| p.schema.push_str("-v2"),
            "pin schema: expected",
        );
        refuse(
            "authority-list",
            &|p| p.authority.clear(),
            "pin authority must cite at least one decision",
        );
        refuse(
            "object-format",
            &|p| p.object_format = "sha256".to_owned(),
            "pin object_format: expected",
        );
        refuse(
            "excluded",
            &|p| p.excluded = "conformance/corpora/heldout".to_owned(),
            "pin excluded: expected",
        );
        refuse(
            "packet-path",
            &|p| p.packet.path = "conformance/haqp/other.json".to_owned(),
            "pin packet.path: expected",
        );
        refuse(
            "frozen-missing",
            &|p| {
                p.frozen.remove("scripts/haqp_paths.py");
            },
            "pin frozen paths must be exactly",
        );
        refuse(
            "frozen-extra",
            &|p| {
                p.frozen.insert("justfile".to_owned(), "0".repeat(40));
            },
            "pin frozen paths must be exactly",
        );
        refuse(
            "toolchain-blank",
            &|p| p.toolchain = " ".to_owned(),
            "pin toolchain must name",
        );
        refuse(
            "crash-points-order",
            &|p| p.compatibility.crash_points.reverse(),
            "must be a non-empty, strictly sorted list",
        );
        refuse(
            "authority-blank",
            &|p| p.authority.push("  ".to_owned()),
            "pin authority must cite at least one decision, none of them blank",
        );
        for (label, receipt) in [
            ("receipt-path", "/etc/receipt.json"),
            ("receipt-empty", ""),
            ("receipt-dotdot", "../receipt.json"),
            ("receipt-locked", "conformance/corpora/heldout/receipt.json"),
        ] {
            refuse(
                label,
                &|p| p.attestation.receipt = receipt.to_owned(),
                "pin attestation.receipt must be a repository-relative path",
            );
        }
    }

    #[test]
    fn each_pin_field_is_bound_to_its_source() {
        assert_eq!(
            FROZEN_PATHS,
            [
                "conformance/haqp",
                "docs/execution/phase1-suite-review.md",
                "docs/execution/rulings",
                "scripts/haqp_blind_review.py",
                "scripts/haqp_campaign_clock.sh",
                "scripts/haqp_flip_packet.py",
                "scripts/haqp_fuzz_campaign.sh",
                "scripts/haqp_paths.py",
                "scripts/haqp_qualify.sh",
                "scripts/haqp_scope_row.py",
            ],
            "the frozen surface is the verdict §3.1 record's ten keys"
        );
        let fixture = dormant_fixture_repo("fields", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        // The untouched record survives its JSON and opens; a stale staging
        // directory from an interrupted build is swept on the way.
        let parsed = dormant_parse_pin(&serde_json::to_vec_pretty(&pin).expect("JSON"))
            .expect("the fixture record parses");
        assert_eq!(parsed, pin);
        let cache = fixture.dormant_fresh_cache("untouched");
        let stale = cache.join(format!(".tmp-{}-1", pin.commit));
        fs::create_dir_all(&stale).expect("plant a stale staging directory");
        drop(
            dormant_fixture_open(&fixture.live, &parsed, &cache).expect("the untouched pin opens"),
        );
        assert!(
            !stale.exists(),
            "a stale staging directory survived a build"
        );
        dormant_assert_source_bindings(&fixture, &pin);
        dormant_assert_materialization_bindings(&fixture, &pin);
        dormant_assert_authority_bindings(&fixture, &pin);
        dormant_assert_parser_refusals(&pin);
        dormant_assert_hex_shapes(&fixture, &pin);
        dormant_assert_record_shapes(&fixture, &pin);
    }

    #[test]
    fn a_baseline_off_heads_history_is_refused() {
        let fixture = dormant_fixture_repo("history", |_| {});
        let live = &fixture.live;
        // P's exact tree on a commit beside HEAD: every digest matches, and
        // only the ancestry check can tell.
        let side = dormant_fixture_git(
            live,
            &[
                "commit-tree",
                "-p",
                &fixture.pin_commit,
                "-m",
                "side",
                &format!("{}^{{tree}}", fixture.pin_commit),
            ],
        );
        let pin = dormant_fixture_pin(live, &side);
        let refusal = dormant_refusal(dormant_fixture_open(
            live,
            &pin,
            &fixture.dormant_fresh_cache("side"),
        ));
        assert!(refusal.contains("is not an ancestor of HEAD"), "{refusal}");

        // A graft that makes the side commit HEAD's parent fools merge-base,
        // so it is refused before ancestry is asked at all.
        let head = dormant_fixture_git(live, &["rev-parse", "HEAD"]);
        let grafts = live.join(".git/info/grafts");
        fs::create_dir_all(grafts.parent().expect("info dir")).expect("create .git/info");
        fs::write(&grafts, format!("{head} {side}\n")).expect("write grafts");
        assert!(
            dormant_git_answers(live, &["merge-base", "--is-ancestor", &side, "HEAD"])
                .expect("merge-base"),
            "the graft must fool merge-base, or this case proves nothing"
        );
        let refusal = dormant_refusal(dormant_fixture_open(
            live,
            &pin,
            &fixture.dormant_fresh_cache("grafted"),
        ));
        assert!(
            refusal.contains("info/grafts rewrites ancestry"),
            "{refusal}"
        );
        fs::remove_file(&grafts).expect("remove grafts");

        // A depth-1 clone holds its tip and nothing before it. No checkout:
        // the fixture's fabricated corpus is never written anywhere.
        let shallow = fixture.scratch.path().join("shallow");
        dormant_fixture_git(
            fixture.scratch.path(),
            &[
                "clone",
                "--quiet",
                "--no-checkout",
                "--depth",
                "1",
                &format!("file://{live}"),
                shallow.as_str(),
            ],
        );
        assert_eq!(
            dormant_fixture_git(&shallow, &["rev-parse", "--is-shallow-repository"]),
            "true"
        );
        let tip = dormant_fixture_git(&shallow, &["rev-parse", "HEAD"]);
        let pin = dormant_fixture_pin(&shallow, &tip);
        let refusal = dormant_refusal(dormant_fixture_open(
            &shallow,
            &pin,
            &fixture.dormant_fresh_cache("shallow"),
        ));
        assert!(refusal.contains("is a shallow repository"), "{refusal}");
    }

    /// Build a fresh copy, tamper with it, and require the next open to refuse
    /// with `expected` while leaving every byte of the cache as the tamper
    /// left it: a failed copy is never repaired.
    fn dormant_assert_tamper_refused(
        fixture: &DormantFixture,
        pin: &DormantPin,
        label: &str,
        tamper: impl FnOnce(&Utf8Path),
        expected: &str,
    ) {
        let cache = fixture.dormant_fresh_cache(label);
        drop(
            dormant_fixture_open(&fixture.live, pin, &cache)
                .unwrap_or_else(|error| panic!("{label}: the untouched copy must open: {error:#}")),
        );
        tamper(&cache.join(&pin.commit));
        let before = dormant_snapshot(&cache);
        let refusal = dormant_refusal_of(label, dormant_fixture_open(&fixture.live, pin, &cache));
        assert!(
            refusal.contains(expected),
            "{label}: expected {expected:?} in {refusal}"
        );
        assert!(
            dormant_snapshot(&cache) == before,
            "{label}: the refused copy changed; a failed copy is never repaired"
        );
    }

    fn dormant_tamper_the_working_tree(fixture: &DormantFixture, pin: &DormantPin) {
        let refuse = |label, tamper: &dyn Fn(&Utf8Path), expected| {
            dormant_assert_tamper_refused(fixture, pin, label, tamper, expected);
        };
        refuse(
            "byte-flip",
            &|root| {
                let path = root.join("crates/demo/src/lib.rs");
                let modified = fs::metadata(&path)
                    .expect("stat")
                    .modified()
                    .expect("mtime");
                let flipped = fs::read_to_string(&path).expect("read").replace('1', "7");
                fs::write(&path, flipped).expect("flip a byte");
                fs::File::options()
                    .write(true)
                    .open(&path)
                    .expect("open")
                    .set_modified(modified)
                    .expect("restore the mtime");
            },
            "content manifest",
        );
        refuse(
            "extra-file",
            &|root| dormant_fixture_write(root, "crates/demo/src/evil.rs", b"pub fn evil() {}\n"),
            "files outside its index: [\"crates/demo/src/evil.rs\"]",
        );
        refuse(
            "deleted-file",
            &|root| fs::remove_file(root.join("conformance/src/lib.rs")).expect("delete"),
            "missing indexed files: [\"conformance/src/lib.rs\"]",
        );
        refuse(
            "exec-bit",
            &|root| {
                fs::set_permissions(
                    root.join("crates/demo/src/lib.rs"),
                    fs::Permissions::from_mode(0o755),
                )
                .expect("chmod");
            },
            "executable files, the record says",
        );
        refuse(
            "empty-dir",
            &|root| fs::create_dir(root.join("crates/empty")).expect("mkdir"),
            "directories with no indexed file: [\"crates/empty\"]",
        );
        refuse(
            "ignored-file",
            &|root| {
                dormant_fixture_write(root, "crates/demo/src/debug.log", b"ignored output\n");
                assert!(
                    dormant_git_answers(root, &["check-ignore", "-q", "crates/demo/src/debug.log"])
                        .expect("check-ignore"),
                    "the planted file must be one git ignores"
                );
            },
            "files outside its index: [\"crates/demo/src/debug.log\"]",
        );
        refuse(
            "symlink",
            &|root| {
                std::os::unix::fs::symlink("lib.rs", root.join("crates/demo/src/alias.rs"))
                    .expect("symlink");
            },
            "symlink or special file at crates/demo/src/alias.rs",
        );
        refuse(
            "corpora",
            &|root| {
                dormant_fixture_write(root, "conformance/corpora/heldout/planted.md", b"planted\n");
            },
            "holds conformance/corpora",
        );
        // Only the top-level `target/` is build output; one anywhere else is
        // part of the tree the copy must match.
        refuse(
            "nested-target",
            &|root| {
                dormant_fixture_write(root, "crates/demo/target/evil.rs", b"pub fn evil() {}\n");
            },
            "files outside its index: [\"crates/demo/target/evil.rs\"]",
        );
    }

    fn dormant_tamper_the_repository(fixture: &DormantFixture, pin: &DormantPin) {
        let refuse = |label, tamper: &dyn Fn(&Utf8Path), expected| {
            dormant_assert_tamper_refused(fixture, pin, label, tamper, expected);
        };
        refuse(
            "index-add",
            &|root| {
                dormant_fixture_write(root, "crates/demo/src/added.rs", b"pub fn added() {}\n");
                dormant_fixture_git(root, &["update-index", "--add", "crates/demo/src/added.rs"]);
            },
            "index differs from its commit",
        );
        refuse(
            "index-locked",
            &|root| {
                let blob = dormant_fixture_git(root, &["rev-parse", "HEAD:crates/demo/src/lib.rs"]);
                let info = format!("100644,{blob},crates/demo/heldout/case.md");
                dormant_fixture_git(root, &["update-index", "--add", "--cacheinfo", &info]);
            },
            "index names a locked path crates/demo/heldout/case.md",
        );
        refuse(
            "index-symlink",
            &|root| {
                let blob = dormant_fixture_git(root, &["rev-parse", "HEAD:crates/demo/src/lib.rs"]);
                let info = format!("120000,{blob},crates/demo/src/link.rs");
                dormant_fixture_git(root, &["update-index", "--add", "--cacheinfo", &info]);
            },
            "index holds crates/demo/src/link.rs as \"120000 ",
        );
        refuse(
            "moved-head",
            &|root| {
                dormant_fixture_git(
                    root,
                    &["update-ref", "--no-deref", "HEAD", &fixture.pin_commit],
                );
            },
            "HEAD is",
        );
        refuse(
            "commit-with-parent",
            &|root| {
                let made = &pin.materialization;
                let forged = dormant_fixture_git(
                    root,
                    &[
                        "commit-tree",
                        "-p",
                        &made.commit,
                        "-m",
                        "forged",
                        &made.pruned_tree,
                    ],
                );
                dormant_replace_loose_object(root, &made.commit, &forged);
            },
            "has a parent",
        );
        refuse(
            "commit-other-tree",
            &|root| {
                let empty =
                    String::from_utf8(dormant_fixture_git_raw(root, &["mktree"], &[], Some(b"")))
                        .expect("tree id");
                let forged =
                    dormant_fixture_git(root, &["commit-tree", "-m", "forged", empty.trim()]);
                dormant_replace_loose_object(root, &pin.materialization.commit, &forged);
            },
            "records tree",
        );
        refuse(
            "symlinked-copy",
            &|root| {
                let real = root.with_file_name(format!("{}-real", pin.commit));
                fs::rename(root, &real).expect("move the copy aside");
                std::os::unix::fs::symlink(&real, root).expect("symlink the copy");
            },
            "is not a directory",
        );
    }

    #[test]
    fn a_tampered_baseline_checkout_is_refused() {
        let fixture = dormant_fixture_repo("tamper", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        dormant_tamper_the_working_tree(&fixture, &pin);
        dormant_tamper_the_repository(&fixture, &pin);
        dormant_assert_tamper_refused(
            &fixture,
            &pin,
            "index-stage",
            |root| {
                let blob = dormant_fixture_git(root, &["rev-parse", "HEAD:crates/demo/src/lib.rs"]);
                let info = format!("100644 {blob} 1\tcrates/demo/src/lib.rs\n");
                dormant_fixture_git_raw(
                    root,
                    &["update-index", "--index-info"],
                    &[],
                    Some(info.as_bytes()),
                );
            },
            "a baseline holds regular files only, unconflicted",
        );
    }

    /// The copy's own `git status` is the last check, behind the disk walk
    /// and the manifest. A record whose manifest was re-measured over a
    /// tampered copy gets past both; only the status still sees the edit.
    #[test]
    fn the_copy_status_refuses_what_a_matching_manifest_hides() {
        let fixture = dormant_fixture_repo("status-only", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let cache = fixture.dormant_fresh_cache("status-only");
        drop(dormant_fixture_open(&fixture.live, &pin, &cache).expect("the untouched copy opens"));
        let root = cache.join(&pin.commit);
        let path = root.join("crates/demo/src/lib.rs");
        let flipped = fs::read_to_string(&path).expect("read").replace('1', "7");
        fs::write(&path, flipped).expect("flip a byte");
        let indexed = dormant_index_paths(&root).expect("index paths");
        let measured = dormant_manifest(&root, &indexed).expect("manifest");
        let mut forged = pin.clone();
        forged.materialization.manifest_blake3 = measured.digest;
        forged.materialization.bytes = measured.bytes;
        let refusal = dormant_refusal(dormant_fixture_open(&fixture.live, &forged, &cache));
        assert!(
            refusal.contains("working tree differs from its index"),
            "{refusal}"
        );
    }

    /// Build output under the copy's top-level `target/` is not part of its
    /// tree: `baseline prepare` builds P there, and the copy still opens.
    #[test]
    fn build_output_under_the_copy_target_is_accepted() {
        let fixture = dormant_fixture_repo("target-ok", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let cache = fixture.dormant_fresh_cache("target-ok");
        drop(dormant_fixture_open(&fixture.live, &pin, &cache).expect("the untouched copy opens"));
        let root = cache.join(&pin.commit);
        dormant_fixture_write(&root, "target/debug/build.bin", b"\x7fELF build output\n");
        dormant_fixture_write(&root, "target/.rustc_info.json", b"{}\n");
        drop(
            dormant_fixture_open(&fixture.live, &pin, &cache)
                .expect("build output under the top-level target/ is accepted"),
        );
    }

    /// An open baseline holds its cache shared, so a rebuild (exclusive) waits;
    /// a build lock of its own keeps builds from queueing behind readers.
    #[test]
    fn an_open_baseline_holds_its_cache_shared() {
        let fixture = dormant_fixture_repo("lock", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let cache = fixture.dormant_fresh_cache("lock");
        let baseline = dormant_fixture_open(&fixture.live, &pin, &cache).expect("opens");
        let second = fs::File::open(cache.join(".lock")).expect("open the lock");
        assert!(
            matches!(second.try_lock(), Err(fs::TryLockError::WouldBlock)),
            "an exclusive lock must wait while a baseline is open"
        );
        second
            .try_lock_shared()
            .expect("another reader shares the lock");
        second.unlock().expect("unlock");
        let build = fs::File::open(cache.join(".build.lock")).expect("open the build lock");
        dormant_lock_within(&build, "the build lock is free once the copy exists");
        build.unlock().expect("unlock");
        drop(baseline);
        dormant_lock_within(&second, "the lock is free once the baseline is dropped");
    }

    /// Take `file` exclusively, allowing a few seconds: under `cargo test`'s
    /// single process another test may fork a child that, until it execs,
    /// shares a just-closed lock's open file description. A lock that never
    /// frees still fails.
    #[track_caller]
    fn dormant_lock_within(file: &fs::File, what: &str) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match file.try_lock() {
                Ok(()) => return,
                Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!("{what}: {error:?}"),
            }
        }
    }

    /// The sanitized runner reads neither the user's attributes nor ignore
    /// file, so checked-out bytes do not depend on the invoking user's home.
    #[test]
    fn the_sanitized_git_ignores_the_users_attributes_and_excludes() {
        let fixture = dormant_fixture_repo("xdg", |_| {});
        let xdg = fixture.scratch.path().join("xdg");
        dormant_fixture_write(&xdg, "git/attributes", b"* text eol=crlf ident\n");
        dormant_fixture_write(&xdg, "git/ignore", b"*.rs\n");
        let run = |args: &[&str]| {
            let mut command = dormant_git_command(&fixture.live);
            command
                .args(args)
                .env("XDG_CONFIG_HOME", xdg.as_str())
                .env("HOME", xdg.as_str());
            command.output().expect("run git")
        };
        let attrs = run(&["check-attr", "-a", "--", "crates/demo/src/lib.rs"]);
        assert!(attrs.status.success(), "check-attr failed");
        assert!(
            attrs.stdout.is_empty(),
            "the user's attributes file leaked into the sanitized git: {}",
            String::from_utf8_lossy(&attrs.stdout)
        );
        // check-ignore exits 1, printing nothing, when no rule matches.
        let ignored = run(&[
            "check-ignore",
            "--no-index",
            "-v",
            "--",
            "crates/demo/src/x.rs",
        ]);
        assert!(
            ignored.status.code() == Some(1) && ignored.stdout.is_empty(),
            "the user's ignore file leaked into the sanitized git: {}",
            String::from_utf8_lossy(&ignored.stdout)
        );
    }

    /// The gate's step 7 needs no object from P, so the portable depth-1
    /// test job can prove HEAD still carries the frozen surface.
    #[test]
    fn the_frozen_surface_check_runs_on_a_depth_one_clone() {
        let fixture = dormant_fixture_repo("shallow", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let shallow = fixture.scratch.path().join("shallow");
        let source = format!("file://{}", fixture.live);
        dormant_fixture_git(
            fixture.scratch.path(),
            &[
                "clone",
                "--quiet",
                "--depth",
                "1",
                &source,
                shallow.as_str(),
            ],
        );
        assert!(
            dormant_git_text(
                &shallow,
                &["cat-file", "-e", &format!("{}^{{commit}}", pin.commit)]
            )
            .is_err(),
            "the clone must lack P, or this case proves nothing"
        );
        verify_frozen_surface(&shallow, &pin, &dormant_fixture_authority(&pin))
            .expect("step 7 runs without P's objects");
    }

    #[test]
    fn git_older_than_2_32_is_refused() {
        dormant_check_git_version("git version 2.32.0").expect("2.32 is enough");
        dormant_check_git_version("git version 2.51.1.windows.1").expect("newer passes");
        let refusal = dormant_refusal(dormant_check_git_version("git version 2.31.8"));
        assert!(refusal.contains("git 2.31 is too old"), "{refusal}");
        let refusal = dormant_refusal(dormant_check_git_version("hub version 2.14"));
        assert!(refusal.contains("unrecognised"), "{refusal}");
    }

    #[test]
    fn a_substituted_object_is_caught_by_the_manifest() {
        let fixture = dormant_fixture_repo("substituted", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let live = &fixture.live;
        let genuine = dormant_fixture_git(
            live,
            &[
                "rev-parse",
                &format!("{}:crates/demo/src/lib.rs", fixture.pin_commit),
            ],
        );
        // The same length as the genuine bytes, so only content can tell.
        let impostor_bytes = b"pub fn demo() -> u8 {\n    9\n}\n";
        let impostor = String::from_utf8(dormant_fixture_git_raw(
            live,
            &["hash-object", "-w", "--stdin"],
            &[],
            Some(impostor_bytes),
        ))
        .expect("blob id");
        dormant_replace_loose_object(live, &genuine, impostor.trim());
        assert_eq!(
            dormant_fixture_git_raw(live, &["cat-file", "blob", &genuine], &[], None),
            impostor_bytes,
            "git must hand out the impostor under the genuine id, or this proves nothing"
        );
        let cache = fixture.dormant_fresh_cache("substituted");
        let refusal = dormant_refusal(dormant_fixture_open(live, &pin, &cache));
        assert!(refusal.contains("content manifest"), "{refusal}");
        dormant_assert_nothing_kept(&cache, &pin.commit, "substituted");
    }

    /// The materializer and the pin checks read objects with replacement off,
    /// so a replace ref in the checkout cannot stand in for packet v2.
    #[test]
    fn a_replace_ref_cannot_stand_in_for_a_pinned_object() {
        let fixture = dormant_fixture_repo("replaced", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let live = &fixture.live;
        let forged_bytes = String::from_utf8(dormant_fixture_packet())
            .expect("UTF-8 packet")
            .replacen("proposed", "ratified", 1);
        let forged = String::from_utf8(dormant_fixture_git_raw(
            live,
            &["hash-object", "-w", "--stdin"],
            &[],
            Some(forged_bytes.as_bytes()),
        ))
        .expect("blob id");
        dormant_fixture_git(live, &["replace", &pin.packet.blob, forged.trim()]);
        // Non-vacuity: git that honours replace refs hands out the forgery.
        let mut plain = dormant_git_command(live);
        plain
            .env_remove("GIT_NO_REPLACE_OBJECTS")
            .args(["cat-file", "blob", &pin.packet.blob]);
        let shown = dormant_run(plain, None).expect("run git cat-file");
        assert_eq!(
            shown.stdout,
            forged_bytes.as_bytes(),
            "a replace-honouring read must see the forgery, or this case proves nothing"
        );
        let baseline = dormant_fixture_open(live, &pin, &fixture.dormant_fresh_cache("replaced"))
            .expect("the pin checks and the materializer read the true objects");
        assert_eq!(
            fs::read(baseline.dormant_root().join(DORMANT_PACKET_PATH)).expect("read"),
            dormant_fixture_packet(),
            "the copy holds the true packet"
        );
    }

    #[test]
    fn the_materializer_never_opens_the_locked_subtree() {
        let fixture = dormant_fixture_repo("trap", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let live = &fixture.live;
        let corpora = dormant_fixture_git(
            live,
            &[
                "rev-parse",
                &format!("{}:conformance/corpora", fixture.pin_commit),
            ],
        );
        let below = dormant_fixture_git(live, &["ls-tree", "-r", "-t", &corpora]);
        let mut doomed = vec![corpora];
        doomed.extend(below.lines().map(|line| {
            line.split_whitespace()
                .nth(2)
                .expect("object id")
                .to_owned()
        }));
        for oid in &doomed {
            let object = live.join(".git/objects").join(&oid[..2]).join(&oid[2..]);
            fs::remove_file(&object).expect("delete a locked-subtree object");
        }
        let walk = dormant_git_output(live, &["ls-tree", "-r", &pin.tree], None).expect("run git");
        assert!(
            !walk.status.success(),
            "the trap is not armed: a full walk of the pinned tree still succeeds"
        );
        let baseline = dormant_fixture_open(live, &pin, &fixture.dormant_fresh_cache("trap"))
            .expect("materialization and verification never open the locked subtree");
        let root = baseline.dormant_root();
        assert!(!dormant_exists(root.join("conformance/corpora")).expect("inspect"));
        let indexed = dormant_index_paths(root).expect("the copy's index");
        assert!(indexed.iter().all(|path| !is_locked_acceptance_path(path)));
        assert_eq!(
            indexed, fixture.files,
            "the copy holds exactly P outside the corpus"
        );
    }

    /// The exclusion is exactly one `corpora` tree; any other locked name in
    /// P is refused before a byte of it reaches the disk.
    #[test]
    fn the_pruning_drops_one_corpora_tree_and_refuses_any_other_locked_name() {
        let fixture = dormant_fixture_repo("stray-heldout", |live| {
            dormant_fixture_write(
                live,
                "crates/demo/heldout/case.md",
                b"fabricated stray case\n",
            );
        });
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let cache = fixture.dormant_fresh_cache("stray");
        let refusal = dormant_refusal(dormant_fixture_open(&fixture.live, &pin, &cache));
        assert!(
            refusal.contains("the pruned tree names a locked path crates/demo/heldout/case.md"),
            "{refusal}"
        );
        dormant_assert_nothing_kept(&cache, &pin.commit, "stray");

        let as_file = |live: &Utf8Path| {
            fs::remove_dir_all(live.join("conformance/corpora")).expect("remove the corpus");
            dormant_fixture_write(live, "conformance/corpora", b"not a tree\n");
        };
        let absent = |live: &Utf8Path| {
            fs::remove_dir_all(live.join("conformance/corpora")).expect("remove the corpus");
        };
        for (label, adjust, found) in [
            ("corpora-file", &as_file as &dyn Fn(&Utf8Path), "blob"),
            ("corpora-absent", &absent, "none"),
        ] {
            let fixture = dormant_fixture_repo(label, adjust);
            let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
            let cache = fixture.dormant_fresh_cache(label);
            let refusal =
                dormant_refusal_of(label, dormant_fixture_open(&fixture.live, &pin, &cache));
            let expected =
                format!("conformance/corpora must be exactly one tree to exclude, found {found}");
            assert!(refusal.contains(&expected), "{label}: {refusal}");
            dormant_assert_nothing_kept(&cache, &pin.commit, label);
        }
    }

    #[test]
    fn a_redirecting_git_environment_is_refused() {
        assert_eq!(
            DORMANT_REDIRECTING_GIT_VARIABLES,
            [
                "GIT_DIR",
                "GIT_WORK_TREE",
                "GIT_INDEX_FILE",
                "GIT_OBJECT_DIRECTORY",
                "GIT_ALTERNATE_OBJECT_DIRECTORIES",
                "GIT_COMMON_DIR",
                "GIT_NAMESPACE",
                "GIT_CONFIG_PARAMETERS",
                "GIT_CONFIG_COUNT",
            ],
            "verdict §3.3 step 1 names these nine"
        );
        for name in DORMANT_REDIRECTING_GIT_VARIABLES {
            for value in ["/elsewhere", ""] {
                let env = DormantEnv::from([(OsString::from(name), OsString::from(value))]);
                let refusal = dormant_refusal_of(name, refuse_git_redirection(&env));
                assert!(
                    refusal.starts_with(&format!("{name} is set")),
                    "{name}={value:?}: {refusal}"
                );
            }
        }
        // Variables that only describe an operation are stripped, not refused.
        let harmless = DormantEnv::from([
            (OsString::from("GIT_AUTHOR_NAME"), OsString::from("someone")),
            (OsString::from("GIT_TRACE"), OsString::from("1")),
            (OsString::from("PATH"), OsString::from("/usr/bin")),
        ]);
        refuse_git_redirection(&harmless).expect("non-redirecting variables are not refused");
        refuse_git_redirection(&DormantEnv::new()).expect("an empty environment is accepted");

        // The gate refuses before it touches git or the cache.
        let fixture = dormant_fixture_repo("redirect", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let cache = fixture.dormant_fresh_cache("redirect");
        let env = DormantEnv::from([(
            OsString::from("GIT_DIR"),
            OsString::from(fixture.live.join(".git").as_str()),
        )]);
        let refusal = dormant_refusal(dormant_open_for_gate(
            &fixture.live,
            &pin,
            &dormant_fixture_authority(&pin),
            &cache,
            &env,
        ));
        assert!(refusal.starts_with("GIT_DIR is set"), "{refusal}");
        assert!(!cache.exists(), "refused only after the cache was touched");
    }

    /// The freeze refuses with `expected`, and every other step accepts the
    /// same HEAD: the guard, not the baseline, is what fired.
    fn dormant_assert_only_the_freeze_refuses(
        fixture: &DormantFixture,
        pin: &DormantPin,
        label: &str,
        expected: &str,
    ) {
        let cache = fixture.dormant_fresh_cache(label);
        let refusal = dormant_refusal_of(label, dormant_fixture_open(&fixture.live, pin, &cache));
        assert!(
            refusal.contains(expected),
            "{label}: expected {expected:?} in {refusal}"
        );
        let live = &fixture.live;
        refuse_git_redirection(&DormantEnv::new()).expect("step 1");
        dormant_verify_pin_record(pin, &dormant_fixture_authority(pin)).expect("step 2");
        dormant_verify_pin_commit(live, pin).expect("steps 3 and 4");
        dormant_verify_pin_history(live, pin).expect("step 5");
        dormant_verify_pin_inputs(live, pin).expect("step 6");
        dormant_verify_pin_frozen(live, pin).expect("step 6, frozen oids at P");
        verify_compatibility_surface(pin).expect("step 8");
        drop(dormant_open_copy(live, pin, &cache).expect("step 9: the baseline copy opens"));
    }

    #[test]
    fn the_frozen_surface_is_enforced_at_head() {
        let fixture = dormant_fixture_repo("frozen-committed", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        dormant_fixture_write(
            &fixture.live,
            "scripts/haqp_paths.py",
            b"# fixture paths, edited\n",
        );
        dormant_fixture_commit(&fixture.live, "edit a frozen script");
        dormant_assert_only_the_freeze_refuses(
            &fixture,
            &pin,
            "committed",
            "ADR-0023 §3 byte-freeze: HEAD:scripts/haqp_paths.py is",
        );

        let fixture = dormant_fixture_repo("frozen-dirty", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        dormant_fixture_write(
            &fixture.live,
            "docs/execution/phase1-suite-review.md",
            b"# fixture review, edited\n",
        );
        dormant_assert_only_the_freeze_refuses(
            &fixture,
            &pin,
            "dirty",
            "ADR-0023 §3 byte-freeze: docs/execution/phase1-suite-review.md on disk is",
        );

        // A same-size edit with its mtime restored, under repo-local stat
        // settings that let a plain `git status` miss it: the content hash
        // sees it, for a frozen file other than the packet too.
        let fixture = dormant_fixture_repo("frozen-stat", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        let live = &fixture.live;
        let packet = live.join("docs/execution/rulings/R-001-fixture.md");
        let old = SystemTime::now() - Duration::from_hours(1);
        let set_old = || {
            fs::File::options()
                .write(true)
                .open(&packet)
                .expect("open the packet")
                .set_modified(old)
                .expect("age the packet");
        };
        set_old();
        dormant_fixture_git(live, &["update-index", "--refresh"]);
        dormant_fixture_git(live, &["config", "core.checkStat", "minimal"]);
        dormant_fixture_git(live, &["config", "core.trustctime", "false"]);
        let edited = fs::read_to_string(&packet)
            .expect("read the ruling")
            .replacen("fixture", "FIXTURE", 1);
        fs::write(&packet, edited).expect("edit the ruling");
        set_old();
        // A plain git with the repository's own config, not the sanitized one
        // (which forces default stat checks).
        let status = Command::new("git")
            .current_dir(live)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "--no-optional-locks",
                "status",
                "--porcelain=v1",
                "--",
                "docs/execution/rulings",
            ])
            .output()
            .expect("status");
        assert!(
            status.status.success() && status.stdout.is_empty(),
            "a plain git status must miss this edit, or this case proves nothing"
        );
        dormant_assert_only_the_freeze_refuses(
            &fixture,
            &pin,
            "stat-invisible",
            "ADR-0023 §3 byte-freeze: docs/execution/rulings/R-001-fixture.md on disk is",
        );
    }

    /// Edits that index flags or the exec bit would hide from `git status`,
    /// and churn outside the frozen paths that the freeze must not see.
    #[test]
    fn the_frozen_surface_hashes_every_file_and_reads_only_its_paths() {
        // An edit git's index is told to ignore: the content hash still sees it.
        let fixture = dormant_fixture_repo("frozen-assume-unchanged", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        dormant_fixture_git(
            &fixture.live,
            &[
                "update-index",
                "--assume-unchanged",
                "scripts/haqp_paths.py",
            ],
        );
        dormant_fixture_write(
            &fixture.live,
            "scripts/haqp_paths.py",
            b"# fixture paths, hidden\n",
        );
        dormant_assert_only_the_freeze_refuses(
            &fixture,
            &pin,
            "assume-unchanged",
            "ADR-0023 §3 byte-freeze: scripts/haqp_paths.py on disk is",
        );

        // An exec-bit flip on a frozen script.
        let fixture = dormant_fixture_repo("frozen-mode", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        fs::set_permissions(
            fixture.live.join("scripts/haqp_paths.py"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("flip the exec bit");
        dormant_assert_only_the_freeze_refuses(
            &fixture,
            &pin,
            "exec-bit",
            "scripts/haqp_paths.py on disk has exec bit true",
        );

        // Churn outside the frozen paths, the locked corpus included, is not
        // the freeze's business: the check reads only the frozen pathspecs.
        let fixture = dormant_fixture_repo("frozen-outside", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        dormant_fixture_write(
            &fixture.live,
            "conformance/corpora/heldout/case-1.md",
            b"fabricated held-out case one, edited\n",
        );
        dormant_fixture_write(
            &fixture.live,
            "conformance/corpora/heldout/case-9.md",
            b"fabricated untracked held-out case\n",
        );
        dormant_fixture_write(&fixture.live, "crates/demo/src/untracked.rs", b"// new\n");
        verify_frozen_surface(&fixture.live, &pin, &dormant_fixture_authority(&pin))
            .expect("changes outside the frozen paths leave the freeze intact");
        let cache = fixture.dormant_fresh_cache("outside");
        drop(
            dormant_fixture_open(&fixture.live, &pin, &cache)
                .expect("the gate opens with churn outside the frozen paths"),
        );

        let fixture = dormant_fixture_repo("frozen-untracked", |_| {});
        let pin = dormant_fixture_pin(&fixture.live, &fixture.pin_commit);
        dormant_fixture_write(
            &fixture.live,
            "conformance/haqp/evidence/extra.json",
            b"{}\n",
        );
        dormant_assert_only_the_freeze_refuses(
            &fixture,
            &pin,
            "untracked",
            "differs from HEAD under the frozen surface: ?? conformance/haqp/evidence/extra.json",
        );
    }

    #[test]
    fn the_cache_may_not_live_inside_the_checkout() {
        let fixture = dormant_fixture_repo("cache-place", |_| {});
        let live = &fixture.live;
        let with = |value: &str| {
            DormantEnv::from([(OsString::from(DORMANT_CACHE_ENV), OsString::from(value))])
        };
        let inside = live.join("target/haqp-baseline");
        let refusal = dormant_refusal(dormant_cache_dir(live, &with(inside.as_str())));
        assert!(refusal.contains("is inside the checkout"), "{refusal}");
        assert!(!inside.exists(), "a refused cache was created anyway");

        // A link into the checkout is resolved, not trusted.
        fs::create_dir_all(live.join("target")).expect("create target");
        let link = fixture.scratch.path().join("link-into-checkout");
        std::os::unix::fs::symlink(live.join("target"), &link).expect("symlink");
        let refusal = dormant_refusal(dormant_cache_dir(live, &with(link.join("cache").as_str())));
        assert!(refusal.contains("is inside the checkout"), "{refusal}");

        let refusal = dormant_refusal(dormant_cache_dir(live, &with("target/haqp-baseline")));
        assert!(
            refusal.contains(
                "LIMINAL_HAQP_BASELINE_DIR=\"target/haqp-baseline\" must be an absolute path"
            ),
            "{refusal}"
        );
        let dotted = format!(
            "{}/../live/target/cache",
            fixture.scratch.path().join("elsewhere")
        );
        let refusal = dormant_refusal(dormant_cache_dir(live, &with(&dotted)));
        assert!(
            refusal.contains("must be an absolute path without `..`"),
            "{refusal}"
        );

        // The gate refuses the same placement when it is handed a cache.
        let pin = dormant_fixture_pin(live, &fixture.pin_commit);
        let handed = live.join("target/cache");
        let refusal = dormant_refusal(dormant_fixture_open(live, &pin, &handed));
        assert!(refusal.contains("is inside the checkout"), "{refusal}");
        assert!(!handed.exists(), "a refused cache was created anyway");

        // Outside the checkout an override is accepted, made private, and
        // keyed by the checkout's git common directory.
        let base = fixture.scratch.path().join("baseline-base");
        let cache = dormant_cache_dir(live, &with(base.as_str())).expect("an outside override");
        let common = fs::canonicalize(live.join(".git")).expect("common dir");
        let key = blake3::hash(common.to_str().expect("UTF-8").as_bytes()).to_hex();
        assert_eq!(cache, base.join(&key.as_str()[..16]));
        assert_eq!(
            fs::symlink_metadata(&base).expect("stat").mode() & 0o777,
            0o700
        );
        assert_eq!(
            dormant_default_cache_base(4242),
            "/var/tmp/liminal-haqp-baseline-4242",
            "verdict §3.2's default base, one per user"
        );
    }

    #[test]
    fn the_cache_base_is_private_to_its_owner() {
        let scratch = liminal_scratch::ScratchDir::new("dormant-cache-base").expect("scratch dir");
        let uid = dormant_effective_uid().expect("uid");
        let base = scratch.path().join("absent/base");
        dormant_secure_base(&base, uid).expect("an absent base is created");
        assert_eq!(
            fs::symlink_metadata(&base).expect("stat").mode() & 0o777,
            0o700
        );
        let refusal = dormant_refusal(dormant_secure_base(&base, uid.wrapping_add(1)));
        assert!(refusal.contains("is owned by uid"), "{refusal}");
        fs::set_permissions(&base, fs::Permissions::from_mode(0o755)).expect("chmod");
        let refusal = dormant_refusal(dormant_secure_base(&base, uid));
        assert!(refusal.contains("has mode 755"), "{refusal}");
        let link = scratch.path().join("link");
        std::os::unix::fs::symlink(&base, &link).expect("symlink");
        let refusal = dormant_refusal(dormant_secure_base(&link, uid));
        assert!(refusal.contains("is a symlink"), "{refusal}");
        let file = scratch.path().join("file");
        fs::write(&file, b"").expect("write");
        let refusal = dormant_refusal(dormant_secure_base(&file, uid));
        assert!(refusal.contains("is not a directory"), "{refusal}");
    }

    #[test]
    fn the_canary_replay_comparison_is_byte_exact() {
        let row = |id: &str, observed: &str| CanaryEvidence {
            id: id.to_owned(),
            gate: "status".to_owned(),
            violation: "set status to ratified".to_owned(),
            expected_failure: "status: expected \"proposed\"".to_owned(),
            observed_failure: observed.to_owned(),
            caught: true,
            mutation_semantics: "packet.status := ratified".to_owned(),
        };
        let records = vec![
            row("C01", "first"),
            row("C02", "second"),
            row("C03", "third"),
        ];
        let recorded = serde_json::to_vec_pretty(&records).expect("JSON");
        dormant_canary_replay_matches(&recorded, &recorded).expect("identical bytes pass");

        let mut flipped = records.clone();
        flipped[1].caught = false;
        let replay = serde_json::to_vec_pretty(&flipped).expect("JSON");
        let refusal = dormant_refusal(dormant_canary_replay_matches(&replay, &recorded));
        assert!(refusal.contains("at canary C02 (row 2)"), "{refusal}");

        let mut one_character = records.clone();
        one_character[2].observed_failure = "Third".to_owned();
        let replay = serde_json::to_vec_pretty(&one_character).expect("JSON");
        let refusal = dormant_refusal(dormant_canary_replay_matches(&replay, &recorded));
        assert!(refusal.contains("at canary C03 (row 3)"), "{refusal}");

        let replay = serde_json::to_vec_pretty(&records[..2]).expect("JSON");
        let refusal = dormant_refusal(dormant_canary_replay_matches(&replay, &recorded));
        assert!(refusal.contains("at canary C03 (row 3)"), "{refusal}");

        let mut trailing = recorded.clone();
        trailing.push(b'\n');
        let refusal = dormant_refusal(dormant_canary_replay_matches(&recorded, &trailing));
        assert!(
            refusal.contains(&format!(
                "at byte {} although every canary record parses equal",
                recorded.len()
            )),
            "{refusal}"
        );
    }

    /// The calls one function body makes, in source order: the called path
    /// (`a::b::c`) and its arguments' tokens. syn leaves macros opaque, so a
    /// call inside `ensure!` is not seen; the gate steps are plain calls.
    #[derive(Default)]
    struct DormantCalls(Vec<(String, String)>);

    impl<'ast> syn::visit::Visit<'ast> for DormantCalls {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(callee) = &*call.func {
                let path = callee
                    .path
                    .segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::");
                let args = quote::ToTokens::to_token_stream(&call.args).to_string();
                self.0.push((path, args));
            }
            syn::visit::visit_expr_call(self, call);
        }
    }

    /// The arms of every `match` in a body: each pattern's tokens and the
    /// paths its arm calls.
    #[derive(Default)]
    struct DormantArms(Vec<(String, Vec<String>)>);

    impl<'ast> syn::visit::Visit<'ast> for DormantArms {
        fn visit_arm(&mut self, arm: &'ast syn::Arm) {
            let mut calls = DormantCalls::default();
            syn::visit::Visit::visit_expr(&mut calls, &arm.body);
            // syn 3 folds an arm's guard into its pattern (`Pat::Guard`);
            // record the pattern alone, as syn 2's `Arm::pat` did.
            let pat = match &arm.pat {
                syn::Pat::Guard(guarded) => &*guarded.pat,
                pat => pat,
            };
            self.0.push((
                quote::ToTokens::to_token_stream(pat).to_string(),
                calls.0.into_iter().map(|(path, _)| path).collect(),
            ));
            syn::visit::visit_arm(self, arm);
        }
    }

    fn dormant_item_fn<'a>(file: &'a syn::File, name: &str) -> &'a syn::ItemFn {
        file.items
            .iter()
            .find_map(|item| match item {
                syn::Item::Fn(function) if function.sig.ident == name => Some(function),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no top-level fn {name}"))
    }

    fn dormant_calls_in(file: &syn::File, name: &str) -> Vec<(String, String)> {
        let mut calls = DormantCalls::default();
        syn::visit::Visit::visit_block(&mut calls, &dormant_item_fn(file, name).block);
        calls.0
    }

    /// The last path segment of each call.
    fn dormant_callees(calls: &[(String, String)]) -> Vec<&str> {
        calls
            .iter()
            .map(|(path, _)| path.rsplit("::").next().unwrap_or(path))
            .collect()
    }

    /// Every identifier in `tokens`, at any depth, macro arguments included.
    fn dormant_token_names(tokens: proc_macro2::TokenStream, names: &mut BTreeSet<String>) {
        for tree in tokens {
            match tree {
                proc_macro2::TokenTree::Group(group) => dormant_token_names(group.stream(), names),
                proc_macro2::TokenTree::Ident(ident) => {
                    names.insert(ident.to_string());
                }
                _ => {}
            }
        }
    }

    /// verdict §3.3's open path, step by step: the calls `dormant_open_for_gate`
    /// must make, exactly and in this order.
    const DORMANT_OPEN_STEPS: [&str; 10] = [
        "refuse_git_redirection",
        "dormant_require_git_version",
        "dormant_verify_pin_record",
        "dormant_verify_pin_commit",
        "dormant_verify_pin_history",
        "dormant_verify_pin_inputs",
        "dormant_verify_pin_frozen",
        "verify_frozen_surface",
        "verify_compatibility_surface",
        "dormant_open_copy",
    ];

    /// The `std::fs` (and `std::os::unix::fs`) calls that change the
    /// filesystem.
    const DORMANT_FS_WRITES: [&str; 12] = [
        "write",
        "rename",
        "copy",
        "create_dir",
        "create_dir_all",
        "remove_file",
        "remove_dir",
        "remove_dir_all",
        "hard_link",
        "set_permissions",
        "symlink",
        "soft_link",
    ];

    /// The `File` constructors that can open a file for writing.
    const DORMANT_FILE_WRITERS: [&str; 3] = ["create", "create_new", "options"];

    /// The builders whose only use is to create or open files and directories.
    const DORMANT_FS_BUILDERS: [&str; 2] = ["OpenOptions", "DirBuilder"];

    /// Whether a called path can change the filesystem, however it is
    /// spelled: a `std::fs` writer named through its module (`fs::write`,
    /// `std::fs::write`) or imported bare (`write`, unless `defined`, the
    /// functions of the file the call is in, has one of that name), a `File`
    /// constructor that opens for writing, or a filesystem builder.
    fn dormant_call_writes(path: &str, defined: &BTreeSet<String>) -> bool {
        let segments = path.split("::").collect::<Vec<_>>();
        let Some((last, init)) = segments.split_last() else {
            return false;
        };
        let writes = match init.last() {
            Some(&"fs") => DORMANT_FS_WRITES.contains(last),
            Some(&"File") => DORMANT_FILE_WRITERS.contains(last),
            Some(_) => false,
            None => DORMANT_FS_WRITES.contains(last) && !defined.contains(*last),
        };
        writes
            || segments
                .iter()
                .any(|segment| DORMANT_FS_BUILDERS.contains(segment))
    }

    /// The top-level functions a file defines.
    fn dormant_defined_fns(file: &syn::File) -> BTreeSet<String> {
        file.items
            .iter()
            .filter_map(|item| match item {
                syn::Item::Fn(function) => Some(function.sig.ident.to_string()),
                _ => None,
            })
            .collect()
    }

    /// The calls in a body that pass `live` itself as an argument: the
    /// called path and the argument's position.
    #[derive(Default)]
    struct DormantLiveArgs(Vec<(String, usize)>);

    impl<'ast> syn::visit::Visit<'ast> for DormantLiveArgs {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(callee) = &*call.func {
                let path = callee
                    .path
                    .segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::");
                for (index, arg) in call.args.iter().enumerate() {
                    if let syn::Expr::Path(arg) = arg
                        && arg.path.is_ident("live")
                    {
                        self.0.push((path.clone(), index));
                    }
                }
            }
            syn::visit::visit_expr_call(self, call);
        }
    }

    /// How often `ident` occurs in `tokens`, at any depth, macro arguments
    /// included.
    fn dormant_ident_count(tokens: proc_macro2::TokenStream, ident: &str) -> usize {
        tokens
            .into_iter()
            .map(|tree| match tree {
                proc_macro2::TokenTree::Group(group) => dormant_ident_count(group.stream(), ident),
                proc_macro2::TokenTree::Ident(name) => usize::from(name == ident),
                _ => 0,
            })
            .sum()
    }

    /// The name of parameter `index` of a top-level function in `file`.
    fn dormant_param_name(file: &syn::File, function: &str, index: usize) -> Option<String> {
        let signature = &dormant_item_fn(file, function).sig;
        match signature.inputs.iter().nth(index)? {
            syn::FnArg::Typed(typed) => match &*typed.pat {
                syn::Pat::Ident(ident) => Some(ident.ident.to_string()),
                _ => None,
            },
            syn::FnArg::Receiver(_) => None,
        }
    }

    /// `main.rs` sends the two gate subcommands to the dormant entries, which
    /// say what they verify, and leaves `Verify` on the live qualified gate.
    fn dormant_assert_main_dispatches_to_the_gates() {
        let main = syn::parse_file(include_str!("../main.rs")).expect("parse main.rs");
        let mut arms = DormantArms::default();
        syn::visit::Visit::visit_block(&mut arms, &dormant_item_fn(&main, "run_haq").block);
        let arm = |variant: &str| {
            let pattern = format!("HaqCommand :: {variant}");
            let (_, calls) = arms
                .0
                .iter()
                .find(|(pat, _)| *pat == pattern)
                .unwrap_or_else(|| panic!("run_haq has no arm for HaqCommand::{variant}"));
            calls.clone()
        };
        for (variant, gate, live) in [
            (
                "VerifyInventory",
                "liminal_xtask::haq::dormant::verify_dormant_inventory",
                "verify_inventory_repo",
            ),
            (
                "RunCanaries",
                "liminal_xtask::haq::dormant::run_dormant_canaries",
                "run_canaries_repo",
            ),
        ] {
            let calls = arm(variant);
            assert!(
                calls.iter().any(|call| call == gate),
                "HaqCommand::{variant} must dispatch to {gate}; it calls {calls:?}"
            );
            assert!(
                !calls.iter().any(|call| call.ends_with(live)),
                "HaqCommand::{variant} still calls the live {live}: {calls:?}"
            );
        }
        let verify = arm("Verify");
        assert!(
            verify
                .iter()
                .any(|call| call == "liminal_xtask::haq::verify_qualified_repo"),
            "HaqCommand::Verify must stay on the live qualified gate: {verify:?}"
        );
        let commands = main
            .items
            .iter()
            .find_map(|item| match item {
                syn::Item::Enum(commands) if commands.ident == "HaqCommand" => Some(commands),
                _ => None,
            })
            .expect("the HaqCommand enum");
        for variant in ["VerifyInventory", "RunCanaries"] {
            let attrs = &commands
                .variants
                .iter()
                .find(|candidate| candidate.ident == variant)
                .unwrap_or_else(|| panic!("HaqCommand has no {variant}"))
                .attrs;
            let mut doc = String::new();
            for attr in attrs.iter().filter(|attr| attr.path().is_ident("doc")) {
                if let syn::Meta::NameValue(value) = &attr.meta
                    && let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(line),
                        ..
                    }) = &value.value
                {
                    doc.push_str(&line.value());
                    doc.push(' ');
                }
            }
            let doc = doc.split_whitespace().collect::<Vec<_>>().join(" ");
            for citation in ["pinned dormant baseline", "ADR-0023 §3", "LIM-SAS-RQ-020"] {
                assert!(
                    doc.contains(citation),
                    "HaqCommand::{variant}'s doc string must say {citation:?}: {doc:?}"
                );
            }
        }
    }

    /// The open path makes verdict §3.3's checks in order and names each of
    /// its nine steps; step 9 verifies the copy on every open; and both gates
    /// open the committed pin with the compiled authority.
    fn dormant_assert_the_gates_take_the_open_path(source: &str, file: &syn::File) {
        let open = dormant_calls_in(file, "dormant_open_for_gate");
        assert_eq!(
            dormant_callees(&open),
            DORMANT_OPEN_STEPS,
            "dormant_open_for_gate must make exactly verdict §3.3's checks, in order"
        );
        let body = crate::haq::item_body(source, "dormant_open_for_gate").expect("the open path");
        for step in 1..=9 {
            assert!(
                [
                    format!("// {step}."),
                    format!("// {step} and"),
                    format!(" and {step}."),
                ]
                .iter()
                .any(|marker| body.contains(marker.as_str())),
                "the open path does not name its step {step}"
            );
        }
        assert!(
            dormant_callees(&dormant_calls_in(file, "dormant_open_copy"))
                .contains(&"dormant_verify_copy"),
            "step 9 must verify the copy on every open, not only when it builds one"
        );
        let committed = dormant_calls_in(file, "baseline_open");
        assert_eq!(
            dormant_callees(&committed),
            [
                "dormant_read_pin",
                "dormant_process_env",
                "dormant_cache_dir",
                "dormant_open_for_gate"
            ],
            "baseline_open must open the committed record through the gate's open path"
        );
        let (_, args) = committed.last().expect("the open call");
        assert!(
            args.contains("& DORMANT_AUTHORITY"),
            "baseline_open must judge the record against the compiled authority: {args}"
        );
        for (gate, body, report) in [
            (
                "verify_dormant_inventory",
                "dormant_inventory_report",
                "DORMANT_INVENTORY_REPORT",
            ),
            (
                "run_dormant_canaries",
                "dormant_canaries",
                "DORMANT_CANARIES_REPORT",
            ),
        ] {
            let calls = dormant_calls_in(file, gate);
            assert_eq!(
                dormant_callees(&calls).get(..3),
                Some(&["baseline_open", body, "dormant_publish_report"][..]),
                "{gate} must open the pinned baseline, run {body} at it and publish its report"
            );
            assert!(
                calls[2].1.contains(report),
                "{gate} must publish to {report}: {}",
                calls[2].1
            );
        }
        assert_eq!(
            dormant_callees(&dormant_calls_in(file, "dormant_inventory_report")).first(),
            Some(&"dormant_inventory"),
            "the inventory report is written only after the dormant inventory passes"
        );
        assert_eq!(
            dormant_calls_in(file, "dormant_inventory"),
            [(
                "super::verify_inventory_repo".to_owned(),
                "baseline . dormant_root () , live".to_owned()
            )],
            "the dormant inventory judges the copy and hands the live checkout only to the \
             held-out alias scan"
        );
    }

    /// In `name`, every use of the live checkout hands it whole to a function
    /// that may hold it: the open path `baseline_open` (which builds only in
    /// the cache, refused inside the checkout), `verify_inventory_repo` as
    /// `head`, which reaches only the held-out alias scan, or a function of
    /// this file whose own parameter is `live`, which is checked in turn. The
    /// checkout is never joined into a path, bound to another name or handed
    /// to anything else, so nothing else in the gates can address it.
    fn dormant_assert_live_reaches_only_its_holders(
        file: &syn::File,
        defined: &BTreeSet<String>,
        name: &str,
    ) {
        let function = dormant_item_fn(file, name);
        let mut handed = DormantLiveArgs::default();
        syn::visit::Visit::visit_block(&mut handed, &function.block);
        let refused = handed
            .0
            .iter()
            .filter(|(path, index)| {
                let held = match path.as_str() {
                    "baseline_open" => *index == 0,
                    "super::verify_inventory_repo" => *index == 1,
                    local => {
                        defined.contains(local)
                            && dormant_param_name(file, local, *index).as_deref() == Some("live")
                    }
                };
                !held
            })
            .collect::<Vec<_>>();
        assert!(
            refused.is_empty(),
            "{name} hands the live checkout to {refused:?}; the dormant gates hand it only to \
             baseline_open, to verify_inventory_repo as head and to their own `live` parameters"
        );
        let uses = dormant_ident_count(quote::ToTokens::to_token_stream(&function.block), "live");
        assert_eq!(
            uses,
            handed.0.len(),
            "{name} uses the live checkout other than by handing it whole to a function: it \
             joins it into a path, binds it or passes it to a method"
        );
    }

    /// The held-out alias scan, the one check that reads the live checkout,
    /// writes nothing: no call it makes, nor any call a `haq.rs` function it
    /// reaches makes, can change the filesystem.
    fn dormant_assert_the_alias_scan_writes_nothing(haq: &syn::File) {
        let defined = dormant_defined_fns(haq);
        let scan = "verify_locked_corpus_has_no_aliases".to_owned();
        let mut seen = BTreeSet::from([scan.clone()]);
        let mut pending = vec![scan];
        while let Some(name) = pending.pop() {
            for (path, _) in dormant_calls_in(haq, &name) {
                assert!(
                    !dormant_call_writes(&path, &defined),
                    "the held-out alias scan must only read the live checkout: {name} calls {path}"
                );
                if defined.contains(&path) && seen.insert(path.clone()) {
                    pending.push(path);
                }
            }
        }
    }

    /// The calls that find a checkout without being handed one: `repo_root`
    /// starts from the working directory, which the others read or set.
    const DORMANT_AMBIENT_ROOTS: [&str; 3] = ["repo_root", "current_dir", "set_current_dir"];

    /// Whether `expr` names a fixed path: a string literal, a constant, or a
    /// path built only from those. Written to, it resolves against the working
    /// directory or names one place on every machine, not a root it was given.
    fn dormant_fixed_path(expr: &syn::Expr) -> bool {
        match expr {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(_),
                ..
            }) => true,
            syn::Expr::Path(path) => path.path.segments.last().is_some_and(|last| {
                let name = last.ident.to_string();
                name.chars().any(|c| c.is_ascii_uppercase())
                    && !name.chars().any(|c| c.is_ascii_lowercase())
            }),
            syn::Expr::Reference(reference) => dormant_fixed_path(&reference.expr),
            syn::Expr::Paren(paren) => dormant_fixed_path(&paren.expr),
            syn::Expr::Call(call) => {
                !call.args.is_empty() && call.args.iter().all(dormant_fixed_path)
            }
            syn::Expr::MethodCall(call) => {
                dormant_fixed_path(&call.receiver) && call.args.iter().all(dormant_fixed_path)
            }
            _ => false,
        }
    }

    /// The ways one body could reach a checkout it was not handed: a call to
    /// one of [`DORMANT_AMBIENT_ROOTS`], `CARGO_MANIFEST_DIR`, or a filesystem
    /// write (in `defined`'s sense) or `open`/`create` to a fixed path.
    struct DormantAmbient<'a> {
        defined: &'a BTreeSet<String>,
        found: Vec<String>,
    }

    impl<'ast> syn::visit::Visit<'ast> for DormantAmbient<'_> {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(callee) = &*call.func {
                let segments = callee
                    .path
                    .segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect::<Vec<_>>();
                let path = segments.join("::");
                if segments
                    .last()
                    .is_some_and(|last| DORMANT_AMBIENT_ROOTS.contains(&last.as_str()))
                {
                    self.found.push(format!("calls {path}"));
                }
                if dormant_call_writes(&path, self.defined)
                    && call.args.first().is_some_and(dormant_fixed_path)
                {
                    self.found.push(format!(
                        "writes a fixed path: {path}({})",
                        quote::ToTokens::to_token_stream(&call.args)
                    ));
                }
            }
            syn::visit::visit_expr_call(self, call);
        }

        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if (call.method == "open" || call.method == "create")
                && call.args.first().is_some_and(dormant_fixed_path)
            {
                self.found.push(format!(
                    "opens a fixed path: .{}({})",
                    call.method,
                    quote::ToTokens::to_token_stream(&call.args)
                ));
            }
            syn::visit::visit_expr_method_call(self, call);
        }

        fn visit_lit_str(&mut self, lit: &'ast syn::LitStr) {
            if lit.value().contains("CARGO_MANIFEST_DIR") {
                self.found.push("names CARGO_MANIFEST_DIR".to_owned());
            }
        }

        fn visit_macro(&mut self, mac: &'ast syn::Macro) {
            let mut names = BTreeSet::new();
            dormant_token_names(mac.tokens.clone(), &mut names);
            if mac.tokens.to_string().contains("CARGO_MANIFEST_DIR") {
                self.found.push("names CARGO_MANIFEST_DIR".to_owned());
            }
            for root in DORMANT_AMBIENT_ROOTS {
                if names.contains(root) {
                    self.found.push(format!(
                        "names {root} in {}!",
                        quote::ToTokens::to_token_stream(&mac.path)
                    ));
                }
            }
        }
    }

    /// The `haq.rs` code the gates reach past the open path finds no checkout
    /// of its own. From each `super::` function a gate calls, every `haq.rs`
    /// function reached by name is walked. None calls `repo_root`, reads or
    /// sets the working directory, names `CARGO_MANIFEST_DIR` or writes to a
    /// fixed path, which would resolve against the working directory. So these
    /// functions write only under the roots they are handed (the copy B or
    /// their own scratch), and the live checkout reaches them only as the
    /// alias scan's `head`.
    fn dormant_assert_the_reached_helpers_find_no_checkout(
        haq: &syn::File,
        reached: BTreeSet<String>,
    ) {
        let defined = dormant_defined_fns(haq);
        for name in &reached {
            assert!(
                defined.contains(name),
                "the dormant gates call super::{name}, which is no top-level fn of haq.rs, so \
                 this walk cannot follow it"
            );
        }
        let mut seen = reached.clone();
        let mut pending = Vec::from_iter(reached);
        while let Some(name) = pending.pop() {
            let mut ambient = DormantAmbient {
                defined: &defined,
                found: Vec::new(),
            };
            syn::visit::Visit::visit_item_fn(&mut ambient, dormant_item_fn(haq, &name));
            assert!(
                ambient.found.is_empty(),
                "the dormant gates reach {name} in haq.rs, which finds a checkout it was not \
                 handed: {:?}",
                ambient.found
            );
            for (path, _) in dormant_calls_in(haq, &name) {
                let callee = path
                    .strip_prefix("self::")
                    .or_else(|| path.strip_prefix("crate::haq::"))
                    .unwrap_or(&path);
                if defined.contains(callee) && seen.insert(callee.to_owned()) {
                    pending.push(callee.to_owned());
                }
            }
        }
        assert!(
            seen.contains("run_canary_suite")
                && seen.contains("verify_locked_corpus_has_no_aliases"),
            "the walk must reach the canary suite and the alias scan: {seen:?}"
        );
    }

    /// The canaries gate compares the replay's bytes with the copy's committed
    /// evidence. Outside the open path (which builds only in the cache,
    /// refused inside the checkout) neither gate writes anything but its
    /// report under `target/haqp/dormant`: every filesystem write they reach
    /// in this file is the report writer's, however it is spelled, and the
    /// live checkout reaches `haq.rs` only as the alias scan's `head`, which
    /// writes nothing.
    fn dormant_assert_the_gates_write_only_reports(file: &syn::File, haq: &syn::File) {
        let canaries = dormant_calls_in(file, "dormant_canaries");
        for (path, args) in [
            ("serde_json::to_vec_pretty", "& records"),
            ("dormant_canary_replay_matches", "& replay , & recorded"),
        ] {
            assert!(
                canaries.iter().any(|call| call.0 == path && call.1 == args),
                "dormant_canaries must call {path}({args}): {canaries:?}"
            );
        }
        let defined = dormant_defined_fns(file);
        let gates = ["verify_dormant_inventory", "run_dormant_canaries"].map(str::to_owned);
        let mut seen = BTreeSet::from(gates.clone());
        let mut pending = Vec::from(gates);
        let mut writers = BTreeSet::new();
        let mut helpers = BTreeSet::new();
        while let Some(name) = pending.pop() {
            for (path, _) in dormant_calls_in(file, &name) {
                if let Some(helper) = path.strip_prefix("super::") {
                    helpers.insert(helper.to_owned());
                }
                let callee = path.rsplit("::").next().unwrap_or(&path).to_owned();
                assert!(
                    callee != "run_canaries_repo",
                    "{name} reaches the live canaries runner, which writes tracked evidence"
                );
                assert!(
                    callee != "repo_root" && callee != "current_dir",
                    "{name} finds a checkout through {path}; the dormant gates judge only the \
                     live checkout they are given"
                );
                if dormant_call_writes(&path, &defined) {
                    writers.insert(name.clone());
                }
                if defined.contains(&callee)
                    && callee != "baseline_open"
                    && seen.insert(callee.clone())
                {
                    pending.push(callee);
                }
            }
            if name != "dormant_report_path" {
                dormant_assert_live_reaches_only_its_holders(file, &defined, &name);
            }
        }
        assert_eq!(
            writers,
            BTreeSet::from([
                "dormant_withdraw_report".to_owned(),
                "dormant_write_report".to_owned()
            ]),
            "the dormant gates may write only through the report writer"
        );
        for writer in &writers {
            assert_eq!(
                dormant_callees(&dormant_calls_in(file, writer)).first(),
                Some(&"dormant_report_path"),
                "{writer} must write at dormant_report_path and nowhere else"
            );
        }
        assert_eq!(
            quote::ToTokens::to_token_stream(&dormant_item_fn(file, "dormant_report_path").block)
                .to_string(),
            "{ live . join (DORMANT_REPORT_DIR) . join (name) }",
            "a report path is the live checkout joined to DORMANT_REPORT_DIR and a report name"
        );
        assert_eq!(DORMANT_REPORT_DIR, "target/haqp/dormant");
        assert_eq!(
            dormant_report_path(Utf8Path::new("/live"), DORMANT_CANARIES_REPORT),
            "/live/target/haqp/dormant/canaries.json"
        );
        dormant_assert_the_alias_scan_writes_nothing(haq);
        dormant_assert_the_reached_helpers_find_no_checkout(haq, helpers);
    }

    /// In `verify_inventory_repo`, `head` reaches the held-out alias scan and
    /// nothing else: every other check judges the baseline.
    fn dormant_assert_only_the_alias_scan_reads_head(haq: &syn::File) {
        let function = dormant_item_fn(haq, "verify_inventory_repo");
        let params = function
            .sig
            .inputs
            .iter()
            .map(|input| quote::ToTokens::to_token_stream(input).to_string())
            .collect::<Vec<_>>();
        assert_eq!(params, ["baseline : & Utf8Path", "head : & Utf8Path"]);
        let readers = function
            .block
            .stmts
            .iter()
            .filter(|stmt| {
                let mut names = BTreeSet::new();
                dormant_token_names(quote::ToTokens::to_token_stream(*stmt), &mut names);
                names.contains("head")
            })
            .map(|stmt| quote::ToTokens::to_token_stream(stmt).to_string())
            .collect::<Vec<_>>();
        assert_eq!(
            readers,
            ["verify_locked_corpus_has_no_aliases (head) ? ;"],
            "in verify_inventory_repo only the held-out alias scan may read head"
        );
    }

    /// Structural (verdict §7): the gate subcommands dispatch to the dormant
    /// entries, the open path names its nine steps, `head` reaches only the
    /// alias scan, and the canaries gate compares bytes. Both gates write only
    /// their reports.
    #[test]
    fn the_dormant_gates_compose_the_pinned_checks() {
        dormant_assert_main_dispatches_to_the_gates();
        let source = include_str!("dormant.rs");
        let file = syn::parse_file(source).expect("parse dormant.rs");
        let haq = syn::parse_file(include_str!("../haq.rs")).expect("parse haq.rs");
        dormant_assert_the_gates_take_the_open_path(source, &file);
        dormant_assert_the_gates_write_only_reports(&file, &haq);
        dormant_assert_only_the_alias_scan_reads_head(&haq);
    }

    /// Two writers of one report in one process, as threaded `cargo test`
    /// runs the inventory gate's tests, never share a staging file, so
    /// neither renames the other's away. Every write publishes whole and
    /// leaves no staging file behind. Portable: a scratch live root. The
    /// writers start each round together and the rounds are few: a rename
    /// over an existing file flushes it on ext4, which takes seconds on a
    /// loaded machine. A writer records a failed write and goes on, so no
    /// writer leaves the others waiting at the barrier.
    #[test]
    fn concurrent_report_writes_never_share_a_staging_file() {
        let scratch = liminal_scratch::ScratchDir::new("dormant-report-writers").expect("scratch");
        let live = scratch.path();
        let dir = dormant_report_path(live, DORMANT_INVENTORY_REPORT)
            .parent()
            .expect("the report dir")
            .to_owned();
        assert_ne!(
            dormant_staging_path(&dir, DORMANT_INVENTORY_REPORT),
            dormant_staging_path(&dir, DORMANT_INVENTORY_REPORT),
            "two writes of one report in one process must stage in different files"
        );
        let payloads = (0..4)
            .map(|writer| format!("{{\"writer\":{writer}}}\n").into_bytes())
            .collect::<Vec<_>>();
        let start = std::sync::Barrier::new(payloads.len());
        let failures = std::thread::scope(|threads| {
            let writers = payloads
                .iter()
                .map(|payload| {
                    let start = &start;
                    threads.spawn(move || {
                        (0..2)
                            .filter_map(|_| {
                                start.wait();
                                dormant_write_report(live, DORMANT_INVENTORY_REPORT, payload)
                                    .err()
                                    .map(|error| format!("{error:#}"))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect::<Vec<_>>();
            writers
                .into_iter()
                .flat_map(|writer| writer.join().expect("a writer thread"))
                .collect::<Vec<_>>()
        });
        assert!(
            failures.is_empty(),
            "every concurrent write must publish its report: {failures:?}"
        );
        let published =
            fs::read(dormant_report_path(live, DORMANT_INVENTORY_REPORT)).expect("the report");
        assert!(
            payloads.contains(&published),
            "the report is one writer's whole payload"
        );
        let left = fs::read_dir(&dir)
            .expect("list the report dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect::<Vec<_>>();
        assert_eq!(
            left,
            [OsString::from(DORMANT_INVENTORY_REPORT)],
            "no staging file is left"
        );
    }

    /// The checkout this crate was built from.
    fn dormant_repo_root() -> Utf8PathBuf {
        let path = fs::canonicalize(Utf8Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .expect("resolve the repository root");
        Utf8PathBuf::from_path_buf(path).expect("UTF-8 repository root")
    }

    /// The committed record and the compiled authority are the same pin: a
    /// re-pin must change both (verdict §3.1). Portable: it reads only the
    /// committed record.
    #[test]
    fn the_pin_matches_the_compiled_authority() {
        let pin = dormant_read_pin(&dormant_repo_root()).expect("the committed pin record");
        dormant_verify_pin_record(&pin, &DORMANT_AUTHORITY)
            .expect("the record agrees with DORMANT_AUTHORITY");
        assert_eq!(pin.commit, DORMANT_AUTHORITY.commit);
        let mut moved = pin.clone();
        moved.packet.blake3 = dormant_flip_hex(&moved.packet.blake3);
        let refusal = dormant_refusal(dormant_verify_pin_record(&moved, &DORMANT_AUTHORITY));
        assert!(
            refusal.contains("differs from the compiled authority"),
            "{refusal}"
        );
    }

    /// The record names the clean, passing merge receipt of its own commit,
    /// by digest. Portable: the receipt is committed.
    #[test]
    fn the_pin_names_the_receipted_baseline() {
        let root = dormant_repo_root();
        let pin = dormant_read_pin(&root).expect("the committed pin record");
        let digest = dormant_check_receipt(&root, &pin.commit, &pin.attestation.receipt)
            .expect("the receipt is a clean passing merge run of the pin");
        assert_eq!(digest, pin.attestation.sha256, "the receipt's bytes moved");
        let refusal = dormant_refusal(dormant_check_receipt(
            &root,
            &dormant_flip_hex(&pin.commit),
            &pin.attestation.receipt,
        ));
        assert!(refusal.contains("not the pin"), "{refusal}");
    }

    /// Host: needs P's objects (full history). Every field of the committed
    /// record is derived again from git and equals the record.
    #[test]
    fn the_pin_record_rederives_from_git() {
        let root = dormant_repo_root();
        let pin = dormant_read_pin(&root).expect("the committed pin record");
        let derived = dormant_derive_pin(&root, &pin.commit, &pin.attestation.receipt)
            .expect("derive the pin from git");
        assert_eq!(
            derived, pin,
            "the committed record no longer derives from git"
        );
    }

    /// Host: the real baseline copy opens through the gate path with the
    /// compiled authority, so its content manifest matches the record.
    #[test]
    fn the_materialized_baseline_matches_its_manifest() {
        let baseline = baseline_open(&dormant_repo_root()).expect("open the pinned baseline");
        let root = baseline.dormant_root();
        let indexed = dormant_index_paths(root).expect("index paths");
        let manifest = dormant_manifest(root, &indexed).expect("manifest");
        let made = &baseline.dormant_pin().materialization;
        assert_eq!(manifest.digest, made.manifest_blake3);
        assert_eq!(
            (manifest.files, manifest.executables, manifest.bytes),
            (made.files, made.executables, made.bytes)
        );
        assert!(
            !root.join(DORMANT_EXCLUDED).exists(),
            "the copy must hold no corpora"
        );
    }

    /// The real checkout's pin, environment and cache, with the real copy
    /// open. It is opened from the real checkout before any mirror reaches
    /// the cache, so a mirror test only ever opens the real copy: one built
    /// from a mirror would borrow the mirror's objects, which go with the test.
    struct DormantReal {
        live: Utf8PathBuf,
        pin: DormantPin,
        env: DormantEnv,
        cache: Utf8PathBuf,
        baseline: DormantBaseline,
    }

    fn dormant_real() -> DormantReal {
        let live = dormant_repo_root();
        let env = dormant_process_env();
        let pin = dormant_read_pin(&live).expect("the committed pin record");
        let cache = dormant_cache_dir(&live, &env).expect("the real baseline cache");
        let baseline =
            baseline_open(&live).expect("open the pinned baseline from the real checkout");
        assert_eq!(
            baseline.dormant_root(),
            cache.join(&pin.commit),
            "the real copy lives in the real cache"
        );
        DormantReal {
            live,
            pin,
            env,
            cache,
            baseline,
        }
    }

    /// A scratch repository with no object of its own: `alternates` lends it
    /// every object of the real one. It starts with no commit and nothing
    /// checked out; its only checkout is a child of P built without the
    /// corpus, so no tree holding the corpus reaches a disk.
    struct DormantMirror {
        scratch: liminal_scratch::ScratchDir,
        repo: Utf8PathBuf,
    }

    fn dormant_mirror(real: &DormantReal, label: &str) -> DormantMirror {
        let scratch = liminal_scratch::ScratchDir::new(&format!("dormant-mirror-{label}"))
            .expect("scratch dir");
        let repo = scratch.path().join("mirror");
        fs::create_dir_all(&repo).expect("create the mirror");
        dormant_fixture_git(
            &repo,
            &[
                "init",
                "--quiet",
                "--template=",
                "--initial-branch=main",
                "--object-format=sha1",
            ],
        );
        let objects = dormant_git_common_dir(&real.live)
            .expect("the real common dir")
            .join("objects");
        fs::write(
            repo.join(".git/objects/info/alternates"),
            format!("{objects}\n"),
        )
        .expect("lend the mirror the real objects");
        DormantMirror { scratch, repo }
    }

    /// Where the placeholder for the locked corpus sits in a mirror's child.
    const DORMANT_PLACEHOLDER_PATH: &str = "conformance/corpora/heldout/placeholder.md";

    /// Commit D0, a child of P whose tree is T' plus a fabricated placeholder
    /// for the locked corpus, and check it out in the mirror. Only T', which
    /// holds no corpus, and the placeholder are ever read or written.
    fn dormant_mirror_checkout_child(mirror: &DormantMirror, pin: &DormantPin) -> String {
        let repo = &mirror.repo;
        let pruned = dormant_pruned_tree(repo, &pin.tree, repo).expect("prune P's tree");
        assert_eq!(
            pruned, pin.materialization.pruned_tree,
            "the mirror prunes P to the pinned T'"
        );
        let placeholder = dormant_fixture_git_raw(
            repo,
            &["hash-object", "-w", "--stdin"],
            &[],
            Some(b"fabricated placeholder for the locked corpus; it holds no held-out bytes\n"),
        );
        let placeholder = String::from_utf8(placeholder).expect("blob id");
        let index = repo.join(".git/dormant-child-index");
        let env = [("GIT_INDEX_FILE", index.as_str())];
        dormant_fixture_git_raw(repo, &["read-tree", &pruned], &env, None);
        let info = format!("100644,{},{DORMANT_PLACEHOLDER_PATH}", placeholder.trim());
        dormant_fixture_git_raw(
            repo,
            &["update-index", "--add", "--cacheinfo", &info],
            &env,
            None,
        );
        let tree = String::from_utf8(dormant_fixture_git_raw(repo, &["write-tree"], &env, None))
            .expect("tree id");
        fs::remove_file(&index).expect("drop the scratch index");
        let child = dormant_fixture_git(
            repo,
            &[
                "commit-tree",
                "--no-gpg-sign",
                "-p",
                &pin.commit,
                "-m",
                "D0: the pin without its corpus, a placeholder in its place",
                tree.trim(),
            ],
        );
        dormant_fixture_git(repo, &["update-ref", "refs/heads/main", &child]);
        dormant_fixture_git(repo, &["read-tree", "--reset", "-u", &child]);
        child
    }

    /// Edit one file of the mirror's checkout in place.
    fn dormant_mirror_edit(repo: &Utf8Path, path: &str, edit: impl FnOnce(String) -> String) {
        let full = repo.join(path);
        let text = fs::read_to_string(&full).unwrap_or_else(|error| panic!("read {path}: {error}"));
        let edited = edit(text.clone());
        assert_ne!(edited, text, "the drift must change {path}");
        fs::write(&full, edited).unwrap_or_else(|error| panic!("write {path}: {error}"));
    }

    /// `text` with `line` (1-based) inserted before line `at`.
    fn dormant_insert_line(text: &str, at: usize, line: &str) -> String {
        let mut lines = text.split_inclusive('\n').collect::<Vec<_>>();
        let inserted = format!("{line}\n");
        lines.insert(at - 1, &inserted);
        lines.concat()
    }

    /// `text` without line `at` (1-based), which must satisfy `expected`.
    fn dormant_remove_line(text: &str, at: usize, expected: impl Fn(&str) -> bool) -> String {
        let mut lines = text.split_inclusive('\n').collect::<Vec<_>>();
        assert!(
            expected(lines[at - 1]),
            "line {at} is not the one to remove: {:?}",
            lines[at - 1]
        );
        lines.remove(at - 1);
        lines.concat()
    }

    /// The first 1-based line of `text` that satisfies `wanted`.
    fn dormant_find_line(text: &str, wanted: impl Fn(&str) -> bool) -> usize {
        text.lines()
            .position(wanted)
            .expect("the drift's coordinate exists at P")
            + 1
    }

    /// Drift the code the dormant baseline does not judge: an anchored
    /// coordinate, an oracle, a requirement clause, a runtime dependency, a new
    /// concurrent and durable member, the concurrency census, the durable
    /// census and an ignored test.
    fn dormant_drift_production(repo: &Utf8Path, packet: &Packet) {
        let mutant = packet
            .mutants
            .iter()
            .find(|mutant| mutant.id == "P1-M001")
            .expect("P declares P1-M001");
        let (file, line) = mutant.source.rsplit_once(':').expect("a file:line source");
        let line: usize = line.parse().expect("a numeric line");
        dormant_mirror_edit(repo, file, |text| {
            dormant_insert_line(
                &text,
                line,
                "// drift at HEAD: a line above P1-M001's anchor",
            )
        });
        dormant_mirror_edit(repo, "crates/liminal-query/src/lib.rs", |text| {
            assert!(text.contains("fn incremental_paragraph_oracle("));
            let renamed = text.replace("incremental_paragraph_oracle", "paragraph_oracle_renamed");
            format!("{renamed}\nuse liminal_source::paragraph::parse as p;\n")
        });
        dormant_mirror_edit(repo, "crates/liminal-query/Cargo.toml", |text| {
            text.replacen(
                "[dependencies]\n",
                "[dependencies]\nsalsa = \"0.23.0\"\n",
                1,
            )
        });
        dormant_mirror_edit(repo, "Cargo.lock", |text| {
            assert!(
                !text.contains("name = \"salsa\""),
                "P's lockfile has no salsa"
            );
            format!(
                "{text}\n[[package]]\nname = \"salsa\"\nversion = \"0.23.0\"\nsource = \
                 \"registry+https://github.com/rust-lang/crates.io-index\"\n"
            )
        });
        dormant_mirror_edit(repo, "Cargo.toml", |text| {
            text.replacen(
                "members = [\"crates/*\", ",
                "members = [\"crates/*\", \"dialects/*\", ",
                1,
            )
        });
        dormant_fixture_write(
            repo,
            "dialects/x/Cargo.toml",
            b"[package]\nname = \"liminal-dialect-x\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        );
        dormant_fixture_write(
            repo,
            "dialects/x/src/lib.rs",
            b"use std::sync::Mutex;\n\npub fn drift(file: &std::fs::File, slot: &Mutex<u8>) {\n    \
              std::thread::spawn(|| {});\n    file.sync_all().ok();\n    *slot.lock().unwrap() = 1;\n}\n",
        );
    }

    /// The censuses' coordinates, checked at P before they move: the
    /// concurrency census's `crash.rs:34`, a `txn.commit` in `runner.rs`, and
    /// the `#[ignore]` at `migration.rs:7`.
    fn dormant_drift_censuses(repo: &Utf8Path) {
        let census = fs::read_to_string(repo.join("conformance/haqp/evidence/concurrency.json"))
            .expect("P's concurrency evidence");
        assert!(
            census.contains("crates/liminal-daemon/src/crash.rs:34:Mutex<"),
            "P's concurrency census names crash.rs:34"
        );
        dormant_mirror_edit(repo, "crates/liminal-daemon/src/crash.rs", |text| {
            assert!(
                text.lines()
                    .nth(33)
                    .is_some_and(|line| line.contains("Mutex<"))
            );
            dormant_insert_line(&text, 34, "// drift at HEAD: crash.rs:34 moves down a line")
        });
        dormant_mirror_edit(repo, "crates/liminal-daemon/src/runner.rs", |text| {
            let at = dormant_find_line(&text, |line| line.trim() == "txn.commit(meta.clone())?;");
            dormant_remove_line(&text, at, |line| line.contains("txn.commit"))
        });
        dormant_mirror_edit(repo, "conformance/tests/classes/migration.rs", |text| {
            dormant_remove_line(&text, 7, |line| line.starts_with("#[ignore"))
        });
    }

    /// The requirement drift: D19.1's clause reworded, and a second D19.1
    /// definition site.
    fn dormant_drift_requirements(repo: &Utf8Path) {
        dormant_mirror_edit(repo, "docs/execution/M19.md", |text| {
            let at = dormant_find_line(&text, |line| line.starts_with("- **D19.1 —**"));
            let mut lines = text
                .split_inclusive('\n')
                .map(str::to_owned)
                .collect::<Vec<_>>();
            assert!(lines[at - 1].contains("ephemeral"), "{}", lines[at - 1]);
            lines[at - 1] = lines[at - 1].replacen("ephemeral", "durable", 1);
            lines.push("\n- **D19.1 —** a second definition site, added at HEAD.\n".to_owned());
            lines.concat()
        });
    }

    /// verdict §7's drift at HEAD, committed as D, a child of the mirror's D0.
    fn dormant_drift_head(mirror: &DormantMirror) -> String {
        let repo = &mirror.repo;
        let packet = crate::haq::read_packet(repo).expect("P's packet in the mirror");
        dormant_drift_production(repo, &packet);
        dormant_drift_censuses(repo);
        dormant_drift_requirements(repo);
        dormant_fixture_commit(repo, "D: drift at HEAD outside the frozen surface");
        dormant_fixture_git(repo, &["rev-parse", "HEAD"])
    }

    /// Both dormant reports for `live`, through the gate's open path with the
    /// compiled authority and the real cache, which is only ever opened.
    fn dormant_gate_reports(real: &DormantReal, live: &Utf8Path) -> (Vec<u8>, Vec<u8>) {
        let baseline =
            dormant_open_for_gate(live, &real.pin, &DORMANT_AUTHORITY, &real.cache, &real.env)
                .expect("the gate opens the pinned baseline from this checkout");
        assert_eq!(
            baseline.dormant_root(),
            real.baseline.dormant_root(),
            "the mirror opens the real copy and builds none"
        );
        let inventory =
            dormant_inventory_report(live, &baseline).expect("the dormant inventory passes");
        let canaries = dormant_canaries(live, &baseline).expect("the dormant canaries pass");
        (inventory, canaries)
    }

    /// git's view of every tracked file outside the locked corpus.
    fn dormant_tracked_status(live: &Utf8Path) -> String {
        let status = dormant_git_bytes(
            live,
            &[
                "--no-optional-locks",
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=no",
                "--",
                ".",
                ":(top,exclude)conformance/corpora",
            ],
        )
        .expect("git status of the tracked files");
        String::from_utf8_lossy(&status).replace('\0', "\n")
    }

    /// What any write changes about a file, whatever bytes it writes: device,
    /// inode, mode, size, and modification and change times to the
    /// nanosecond. `None` when the tracked file is absent.
    type DormantStat = Option<(u64, u64, u32, u64, i64, i64, i64, i64)>;

    /// The stat identity of every tracked file outside the corpora, by path.
    /// `git status` compares content, so it cannot see a file rewritten with
    /// the bytes it already holds, which is what a write of a replay that
    /// matched P's evidence would be. This sees that write, and a rename over
    /// the file.
    fn dormant_tracked_stats(live: &Utf8Path) -> BTreeMap<String, DormantStat> {
        let listed = dormant_git_bytes(
            live,
            &[
                "ls-files",
                "-z",
                "--",
                ".",
                ":(top,exclude)conformance/corpora",
            ],
        )
        .expect("list the tracked files outside the corpora");
        listed
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| {
                let path = String::from_utf8(path.to_vec()).expect("a UTF-8 tracked path");
                let stat = match fs::symlink_metadata(live.join(&path)) {
                    Ok(meta) => Some((
                        meta.dev(),
                        meta.ino(),
                        meta.mode(),
                        meta.size(),
                        meta.mtime(),
                        meta.mtime_nsec(),
                        meta.ctime(),
                        meta.ctime_nsec(),
                    )),
                    Err(error) if error.kind() == ErrorKind::NotFound => None,
                    Err(error) => panic!("stat the tracked {path}: {error}"),
                };
                (path, stat)
            })
            .collect()
    }

    /// Host: both gates pass at the real pinned baseline. The canaries
    /// report is P's committed `canaries.json` byte for byte, the inventory
    /// report holds the pin's ids and digests and no path, and the run leaves
    /// every tracked file as it found it: its content, and also its inode and
    /// times, so a rewrite with identical bytes is seen too.
    #[test]
    fn the_dormant_gates_accept_the_pinned_baseline() {
        let real = dormant_real();
        let live = &real.live;
        let stats = dormant_tracked_stats(live);
        assert!(
            stats
                .get("conformance/haqp/evidence/canaries.json")
                .is_some_and(Option::is_some),
            "the tracked canaries evidence must be on disk for its stat to be watched"
        );
        let before = dormant_tracked_status(live);
        for name in [DORMANT_INVENTORY_REPORT, DORMANT_CANARIES_REPORT] {
            dormant_withdraw_report(live, name).expect("clear an earlier report");
        }
        verify_dormant_inventory(live).expect("the dormant inventory gate passes at the pin");
        run_dormant_canaries(live).expect("the dormant canaries gate passes at the pin");
        let replay = fs::read(dormant_report_path(live, DORMANT_CANARIES_REPORT))
            .expect("the canaries gate wrote its replay");
        let committed = dormant_git_bytes(
            live,
            &[
                "cat-file",
                "blob",
                &format!(
                    "{}:conformance/haqp/evidence/canaries.json",
                    real.pin.commit
                ),
            ],
        )
        .expect("P's committed canaries.json");
        assert!(
            replay == committed,
            "the replay report must be P's committed canaries.json byte for byte"
        );
        let text = fs::read_to_string(dormant_report_path(live, DORMANT_INVENTORY_REPORT))
            .expect("the inventory gate wrote its report");
        assert!(
            !text.contains('/'),
            "the inventory report names a path: {text}"
        );
        let report: DormantInventoryReport =
            serde_json::from_str(&text).expect("the inventory report parses");
        let pin = &real.pin;
        assert_eq!(
            report,
            DormantInventoryReport {
                schema: DORMANT_INVENTORY_REPORT_SCHEMA.to_owned(),
                authority: vec!["ADR-0023 §3".to_owned(), "LIM-SAS-RQ-020".to_owned()],
                commit: pin.commit.clone(),
                tree: pin.tree.clone(),
                packet: DormantReportPacket {
                    blob: pin.packet.blob.clone(),
                    sha256: pin.packet.sha256.clone(),
                    blake3: pin.packet.blake3.clone(),
                    typed_digest: pin.packet.typed_digest.clone(),
                },
                manifest_blake3: pin.materialization.manifest_blake3.clone(),
                verdict: "passed".to_owned(),
            }
        );
        let after = dormant_tracked_status(live);
        assert!(
            after == before,
            "the dormant gates changed the tracked tree; tracked evidence is never written while \
             HAQP is dormant\nbefore:\n{before}\nafter:\n{after}"
        );
        let restated = dormant_tracked_stats(live);
        let written = stats
            .iter()
            .filter(|(path, stat)| restated.get(*path) != Some(stat))
            .map(|(path, _)| path.as_str())
            .collect::<Vec<_>>();
        assert!(
            written.is_empty() && restated.len() == stats.len(),
            "the dormant gates wrote tracked files, though git status shows no change in their \
             content; tracked evidence is never written while HAQP is dormant: {written:?}"
        );
    }

    /// The fields of a pin for `commit` that the open path reads before the
    /// copy, derived from `commit`'s own objects; the copy's fields stay the
    /// record's, since every case refuses before step 9 reads them.
    fn dormant_pin_fields_at(live: &Utf8Path, commit: &str, record: &DormantPin) -> DormantPin {
        let git = |args: &[&str]| dormant_git_text(live, args).expect("read the earlier commit");
        let spec = format!("{commit}:{DORMANT_PACKET_PATH}");
        let blob = git(&["rev-parse", "--verify", &spec]);
        let bytes = dormant_git_bytes(live, &["cat-file", "blob", &blob]).expect("the packet");
        let packet: Packet = serde_json::from_slice(&bytes).expect("the earlier packet parses");
        let toolchain = toml::from_str::<toml::Value>(&git(&[
            "cat-file",
            "blob",
            &format!("{commit}:rust-toolchain.toml"),
        ]))
        .expect("the earlier toolchain file")["toolchain"]["channel"]
            .as_str()
            .expect("a channel")
            .to_owned();
        DormantPin {
            commit: commit.to_owned(),
            tree: git(&["rev-parse", "--verify", &format!("{commit}^{{tree}}")]),
            packet: DormantPinPacket {
                path: DORMANT_PACKET_PATH.to_owned(),
                blob,
                sha256: format!("{:x}", Sha256::digest(&bytes)),
                blake3: hex_digest(&bytes),
                typed_digest: packet_digest(&packet).expect("typed digest"),
            },
            frozen: FROZEN_PATHS
                .iter()
                .map(|path| {
                    (
                        (*path).to_owned(),
                        git(&["rev-parse", "--verify", &format!("{commit}:{path}")]),
                    )
                })
                .collect(),
            toolchain,
            ..record.clone()
        }
    }

    /// `4218d76b^`, the commit before M17.5 F-96, whose packet blob is
    /// `4fa6ed17`: a real earlier state of packet v2.
    const DORMANT_EARLIER_COMMIT: &str = "cfbc8b3d491a4b11e510e290834ef89d39145beb";

    /// Host: wrong pins, each through the open path the gates use, with the
    /// compiled authority, on the real repository. The committed record is
    /// never edited: the variants are passed to the open path directly.
    #[test]
    fn a_wrong_pin_refuses_the_dormant_gates() {
        let real = dormant_real();
        let live = &real.live;
        let scratch = liminal_scratch::ScratchDir::new("dormant-wrong-pin").expect("scratch");
        // No case may reach the copy: each is refused before step 9.
        let cache = scratch.path().join("cache");
        let refuse = |label: &str, pin: &DormantPin, authority: &Authority<'_>, expected: &str| {
            let refusal = dormant_refusal_of(
                label,
                dormant_open_for_gate(live, pin, authority, &cache, &real.env),
            );
            assert!(
                refusal.contains(expected),
                "{label}: expected {expected:?} in {refusal}"
            );
            assert!(
                !cache.exists(),
                "{label}: refused only after the cache was touched"
            );
        };
        for (label, commit) in [
            ("zeros", "0".repeat(40)),
            ("tree-id", real.pin.tree.clone()),
            ("blob-id", real.pin.packet.blob.clone()),
        ] {
            let mut pin = real.pin.clone();
            pin.commit.clone_from(&commit);
            refuse(
                label,
                &pin,
                &DORMANT_AUTHORITY,
                "but the compiled authority names",
            );
            let agreeing = Authority {
                commit: &commit,
                ..DORMANT_AUTHORITY
            };
            refuse(label, &pin, &agreeing, "names no commit in");
        }
        let head_tree =
            dormant_git_text(live, &["rev-parse", "--verify", "HEAD^{tree}"]).expect("HEAD's tree");
        assert_ne!(head_tree, real.pin.tree, "HEAD has moved past the pin");
        let mut pin = real.pin.clone();
        pin.tree = head_tree;
        refuse("head-tree", &pin, &DORMANT_AUTHORITY, "pin tree: commit");
        let mut pin = real.pin.clone();
        pin.packet.sha256 = dormant_flip_hex(&pin.packet.sha256);
        refuse("packet-sha256", &pin, &DORMANT_AUTHORITY, "packet sha256: ");
        let mut pin = real.pin.clone();
        pin.packet.blake3 = dormant_flip_hex(&pin.packet.blake3);
        refuse(
            "packet-blake3",
            &pin,
            &DORMANT_AUTHORITY,
            "the pin record's packet blake3",
        );

        // A pin that is true of an earlier commit refuses on the compiled
        // authority alone: steps 3-6 accept it against its own authority, and
        // HEAD's frozen surface then holds it to P.
        let earlier = dormant_pin_fields_at(live, DORMANT_EARLIER_COMMIT, &real.pin);
        assert!(
            earlier.packet.blob.starts_with("4fa6ed17")
                && earlier.packet.blob != real.pin.packet.blob,
            "the earlier commit carries another packet blob: {}",
            earlier.packet.blob
        );
        refuse(
            "earlier",
            &earlier,
            &DORMANT_AUTHORITY,
            "but the compiled authority names",
        );
        let own = Authority {
            commit: &earlier.commit,
            packet_blake3: &earlier.packet.blake3,
            packet_typed_digest: &earlier.packet.typed_digest,
        };
        dormant_verify_pin_record(&earlier, &own).expect("step 2 against its own authority");
        dormant_verify_pin_commit(live, &earlier).expect("steps 3 and 4");
        dormant_verify_pin_history(live, &earlier).expect("step 5");
        dormant_verify_pin_inputs(live, &earlier).expect("step 6");
        dormant_verify_pin_frozen(live, &earlier).expect("step 6, frozen oids");
        refuse(
            "earlier-own-authority",
            &earlier,
            &own,
            "ADR-0023 §3 byte-freeze: HEAD:conformance/haqp is",
        );
    }

    /// C' for `commit` with tree `tree`, hashed from the commit text a pin
    /// record promises, independently of the materializer.
    fn dormant_expected_materialized_commit(
        repo: &Utf8Path,
        pruned_tree: &str,
        commit: &str,
        tree: &str,
    ) -> String {
        let identity =
            "Liminal dormant baseline <dormant-baseline@liminal.invalid> 1792454400 +0000";
        let text = format!(
            "tree {pruned_tree}\nauthor {identity}\ncommitter {identity}\n\ndormant HAQP baseline \
             {commit} (tree {tree}) without conformance/corpora\n"
        );
        String::from_utf8(dormant_fixture_git_raw(
            repo,
            &["hash-object", "-t", "commit", "--stdin"],
            &[],
            Some(text.as_bytes()),
        ))
        .expect("commit id")
        .trim()
        .to_owned()
    }

    /// Host: an orphan commit of P's exact tree, in a mirror on alternates,
    /// with a record and authority that match every digest. Only the ancestry
    /// check refuses it: once a merge puts the orphan on HEAD's line, changing
    /// nothing else, the same pin opens.
    #[test]
    fn a_consistent_pin_off_the_main_line_is_refused() {
        let real = dormant_real();
        let mirror = dormant_mirror(&real, "orphan");
        let repo = &mirror.repo;
        let child = dormant_mirror_checkout_child(&mirror, &real.pin);
        let orphan = dormant_fixture_git(
            repo,
            &[
                "commit-tree",
                "--no-gpg-sign",
                "-m",
                "P's exact tree, off the main line",
                &real.pin.tree,
            ],
        );
        assert_ne!(orphan, real.pin.commit);
        let mut pin = real.pin.clone();
        pin.commit.clone_from(&orphan);
        pin.materialization.commit = dormant_expected_materialized_commit(
            repo,
            &pin.materialization.pruned_tree,
            &orphan,
            &pin.tree,
        );
        let authority = Authority {
            commit: &orphan,
            ..DORMANT_AUTHORITY
        };
        let cache = mirror.scratch.path().join("cache");
        let refusal = dormant_refusal(dormant_open_for_gate(
            repo, &pin, &authority, &cache, &real.env,
        ));
        assert!(refusal.contains("is not an ancestor of HEAD"), "{refusal}");
        assert!(!cache.exists(), "refused only after the cache was touched");

        let tree = dormant_fixture_git(repo, &["rev-parse", "HEAD^{tree}"]);
        let merged = dormant_fixture_git(
            repo,
            &[
                "commit-tree",
                "--no-gpg-sign",
                "-p",
                &child,
                "-p",
                &orphan,
                "-m",
                "the orphan on HEAD's line, D0's tree unchanged",
                &tree,
            ],
        );
        dormant_fixture_git(repo, &["update-ref", "refs/heads/main", &merged]);
        let baseline = dormant_open_for_gate(repo, &pin, &authority, &cache, &real.env)
            .expect("on HEAD's line the orphan pin opens: ancestry was the only refusal");
        assert_eq!(baseline.dormant_root(), cache.join(&orphan));
    }

    /// Host: `git replace` swaps P's packet blob in a mirror. The open path,
    /// materialization included, still reads the true objects, while a plain
    /// `git show` in the same mirror returns the tampered bytes.
    #[test]
    fn object_replacement_cannot_substitute_the_baseline() {
        let real = dormant_real();
        let mirror = dormant_mirror(&real, "replace");
        let repo = &mirror.repo;
        dormant_mirror_checkout_child(&mirror, &real.pin);
        let genuine = dormant_git_bytes(repo, &["cat-file", "blob", &real.pin.packet.blob])
            .expect("P's packet");
        let tampered = String::from_utf8(genuine.clone())
            .expect("UTF-8 packet")
            .replacen("\"proposed\"", "\"ratified\"", 1);
        assert_ne!(tampered.as_bytes(), genuine, "the tampered packet differs");
        let forged = String::from_utf8(dormant_fixture_git_raw(
            repo,
            &["hash-object", "-w", "--stdin"],
            &[],
            Some(tampered.as_bytes()),
        ))
        .expect("blob id");
        dormant_fixture_git(repo, &["replace", &real.pin.packet.blob, forged.trim()]);
        let spec = format!("{}:{DORMANT_PACKET_PATH}", real.pin.commit);
        let mut plain = dormant_git_command(repo);
        plain
            .env_remove("GIT_NO_REPLACE_OBJECTS")
            .args(["show", spec.as_str()]);
        let shown = dormant_run(plain, None).expect("run git show");
        assert!(
            shown.status.success() && shown.stdout == tampered.as_bytes(),
            "a plain git show must hand out the tampered packet, or this case proves nothing"
        );
        let cache = mirror.scratch.path().join("cache");
        let baseline =
            dormant_open_for_gate(repo, &real.pin, &DORMANT_AUTHORITY, &cache, &real.env)
                .expect("the pin checks and the materializer read the true objects");
        assert_eq!(
            baseline.dormant_root(),
            cache.join(&real.pin.commit),
            "the copy was materialized afresh from the mirror"
        );
        let materialized =
            fs::read(baseline.dormant_root().join(DORMANT_PACKET_PATH)).expect("read the copy");
        assert!(materialized == genuine, "the copy holds the true packet");
        assert_eq!(hex_digest(&materialized), DORMANT_AUTHORITY.packet_blake3);
    }

    /// Host: drift at HEAD outside the frozen surface (verdict §7) leaves both
    /// dormant reports byte-identical, and the same drift does change every
    /// verdict that is not pinned.
    #[test]
    fn drift_at_head_does_not_change_the_dormant_verdict() {
        let real = dormant_real();
        let mirror = dormant_mirror(&real, "drift");
        let repo = &mirror.repo;
        dormant_mirror_checkout_child(&mirror, &real.pin);
        let packet = crate::haq::read_packet(repo).expect("P's packet in the mirror");
        // Before the drift every unpinned check accepts the child of P, so
        // each refusal below is the drift's.
        crate::haq::verify_inventory_repo(repo, repo).expect("the unpinned inventory at D0");
        crate::haq::verify_crash_boundary_scope(repo, &packet).expect("the durable census at D0");
        let (inventory, canaries) = dormant_gate_reports(&real, repo);
        let committed = fs::read(
            real.baseline
                .dormant_root()
                .join("conformance/haqp/evidence/canaries.json"),
        )
        .expect("P's canaries.json in the copy");
        assert!(
            canaries == committed,
            "the replay at D0 is P's canaries.json"
        );

        let drifted = dormant_drift_head(&mirror);
        assert_eq!(
            dormant_fixture_git(repo, &["rev-parse", &format!("{drifted}^^")]),
            real.pin.commit,
            "D is a grandchild of P through D0"
        );
        let (drifted_inventory, drifted_canaries) = dormant_gate_reports(&real, repo);
        assert!(
            drifted_inventory == inventory,
            "the dormant inventory report moved with HEAD"
        );
        assert!(
            drifted_canaries == canaries,
            "the dormant canaries replay moved with HEAD"
        );

        let refusal = dormant_drift_refusal(
            "the unpinned inventory at D",
            crate::haq::verify_inventory_repo(repo, repo),
        );
        assert!(refusal.contains("D19.1"), "{refusal}");
        for (label, outcome, expected) in [
            (
                "anchored coordinate",
                crate::haq::verify_mutant_source_coordinates(repo, &packet),
                "does not name family anchor",
            ),
            (
                "oracle independence",
                crate::haq::verify_oracle_independence(repo),
                "incremental_paragraph_oracle",
            ),
            (
                "requirement sources",
                crate::haq::verify_requirement_sources(repo, &packet),
                "D19.1",
            ),
            (
                "durable census",
                crate::haq::verify_crash_boundary_scope(repo, &packet),
                "crates/liminal-daemon/src/runner.rs",
            ),
        ] {
            let refusal = dormant_drift_refusal(label, outcome);
            assert!(refusal.contains(expected), "{label}: {refusal}");
        }
    }

    /// The bite half's refusal: a check the pin does not hold must see HEAD's
    /// drift, or the drift proves nothing about the pin.
    #[track_caller]
    fn dormant_drift_refusal(label: &str, result: Result<()>) -> String {
        match result {
            Ok(()) => panic!(
                "{label}: the unpinned check accepted HEAD's drift, so the drift shows nothing \
                 about the pinned verdict"
            ),
            Err(error) => format!("{error:#}"),
        }
    }

    /// Host (OBL-002): the held-out protection still reads HEAD. In the
    /// drifted checkout a symlink alias into the placeholder makes the
    /// dormant gates refuse, and so does removing the placeholder; the copy
    /// of P never holds a corpus.
    #[test]
    fn the_held_out_check_still_reads_head() {
        let real = dormant_real();
        let mirror = dormant_mirror(&real, "held-out");
        let repo = &mirror.repo;
        dormant_mirror_checkout_child(&mirror, &real.pin);
        dormant_drift_head(&mirror);
        let open = || {
            dormant_open_for_gate(repo, &real.pin, &DORMANT_AUTHORITY, &real.cache, &real.env)
                .expect("the gate opens at D")
        };
        dormant_inventory_report(repo, &open()).expect("D as committed passes");
        let alias = repo.join("notes/corpus-alias");
        fs::create_dir_all(alias.parent().expect("parent")).expect("mkdir");
        std::os::unix::fs::symlink(repo.join("conformance/corpora/heldout"), &alias)
            .expect("symlink into the placeholder");
        let refusal = dormant_refusal(dormant_inventory_report(repo, &open()));
        assert!(
            refusal.contains("the locked acceptance corpus is reachable under 1 alias(es)"),
            "{refusal}"
        );
        let refusal = dormant_refusal(dormant_canaries(repo, &open()));
        assert!(refusal.contains("alias(es)"), "{refusal}");
        fs::remove_file(&alias).expect("remove the alias");
        dormant_inventory_report(repo, &open()).expect("without the alias D passes again");
        fs::remove_dir_all(repo.join("conformance/corpora/heldout"))
            .expect("remove the placeholder");
        let refusal = dormant_refusal(dormant_inventory_report(repo, &open()));
        assert!(refusal.contains("is missing"), "{refusal}");
        let copy = real.baseline.dormant_root();
        assert!(!dormant_exists(copy.join(DORMANT_EXCLUDED)).expect("inspect the copy"));
        let indexed = dormant_index_paths(copy).expect("the copy's index");
        assert!(
            indexed
                .iter()
                .all(|path| !path.starts_with("conformance/corpora/")
                    && !is_locked_acceptance_path(path)),
            "the copy of P holds no corpus"
        );
    }
}
