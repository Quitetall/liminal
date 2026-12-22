//! The §-1.5 scorecard pipeline (M11 Algorithm C; D11.4).
//!
//! `run(corpus_dir, profile)` replays every matching `*.trace.ndjson`
//! through the ONE M03/M05 runner (`liminal_daemon::runner::StepRunner`,
//! AM-11.4 — never a second implementation of save/foreign-edit semantics),
//! collects observables PER EVENT (checker findings + rendered bytes,
//! reconciliation items expected-vs-unexpected, overlay dispositions), and
//! applies Algorithm A + D11.1–D11.4 to produce the nine frozen
//! [`Scorecard`] fields plus the side [`TransientDraftReport`].
//!
//! Event → runner mapping (Algorithm C step 1, verbatim):
//! `session_open`→(accounting only), `buffer_open`→`open_buffer`,
//! `buffer_edit`→`buffer_edit` step, `save`→`save` step,
//! `file_change_external`|`formatter_rewrite`→`foreign_edit` step,
//! `holder_*`→`holder_(un)available` steps (set/clear + sweep),
//! `resolver_observe`→`ToyWorkspace::inject_observation`,
//! `clock_advance`→`advance_clock` step (delta from the previous event's
//! logical `at`).
//!
//! Soundness is INPUT-based (v4 §7.4: "inputs remain within the declared
//! profile invariants"), projected mechanically onto the toy: a session (or
//! the whole workspace) is unsound once (a) a Holder-unavailable interval
//! overlaps it, (b) a foreign change lands on a path some open buffer has
//! edited without saving (an injected merge dispute), or (c) a foreign
//! event's ingestion surfaces new identity findings (injected foreign
//! corruption, detected by the checker on the post-ingest world). Checker
//! findings in sessions that stay sound count as sound-session diagnostics;
//! rendered checker bytes accumulate into `sound_checker_output_bytes`
//! while the workspace prefix is still entirely sound (Law 3E is asserted
//! at every observation point).

use std::collections::{BTreeMap, BTreeSet};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_daemon::reactor::Observation;
use liminal_daemon::runner::{StepRunner, sweep_overlays};
use liminal_daemon::scenario::{Setup, SetupFile, Step};
use liminal_daemon::{FsExecutor, ToyWorkspace};
use liminal_graph::ns;
use liminal_id::{SourceId, Timestamp};
use liminal_jurisdiction::{NoCrash, Overlay, OverlayState, ReconciliationQueue};
use liminal_revision::{BasisPerspective, WorkspaceBasis};
use serde::Serialize;

use crate::denominator;
use crate::slo::Scorecard;
use crate::trace::{Trace, TraceEvent};

/// D11.4's side report: profile-declared transient drafts (saves during
/// `holder_unavailable`) are EXCLUDED from the auto-resolution numerator
/// and denominator and accounted here instead — they must reconcile within
/// their policy window or become debt, never silently count as resolved
/// (R4 §2.3). A SIDE struct by decree: the nine `Scorecard` fields are
/// frozen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct TransientDraftReport {
    /// Declared-transient drafts created (distinct Overlays; D05.3-coalesced
    /// re-saves stay ONE draft).
    pub declared: u64,
    /// Drafts reconciled on Holder return WITHOUT ever aging past the
    /// policy window.
    pub reconciled_within_window: u64,
    /// Drafts that aged past their window into visible debt (the coalesced
    /// `offline:` reconciliation item).
    pub aged_into_debt: u64,
}

/// Everything one trace's replay contributes to the aggregate scorecard.
#[derive(Debug, Clone, Default)]
pub struct TraceReplay {
    /// Total Algorithm A ops (== the frozen denominator).
    pub ops: u64,
    /// Ops excluded as declared transient drafts (D11.4).
    pub excluded_ops: u64,
    /// Ops whose replay surfaced a failure (unexpected item, new finding,
    /// or undeclared Overlay) — not automatically resolved.
    pub failed_ops: u64,
    /// Session count (D11.2).
    pub sessions: u64,
    /// Sessions with no intervention surface.
    pub intervention_free_sessions: u64,
    /// New findings observed during events inside sessions that stayed
    /// sound.
    pub sound_session_diagnostics: u64,
    /// Unexpected reconciliation items created during events inside sound
    /// sessions.
    pub unexpected_items_in_sound_sessions: u64,
    /// Rendered checker bytes observed while the workspace prefix was
    /// entirely sound.
    pub sound_checker_output_bytes: u64,
    /// Worst visible-incident count for one `(session, root cause)` pair
    /// (D11.3).
    pub max_visible_incidents_per_root_cause: u64,
    /// The side transient-draft accounting.
    pub drafts: TransientDraftReport,
    /// Per holder_available event index: Overlay reconciliations actually
    /// attempted on Holder return (observed from replay — the DG-11.1
    /// cross-check reads this).
    pub reconciliation_attempts_by_event: BTreeMap<usize, u64>,
}

/// One immutable observable snapshot between events.
#[derive(Debug, Clone, Default)]
struct Snapshot {
    /// item id → root_cause.
    items: BTreeMap<String, String>,
    /// overlay aux key → (state, declared_transient).
    overlays: BTreeMap<String, (OverlayState, bool)>,
    /// Rendered checker lines (the `lim check` byte format).
    findings: Vec<String>,
}

fn snapshot(ws: &ToyWorkspace) -> anyhow::Result<Snapshot> {
    let store = ws.store();
    let mut items = BTreeMap::new();
    for item in (ReconciliationQueue { store }).items()? {
        items.insert(item.id.to_string(), item.root_cause);
    }
    let mut overlays = BTreeMap::new();
    for (key, value) in store.scan_aux(ns::JUR_OVERLAY)? {
        let overlay: Overlay = serde_json::from_value(value)?;
        overlays.insert(key, (overlay.state, overlay.lifecycle.declared_transient));
    }
    // The same check `lim check` runs (DurableOnly, empty components) with
    // the same one-line-per-finding byte format.
    let basis = WorkspaceBasis {
        transaction: liminal_id::TransactionId::new(),
        perspective: BasisPerspective::DurableOnly,
        components: BTreeMap::new(),
    };
    let report = ws
        .checker()
        .check_workspace(&basis)
        .map_err(|e| anyhow::anyhow!("checker: {e}"))?;
    let findings = report
        .findings
        .iter()
        .map(|f| {
            let subject = ws
                .alias_for(f.subject)
                .unwrap_or_else(|| f.subject.to_string());
            format!(
                "{}: {subject} [{}]\n",
                liminal_jurisdiction::everyday_rendering(f.code),
                f.code
            )
        })
        .collect();
    Ok(Snapshot {
        items,
        overlays,
        findings,
    })
}

/// Build a one-entry `Step` table.
fn step(kind: &str, fields: &[(&str, toml::Value)]) -> Step {
    let mut extra = toml::Table::new();
    for (k, v) in fields {
        extra.insert((*k).to_owned(), v.clone());
    }
    Step {
        kind: kind.to_owned(),
        extra,
    }
}

fn s(v: &str) -> toml::Value {
    toml::Value::String(v.to_owned())
}

/// How one trace's replay names its scratch workspace, and whether the
/// workspace may outlive the replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReplayScratch {
    /// Named after the trace id, and retained for post-mortem when the replay
    /// panics or `LIMINAL_KEEP_SCRATCH` is set
    /// ([`liminal_scratch::ScratchDir::new`]).
    Retainable,
    /// The `position`th trace (1-based, in `run`'s order) of a locked corpus
    /// (ADR-0028). The workspace holds the trace's setup files, so it is
    /// named by the position, never by the trace id, and it is removed even
    /// when the replay panics, with nothing printed that names it
    /// ([`liminal_scratch::ScratchDir::new_unretained`]).
    Locked { position: usize },
}

/// The scratch workspace kind `run` replays its `position`th trace (1-based)
/// in: [`ReplayScratch::Locked`] when the trace is locked (`locked` is its
/// label, from [`trace_lock`]), [`ReplayScratch::Retainable`] otherwise.
fn replay_scratch(locked: Option<&str>, position: usize) -> ReplayScratch {
    if locked.is_some() {
        ReplayScratch::Locked { position }
    } else {
        ReplayScratch::Retainable
    }
}

/// The label of one replay's scratch workspace: `pipeline-`, `unique`, and
/// the trace id with every character but alphanumerics and `-` replaced by
/// `_`; for a locked trace, its position in place of the id.
fn scratch_label(unique: &str, trace_id: &str, scratch: ReplayScratch) -> String {
    if let ReplayScratch::Locked { position } = scratch {
        return format!("pipeline-{unique}-locked-trace-{position}");
    }
    let clean: String = trace_id
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("pipeline-{unique}-{clean}")
}

/// A fresh scratch workspace root for one trace replay.
///
/// M17.5 F-12: this used to build the path by hand and never remove it — it
/// only cleaned a directory it was about to REUSE, which a globally unique
/// component guarantees never happens. `ScratchDir` keeps the uniqueness and
/// adds the removal, retaining the workspace when a replay fails, unless the
/// trace is a locked corpus's ([`ReplayScratch::Locked`]).
fn scratch_root(
    trace_id: &str,
    scratch: ReplayScratch,
) -> anyhow::Result<liminal_scratch::ScratchDir> {
    // Isolation must not depend on the test runner. nextest gives every test its
    // own PROCESS, so `pid` alone sufficed there; `cargo test` (which
    // cargo-mutants drives) runs tests as THREADS in one process, where two
    // replays could contend for the same store lock. `ScratchDir` carries pid,
    // a process-wide counter and a nanosecond stamp, so the root is unique under
    // either runner (M17.5 F-11).
    let unique = liminal_id::TransactionId::new().to_string();
    let label = scratch_label(&unique, trace_id, scratch);
    Ok(match scratch {
        ReplayScratch::Retainable => liminal_scratch::ScratchDir::new(&label)?,
        ReplayScratch::Locked { .. } => liminal_scratch::ScratchDir::new_unretained(&label)?,
    })
}

/// Holder-unavailable intervals `[from, to]` per the trace's own timeline
/// (an interval left open runs to `u64::MAX`).
fn holder_intervals(events: &[TraceEvent]) -> Vec<(u64, u64)> {
    let mut intervals = Vec::new();
    let mut open: BTreeMap<&str, u64> = BTreeMap::new();
    for event in events {
        match event {
            TraceEvent::HolderUnavailable { at, holder, .. } => {
                open.entry(holder.as_str()).or_insert(*at);
            }
            TraceEvent::HolderAvailable { at, holder } => {
                if let Some(from) = open.remove(holder.as_str()) {
                    intervals.push((from, *at));
                }
            }
            _ => {}
        }
    }
    for (_, from) in open {
        intervals.push((from, u64::MAX));
    }
    intervals
}

/// Replay ONE parsed trace through the runner, collecting per-event
/// observables (Algorithm C steps 1–2) and folding them into the D11.4
/// accounting (step 3).
///
/// # Errors
/// Replay/setup/IO failures, or a structurally invalid trace (e.g. an edit
/// on an unopened buffer, a splice out of bounds or inside a character) —
/// corpus defects fail loudly (D11.5 spirit).
pub fn replay_trace(trace: &Trace) -> anyhow::Result<TraceReplay> {
    replay_trace_in(trace, ReplayScratch::Retainable)
}

/// [`replay_trace`], with its scratch workspace named and kept as `scratch`
/// says.
#[allow(clippy::too_many_lines)] // one linear pass per event kind; splitting would scatter the accounting state
fn replay_trace_in(trace: &Trace, scratch: ReplayScratch) -> anyhow::Result<TraceReplay> {
    let TraceEvent::TraceHeader {
        trace_id, setup, ..
    } = &trace.header
    else {
        anyhow::bail!("trace has no header");
    };
    let events = &trace.events;

    // ── Runner setup from the header (Algorithm C step 1). ──
    let root = scratch_root(trace_id, scratch)?;
    let runner_setup = Setup {
        files: setup
            .files
            .iter()
            .map(|f| SetupFile {
                path: f.path.clone(),
                text: f.contents.clone(),
            })
            .collect(),
        graph: setup.graph.clone(),
        buffers: Vec::new(),
    };
    // `root` is the scratch GUARD and must outlive the runner: the executor
    // holds a copy of the path, and dropping `root` early would delete the
    // directory out from under it (M17.5 F-12).
    let mut runner = StepRunner::open(
        &root,
        &runner_setup,
        FsExecutor::new(root.path().to_owned()),
        NoCrash,
    )?;

    // ── Trace-level accounting state. ──
    let per_event_ops = denominator::per_event_ops(events);
    let spans = denominator::session_spans(events);
    let mut span_unsound = vec![false; spans.len()];
    for (from, to) in holder_intervals(events) {
        for (i, span) in spans.iter().enumerate() {
            if from <= span.end && to >= span.start {
                span_unsound[i] = true;
            }
        }
    }

    let mut buffer_info: BTreeMap<String, (String, String)> = BTreeMap::new(); // buffer → (client, path)
    let mut buffer_text: BTreeMap<String, String> = BTreeMap::new();
    let mut dirty_paths: BTreeMap<String, u64> = BTreeMap::new(); // path → dirty-buffer count
    let mut unavailable: BTreeSet<String> = BTreeSet::new();
    let mut declared_paths: BTreeSet<String> = BTreeSet::new();
    let mut prev_at = 0u64;
    let mut prefix_sound = true;

    let mut out = TraceReplay {
        ops: per_event_ops.iter().sum(),
        sessions: spans.len() as u64,
        ..TraceReplay::default()
    };
    // (span index, root cause) → distinct visible surfaces (item ids).
    let mut incidents: BTreeMap<(usize, String), BTreeSet<String>> = BTreeMap::new();
    // span index → an intervention surface appeared.
    let mut span_intervention = vec![false; spans.len()];
    // span index → diagnostics observed (summed only if the span stays sound).
    let mut span_diags = vec![0u64; spans.len()];
    let mut span_unexpected_items = vec![0u64; spans.len()];
    // overlay key → (declared_transient, aged into debt).
    let mut draft_state: BTreeMap<String, bool> = BTreeMap::new();

    let mut prev = snapshot(runner.workspace())?;

    for (idx, event) in events.iter().enumerate() {
        let at = event.at().unwrap_or(prev_at);
        let mut excluded_here = 0u64;
        let mut foreign_paths: Vec<String> = Vec::new();

        // ── Step 1: apply the event through the runner. ──
        match event {
            TraceEvent::TraceHeader { .. } => anyhow::bail!("header inside the timeline"),
            TraceEvent::SessionOpen { .. } | TraceEvent::SessionClose { .. } => {}
            TraceEvent::BufferOpen {
                client,
                buffer,
                path,
                ..
            } => {
                runner.open_buffer(client, path)?;
                let bytes = std::fs::read_to_string(root.join(path))?;
                buffer_info.insert(buffer.clone(), (client.clone(), path.clone()));
                buffer_text.insert(buffer.clone(), bytes);
            }
            TraceEvent::BufferEdit {
                buffer,
                range,
                insert,
                ..
            } => {
                let (client, path) = buffer_info
                    .get(buffer)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("buffer_edit on unopened buffer {buffer}"))?;
                let old = buffer_text
                    .get(buffer)
                    .cloned()
                    .expect("info and text maps agree");
                let (start, end) = (usize::try_from(range.start)?, usize::try_from(range.end)?);
                anyhow::ensure!(
                    start <= end && end <= old.len(),
                    "buffer_edit splice out of bounds ({start}..{end} of {})",
                    old.len()
                );
                // A splice inside a character would panic on the slices
                // below, and the panic message quotes from the buffer, which
                // is the trace's own text. Brian ruled on 2026-10-30, "Error,
                // all corpora (Recommended)": it is a corpus defect like the
                // one above, and its error quotes no text.
                anyhow::ensure!(
                    old.is_char_boundary(start) && old.is_char_boundary(end),
                    "buffer_edit at bytes {start}..{end} does not fall on character boundaries"
                );
                let new = format!("{}{}{}", &old[..start], insert, &old[end..]);
                runner.step(&step(
                    "buffer_edit",
                    &[
                        ("client", s(&client)),
                        ("path", s(&path)),
                        ("find", s(&old)),
                        ("replace", s(&new)),
                    ],
                ))?;
                buffer_text.insert(buffer.clone(), new);
                *dirty_paths.entry(path).or_insert(0) += 1;
            }
            TraceEvent::Save { buffer, .. } => {
                let (client, path) = buffer_info
                    .get(buffer)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("save on unopened buffer {buffer}"))?;
                if unavailable.contains(&path) {
                    // D11.4: a profile-declared transient draft — excluded
                    // from numerator AND denominator.
                    excluded_here = per_event_ops[idx];
                    declared_paths.insert(path.clone());
                }
                runner.step(&step("save", &[("client", s(&client)), ("path", s(&path))]))?;
                dirty_paths.remove(&path);
            }
            TraceEvent::FileChangeExternal { path, contents, .. }
            | TraceEvent::FormatterRewrite { path, contents, .. } => {
                foreign_paths.push(path.clone());
                // DG-11.3: an imported real history can ADD a file (in a
                // directory that never existed at setup). A foreign add is
                // an edit from nothing: create parents + an empty file, and
                // the `find:""` whole-content replace below lands the bytes.
                //
                // DG-11.4: real histories also transition a path dir→file
                // and file→dir. Deletions are never replayed, so a stale
                // counterpart can block the write: a directory sitting where
                // the file must land, or a file sitting where an ancestor
                // directory must exist. The history says the path is a file
                // NOW — clear the stale shape and proceed.
                let abs = root.join(path);
                if abs.is_dir() {
                    std::fs::remove_dir_all(&abs)?;
                }
                let mut ancestor = abs.parent();
                while let Some(a) = ancestor {
                    if a == root.path() {
                        break;
                    }
                    if a.is_file() {
                        std::fs::remove_file(a)?;
                    }
                    ancestor = a.parent();
                }
                if !abs.exists() {
                    if let Some(parent) = abs.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&abs, b"")?;
                }
                let current = std::fs::read_to_string(&abs)?;
                runner.step(&step(
                    "foreign_edit",
                    &[
                        ("path", s(path)),
                        ("find", s(&current)),
                        ("replace", s(contents)),
                    ],
                ))?;
            }
            TraceEvent::GitOp { files, .. } => {
                // The op is counted here; its byte deliveries follow as
                // file_change_external events with the same cause pair.
                foreign_paths.extend(files.iter().cloned());
            }
            TraceEvent::HolderUnavailable { holder, .. } => {
                unavailable.insert(holder.clone());
                runner.step(&step("holder_unavailable", &[("path", s(holder))]))?;
            }
            TraceEvent::HolderAvailable { holder, .. } => {
                unavailable.remove(holder);
                runner.step(&step("holder_available", &[("path", s(holder))]))?;
            }
            TraceEvent::ClockAdvance { at } => {
                let by_secs = i64::try_from(at.saturating_sub(prev_at) / 1000)?;
                runner.step(&step(
                    "advance_clock",
                    &[("by_secs", toml::Value::Integer(by_secs))],
                ))?;
            }
            TraceEvent::ResolverObserve {
                at,
                source,
                observed,
                ..
            } => {
                let payload = serde_json::from_str(observed)
                    .unwrap_or_else(|_| serde_json::Value::String(observed.clone()));
                runner.workspace_mut().inject_observation(Observation {
                    source: SourceId::from_name(source),
                    observed_at: Timestamp(i64::try_from(*at)?),
                    payload,
                })?;
                // Parity with the runner's post-step sweep (Algorithm B runs
                // after every scenario step).
                sweep_overlays(runner.workspace(), &root)?;
            }
        }

        // ── Step 2: collect observables and diff. ──
        let cur = snapshot(runner.workspace())?;

        let new_items: Vec<(&String, &String)> = cur
            .items
            .iter()
            .filter(|(id, _)| !prev.items.contains_key(*id))
            .collect();
        let prev_findings: BTreeSet<&String> = prev.findings.iter().collect();
        let new_findings: Vec<&String> = cur
            .findings
            .iter()
            .filter(|l| !prev_findings.contains(l))
            .collect();
        let new_overlays: Vec<(&String, &(OverlayState, bool))> = cur
            .overlays
            .iter()
            .filter(|(key, _)| !prev.overlays.contains_key(*key))
            .collect();

        // Expected items: the declared-transient aging item ONLY.
        let is_expected = |cause: &str| {
            declared_paths
                .iter()
                .any(|p| cause == format!("offline:path:{p}"))
        };
        let unexpected_items: Vec<&String> = new_items
            .iter()
            .filter(|(_, cause)| !is_expected(cause))
            .map(|(id, _)| *id)
            .collect();

        // Declared overlays: created by THIS save on an unavailable path.
        let is_offline_save = excluded_here > 0;
        let mut undeclared_overlay = false;
        for (key, (_state, declared_transient)) in &new_overlays {
            if *declared_transient && is_offline_save {
                out.drafts.declared += 1;
                draft_state.insert((*key).clone(), false);
            } else {
                undeclared_overlay = true;
            }
        }

        // Transient-draft aging + reconciliation accounting.
        for (id, cause) in &new_items {
            let _ = id;
            if is_expected(cause) {
                // The aging item marks every still-live declared draft on
                // that path as aged.
                for (key, aged) in &mut draft_state {
                    if cur.overlays.contains_key(key) && !*aged {
                        *aged = true;
                        out.drafts.aged_into_debt += 1;
                    }
                }
            }
        }
        let mut attempts_here = 0u64;
        for (key, (state, _)) in &prev.overlays {
            let was_active = *state == OverlayState::Active;
            let now_gone = !cur.overlays.contains_key(key);
            let now_changed = cur
                .overlays
                .get(key)
                .is_some_and(|(now_state, _)| now_state != state);
            if was_active && (now_gone || now_changed) {
                attempts_here += 1;
            }
            if now_gone
                && let Some(aged) = draft_state.get(key)
                && !aged
            {
                out.drafts.reconciled_within_window += 1;
            }
        }
        if matches!(event, TraceEvent::HolderAvailable { .. }) {
            out.reconciliation_attempts_by_event
                .insert(idx, attempts_here);
        }

        // ── Soundness bookkeeping (input-based; see module docs). ──
        let dispute = foreign_paths
            .iter()
            .any(|p| dirty_paths.get(p).copied().unwrap_or(0) > 0);
        let corruption = !foreign_paths.is_empty() && !new_findings.is_empty();
        if dispute || corruption {
            for (i, span) in spans.iter().enumerate() {
                if span.contains(at) {
                    span_unsound[i] = true;
                }
            }
            prefix_sound = false;
        }

        // Checker bytes on the entirely-sound workspace prefix (Law 3E at
        // every observation point).
        if prefix_sound && unavailable.is_empty() {
            out.sound_checker_output_bytes +=
                cur.findings.iter().map(|l| l.len() as u64).sum::<u64>();
        }

        // ── D11.4 failure attribution. ──
        let failed = !unexpected_items.is_empty() || !new_findings.is_empty() || undeclared_overlay;
        if failed {
            out.failed_ops += per_event_ops[idx].saturating_sub(excluded_here);
        }
        out.excluded_ops += excluded_here;

        // ── Session attribution. ──
        for (i, span) in spans.iter().enumerate() {
            if !span.contains(at) {
                continue;
            }
            if failed {
                span_intervention[i] = true;
            }
            span_diags[i] += new_findings.len() as u64;
            span_unexpected_items[i] += unexpected_items.len() as u64;
            for (id, cause) in &new_items {
                incidents
                    .entry((i, (*cause).clone()))
                    .or_default()
                    .insert((*id).clone());
            }
            for line in &new_findings {
                incidents
                    .entry((i, format!("diag:{line}")))
                    .or_default()
                    .insert((*line).clone());
            }
        }

        prev = cur;
        prev_at = at;
    }

    // ── Fold session-level outcomes. ──
    for i in 0..spans.len() {
        if !span_intervention[i] {
            out.intervention_free_sessions += 1;
        }
        if !span_unsound[i] {
            out.sound_session_diagnostics += span_diags[i];
            out.unexpected_items_in_sound_sessions += span_unexpected_items[i];
        }
    }
    out.max_visible_incidents_per_root_cause = incidents
        .values()
        .map(|ids| ids.len() as u64)
        .max()
        .unwrap_or(0);

    Ok(out)
}

/// The corpus label a scorecard records (`Scorecard.corpus`): a locked
/// corpus's [`locked_label`], which stops at the version directory, so it
/// never names anything inside a version; any other corpus dir's last
/// component, or `corpus` when it has none.
fn corpus_label(corpus_dir: &Utf8Path) -> String {
    locked_label(corpus_dir)
        .unwrap_or_else(|| corpus_dir.file_name().unwrap_or("corpus").to_owned())
}

/// The label a locked corpus's errors name it by, or `None` when
/// `corpus_dir` is not locked (ADR-0028: a reader's output names no held-out
/// file beyond the version directory). A dir is locked when any of its path
/// components is `heldout` in any ASCII case, so a case variant, or a dir
/// inside a version, is locked too. The label is that component and the one
/// after it, the version directory, so it names nothing inside a version.
/// [`corpus_label`] uses it as a locked corpus's scorecard label.
fn locked_label(corpus_dir: &Utf8Path) -> Option<String> {
    let mut components = corpus_dir.components().map(|component| component.as_str());
    let locked = components
        .by_ref()
        .find(|component| component.eq_ignore_ascii_case("heldout"))?;
    Some(match components.next() {
        Some(version) => format!("{locked}/{version}"),
        None => locked.to_owned(),
    })
}

/// The label `run`'s errors name a trace's corpus by, or `None` when the
/// trace is not locked. `corpus_dir`'s lock decides first. A dir that is
/// not locked can still hold one that is, as `conformance/corpora` holds
/// `heldout/v1`. `run` refuses to walk into a locked dir from one that is
/// not ([`corpus_traces`], AM-S0.4); in case a walk ever does, the trace's
/// own directory decides next, as defense in depth. Its directory, not its
/// path: a trace directly under a `heldout` dir is labelled by that dir
/// alone, never by its file name.
fn trace_lock(corpus_dir: &Utf8Path, trace: &Utf8Path) -> Option<String> {
    locked_label(corpus_dir).or_else(|| trace.parent().and_then(locked_label))
}

/// The error `run` reports about its `position`th trace (1-based, of
/// `total`, in `run`'s sorted order). In a locked corpus (`locked` is its
/// label) the error names the trace by position only and withholds
/// `unlocked`, whose text can name the file and quote the trace and whose
/// source error can hold the trace's bytes; `unlocked` is never built.
/// Otherwise the error is `unlocked`, as it always was.
fn trace_error(
    locked: Option<&str>,
    position: usize,
    total: usize,
    failure: &str,
    unlocked: impl FnOnce() -> anyhow::Error,
) -> anyhow::Error {
    match locked {
        Some(label) => anyhow::anyhow!(
            "trace {position} of {total} in {label}: {failure} (detail withheld: the corpus is \
             locked, ADR-0028)"
        ),
        None => unlocked(),
    }
}

/// Recursively collect `*.trace.ndjson` under a corpus dir, sorted.
///
/// # Errors
/// IO failures, and a walk from a dir that is not locked which would enter a
/// locked corpus (AM-S0.4). ADR-0028 admits C1 and C8 only on the locked
/// version itself, and a walk from an ancestor would fold its traces into a
/// scorecard with others. The walk refuses on meeting an entry whose name is
/// `heldout` in any ASCII case ([`locked_label`]), before it stats or lists
/// it, and the refusal names only `corpus_dir` and that entry's name.
fn corpus_traces(corpus_dir: &Utf8Path) -> anyhow::Result<Vec<Utf8PathBuf>> {
    let unlocked = locked_label(corpus_dir).is_none();
    let mut found = Vec::new();
    let mut stack = vec![corpus_dir.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let Ok(path) = Utf8PathBuf::from_path_buf(entry.path()) else {
                continue;
            };
            if unlocked
                && let Some(label) = path
                    .file_name()
                    .and_then(|name| locked_label(Utf8Path::new(name)))
            {
                anyhow::bail!(
                    "{corpus_dir}: refused: the walk would enter {label}, a locked corpus; a \
                     replay runs only on the locked version itself, never on an ancestor \
                     (ADR-0028)"
                );
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.as_str().ends_with(".trace.ndjson")
                || path.as_str().ends_with(".trace.ndjson.zst")
            {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Read one corpus trace file, transparently decompressing `.zst` (AM-11.6:
/// large imported histories are stored zstd-compressed in-tree — the
/// MANIFEST freezes the COMPRESSED bytes; this is the only decode site).
///
/// # Errors
/// IO/decompression failures, or non-UTF-8 decompressed content.
pub fn read_trace_file(path: &Utf8Path) -> anyhow::Result<String> {
    if path.extension() == Some("zst") {
        let file = std::fs::File::open(path)?;
        let bytes = zstd::decode_all(std::io::BufReader::new(file))?;
        Ok(String::from_utf8(bytes)?)
    } else {
        Ok(std::fs::read_to_string(path)?)
    }
}

/// Algorithm C entry: replay every trace in `corpus_dir` whose header
/// declares `profile`, aggregate per D11.4, and emit the nine frozen
/// scorecard fields plus the side transient-draft report.
///
/// # Errors
/// IO/parse/replay failures, or a corpus containing NO trace for the
/// requested profile (an empty measurement is meaningless and fails loudly).
/// C1 and C8 of ADR-0028 run this on `heldout/v1`, and only there: a run on
/// a dir above the locked corpus, such as `conformance/corpora`, refuses
/// before it lists it (`corpus_traces`, AM-S0.4). Whether a trace is locked
/// is still decided per trace (`trace_lock`), as defense in depth. An error about a locked trace names it by position only and
/// withholds the detail (see `trace_error`), and its replay workspace is
/// named by that position and never retained (`ReplayScratch::Locked`).
/// An empty measurement names a locked `corpus_dir` by its label.
pub fn run(
    corpus_dir: &Utf8Path,
    profile: &str,
) -> anyhow::Result<(Scorecard, TransientDraftReport)> {
    let mut totals = TraceReplay::default();
    let mut drafts = TransientDraftReport::default();
    let mut max_incidents = 0u64;
    let mut matched = 0u64;

    let traces = corpus_traces(corpus_dir)?;
    let total = traces.len();
    for (index, path) in traces.iter().enumerate() {
        let position = index + 1;
        let locked = trace_lock(corpus_dir, path);
        let locked = locked.as_deref();
        let ndjson = read_trace_file(path)
            .map_err(|e| trace_error(locked, position, total, "unreadable", || e))?;
        let trace = Trace::parse(&ndjson).map_err(|e| {
            trace_error(locked, position, total, "corpus defect", || {
                anyhow::anyhow!("{path}: corpus defect: {e}")
            })
        })?;
        let TraceEvent::TraceHeader {
            profile: trace_profile,
            ..
        } = &trace.header
        else {
            return Err(trace_error(locked, position, total, "no header", || {
                anyhow::anyhow!("{path}: no header")
            }));
        };
        if trace_profile != profile {
            continue;
        }
        matched += 1;
        let replay = replay_trace_in(&trace, replay_scratch(locked, position)).map_err(|e| {
            trace_error(locked, position, total, "replay failed", || {
                anyhow::anyhow!("{path}: replay failed: {e}")
            })
        })?;
        totals.ops += replay.ops;
        totals.excluded_ops += replay.excluded_ops;
        totals.failed_ops += replay.failed_ops;
        totals.sessions += replay.sessions;
        totals.intervention_free_sessions += replay.intervention_free_sessions;
        totals.sound_session_diagnostics += replay.sound_session_diagnostics;
        totals.unexpected_items_in_sound_sessions += replay.unexpected_items_in_sound_sessions;
        totals.sound_checker_output_bytes += replay.sound_checker_output_bytes;
        max_incidents = max_incidents.max(replay.max_visible_incidents_per_root_cause);
        drafts.declared += replay.drafts.declared;
        drafts.reconciled_within_window += replay.drafts.reconciled_within_window;
        drafts.aged_into_debt += replay.drafts.aged_into_debt;
    }
    if matched == 0 {
        // A locked corpus_dir is named by its label, which stops at the
        // version directory (ADR-0028); any other by its path, as always.
        let corpus = locked_label(corpus_dir).unwrap_or_else(|| corpus_dir.to_string());
        anyhow::bail!("{corpus}: no {profile} traces — an empty measurement is meaningless");
    }

    let denom = totals.ops - totals.excluded_ops;
    let auto = denom - totals.failed_ops.min(denom);
    #[allow(clippy::cast_precision_loss)] // toy-scale counts
    let auto_resolution_rate = if denom == 0 {
        1.0
    } else {
        auto as f64 / denom as f64
    };
    #[allow(clippy::cast_precision_loss)]
    let intervention_free_session_rate = if totals.sessions == 0 {
        1.0
    } else {
        totals.intervention_free_sessions as f64 / totals.sessions as f64
    };

    Ok((
        Scorecard {
            profile: profile.to_owned(),
            corpus: corpus_label(corpus_dir),
            auto_resolution_rate,
            intervention_free_session_rate,
            sound_session_diagnostics: totals.sound_session_diagnostics,
            sound_checker_output_bytes: totals.sound_checker_output_bytes,
            unexpected_reconciliation_items: totals.unexpected_items_in_sound_sessions,
            max_visible_incidents_per_root_cause: max_incidents,
            manual_contract_authoring: 0, // Phase -1 surfaces no Contract authoring; collected as a constant
        },
        drafts,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labeled(name: &str) -> Trace {
        let path = Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/traces/labeled/{name}.trace.ndjson"));
        let ndjson = std::fs::read_to_string(&path).expect("labeled fixture readable");
        Trace::parse(&ndjson).expect("labeled fixture parses")
    }

    /// The DG-11.1 cross-check the frozen golden's T1 ruling mandated: the
    /// denominator's trace-level `holder_available` reading (one op per
    /// distinct pending-draft path, per D05.1/D05.3) must equal the number
    /// of Overlay reconciliations the REAL replay attempts on Holder
    /// return. A mismatch here is a T1 escalation, never a silent fix.
    #[test]
    fn dg11_1_replay_reconciliation_attempts_match_frozen_denominator() {
        let trace = labeled("offline-transient");
        let per_event = denominator::per_event_ops(&trace.events);
        let replay = replay_trace(&trace).expect("offline-transient replays");

        let holder_available_indices: Vec<usize> = trace
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, TraceEvent::HolderAvailable { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_ne!(holder_available_indices, [] as [usize; 0]);
        for idx in holder_available_indices {
            let counted = per_event[idx];
            let attempted = replay
                .reconciliation_attempts_by_event
                .get(&idx)
                .copied()
                .unwrap_or(0);
            assert_eq!(
                counted, attempted,
                "DG-11.1: denominator counted {counted} reconciliation op(s) at event \
                 {idx} but replay attempted {attempted} — the frozen reading and the \
                 real runner disagree (T1 escalation)"
            );
        }
    }

    /// The offline labeled fixture drives the declared-transient path: one
    /// declared draft, reconciled WITHIN its window (the fixture's
    /// clock_advance is ~16.6 min — inside the 24 h escalate window, so no
    /// aging); the save op is excluded from the D11.4 numerator/denominator.
    /// The aged-into-debt branch is exercised by `tracegen offline`'s 25 h
    /// corpus traces (third slo test, M11.8).
    #[test]
    fn offline_transient_draft_accounting() {
        let replay = replay_trace(&labeled("offline-transient")).expect("replays");
        assert_eq!(replay.drafts.declared, 1);
        assert_eq!(replay.drafts.aged_into_debt, 0);
        assert_eq!(replay.drafts.reconciled_within_window, 1);
        assert_eq!(replay.excluded_ops, 1, "the offline save is excluded");
    }

    /// Line 1 of every failing trace below: a valid `external-file` header.
    const HEADER: &str = r#"{"type":"trace_header","version":1,"trace_id":"t","source":"synthetic","capture_tool":"test","consent":"public-git","profile":"external-file","setup":{"files":[{"path":"notes.md","contents":"hello\n"}],"graph":[]}}"#;

    /// The stem of every failing trace's file name below.
    const SECRET_NAME: &str = "secretname";

    /// Stands for the bytes of a trace: each failure below could quote it.
    const SENTINEL: &str = "SENTINELBYTES";

    /// One failing trace per kind of error `run` builds about a trace:
    /// (file name, bytes, what `run` calls the failure).
    fn failing_traces() -> [(&'static str, Vec<u8>, &'static str); 3] {
        [
            // Line 2 is no trace event, and serde's message quotes its type.
            (
                "secretname.trace.ndjson",
                format!("{HEADER}\n{{\"type\":\"{SENTINEL}\"}}\n").into_bytes(),
                "corpus defect",
            ),
            // A valid trace that edits a buffer it never opened; the replay
            // error names the buffer.
            (
                "secretname.trace.ndjson",
                format!(
                    "{HEADER}\n{{\"type\":\"buffer_edit\",\"at\":1,\"session\":\"s\",\"buffer\":\
                     \"{SENTINEL}\",\"range\":{{\"start\":0,\"end\":0}},\"insert\":\"x\"}}\n"
                )
                .into_bytes(),
                "replay failed",
            ),
            // Compressed bytes that decode to non-UTF-8: the decode error
            // keeps them.
            (
                "secretname.trace.ndjson.zst",
                zstd::encode_all([SENTINEL.as_bytes(), &[0xff]].concat().as_slice(), 0)
                    .expect("compress the fixture"),
                "unreadable",
            ),
        ]
    }

    /// Writes one trace into `<scratch>/<dir>` and returns that corpus dir.
    fn corpus_holding(scratch: &Utf8Path, dir: &str, file: &str, bytes: &[u8]) -> Utf8PathBuf {
        let corpus = scratch.join(dir);
        std::fs::create_dir_all(&corpus).expect("create the corpus dir");
        std::fs::write(corpus.join(file), bytes).expect("write the trace");
        corpus
    }

    /// Every way anyhow renders an error: Display, the chain (`{:#}`), and
    /// both Debug forms. `.expect` prints `{:?}`; `{:#?}` prints the source
    /// error's own Debug, which for a UTF-8 error holds the decoded bytes.
    fn renderings(err: &anyhow::Error) -> String {
        format!("{err}\n{err:#}\n{err:?}\n{err:#?}")
    }

    /// The sentinel's bytes as a byte vector's Debug lists them, with the
    /// whitespace taken out: a UTF-8 error's Debug lists the bytes it refused
    /// this way, on one line in `{:?}` and one per line in `{:#?}`.
    fn sentinel_byte_list() -> String {
        SENTINEL
            .bytes()
            .map(|byte| byte.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// What an error about a locked trace must not carry beyond its text:
    /// the sentinel's bytes as a decimal list in any rendering, and a source
    /// error under its one message.
    fn assert_no_byte_list_and_no_source(err: &anyhow::Error, failure: &str) {
        let shown = renderings(err);
        let compact: String = shown.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(
            !compact.contains(&sentinel_byte_list()),
            "{failure}: a locked corpus's error lists the trace's bytes:\n{shown}"
        );
        assert_eq!(
            err.chain().count(),
            1,
            "{failure}: a locked corpus's error carries a source error:\n{shown}"
        );
    }

    /// ADR-0028: "Every reader's output carries no corpus content". C1
    /// (slo.rs `heldout_run`) and C8 (the scorecard bin) hand `run` the
    /// locked corpus, so an error about one of its traces names the trace by
    /// position only, quotes nothing read from it, and carries no source
    /// error that could.
    #[test]
    fn a_locked_corpus_error_names_no_trace_and_quotes_no_content() {
        let label = "heldout/v9";
        for (file, bytes, failure) in failing_traces() {
            let scratch = liminal_scratch::ScratchDir::new("pipeline-locked").expect("scratch dir");
            let corpus = corpus_holding(&scratch, label, file, &bytes);
            let err = run(&corpus, "external-file").expect_err("a failing trace fails the run");
            let shown = renderings(&err);
            assert!(
                !shown.contains(SECRET_NAME) && !shown.contains(SENTINEL),
                "{failure}: a locked corpus's error names its trace or quotes it:\n{shown}"
            );
            assert_eq!(
                format!("{err:#}"),
                format!(
                    "trace 1 of 1 in {label}: {failure} (detail withheld: the corpus is locked, \
                     ADR-0028)"
                ),
                "{failure}: the error is one line, with no source error under it"
            );
            assert_no_byte_list_and_no_source(&err, failure);
        }
    }

    /// Outside a locked corpus `run`'s errors are what they were: a parse or
    /// replay error names the trace file and quotes its cause, and a read
    /// error is the read error itself.
    #[test]
    fn an_unlocked_corpus_error_still_names_the_trace() {
        for (file, bytes, failure) in failing_traces() {
            let scratch =
                liminal_scratch::ScratchDir::new("pipeline-unlocked").expect("scratch dir");
            let corpus = corpus_holding(&scratch, "dev", file, &bytes);
            let path = corpus.join(file);
            let err = run(&corpus, "external-file").expect_err("a failing trace fails the run");
            let expected = match failure {
                "corpus defect" => {
                    let ndjson = std::str::from_utf8(&bytes).expect("the fixture is UTF-8");
                    let cause = Trace::parse(ndjson).expect_err("the fixture is malformed");
                    format!("{path}: corpus defect: {cause}")
                }
                "replay failed" => {
                    format!("{path}: replay failed: buffer_edit on unopened buffer {SENTINEL}")
                }
                "unreadable" => {
                    format!(
                        "{:#}",
                        read_trace_file(&path).expect_err("the fixture is unreadable")
                    )
                }
                other => unreachable!("no fixture fails as {other}"),
            };
            assert_eq!(
                format!("{err:#}"),
                expected,
                "{failure}: the message changed"
            );
            if failure != "unreadable" {
                assert!(
                    err.to_string().contains(SECRET_NAME),
                    "{failure}: the error no longer names the trace: {err}"
                );
            }
        }
    }

    /// A corpus is locked by any `heldout` component in any ASCII case, and
    /// its label stops at the version directory.
    #[test]
    fn a_corpus_is_locked_by_any_heldout_component_in_any_case() {
        for (dir, label) in [
            ("conformance/corpora/heldout/v1", Some("heldout/v1")),
            ("/abs/HeldOut/v2", Some("HeldOut/v2")),
            ("x/heldout/v3/inner/deeper", Some("heldout/v3")),
            ("x/heldout", Some("heldout")),
            ("conformance/corpora/dev", None),
            ("x/heldout-notes/v1", None),
            ("x/withheldout/v1", None),
        ] {
            assert_eq!(locked_label(Utf8Path::new(dir)).as_deref(), label, "{dir}");
        }
    }

    /// The refusal `run` returns for a walk from `root`, an unlocked
    /// ancestor, that would enter its `heldout` dir.
    fn ancestor_refusal(root: &Utf8Path) -> String {
        format!(
            "{root}: refused: the walk would enter heldout, a locked corpus; a replay runs only \
             on the locked version itself, never on an ancestor (ADR-0028)"
        )
    }

    /// AM-S0.4: ADR-0028 admits C1 and C8 only on the locked version itself.
    /// A run on an ancestor of the locked corpus (`conformance/corpora`, as
    /// the scorecard bin's `--corpus conformance/corpora` would give it)
    /// would fold its traces into one scorecard with dev traces, so it
    /// refuses, and the refusal names no trace and quotes nothing.
    #[test]
    fn a_locked_trace_below_an_unlocked_root_names_no_trace_and_quotes_no_content() {
        let label = "heldout/v9";
        for (file, bytes, failure) in failing_traces() {
            let root = liminal_scratch::ScratchDir::new("pipeline-root").expect("scratch dir");
            corpus_holding(&root, "dev", "ok.trace.ndjson", HEADER.as_bytes());
            corpus_holding(&root, label, file, &bytes);
            let err = run(&root, "external-file").expect_err("a run on an ancestor refuses");
            let shown = renderings(&err);
            assert!(
                !shown.contains(SECRET_NAME) && !shown.contains(SENTINEL),
                "{failure}: a run on an ancestor names a locked trace or quotes it:\n{shown}"
            );
            assert_eq!(
                format!("{err:#}"),
                ancestor_refusal(&root),
                "{failure}: a run on an ancestor of the locked corpus refuses"
            );
            assert_no_byte_list_and_no_source(&err, failure);
        }
    }

    /// Puts a dir's mode back to 0o755 when dropped, so a scratch tree whose
    /// dir was made unreadable can be removed.
    struct RestoreMode(Utf8PathBuf);

    impl Drop for RestoreMode {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755))
                .expect("restore the dir's mode");
        }
    }

    /// The walk refuses before it lists the `heldout` dir: with the version
    /// dir unreadable, the error is the refusal, not a read error, and it
    /// names nothing inside the version.
    #[test]
    fn a_run_on_an_ancestor_refuses_before_listing_the_locked_corpus() {
        use std::os::unix::fs::PermissionsExt;
        let root = liminal_scratch::ScratchDir::new("pipeline-ancestor").expect("scratch dir");
        corpus_holding(&root, "dev", "ok.trace.ndjson", HEADER.as_bytes());
        let version = corpus_holding(
            &root,
            "heldout/v9",
            &format!("{SECRET_NAME}.trace.ndjson"),
            HEADER.as_bytes(),
        );
        std::fs::set_permissions(&version, std::fs::Permissions::from_mode(0o000))
            .expect("make the version dir unreadable");
        let restore = RestoreMode(version);
        let result = run(&root, "external-file");
        drop(restore);
        let err = result.expect_err("a run on an ancestor refuses");
        let shown = renderings(&err);
        assert!(
            !shown.contains(SECRET_NAME),
            "a run on an ancestor names a locked trace:\n{shown}"
        );
        assert_eq!(
            format!("{err:#}"),
            ancestor_refusal(&root),
            "the walk listed the locked corpus before refusing"
        );
    }

    /// A scorecard's label for a locked corpus is its locked label, which
    /// stops at the version directory; any other's is the dir's last
    /// component, as always.
    #[test]
    fn a_locked_scorecard_label_never_names_anything_inside_a_version() {
        for (dir, label) in [
            ("conformance/corpora/heldout/v1", "heldout/v1"),
            ("/abs/HeldOut/v2", "HeldOut/v2"),
            ("x/heldout/v3/secretname", "heldout/v3"),
            ("x/heldout", "heldout"),
            ("conformance/corpora/dev", "dev"),
            ("/", "corpus"),
        ] {
            assert_eq!(corpus_label(Utf8Path::new(dir)), label, "{dir}");
        }
    }

    /// A locked trace replays in an unretained workspace named by its
    /// position; any other in a retainable one.
    #[test]
    fn a_locked_trace_replays_in_locked_scratch_and_any_other_in_retainable() {
        assert_eq!(
            replay_scratch(Some("label"), 4),
            ReplayScratch::Locked { position: 4 }
        );
        assert_eq!(replay_scratch(None, 4), ReplayScratch::Retainable);
    }

    /// A trace is locked by its corpus dir or, failing that, by its own
    /// directory, and its label never reaches the trace's file name.
    #[test]
    fn a_trace_is_locked_by_its_corpus_or_its_own_directory() {
        for (corpus, trace, label) in [
            (
                "corpora",
                "corpora/heldout/v1/t.trace.ndjson",
                Some("heldout/v1"),
            ),
            (
                "corpora",
                "corpora/heldout/v1/inner/t.trace.ndjson",
                Some("heldout/v1"),
            ),
            ("corpora", "corpora/HELDOUT/t.trace.ndjson", Some("HELDOUT")),
            (
                "corpora/heldout/v1",
                "corpora/heldout/v1/t.trace.ndjson",
                Some("heldout/v1"),
            ),
            ("corpora", "corpora/dev/t.trace.ndjson", None),
        ] {
            assert_eq!(
                trace_lock(Utf8Path::new(corpus), Utf8Path::new(trace)).as_deref(),
                label,
                "{trace} in {corpus}"
            );
        }
    }

    /// With no trace of the profile, `run` names the corpus it was given: a
    /// locked one by its label, which stops at the version directory, and
    /// any other by its path, in the same words as always.
    #[test]
    fn an_empty_measurement_names_a_locked_corpus_by_its_label_only() {
        let label = "heldout/v9";
        let scratch = liminal_scratch::ScratchDir::new("pipeline-empty").expect("scratch dir");
        let locked = scratch.join(label).join(SECRET_NAME);
        let unlocked = scratch.join("dev");
        for dir in [&locked, &unlocked] {
            std::fs::create_dir_all(dir).expect("create the corpus dir");
        }
        let err = run(&locked, "external-file").expect_err("an empty corpus fails the run");
        let shown = renderings(&err);
        assert!(
            !shown.contains(SECRET_NAME),
            "an empty locked corpus's error names a dir inside its version:\n{shown}"
        );
        assert_eq!(
            format!("{err:#}"),
            format!("{label}: no external-file traces — an empty measurement is meaningless"),
            "an empty locked corpus is named by its label"
        );
        let err = run(&unlocked, "external-file").expect_err("an empty corpus fails the run");
        assert_eq!(
            format!("{err:#}"),
            format!("{unlocked}: no external-file traces — an empty measurement is meaningless"),
            "an empty unlocked corpus is named by its path, as it always was"
        );
    }

    /// A locked trace's replay workspace is named by its position, never by
    /// its trace id, which would show in any listing of the temp dir; any
    /// other trace's is named by its id, as it always was.
    #[test]
    fn a_locked_replay_scratch_is_named_by_position_not_trace_id() {
        let trace_id = format!("{SENTINEL}/x y");
        assert_eq!(
            scratch_label("txn:u", &trace_id, ReplayScratch::Locked { position: 3 }),
            "pipeline-txn:u-locked-trace-3"
        );
        assert_eq!(
            scratch_label("txn:u", &trace_id, ReplayScratch::Retainable),
            format!("pipeline-txn:u-{SENTINEL}_x_y")
        );
    }

    /// A locked trace's replay workspace holds its setup files, so it is
    /// removed even when the replay panics, and its path holds no trace id.
    #[test]
    fn a_locked_replay_scratch_is_removed_even_when_the_replay_panics() {
        let captured = std::sync::Mutex::new(None);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let root =
                scratch_root(SENTINEL, ReplayScratch::Locked { position: 1 }).expect("scratch dir");
            std::fs::write(root.join("notes.md"), SENTINEL).expect("write a setup file");
            *captured.lock().expect("lock") = Some(root.path().to_owned());
            panic!("a replay panics with its workspace open");
        }));
        assert!(result.is_err(), "the closure must panic");
        let path = captured
            .lock()
            .expect("lock")
            .clone()
            .expect("the workspace path was recorded before the panic");
        let survived = path.exists();
        if survived {
            std::fs::remove_dir_all(&path).expect("clean up the retained workspace");
        }
        assert!(
            !survived,
            "a locked trace's replay workspace at {path} survived a panic"
        );
        assert!(
            !path.as_str().contains(SENTINEL),
            "a locked trace's replay workspace is named by its trace id: {path}"
        );
    }

    /// The two-byte character every splice test below cuts. On the pinned
    /// toolchain a slice that cuts a character panics with a message quoting
    /// that character; older toolchains quoted up to 256 bytes of the string.
    const CUT: char = 'é';

    /// The trace file every splice test below writes.
    fn splice_file() -> String {
        format!("{SECRET_NAME}.trace.ndjson")
    }

    /// A valid trace that opens `notes.md`, whose bytes are the sentinel,
    /// [`CUT`] and a newline, and splices `start..end` of it.
    fn splice_trace(start: usize, end: usize) -> String {
        let header = HEADER.replace("hello", &format!("{SENTINEL}{CUT}"));
        format!(
            "{header}\n{{\"type\":\"buffer_open\",\"at\":0,\"session\":\"s\",\"client\":\"c\",\
             \"buffer\":\"b\",\"path\":\"notes.md\"}}\n{{\"type\":\"buffer_edit\",\"at\":1,\
             \"session\":\"s\",\"buffer\":\"b\",\"range\":{{\"start\":{start},\"end\":{end}}},\
             \"insert\":\"x\"}}\n"
        )
    }

    /// Splices of [`splice_trace`]'s buffer that pass the bounds check but
    /// cut its [`CUT`]: at both ends, at the end only, and at the start only.
    fn off_boundary_splices() -> [(usize, usize); 3] {
        let (from, to) = (SENTINEL.len(), SENTINEL.len() + CUT.len_utf8());
        [(from + 1, from + 1), (from, from + 1), (from + 1, to)]
    }

    /// Runs `f`, failing the test if it panics; the panic hook has printed
    /// the panic's own message by then.
    fn without_panic<T>(what: &str, f: impl FnOnce() -> T) -> T {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
            .unwrap_or_else(|_| panic!("{what} panicked instead of returning an error"))
    }

    /// Brian ruled on 2026-10-30, "Error, all corpora (Recommended)": a
    /// `buffer_edit` whose range is in bounds but falls inside a character
    /// is a replay error for every corpus, not a panic, whose message would
    /// quote from the buffer. The error quotes no text, and outside a locked
    /// corpus `run` still names the trace.
    #[test]
    fn a_splice_off_a_char_boundary_is_an_error_not_a_panic() {
        for (start, end) in off_boundary_splices() {
            let expected = format!(
                "buffer_edit at bytes {start}..{end} does not fall on character boundaries"
            );
            let ndjson = splice_trace(start, end);
            let trace = Trace::parse(&ndjson).expect("the splice trace parses");
            let err = without_panic("replay_trace", || replay_trace(&trace))
                .expect_err("a splice off a char boundary fails the replay");
            assert_eq!(format!("{err:#}"), expected, "{start}..{end}: replay_trace");

            let scratch = liminal_scratch::ScratchDir::new("pipeline-splice").expect("scratch dir");
            let corpus = corpus_holding(&scratch, "dev", &splice_file(), ndjson.as_bytes());
            let path = corpus.join(splice_file());
            let err = without_panic("run", || run(&corpus, "external-file"))
                .expect_err("a splice off a char boundary fails the run");
            assert_eq!(
                format!("{err:#}"),
                format!("{path}: replay failed: {expected}"),
                "{start}..{end}: run names the unlocked trace and the splice"
            );
            let shown = renderings(&err);
            assert!(
                !shown.contains(SENTINEL) && !shown.contains(CUT),
                "{start}..{end}: the splice error quotes the buffer:\n{shown}"
            );
        }
    }

    /// The same splices in a locked corpus: `run` reports the error every
    /// failed locked replay gets, naming the trace by position and quoting
    /// nothing (ADR-0028, C1 and C8), where the panic quoted from the buffer.
    #[test]
    fn a_locked_splice_off_a_char_boundary_quotes_no_content() {
        let label = "heldout/v9";
        for (start, end) in off_boundary_splices() {
            let scratch =
                liminal_scratch::ScratchDir::new("pipeline-locked-splice").expect("scratch dir");
            let ndjson = splice_trace(start, end);
            let corpus = corpus_holding(&scratch, label, &splice_file(), ndjson.as_bytes());
            let err = without_panic("run", || run(&corpus, "external-file"))
                .expect_err("a splice off a char boundary fails the run");
            let shown = renderings(&err);
            assert!(
                !shown.contains(SECRET_NAME) && !shown.contains(SENTINEL) && !shown.contains(CUT),
                "{start}..{end}: a locked splice's error names its trace or quotes it:\n{shown}"
            );
            assert_eq!(
                format!("{err:#}"),
                format!(
                    "trace 1 of 1 in {label}: replay failed (detail withheld: the corpus is \
                     locked, ADR-0028)"
                ),
                "{start}..{end}: the locked splice's error is one line"
            );
            assert_no_byte_list_and_no_source(&err, "replay failed");
        }
    }
}
