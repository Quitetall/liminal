//! ADR-0028's guard: the closed list of held-out corpus readers.
//!
//! ADR-0028 reads ADR-0023 item 10 ("The held-out corpus is never read,
//! hashed or tuned") as admitting exactly eight readers, C1–C8, and pins them
//! with this test:
//!
//! > A guard test pins the list: it finds every code path in `crates/`,
//! > `conformance/src`, `conformance/tests`, `conformance/spikes`, `scripts/` and
//! > the `justfile` that names the locked directory, and it fails unless each is
//! > one of C1–C8 or an exact-path exclusion that keeps a walk out of it (such
//! > as AM-S0.1's). Adding a reader therefore takes a new ADR.
//!
//! **What names the locked directory.** The tracked files in that scope are
//! listed from the index; no pathspec here covers conformance/corpora. In a
//! Rust file every string literal counts: byte, C and raw strings, and those
//! inside macro invocations and attribute arguments, included. Doc comments
//! and ordinary comments are prose and do not count: a `#[doc]` attribute is
//! skipped only when its value is a plain string literal, as a doc comment's
//! is, and any other value (`include_str!(...)`, `concat!(...)`) is walked
//! like code, in a macro's tokens too. A literal names the
//! directory when one of its path components, split on `/` and `\`, is
//! `heldout` in any ASCII case, or when it holds `corpora/heldout`. Message
//! text such as "heldout replay must succeed" has no such component: it is a
//! message, not a path. Every other file (the scripts, the justfile, and any
//! manifest or snapshot in scope) is read by line. A line whose first
//! non-blank character is `#` is a comment, and a line names the directory
//! when it holds `heldout`, in any ASCII case, with no `[A-Za-z0-9_-]` on
//! either side. A symbolic link is never followed; its target is read as one
//! line.
//!
//! **What reaches it through its parent.** A walk of the corpora tree reaches
//! the locked directory without naming it. So a literal is also matched when
//! its path ends at `corpora`: after any trailing `/`, `\`, `*` and white
//! space are dropped, its last component is `corpora` in any ASCII case,
//! alone or after a prefix such as `conformance/`, `!/` or `:(top,exclude)`.
//! That covers `conformance/corpora`, with or without a trailing slash, and a
//! bare `corpora` joined to the conformance crate's directory. A path that
//! goes below the corpora tree through a component that could be the locked
//! directory reaches it too. So a literal is matched as well when one of its
//! runs of non-white-space characters, without the quotes, parentheses,
//! commas and semicolons around it, holds a `corpora` component, in any ASCII
//! case, followed by a component that is not empty, and the open components
//! after it (empty, `.`, `..`, or holding a glob metacharacter `*`, `?` or
//! `[`, or a format placeholder `{`) run to the end of that path or include a
//! glob or a placeholder: `conformance/corpora/*/x`,
//! `conformance/corpora/{v}/x` and `conformance/corpora/..` match, while
//! `conformance/corpora/dev/*` and `conformance/corpora/../x` do not. A line
//! is matched when it holds `corpora`, in any ASCII case, with no
//! `[A-Za-z0-9_.-]` before it and none after it once any `/` that follows is
//! skipped, along with any `.` or `..` component after such a `/`. A glob or a
//! placeholder after the `/` already ends the name. These mentions have a
//! table of their own, keyed the same way.
//!
//! **What uses a locked path or a reader.** A new reader need not add a
//! literal: it can reuse a constant that holds a locked path, or call a
//! sanctioned reader. So every use of such a name is pinned as well: the
//! consts and statics whose value holds a literal of either kind above, as the
//! scan finds them, and the reader functions in `READER_FUNCTIONS`. The scan
//! also finds a const or static that a macro's tokens declare, as in
//! `lazy_static!`, `thread_local!` or a `macro_rules!` body: the name after
//! `const`, `static`, `static ref` or `static mut` at the start of an item
//! holds the literals up to that item's `;`. A use is a path expression whose
//! last segment is the name (a call's callee among them), a method call of
//! that name, an identifier in a macro's tokens or an attribute's arguments, a
//! name that a format string in those tokens captures inline
//! (`"{LOCKED_CORPUS}"`), and a name that a `use` imports, each name of a group
//! included. `use path::name as alias` pins `alias` in that file, and a
//! re-export (a `use` with a visibility written, as in `pub use` or
//! `pub(crate) use`) pins it in every file; a re-export of that alias is
//! followed in turn. A use is keyed by the file where it occurs, the
//! enclosing item and the name as written, and its count is pinned. An item
//! of the same name in another file is pinned as well.
//!
//! **Where the readers are.** Each reader's function must exist at the file
//! and item path `DEFINED` names: for the bins C7 and C8 their `main`, and
//! for C7 the harness function that walks the version directory. C6 is a
//! script, so its sparse build root's lines must stand as written. A missing
//! one fails with "a sanctioned reader was moved or renamed: ADR-0028 needs a
//! new ADR".
//!
//! **What is pinned.** A Rust mention is keyed by its file and the path of the
//! items around it: modules, then an impl's type and fn, or a const, static,
//! fn, struct, enum, trait or macro_rules name. A line is keyed by its file
//! and its trimmed text. Each key's count of
//! mentions is pinned, so a new reader added inside a listed function still
//! changes the count. The test fails on a mention with no entry, on an entry
//! whose count differs from what was found, and on an entry that matches
//! nothing.
//!
//! **How the sentence is read.** It admits two kinds of code path: the readers
//! C1–C8, and exclusions that keep a walk out of the directory. Exclusion
//! covers an exact-path skip (AM-S0.1's and the later S0 fixes'), a pathspec
//! exclude, and a refusal check: one that refuses a path, or a trace or
//! manifest line, because it names the corpus. A reader's helpers carry that
//! reader's class. Brian ruled on 2026-10-30, "Yes, C4 covers its callers
//! (Recommended)": the access class belongs to the function, so every caller
//! of `verify_locked_corpus_has_no_aliases` or `locked_corpus_identities` is
//! Reader(4), whether it runs on the checkout or on a scratch tree. Two of
//! them, `locked_corpus_write` and `corpus_identity_touched`, are dormant HAQP
//! write checks, on the pass-entry list for review at Q. A call of another
//! reader's function is read the same way and carries that function's
//! reader, except inside a reader's own definition, which carries its own.
//! Code also names the directory in two ways that touch nothing in it:
//!
//! - Fixture: a test builds, or runs against, a scratch tree and names a path
//!   inside that tree: a fabricated corpus or placeholder, a doctored index
//!   entry, a fabricated trace in scratch evidence. The repository's
//!   directory is never involved.
//! - Text: nothing on any file system derives from the mention. It is a
//!   label, a message, a matcher's input, trace text parsed in memory, or a
//!   doctored record field refused before it is used as a path.
//!
//! Brian ruled on these two classes on 2026-10-30: "Pin Fixture and Text too
//! (Recommended)". They are pinned like the rest: listed, counted and
//! classed, so a change to one fails until the table changes with it.
//!
//! **What it cannot see.** The guard sees names, not behavior. Out of its
//! view are:
//!
//! - a path built at run time from pieces none of which names the directory
//!   or reaches the corpora tree, such as `join(["corp", "ora"].concat())` on
//!   the conformance crate's directory, and a path read from input or handed
//!   in as an argument, as C7 and C8 take theirs;
//! - a path that `concat!` or a like macro assembles from pieces none of
//!   which matches;
//! - a script variable, or any value a script computes;
//! - a reader reached through an unlisted generic helper, such as the
//!   pipeline's `run`, which C1 and C8 call: only the functions in
//!   `READER_FUNCTIONS` and the consts and statics the scan finds have their
//!   uses pinned;
//! - a pinned name bound to another name at run time, as in `let check =
//!   verify_heldout_manifest;` or a const that holds it: the binding is
//!   counted where it stands, and the later uses of `check` are not;
//! - in a macro's tokens, a const or static whose name the macro takes as an
//!   argument (`const $name: &str = ...`), and the alias of a `use ... as`,
//!   whose original name is counted but whose later uses are not;
//! - a walk from a higher ancestor, such as `conformance/` or the repository
//!   root, or through a glob or placeholder that stands for `corpora` itself
//!   (`conformance/*/*`), none of which names the directory or the corpora
//!   tree. The exact-path skips listed below are what keep those walks out.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use proc_macro2::{Delimiter, Literal, TokenStream, TokenTree};
use syn::visit::{self, Visit};

/// The guard's scope, as ADR-0028 names it.
const SCOPE: [&str; 6] = [
    "crates",
    "conformance/src",
    "conformance/tests",
    "conformance/spikes",
    "scripts",
    "justfile",
];

/// This file. Its table and its matcher fixtures name the locked directory as
/// text, and nothing here touches it, so it is left out: listing it would make
/// the table list itself, and every new entry would change its own count.
const THIS_FILE: &str = "crates/liminal-xtask/tests/heldout_readers.rs";

/// How an entry relates to the locked directory (see the module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// ADR-0028's reader C1–C8, by number.
    Reader(u8),
    /// Keeps a walk, a listing or an operation out of the directory.
    Exclusion,
    /// Names a path inside a scratch tree, never the repository's.
    Fixture,
    /// Names it as text; nothing on any file system derives from it.
    Text,
}

use Class::{Exclusion, Fixture, Reader, Text};

/// One listed key: a Rust item path, or a non-Rust file's trimmed line.
#[derive(Debug)]
struct Entry {
    file: &'static str,
    at: &'static str,
    count: usize,
    class: Class,
    why: &'static str,
}

const fn entry(
    file: &'static str,
    at: &'static str,
    count: usize,
    class: Class,
    why: &'static str,
) -> Entry {
    Entry {
        file,
        at,
        count,
        class,
        why,
    }
}

const HAQ: &str = "crates/liminal-xtask/src/haq.rs";
const DORMANT: &str = "crates/liminal-xtask/src/haq/dormant.rs";
const ASSURANCE_TESTS: &str = "crates/liminal-xtask/tests/assurance.rs";
const GATE_FINAL: &str = "conformance/tests/gate_final.rs";
const M05: &str = "conformance/tests/milestones/m05.rs";
const DEBT: &str = "conformance/src/debt.rs";
const RUNNER: &str = "crates/liminal-xtask/src/assurance/runner.rs";
const HARNESS: &str = "conformance/src/harness.rs";
const TRACE_REPLAY: &str = "conformance/tests/classes/trace_replay.rs";
const SLO_TESTS: &str = "conformance/tests/slo.rs";
const GEN_MANIFEST: &str = "conformance/src/bin/gen_manifest.rs";
const SCORECARD: &str = "conformance/src/bin/scorecard.rs";
const FUZZ_CAMPAIGN: &str = "scripts/haqp_fuzz_campaign.sh";
const M11: &str = "conformance/tests/milestones/m11.rs";

/// Every code path in scope that names the locked directory, as of ADR-0028.
const LISTED: &[Entry] = &[
    // ── Readers: ADR-0028 C1–C8 ──────────────────────────────────────────
    entry(
        "conformance/tests/slo.rs",
        "heldout_run",
        1,
        Reader(1),
        "C1: replays every trace in corpora/heldout/v1 for the three M11 graduation tests",
    ),
    entry(
        "conformance/tests/classes/trace_replay.rs",
        "heldout_root",
        1,
        Reader(2),
        "C2: the corpus root heldout_manifest_locked hands, a version at a time, to \
         harness.rs verify_heldout_manifest",
    ),
    entry(
        GATE_FINAL,
        "denominators_frozen_and_split_locked",
        4,
        Reader(3),
        "C3: gate 9's split check on corpora/heldout/v1 and its manifest, two expect \
         messages, and the recorded scorecard's corpus label",
    ),
    entry(
        HAQ,
        "verify_locked_corpus_has_no_aliases",
        4,
        Reader(4),
        "C4: the locked path, as the walk's boundary and as locked_corpus_identities' root; \
         the name that refuses a copy, or a symlink out of the corpus, outside the canonical \
         place; that refusal's text",
    ),
    // ── Exclusions ───────────────────────────────────────────────────────
    entry(
        M05,
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "AM-S0.1 (A1): the M05 token sweep skips this exact path",
    ),
    entry(
        GATE_FINAL,
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "AM-S0.2 (A2): the final gate's token sweep skips this exact path",
    ),
    entry(
        DEBT,
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "A4: the debt meter's listing and walk skip this exact path",
    ),
    entry(
        RUNNER,
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "B2: the dirty and impact probes exclude this exact path",
    ),
    entry(
        HAQ,
        "TEST_TREE_LOCKED_CORPUS",
        1,
        Exclusion,
        "D3: the test-tree walks skip this exact path",
    ),
    entry(
        "crates/liminal-xtask/src/assurance.rs",
        "inside",
        2,
        Exclusion,
        "refuses a catalog path with a heldout component, before and after resolving it",
    ),
    entry(
        "crates/liminal-xtask/src/assurance/amendment.rs",
        "propose_coordinate",
        1,
        Exclusion,
        "refuses a source path in the corpus before reading any source",
    ),
    entry(
        "crates/liminal-xtask/src/assurance/authorization.rs",
        "auth_check_registry_binding",
        1,
        Exclusion,
        "refuses a registry source path in the corpus",
    ),
    entry(
        HAQ,
        "FORBIDDEN_TRACE_FRAGMENTS",
        1,
        Exclusion,
        "HAQP trace filter: a scope trace or traced path naming the corpus is refused",
    ),
    entry(
        HAQ,
        "is_locked_acceptance_path",
        1,
        Exclusion,
        "refuses review targets, coordinates and evidence paths with a heldout component",
    ),
    entry(
        HAQ,
        "verify_corpus_audit_campaign_binding",
        2,
        Exclusion,
        "HAQP trace filter: an access manifest or raw trace naming the corpus is refused",
    ),
    entry(
        HAQ,
        "verify_requirement_sources",
        1,
        Exclusion,
        "refuses a requirement source in the corpus before stat'ing it",
    ),
    entry(
        ASSURANCE_TESTS,
        "trace_archive_findings",
        1,
        Exclusion,
        "B20: the trace-archive guard's index listing excludes the corpus by pathspec",
    ),
    entry(
        ASSURANCE_TESTS,
        "locked_corpus_tokens::TOKEN",
        1,
        Exclusion,
        "B20: the token by which a tracked trace archive naming the corpus is refused",
    ),
    entry(
        "justfile",
        "git ls-files -z -- ':!conformance/corpora/heldout/**' | xargs -0 typos --force-exclude",
        1,
        Exclusion,
        "typos checks every tracked file but the corpus (pathspec exclude)",
    ),
    entry(
        "scripts/check_tracked_file_sizes.sh",
        "done < <(git ls-files -z -- ':(top,exclude)conformance/corpora/heldout')",
        1,
        Exclusion,
        "B1: the tracked-size guard's listing excludes the corpus by pathspec",
    ),
    entry(
        "scripts/haqp_fuzz_campaign.sh",
        "*heldout*|*conformance/corpora*) return 1 ;;",
        1,
        Exclusion,
        "HAQP trace filter: resolve_corpus_paths refuses a traced fuzz input naming the corpus",
    ),
    // ── Text: nothing on any file system derives from it ─────────────────
    entry(
        "conformance/src/pipeline.rs",
        "locked_label",
        1,
        Text,
        "C1 fix: the component by which run calls a corpus locked and withholds its traces' \
         names and detail from its errors; corpus_label, the scorecard label, and the \
         ancestor-walk refusal (AM-S0.4) read it too",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_locked_scorecard_label_never_names_anything_inside_a_version",
        8,
        Text,
        "C1 second follow-up: inputs to corpus_label, and the labels it must yield",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_corpus_is_locked_by_any_heldout_component_in_any_case",
        8,
        Text,
        "C1 fix: inputs to locked_label, and the labels it must yield",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_trace_is_locked_by_its_corpus_or_its_own_directory",
        9,
        Text,
        "C1 follow-up: inputs to trace_lock, and the labels it must yield",
    ),
    entry(
        "conformance/src/slo.rs",
        "tests::perfect",
        1,
        Text,
        "a scorecard's corpus label in a unit fixture",
    ),
    entry(
        HAQ,
        "alias_label",
        1,
        Text,
        "C4 alias refusal: the component at which an alias's printed path stops",
    ),
    entry(
        HAQ,
        "tests::a_requirement_source_that_does_not_resolve_is_refused",
        1,
        Text,
        "a doctored requirement source, refused by its path before any stat",
    ),
    entry(
        HAQ,
        "tests::a_reused_pid_does_not_inherit_a_dead_process_cwd",
        4,
        Text,
        "strace text parsed in memory, and the write candidate it must yield",
    ),
    entry(
        HAQ,
        "tests::a_streamed_scan_matches_the_whole_buffer_extraction",
        2,
        Text,
        "strace text parsed in memory, and the fragment it must report",
    ),
    entry(
        HAQ,
        "tests::a_write_through_a_descriptor_is_still_a_write",
        3,
        Text,
        "strace text parsed in memory, and the write candidate it must yield",
    ),
    entry(
        HAQ,
        "tests::locked_acceptance_paths_are_rejected_by_component",
        2,
        Text,
        "inputs to the path matcher",
    ),
    entry(
        HAQ,
        "tests::the_locked_corpus_has_no_second_name",
        1,
        Text,
        "the expect message of a test that runs C4 on the checkout (head_root); its C4 call \
         is pinned in REFERENCED",
    ),
    entry(
        DORMANT,
        "tests::dormant_assert_record_shapes",
        2,
        Text,
        "doctored pin fields, refused by the record checks before use as a path",
    ),
    entry(
        ASSURANCE_TESTS,
        "the_trace_archive_scan_counts_the_locked_corpus_as_a_token",
        5,
        Text,
        "B20 follow-up: inputs to the archive scan's token rule, read from memory",
    ),
    // ── Fixtures: a path inside a scratch tree ───────────────────────────
    entry(
        "conformance/spikes/spike-annotation/src/lib.rs",
        "git_label_tests::the_report_git_label_never_reads_the_work_tree",
        2,
        Fixture,
        "A3: a placeholder in a scratch repository, and its assert message",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_locked_corpus_error_names_no_trace_and_quotes_no_content",
        1,
        Fixture,
        "C1 fix: a fabricated locked corpus of failing traces in a scratch tree",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_locked_trace_below_an_unlocked_root_names_no_trace_and_quotes_no_content",
        1,
        Fixture,
        "C1 follow-up, AM-S0.4: a fabricated locked corpus of failing traces below an \
         unlocked root in a scratch tree, which a run on the root refuses",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_run_on_an_ancestor_refuses_before_listing_the_locked_corpus",
        1,
        Fixture,
        "C1 second follow-up (AM-S0.4): an unreadable fabricated locked corpus below an \
         unlocked root in a scratch tree",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::an_empty_measurement_names_a_locked_corpus_by_its_label_only",
        1,
        Fixture,
        "C1 follow-up: an empty dir inside a fabricated locked corpus in a scratch tree",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_locked_splice_off_a_char_boundary_quotes_no_content",
        1,
        Fixture,
        "C1 replay: a fabricated locked corpus, in a scratch tree, of a trace whose splice cuts \
         a character",
    ),
    entry(
        DEBT,
        "tests::the_meter_never_reads_the_locked_corpus",
        3,
        Fixture,
        "A4: decoys and a symlink target in scratch trees",
    ),
    entry(
        GATE_FINAL,
        "the_final_token_sweep_skips_the_locked_corpus",
        2,
        Fixture,
        "A2: a decoy and a symlink target in a scratch tree",
    ),
    entry(
        M05,
        "the_token_sweep_skips_the_locked_corpus",
        2,
        Fixture,
        "A1: a decoy and a symlink target in a scratch tree",
    ),
    entry(
        RUNNER,
        "tests::the_dirty_probes_never_enter_the_locked_corpus",
        7,
        Fixture,
        "B2: a placeholder corpus and its siblings in a scratch repository",
    ),
    entry(
        HAQ,
        "tests::a_forked_child_inherits_the_working_directory_it_was_given",
        3,
        Fixture,
        "a scratch scope fixture's corpus, and traces naming it",
    ),
    entry(
        HAQ,
        "tests::a_fuzz_read_of_a_corpus_inode_is_a_touch",
        1,
        Fixture,
        "a corpus in a scratch tree",
    ),
    entry(
        HAQ,
        "tests::a_fuzz_scope_is_judged_on_the_union_of_its_carved_parts",
        1,
        Fixture,
        "a trace written into a scratch scope fixture",
    ),
    entry(
        HAQ,
        "tests::a_hard_link_into_the_locked_corpus_is_refused",
        1,
        Fixture,
        "a corpus in a scratch tree",
    ),
    entry(
        HAQ,
        "tests::a_misplaced_held_out_refusal_is_repository_relative_and_joins_with_aliases",
        9,
        Fixture,
        "C4 guard follow-up: canonical and copied corpora, a heldout-named symlink out of \
         and one into a scratch corpus, and the refusal text expected for them",
    ),
    entry(
        HAQ,
        "tests::a_relative_write_that_climbs_into_the_locked_corpus_is_refused",
        1,
        Fixture,
        "a trace written into a scratch scope fixture",
    ),
    entry(
        HAQ,
        "tests::a_second_name_for_the_locked_corpus_is_refused",
        1,
        Fixture,
        "a corpus in a scratch tree",
    ),
    entry(
        HAQ,
        "tests::a_stage_may_read_the_locked_corpus_but_never_write_it",
        10,
        Fixture,
        "a scratch scope fixture's corpus, and traces naming it",
    ),
    entry(
        HAQ,
        "tests::a_write_after_chdir_into_the_locked_corpus_is_refused",
        3,
        Fixture,
        "a scratch scope fixture's corpus, and traces naming it",
    ),
    entry(
        HAQ,
        "tests::a_write_through_a_locked_directory_fd_is_refused",
        3,
        Fixture,
        "a scratch scope fixture's corpus, and traces naming it",
    ),
    entry(
        HAQ,
        "tests::corpus_access_audit_rejects_forbidden_paths_and_accepts_unlocked_paths",
        3,
        Fixture,
        "a corpus in a scratch tree, and an access manifest and trace naming it",
    ),
    entry(
        HAQ,
        "tests::the_alias_refusal_names_no_alias_below_its_directory",
        8,
        Fixture,
        "C4 alias refusal: a corpus in a scratch tree, and alias paths in that tree handed to \
         alias_label, with the names it must print",
    ),
    entry(
        HAQ,
        "tests::the_alias_scan_refuses_a_held_out_directory_outside_the_canonical_place",
        11,
        Fixture,
        "C4 guard: canonical, copied and case-variant corpora in scratch trees, the copy's \
         and the variant's seals, and a heldout-named symlink out of a scratch corpus",
    ),
    entry(
        HAQ,
        "tests::the_inventory_gate_refuses_a_doctored_tree",
        1,
        Fixture,
        "a placeholder corpus in a scratch tree",
    ),
    entry(
        HAQ,
        "tests::the_locked_corpus_must_exist_to_be_shown_untouched",
        1,
        Fixture,
        "a corpus in a scratch tree, hard-linked to an innocent name; the test's C4 calls, \
         on the checkout (head_root) and on scratch trees, are pinned in REFERENCED",
    ),
    entry(
        HAQ,
        "tests::the_test_tree_walks_skip_the_locked_corpus",
        6,
        Fixture,
        "D3: decoys, siblings and a symlink target in a scratch tree",
    ),
    entry(
        DORMANT,
        "tests::DORMANT_FIXTURE_FILES",
        2,
        Fixture,
        "fabricated corpus files in the scratch fixture repository",
    ),
    entry(
        DORMANT,
        "tests::DORMANT_PLACEHOLDER_PATH",
        1,
        Fixture,
        "the placeholder committed in a scratch mirror's child",
    ),
    entry(
        DORMANT,
        "tests::dormant_tamper_the_repository",
        2,
        Fixture,
        "a locked index entry in a scratch fixture, and its refusal",
    ),
    entry(
        DORMANT,
        "tests::dormant_tamper_the_working_tree",
        1,
        Fixture,
        "a file planted in a scratch fixture's corpus",
    ),
    entry(
        DORMANT,
        "tests::the_frozen_surface_hashes_every_file_and_reads_only_its_paths",
        2,
        Fixture,
        "edits to a scratch fixture's corpus",
    ),
    entry(
        DORMANT,
        "tests::the_held_out_check_still_reads_head",
        2,
        Fixture,
        "a symlink into, then the removal of, a scratch mirror's placeholder",
    ),
    entry(
        DORMANT,
        "tests::the_pruning_drops_one_corpora_tree_and_refuses_any_other_locked_name",
        2,
        Fixture,
        "a stray heldout path in a scratch fixture, and its refusal",
    ),
    entry(
        ASSURANCE_TESTS,
        "cargo_doc_never_lists_the_locked_corpus",
        2,
        Fixture,
        "B3: a sealed directory and a placeholder in a scratch repository",
    ),
    entry(
        ASSURANCE_TESTS,
        "cargo_doc_walk_fixture",
        1,
        Fixture,
        "B3: the scratch repository's placeholder",
    ),
    entry(
        ASSURANCE_TESTS,
        "the_trace_archive_guard_reads_index_blobs_and_refuses_archive_symlinks",
        2,
        Fixture,
        "B20 second follow-up: a staged archive's bytes and a symbolic link's target, both \
         in a scratch repository's index",
    ),
    entry(
        ASSURANCE_TESTS,
        "the_trace_archive_scan_counts_every_mention_of_the_locked_corpus",
        1,
        Fixture,
        "B20: the bytes of a scratch archive",
    ),
    entry(
        ASSURANCE_TESTS,
        "the_trace_archive_scan_finds_the_token_across_read_boundaries",
        1,
        Fixture,
        "B20 follow-up: the bytes of a scratch archive, read a few bytes at a time",
    ),
    entry(
        ASSURANCE_TESTS,
        "tracked_size_guard_skips_only_the_locked_corpus",
        3,
        Fixture,
        "B1: a placeholder and its siblings in a scratch repository",
    ),
];

/// Every literal or line in scope whose path ends at the corpora tree, the
/// locked directory's parent: a walk of it reaches the locked directory
/// without naming it.
const PARENT_LISTED: &[Entry] = &[
    // ── Readers: ADR-0028 C4 callers, C5 and C6 ──────────────────────────
    entry(
        HAQ,
        "add_sparse_worktree",
        3,
        Reader(5),
        "C5: the sparse root that leaves conformance/corpora out of the worktree, the check \
         that it was not materialized, and that check's message",
    ),
    entry(
        HAQ,
        "corpus_identity_touched",
        1,
        Reader(4),
        "C4 caller: the corpora tree handed to locked_corpus_identities, whose inodes a fuzz \
         part's paths are judged against; dormant HAQP write check; on the pass-entry list for \
         review at Q",
    ),
    entry(
        HAQ,
        "locked_corpus_write",
        4,
        Reader(4),
        "C4 caller: the corpora tree handed to locked_corpus_identities, and three lexical \
         refusals of a write that names it; dormant HAQP write check; on the pass-entry list \
         for review at Q",
    ),
    entry(
        FUZZ_CAMPAIGN,
        r#"git -C "$BUILD_ROOT" sparse-checkout set --no-cone '/*' '!/conformance/corpora/'"#,
        1,
        Reader(6),
        "C6: the sparse build root leaves conformance/corpora out",
    ),
    entry(
        FUZZ_CAMPAIGN,
        r#"if [ -e "$BUILD_ROOT/conformance/corpora" ]; then"#,
        1,
        Reader(6),
        "C6: the check that the sparse build root did not materialize it",
    ),
    // ── Exclusions ───────────────────────────────────────────────────────
    entry(
        HAQ,
        "FORBIDDEN_TRACE_FRAGMENTS",
        1,
        Exclusion,
        "HAQP trace filter: a scope trace or traced path naming the corpora tree is refused",
    ),
    entry(
        HAQ,
        "is_locked_acceptance_path",
        1,
        Exclusion,
        "refuses review targets, coordinates and evidence paths whose components hold \
         conformance/corpora",
    ),
    entry(
        HAQ,
        "verify_corpus_audit_campaign_binding",
        2,
        Exclusion,
        "HAQP trace filter: an access manifest or raw trace naming the corpora tree is refused",
    ),
    entry(
        HAQ,
        "verify_requirement_sources",
        1,
        Exclusion,
        "refuses a requirement source in the corpora tree before stat'ing it",
    ),
    entry(
        DORMANT,
        "DORMANT_EXCLUDED",
        1,
        Exclusion,
        "the subtree the dormant baseline copy never holds and the materializer never opens",
    ),
    entry(
        DORMANT,
        "dormant_pruned_tree",
        1,
        Exclusion,
        "drops the corpora entry from the pinned conformance tree by name; its id is seen and \
         never opened",
    ),
    entry(
        DORMANT,
        "tests::dormant_tracked_stats",
        1,
        Exclusion,
        "the stat census of the checkout's tracked files excludes the corpora tree by pathspec",
    ),
    entry(
        DORMANT,
        "tests::dormant_tracked_status",
        1,
        Exclusion,
        "the status of the checkout's tracked files excludes the corpora tree by pathspec",
    ),
    entry(
        DORMANT,
        "tests::the_held_out_check_still_reads_head",
        1,
        Exclusion,
        "the real baseline copy's index must hold no path under the corpora tree",
    ),
    entry(
        FUZZ_CAMPAIGN,
        "*heldout*|*conformance/corpora*) return 1 ;;",
        1,
        Exclusion,
        "HAQP trace filter: resolve_corpus_paths refuses a traced fuzz input in the corpora \
         tree",
    ),
    // ── Text: nothing on any file system derives from it ─────────────────
    entry(
        "conformance/src/pipeline.rs",
        "tests::a_trace_is_locked_by_its_corpus_or_its_own_directory",
        4,
        Text,
        "C1 follow-up: a corpora root handed to trace_lock as input, read from memory",
    ),
    entry(
        DORMANT,
        "tests::dormant_expected_materialized_commit",
        1,
        Text,
        "the commit text a pin record promises, hashed in memory",
    ),
    entry(
        DORMANT,
        "tests::dormant_tamper_the_working_tree",
        2,
        Text,
        "a tamper case's label and the refusal text expected for it",
    ),
    entry(
        "scripts/haqp_flip_packet.py",
        r#"text = field_row(text, "locked acceptance corpora touched", "NO" if not touched else "YES")"#,
        1,
        Text,
        "a packet field's label",
    ),
    entry(
        FUZZ_CAMPAIGN,
        r#"echo "ERROR: sparse worktree still materialized conformance/corpora" >&2"#,
        1,
        Text,
        "C6's failure message",
    ),
    // ── Fixtures: a path inside a scratch tree ───────────────────────────
    entry(
        HAQ,
        "tests::a_stage_may_read_the_locked_corpus_but_never_write_it",
        1,
        Fixture,
        "a symlink to a scratch scope fixture's corpora tree",
    ),
    entry(
        DORMANT,
        "tests::dormant_fixture_pin",
        2,
        Fixture,
        "a scratch fixture's pin: the commit text it promises and its excluded field",
    ),
    entry(
        DORMANT,
        "tests::dormant_fixture_pruned_tree",
        1,
        Fixture,
        "drops the corpora tree from a scratch index of the scratch fixture",
    ),
    entry(
        DORMANT,
        "tests::dormant_fixture_repo",
        2,
        Fixture,
        "leaves the corpora tree out of the scratch fixture's expected file list",
    ),
    entry(
        DORMANT,
        "tests::the_materializer_never_opens_the_locked_subtree",
        2,
        Fixture,
        "the scratch fixture's corpora tree, whose objects the trap deletes, and its absence \
         from the fixture's copy",
    ),
    entry(
        DORMANT,
        "tests::the_pruning_drops_one_corpora_tree_and_refuses_any_other_locked_name",
        3,
        Fixture,
        "a scratch fixture's corpora tree replaced by a file, or removed",
    ),
];

/// One listed key of uses: a pinned name used in an item of a file.
#[derive(Debug)]
struct Reference {
    file: &'static str,
    at: &'static str,
    name: &'static str,
    count: usize,
    class: Class,
    why: &'static str,
}

const fn uses(
    file: &'static str,
    at: &'static str,
    name: &'static str,
    count: usize,
    class: Class,
    why: &'static str,
) -> Reference {
    Reference {
        file,
        at,
        name,
        count,
        class,
        why,
    }
}

/// Every use, in scope, of a const or static that holds a locked path and of
/// a sanctioned reader's function.
const REFERENCED: &[Reference] = &[
    // ── Readers: ADR-0028 C1–C8, and every caller of a reader's function ─
    uses(
        SLO_TESTS,
        "external_file_profile_graduates_on_heldout_corpus",
        "heldout_run",
        1,
        Reader(1),
        "C1: one of the three M11 graduation tests",
    ),
    uses(
        SLO_TESTS,
        "graph_native_profile_graduates_on_heldout_corpus",
        "heldout_run",
        1,
        Reader(1),
        "C1: one of the three M11 graduation tests",
    ),
    uses(
        SLO_TESTS,
        "transient_drafts_are_reported_separately_and_age_into_debt",
        "heldout_run",
        1,
        Reader(1),
        "C1: one of the three M11 graduation tests",
    ),
    uses(
        TRACE_REPLAY,
        "heldout_manifest_locked",
        "heldout_root",
        1,
        Reader(2),
        "C2: the held-out root whose version directories it lists",
    ),
    uses(
        TRACE_REPLAY,
        "heldout_manifest_locked",
        "verify_heldout_manifest",
        1,
        Reader(2),
        "C2: checks each version directory against its manifest",
    ),
    uses(
        HARNESS,
        "verify_heldout_manifest",
        "collect_hashes",
        1,
        Reader(2),
        "C2: hashes the version directory to compare it with its manifest",
    ),
    uses(
        HARNESS,
        "collect_hashes",
        "collect_hashes",
        1,
        Reader(2),
        "C2: its walk descends into each subdirectory",
    ),
    uses(
        HARNESS,
        "tests::a_bad_manifest_line_is_reported_by_number_not_content",
        "verify_heldout_manifest",
        1,
        Reader(2),
        "C2 caller: the C2 fix's test runs it on a scratch version directory",
    ),
    uses(
        M11,
        "gen_manifest_output_passes_verifier",
        "verify_heldout_manifest",
        1,
        Reader(2),
        "C2 caller: M11.6's round trip checks a scratch version directory",
    ),
    uses(
        GATE_FINAL,
        "denominators_frozen_and_split_locked",
        "verify_heldout_manifest",
        2,
        Reader(3),
        "C3: gate 9's split check, on an empty scratch probe and on corpora/heldout/v1",
    ),
    uses(
        HAQ,
        "verify_locked_corpus_has_no_aliases",
        "locked_corpus_identities",
        1,
        Reader(4),
        "C4: the held-out corpus's inodes",
    ),
    uses(
        HAQ,
        "verify_inventory_repo",
        "verify_locked_corpus_has_no_aliases",
        1,
        Reader(4),
        "C4 caller: the inventory gate runs the alias scan on the head tree",
    ),
    uses(
        HAQ,
        "verify_qualified_repo",
        "verify_locked_corpus_has_no_aliases",
        1,
        Reader(4),
        "C4 caller: the qualification gate runs the alias scan on the repository",
    ),
    uses(
        HAQ,
        "locked_corpus_write",
        "locked_corpus_identities",
        1,
        Reader(4),
        "C4 caller: the inodes of the whole corpora tree, against which a stage's writes are \
         judged; dormant HAQP write check; on the pass-entry list for review at Q",
    ),
    uses(
        HAQ,
        "corpus_identity_touched",
        "locked_corpus_identities",
        1,
        Reader(4),
        "C4 caller: the inodes of the whole corpora tree, against which a fuzz part's paths are \
         judged; dormant HAQP write check; on the pass-entry list for review at Q",
    ),
    uses(
        HAQ,
        "tests::the_locked_corpus_has_no_second_name",
        "verify_locked_corpus_has_no_aliases",
        1,
        Reader(4),
        "C4 caller: runs the alias scan on the checkout (head_root)",
    ),
    uses(
        HAQ,
        "tests::the_locked_corpus_must_exist_to_be_shown_untouched",
        "verify_locked_corpus_has_no_aliases",
        4,
        Reader(4),
        "C4 caller: runs the alias scan on the checkout (head_root), then on scratch trees",
    ),
    uses(
        HAQ,
        "tests::a_misplaced_held_out_refusal_is_repository_relative_and_joins_with_aliases",
        "verify_locked_corpus_has_no_aliases",
        2,
        Reader(4),
        "C4 caller: runs the alias scan on scratch trees",
    ),
    uses(
        HAQ,
        "tests::a_second_name_for_the_locked_corpus_is_refused",
        "verify_locked_corpus_has_no_aliases",
        5,
        Reader(4),
        "C4 caller: runs the alias scan on scratch trees",
    ),
    uses(
        HAQ,
        "tests::the_alias_refusal_names_no_alias_below_its_directory",
        "verify_locked_corpus_has_no_aliases",
        1,
        Reader(4),
        "C4 caller: runs the alias scan on a scratch tree",
    ),
    uses(
        HAQ,
        "tests::the_alias_scan_refuses_a_held_out_directory_outside_the_canonical_place",
        "verify_locked_corpus_has_no_aliases",
        3,
        Reader(4),
        "C4 caller: runs the alias scan on scratch trees",
    ),
    uses(
        HAQ,
        "verify_sanitizer_build_replay",
        "add_sparse_worktree",
        1,
        Reader(5),
        "C5 caller: the sanitizer replay's build worktree",
    ),
    uses(
        GEN_MANIFEST,
        "main",
        "generate_heldout_manifest",
        1,
        Reader(7),
        "C7: generates the manifest of the version directory it is handed",
    ),
    uses(
        GEN_MANIFEST,
        "main",
        "verify_heldout_manifest",
        1,
        Reader(7),
        "C7: round-trips the manifest it has just generated",
    ),
    uses(
        HARNESS,
        "generate_heldout_manifest",
        "collect_hashes",
        1,
        Reader(7),
        "C7: hashes the version directory through C2's walk",
    ),
    uses(
        M11,
        "gen_manifest_output_passes_verifier",
        "generate_heldout_manifest",
        2,
        Reader(7),
        "C7 caller: M11.6's round trip generates, then regenerates, a scratch version \
         directory's manifest",
    ),
    // ── Exclusions ───────────────────────────────────────────────────────
    uses(
        M05,
        "scan_for_needle",
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "AM-S0.1 (A1): the M05 token sweep skips this exact path",
    ),
    uses(
        GATE_FINAL,
        "scan_token_hits",
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "AM-S0.2 (A2): the final gate's token sweep skips this exact path",
    ),
    uses(
        DEBT,
        "scan_tracked_workspace_debt",
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "A4: the debt meter's listing excludes it by pathspec",
    ),
    uses(
        DEBT,
        "scan_filesystem_debt",
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "A4: the debt meter's walk skips this exact path",
    ),
    uses(
        RUNNER,
        "source_status",
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "B2: the dirty probe's tracked status excludes it by pathspec",
    ),
    uses(
        RUNNER,
        "beside_locked_corpus",
        "LOCKED_CORPUS",
        2,
        Exclusion,
        "B2: the untracked probe lists only the repository root, conformance and the corpora \
         tree on the way to the corpus, and skips the corpus by name before any stat",
    ),
    uses(
        RUNNER,
        "changed_paths",
        "LOCKED_CORPUS",
        1,
        Exclusion,
        "B2: the impact probe's diff excludes it by pathspec",
    ),
    uses(
        HAQ,
        "visit_test_tree_sources",
        "TEST_TREE_LOCKED_CORPUS",
        1,
        Exclusion,
        "D3: the test-tree walks skip this exact path",
    ),
    uses(
        HAQ,
        "scan_scope_trace",
        "FORBIDDEN_TRACE_FRAGMENTS",
        1,
        Exclusion,
        "HAQP trace filter: a scope trace line naming the corpus marks the trace forbidden",
    ),
    uses(
        HAQ,
        "resolved_corpus_paths_digest_from",
        "FORBIDDEN_TRACE_FRAGMENTS",
        1,
        Exclusion,
        "HAQP trace filter: a traced fuzz input resolving into the corpus is refused",
    ),
    uses(
        DORMANT,
        "DormantPin::dormant_check_shape",
        "DORMANT_EXCLUDED",
        1,
        Exclusion,
        "refuses a pin whose excluded subtree is not the corpora tree",
    ),
    uses(
        DORMANT,
        "dormant_pruned_tree",
        "DORMANT_EXCLUDED",
        1,
        Exclusion,
        "the message of the refusal that requires exactly one corpora tree to drop",
    ),
    uses(
        DORMANT,
        "dormant_verify_copy",
        "DORMANT_EXCLUDED",
        2,
        Exclusion,
        "refuses a baseline copy that holds the corpora tree, and that refusal's message",
    ),
    uses(
        DORMANT,
        "tests::the_held_out_check_still_reads_head",
        "DORMANT_EXCLUDED",
        1,
        Exclusion,
        "the real baseline copy must not hold the corpora tree",
    ),
    uses(
        DORMANT,
        "tests::the_materialized_baseline_matches_its_manifest",
        "DORMANT_EXCLUDED",
        1,
        Exclusion,
        "the materialized baseline copy must not hold the corpora tree",
    ),
    uses(
        ASSURANCE_TESTS,
        "locked_corpus_tokens",
        "TOKEN",
        3,
        Exclusion,
        "B20: the token the archive scan counts, by which a tracked trace archive naming the \
         corpus is refused",
    ),
    // ── Text: nothing on any file system derives from it ─────────────────
    uses(
        DORMANT,
        "dormant_build_copy",
        "DORMANT_EXCLUDED",
        1,
        Text,
        "a refusal message naming the pruned subtree",
    ),
    uses(
        DORMANT,
        "dormant_construct",
        "DORMANT_EXCLUDED",
        1,
        Text,
        "the baseline commit's message",
    ),
    uses(
        DORMANT,
        "dormant_derive_pin",
        "DORMANT_EXCLUDED",
        1,
        Text,
        "the pin record's excluded field, which dormant_check_shape requires to be this path",
    ),
    // ── Fixtures: a path inside a scratch tree ───────────────────────────
    uses(
        DORMANT,
        "tests::dormant_fixture_repo",
        "DORMANT_FIXTURE_FILES",
        1,
        Fixture,
        "writes the fabricated files, the corpus's among them, into the scratch fixture",
    ),
    uses(
        DORMANT,
        "tests::dormant_mirror_checkout_child",
        "DORMANT_PLACEHOLDER_PATH",
        1,
        Fixture,
        "the placeholder committed in a scratch mirror's child",
    ),
];

/// The sanctioned readers' functions whose every use is pinned: C1's and
/// C2's roots, C2's manifest check and its walk, C7's generator, C4's alias
/// scan and its identity walk, and C5's sparse worktree. C3 has no helper of
/// its own: it calls C2's `verify_heldout_manifest`.
const READER_FUNCTIONS: [&str; 8] = [
    "heldout_run",
    "heldout_root",
    "verify_heldout_manifest",
    "collect_hashes",
    "generate_heldout_manifest",
    "verify_locked_corpus_has_no_aliases",
    "locked_corpus_identities",
    "add_sparse_worktree",
];

/// How a reader is found where ADR-0028 names it.
#[derive(Clone, Copy, Debug)]
enum Defined {
    /// A fn at this item path of a Rust file.
    Item,
    /// A script line, trimmed.
    Line,
}

/// One place a sanctioned reader must be.
#[derive(Debug)]
struct Definition {
    reader: u8,
    file: &'static str,
    at: &'static str,
    kind: Defined,
}

const fn defined(reader: u8, file: &'static str, at: &'static str) -> Definition {
    Definition {
        reader,
        file,
        at,
        kind: Defined::Item,
    }
}

const fn line(reader: u8, file: &'static str, at: &'static str) -> Definition {
    Definition {
        reader,
        file,
        at,
        kind: Defined::Line,
    }
}

/// ADR-0028's readers C1–C8, each where the ADR names it.
const DEFINED: &[Definition] = &[
    defined(1, SLO_TESTS, "heldout_run"),
    defined(2, TRACE_REPLAY, "heldout_manifest_locked"),
    defined(2, TRACE_REPLAY, "heldout_root"),
    defined(2, HARNESS, "verify_heldout_manifest"),
    defined(2, HARNESS, "collect_hashes"),
    defined(3, GATE_FINAL, "denominators_frozen_and_split_locked"),
    defined(4, HAQ, "verify_locked_corpus_has_no_aliases"),
    defined(4, HAQ, "locked_corpus_identities"),
    defined(5, HAQ, "add_sparse_worktree"),
    line(
        6,
        FUZZ_CAMPAIGN,
        "git worktree add --quiet --detach --no-checkout \"$BUILD_ROOT\" \"$source_commit\"",
    ),
    line(
        6,
        FUZZ_CAMPAIGN,
        "git -C \"$BUILD_ROOT\" sparse-checkout set --no-cone '/*' '!/conformance/corpora/'",
    ),
    line(
        6,
        FUZZ_CAMPAIGN,
        "if [ -e \"$BUILD_ROOT/conformance/corpora\" ]; then",
    ),
    defined(7, GEN_MANIFEST, "main"),
    defined(7, HARNESS, "generate_heldout_manifest"),
    defined(8, SCORECARD, "main"),
];

/// Whether a string literal's value names the locked directory: a path
/// component, split on `/` and `\`, equal to `heldout` in any ASCII case, or
/// the text `corpora/heldout`. Message text such as "heldout replay must
/// succeed" has no such component and does not match: it is a message, not a
/// path.
fn literal_names_the_locked_corpus(value: &str) -> bool {
    value.contains("corpora/heldout")
        || value
            .split(['/', '\\'])
            .any(|component| component.eq_ignore_ascii_case("heldout"))
}

/// Whether a line of a script or other non-Rust file names the locked
/// directory: `heldout`, in any ASCII case, with no `[A-Za-z0-9_-]` on either
/// side.
fn line_names_the_locked_corpus(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    lower.match_indices("heldout").any(|(at, needle)| {
        let before = at.checked_sub(1).map(|index| bytes[index]);
        let after = bytes.get(at + needle.len()).copied();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// Whether a string literal's path ends at the corpora tree, the locked
/// directory's parent: once any trailing `/`, `\`, `*` and white space are
/// dropped, its last component, split on `/` and `\`, is `corpora` in any
/// ASCII case. Message text such as "the copy must hold no corpora" has no
/// such component.
fn literal_ends_at_the_corpora(value: &str) -> bool {
    value
        .trim_end_matches(|c: char| c == '/' || c == '\\' || c == '*' || c.is_whitespace())
        .rsplit(['/', '\\'])
        .next()
        .is_some_and(|last| last.eq_ignore_ascii_case("corpora"))
}

/// Whether a line of a script or other non-Rust file holds a path that ends
/// at the corpora tree: `corpora`, in any ASCII case, with no
/// `[A-Za-z0-9_.-]` before it and none after it once any `/` that follows is
/// skipped.
fn line_ends_at_the_corpora(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let name = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.');
    lower.match_indices("corpora").any(|(at, needle)| {
        let before = at.checked_sub(1).map(|index| bytes[index]);
        let mut after = at + needle.len();
        while bytes.get(after) == Some(&b'/') {
            after += 1;
        }
        !before.is_some_and(name) && !bytes.get(after).copied().is_some_and(name)
    })
}

/// Whether a path component holds a glob metacharacter (`*`, `?`, `[`) or a
/// format placeholder (`{`), so that it may stand for any name, the locked
/// directory's among them.
fn wildcard_component(component: &str) -> bool {
    component.contains(['*', '?', '[', '{'])
}

/// Whether a path component leaves open where the path goes: it is empty, `.`
/// or `..`, or a wildcard.
fn open_component(component: &str) -> bool {
    component.is_empty() || component == "." || component == ".." || wildcard_component(component)
}

/// Whether a string literal's path goes below the corpora tree through a
/// component that could be the locked directory. Each run of the literal's
/// non-white-space characters is read as a path, without the quotes,
/// parentheses, commas and semicolons around it, since a path in a message or
/// in trace text ends at white space. A path matches when a `corpora`
/// component, in any ASCII case, is followed by a component that is not empty,
/// and the open components after `corpora` run to the end of the path or one
/// of them is a wildcard. `conformance/corpora/*/x`,
/// `conformance/corpora/{v}/x` and `conformance/corpora/..` match;
/// `conformance/corpora/dev/*`, `conformance/corpora/../x` and the message
/// "outside conformance/corpora/heldout: [...]" do not.
fn literal_walks_below_the_corpora(value: &str) -> bool {
    value.split_whitespace().any(|word| {
        let path =
            word.trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '(' | ')' | ',' | ';'));
        let components: Vec<&str> = path.split(['/', '\\']).collect();
        components.iter().enumerate().any(|(index, component)| {
            if !component.eq_ignore_ascii_case("corpora") {
                return false;
            }
            let rest = &components[index + 1..];
            let open = rest.iter().take_while(|next| open_component(next)).count();
            rest[..open].iter().any(|next| wildcard_component(next))
                || (open == rest.len() && rest.iter().any(|next| !next.is_empty()))
        })
    })
}

/// Whether a string literal reaches the locked directory through the corpora
/// tree: its path ends there or goes below it through a wildcard.
fn literal_reaches_the_corpora(value: &str) -> bool {
    literal_ends_at_the_corpora(value) || literal_walks_below_the_corpora(value)
}

/// Whether a line of a script or other non-Rust file goes below the corpora
/// tree through `.` or `..`: `corpora`, in any ASCII case, with no
/// `[A-Za-z0-9_.-]` before it, then one or more `.` or `..` components, each
/// after a `/`, and no `[A-Za-z0-9_.-]` after them once any `/` that follows
/// is skipped. A glob or a placeholder after `corpora/` already ends the name
/// for `line_ends_at_the_corpora`.
fn line_walks_below_the_corpora(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let name = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.');
    lower.match_indices("corpora").any(|(at, needle)| {
        if at.checked_sub(1).is_some_and(|index| name(bytes[index])) {
            return false;
        }
        let mut after = at + needle.len();
        let mut dotted = false;
        loop {
            let slash = after;
            while bytes.get(after) == Some(&b'/') {
                after += 1;
            }
            let dots = bytes[after..]
                .iter()
                .take_while(|&&byte| byte == b'.')
                .count();
            if after == slash
                || !(1..=2).contains(&dots)
                || bytes.get(after + dots).copied().is_some_and(name)
            {
                break;
            }
            after += dots;
            dotted = true;
        }
        dotted && !bytes.get(after).copied().is_some_and(name)
    })
}

/// Whether a line of a script or other non-Rust file reaches the locked
/// directory through the corpora tree: its path ends there or goes below it
/// through `.` or `..`.
fn line_reaches_the_corpora(line: &str) -> bool {
    line_ends_at_the_corpora(line) || line_walks_below_the_corpora(line)
}

/// The names a format string captures inline, as in `"{LOCKED_CORPUS}"` or
/// `"{name:?}"`. An escaped `{{` captures nothing.
fn format_captures(text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        if let Some(escaped) = after.strip_prefix('{') {
            rest = escaped;
            continue;
        }
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        let name = &after[..end];
        if !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && after[end..].starts_with(['}', ':'])
        {
            names.push(name);
        }
        rest = &after[end..];
    }
    names
}

/// One literal or line that names the locked directory.
#[derive(Debug)]
struct Mention {
    line: usize,
    text: String,
}

/// Mentions keyed by (file, item path) for Rust and (file, trimmed line) for
/// every other file.
type Found = BTreeMap<(String, String), Vec<Mention>>;

/// Uses of a pinned name keyed by (file, item path, name), each by its line.
type Referenced = BTreeMap<(String, String, String), Vec<usize>>;

/// What a walk of the scope collects.
#[derive(Debug, Default)]
struct Survey {
    /// Literals and lines that name the locked directory.
    named: Found,
    /// Literals and lines whose path ends at the corpora tree.
    parents: Found,
    /// The consts and statics whose value holds a literal of either kind, by
    /// name.
    holders: BTreeSet<String>,
    /// Uses of a pinned name.
    references: Referenced,
    /// The aliases that `use ... as` gives a pinned name, by file.
    aliases: BTreeMap<String, BTreeSet<String>>,
    /// The aliases that a re-export (`pub use ... as`) gives a pinned name,
    /// pinned in every file.
    exported: BTreeSet<String>,
    /// Every fn's item path, by file.
    defined: BTreeSet<(String, String)>,
}

/// Walks a parsed Rust file: every string literal that names the locked
/// directory or ends at the corpora tree, every fn defined, and every use of
/// a pinned name, keyed by the path of the item that encloses it.
struct Walk<'a> {
    file: &'a str,
    /// The enclosing items, innermost last, each marked when it is a const or
    /// static.
    item: Vec<(String, bool)>,
    /// The consts and statics that a macro's tokens declare, innermost last,
    /// each while the tokens up to its `;` are walked.
    declared: Vec<String>,
    /// Whether the `use` being walked re-exports its names: it has a
    /// visibility written.
    exported: bool,
    /// The names whose uses are pinned.
    pinned: &'a BTreeSet<String>,
    survey: &'a mut Survey,
}

impl Walk<'_> {
    fn within(&mut self, name: String, holder: bool, walk: impl FnOnce(&mut Self)) {
        self.item.push((name, holder));
        walk(self);
        self.item.pop();
    }

    fn at(&self) -> String {
        if self.item.is_empty() {
            "<file>".to_owned()
        } else {
            self.item
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join("::")
        }
    }

    fn define(&mut self) {
        let at = self.at();
        self.survey.defined.insert((self.file.to_owned(), at));
    }

    fn record(&mut self, line: usize, value: String) {
        let named = literal_names_the_locked_corpus(&value);
        let parent = literal_reaches_the_corpora(&value);
        if !named && !parent {
            return;
        }
        if let Some(name) = self.declared.last() {
            self.survey.holders.insert(name.clone());
        } else if let Some((name, true)) = self.item.last() {
            self.survey.holders.insert(name.clone());
        }
        let key = (self.file.to_owned(), self.at());
        if parent {
            self.survey
                .parents
                .entry(key.clone())
                .or_default()
                .push(Mention {
                    line,
                    text: value.clone(),
                });
        }
        if named {
            self.survey
                .named
                .entry(key)
                .or_default()
                .push(Mention { line, text: value });
        }
    }

    fn refer(&mut self, name: &str, line: usize) {
        if !self.pinned.contains(name) {
            return;
        }
        let key = (self.file.to_owned(), self.at(), name.to_owned());
        self.survey.references.entry(key).or_default().push(line);
    }

    /// Pins the alias that `use name as alias` gives a pinned name: in this
    /// file, or in every file when the `use` re-exports it.
    fn rename(&mut self, name: &str, alias: &str) {
        if !self.pinned.contains(name) || alias == "_" {
            return;
        }
        if self.exported {
            self.survey.exported.insert(alias.to_owned());
        } else {
            self.survey
                .aliases
                .entry(self.file.to_owned())
                .or_default()
                .insert(alias.to_owned());
        }
    }

    fn record_token(&mut self, literal: &Literal) {
        let line = literal.span().start().line;
        match syn::Lit::new(literal.clone()) {
            syn::Lit::Str(text) => {
                let value = text.value();
                for name in format_captures(&value) {
                    self.refer(name, line);
                }
                self.record(line, value);
            }
            syn::Lit::ByteStr(bytes) => {
                self.record(line, String::from_utf8_lossy(&bytes.value()).into_owned());
            }
            syn::Lit::CStr(text) => {
                self.record(line, text.value().to_string_lossy().into_owned());
            }
            _ => {}
        }
    }

    /// Walks a token stream syn leaves unparsed (a macro's body, an
    /// attribute's arguments), skipping doc comments, which reach a token
    /// stream as `#[doc = "..."]` or `#![doc = "..."]`. A `#[doc]` with any
    /// other value is walked like the rest. A const or static declared in the
    /// tokens holds the literals up to its `;` (see `declaration`).
    fn scan_tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let depth = self.declared.len();
        let mut index = 0;
        while index < tokens.len() {
            match &tokens[index] {
                TokenTree::Punct(hash) if hash.as_char() == '#' => {
                    let mut next = index + 1;
                    if matches!(tokens.get(next), Some(TokenTree::Punct(bang)) if bang.as_char() == '!')
                    {
                        next += 1;
                    }
                    if let Some(TokenTree::Group(group)) = tokens.get(next)
                        && group.delimiter() == Delimiter::Bracket
                        && is_plain_doc(&group.stream())
                    {
                        index = next + 1;
                        continue;
                    }
                }
                TokenTree::Punct(semicolon) if semicolon.as_char() == ';' => {
                    self.declared.truncate(depth);
                }
                TokenTree::Group(group) => self.scan_tokens(group.stream()),
                TokenTree::Literal(literal) => self.record_token(literal),
                TokenTree::Ident(ident) => {
                    if let Some((name, at)) = declaration(&tokens, index) {
                        // The name is declared here, not used.
                        self.declared.truncate(depth);
                        self.declared.push(name);
                        index = at + 1;
                        continue;
                    }
                    self.refer(&ident.to_string(), ident.span().start().line);
                }
                TokenTree::Punct(_) => {}
            }
            index += 1;
        }
        self.declared.truncate(depth);
    }
}

/// The const or static that a macro's tokens declare at `index`, with the
/// index of its name: `const NAME`, `static NAME`, `static ref NAME` or
/// `static mut NAME` at the start of an item, that is after nothing, a `;`, a
/// group (an attribute, `pub(crate)` or the item before) or `pub`. A const fn,
/// a `*const` type, a `'static` lifetime and a const generic declare nothing.
fn declaration(tokens: &[TokenTree], index: usize) -> Option<(String, usize)> {
    let TokenTree::Ident(keyword) = &tokens[index] else {
        return None;
    };
    if keyword != "const" && keyword != "static" {
        return None;
    }
    let starts_an_item = match index.checked_sub(1).map(|before| &tokens[before]) {
        None | Some(TokenTree::Group(_)) => true,
        Some(TokenTree::Punct(punct)) => punct.as_char() == ';',
        Some(TokenTree::Ident(ident)) => ident == "pub",
        Some(TokenTree::Literal(_)) => false,
    };
    if !starts_an_item {
        return None;
    }
    let mut at = index + 1;
    if keyword == "static"
        && matches!(tokens.get(at), Some(TokenTree::Ident(word)) if word == "ref" || word == "mut")
    {
        at += 1;
    }
    let Some(TokenTree::Ident(name)) = tokens.get(at) else {
        return None;
    };
    let name = name.to_string();
    if matches!(name.as_str(), "fn" | "unsafe" | "async" | "extern" | "_") {
        return None;
    }
    Some((name, at))
}

/// Whether an attribute's tokens are `doc = "..."`, a doc comment's form.
fn is_plain_doc(attribute: &TokenStream) -> bool {
    let tokens: Vec<TokenTree> = attribute.clone().into_iter().collect();
    matches!(
        tokens.as_slice(),
        [TokenTree::Ident(ident), TokenTree::Punct(equals), TokenTree::Literal(value)]
            if ident == "doc"
                && equals.as_char() == '='
                && matches!(syn::Lit::new(value.clone()), syn::Lit::Str(_))
    )
}

fn type_name(ty: &syn::Type) -> String {
    match ty {
        syn::Type::Path(path) => path
            .path
            .segments
            .last()
            .map_or_else(|| "_".to_owned(), |segment| segment.ident.to_string()),
        syn::Type::Reference(reference) => type_name(&reference.elem),
        _ => "_".to_owned(),
    }
}

impl<'ast> Visit<'ast> for Walk<'_> {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.within(node.ident.to_string(), false, |walk| {
            visit::visit_item_mod(walk, node);
        });
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.within(node.sig.ident.to_string(), false, |walk| {
            walk.define();
            visit::visit_item_fn(walk, node);
        });
    }

    fn visit_item_const(&mut self, node: &'ast syn::ItemConst) {
        self.within(node.ident.to_string(), true, |walk| {
            visit::visit_item_const(walk, node);
        });
    }

    fn visit_item_static(&mut self, node: &'ast syn::ItemStatic) {
        self.within(node.ident.to_string(), true, |walk| {
            visit::visit_item_static(walk, node);
        });
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.within(node.ident.to_string(), false, |walk| {
            visit::visit_item_struct(walk, node);
        });
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.within(node.ident.to_string(), false, |walk| {
            visit::visit_item_enum(walk, node);
        });
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.within(node.ident.to_string(), false, |walk| {
            visit::visit_item_trait(walk, node);
        });
    }

    fn visit_item_macro(&mut self, node: &'ast syn::ItemMacro) {
        let name = node.ident.as_ref().map_or_else(
            || {
                node.mac
                    .path
                    .segments
                    .last()
                    .map_or_else(|| "_!".to_owned(), |segment| format!("{}!", segment.ident))
            },
            ToString::to_string,
        );
        self.within(name, false, |walk| visit::visit_item_macro(walk, node));
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        self.within(type_name(&node.self_ty), false, |walk| {
            visit::visit_item_impl(walk, node);
        });
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.within(node.sig.ident.to_string(), false, |walk| {
            walk.define();
            visit::visit_impl_item_fn(walk, node);
        });
    }

    fn visit_impl_item_const(&mut self, node: &'ast syn::ImplItemConst) {
        self.within(node.ident.to_string(), true, |walk| {
            visit::visit_impl_item_const(walk, node);
        });
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.within(node.sig.ident.to_string(), false, |walk| {
            walk.define();
            visit::visit_trait_item_fn(walk, node);
        });
    }

    fn visit_trait_item_const(&mut self, node: &'ast syn::TraitItemConst) {
        self.within(node.ident.to_string(), true, |walk| {
            visit::visit_trait_item_const(walk, node);
        });
    }

    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        // A doc comment, or `#[doc = "..."]`, is prose. Any other doc value,
        // such as `include_str!(...)`, is walked like code.
        if let syn::Meta::NameValue(pair) = &node.meta
            && pair.path.is_ident("doc")
            && matches!(
                &pair.value,
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(_),
                    ..
                })
            )
        {
            return;
        }
        visit::visit_attribute(self, node);
        if let syn::Meta::List(list) = &node.meta {
            self.scan_tokens(list.tokens.clone());
        }
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        visit::visit_macro(self, node);
        self.scan_tokens(node.tokens.clone());
    }

    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        let exported = !matches!(node.vis, syn::Visibility::Inherited);
        let outer = std::mem::replace(&mut self.exported, exported);
        visit::visit_item_use(self, node);
        self.exported = outer;
    }

    fn visit_use_name(&mut self, node: &'ast syn::UseName) {
        self.refer(&node.ident.to_string(), node.ident.span().start().line);
        visit::visit_use_name(self, node);
    }

    fn visit_use_rename(&mut self, node: &'ast syn::UseRename) {
        let name = node.ident.to_string();
        self.refer(&name, node.ident.span().start().line);
        self.rename(&name, &node.rename.to_string());
        visit::visit_use_rename(self, node);
    }

    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        if let Some(last) = node.path.segments.last() {
            self.refer(&last.ident.to_string(), last.ident.span().start().line);
        }
        visit::visit_expr_path(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.refer(&node.method.to_string(), node.method.span().start().line);
        visit::visit_expr_method_call(self, node);
    }

    fn visit_lit_str(&mut self, node: &'ast syn::LitStr) {
        self.record(node.span().start().line, node.value());
    }

    fn visit_lit_byte_str(&mut self, node: &'ast syn::LitByteStr) {
        self.record(
            node.span().start().line,
            String::from_utf8_lossy(&node.value()).into_owned(),
        );
    }

    fn visit_lit_cstr(&mut self, node: &'ast syn::LitCStr) {
        self.record(
            node.span().start().line,
            node.value().to_string_lossy().into_owned(),
        );
    }
}

fn walk_file(file: &str, parsed: &syn::File, pinned: &BTreeSet<String>, survey: &mut Survey) {
    Walk {
        file,
        item: Vec::new(),
        declared: Vec::new(),
        exported: false,
        pinned,
        survey,
    }
    .visit_file(parsed);
}

fn merge(into: &mut Found, from: Found) {
    for (key, mentions) in from {
        into.entry(key).or_default().extend(mentions);
    }
}

/// The literals in one Rust file that name the locked directory.
fn scan_rust(file: &str, source: &str, found: &mut Found) -> Result<(), syn::Error> {
    let parsed = syn::parse_file(source)?;
    let mut survey = Survey::default();
    walk_file(file, &parsed, &BTreeSet::new(), &mut survey);
    merge(found, survey.named);
    Ok(())
}

/// The names whose uses are pinned in `file`: `READER_FUNCTIONS`, the consts
/// and statics that hold a matched literal, every re-exported alias of one,
/// and the aliases that `file` gives one.
fn pinned_in(file: &str, survey: &Survey) -> BTreeSet<String> {
    READER_FUNCTIONS
        .iter()
        .map(|name| (*name).to_owned())
        .chain(survey.holders.iter().cloned())
        .chain(survey.exported.iter().cloned())
        .chain(survey.aliases.get(file).into_iter().flatten().cloned())
        .collect()
}

/// Walks Rust sources until the pinned names settle, then counts their uses.
/// The first walk finds the literals, the fns defined and the consts and
/// statics that hold a matched literal. The next walks find the aliases that
/// a `use ... as` gives a pinned name, until one finds no new alias, since a
/// re-export can rename an alias that another file re-exports. The last walk
/// counts every use of the names pinned in each file.
fn survey_rust(sources: &[(String, String)]) -> Result<Survey, String> {
    let parsed = sources
        .iter()
        .map(|(file, source)| {
            syn::parse_file(source)
                .map(|parsed| (file.as_str(), parsed))
                .map_err(|error| format!("{file}: syn cannot parse it: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut survey = Survey::default();
    for (file, parsed) in &parsed {
        walk_file(file, parsed, &BTreeSet::new(), &mut survey);
    }
    loop {
        let mut renames = Survey::default();
        for (file, parsed) in &parsed {
            walk_file(file, parsed, &pinned_in(file, &survey), &mut renames);
        }
        let mut grew = false;
        for alias in renames.exported {
            grew |= survey.exported.insert(alias);
        }
        for (file, aliases) in renames.aliases {
            let known = survey.aliases.entry(file).or_default();
            for alias in aliases {
                grew |= known.insert(alias);
            }
        }
        if !grew {
            break;
        }
    }
    let mut uses = Survey::default();
    for (file, parsed) in &parsed {
        walk_file(file, parsed, &pinned_in(file, &survey), &mut uses);
    }
    survey.references = uses.references;
    Ok(survey)
}

fn scan_lines_by(file: &str, text: &str, matches: fn(&str) -> bool, found: &mut Found) {
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || !matches(trimmed) {
            continue;
        }
        found
            .entry((file.to_owned(), trimmed.to_owned()))
            .or_default()
            .push(Mention {
                line: index + 1,
                text: trimmed.to_owned(),
            });
    }
}

fn scan_lines(file: &str, text: &str, found: &mut Found) {
    scan_lines_by(file, text, line_names_the_locked_corpus, found);
}

fn survey_lines(file: &str, text: &str, survey: &mut Survey) {
    scan_lines(file, text, &mut survey.named);
    scan_lines_by(file, text, line_reaches_the_corpora, &mut survey.parents);
}

fn repository_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The tracked files in scope, from the index. None of the pathspecs covers
/// conformance/corpora.
fn tracked_files(root: &Path) -> Vec<String> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .current_dir(root)
        .args(["ls-files", "-z", "--"])
        .args(SCOPE)
        .output()
        .expect("run git ls-files");
    assert!(
        output.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
        .stdout
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .filter(|path| path != THIS_FILE)
        .collect()
}

/// Surveys every tracked file in scope and returns what it found and the
/// number of files scanned. A symbolic link is never followed: its target is
/// scanned as one line.
fn survey_scope(root: &Path) -> (Survey, usize) {
    let mut survey = Survey::default();
    let mut rust = Vec::new();
    let files = tracked_files(root);
    for file in &files {
        let path = root.join(file);
        let metadata =
            fs::symlink_metadata(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
        if metadata.file_type().is_symlink() {
            let target = fs::read_link(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
            survey_lines(file, &target.to_string_lossy(), &mut survey);
            continue;
        }
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
        if Path::new(file)
            .extension()
            .is_some_and(|extension| extension == "rs")
        {
            let source = String::from_utf8(bytes)
                .unwrap_or_else(|error| panic!("{file}: not UTF-8: {error}"));
            rust.push((file.clone(), source));
        } else {
            survey_lines(file, &String::from_utf8_lossy(&bytes), &mut survey);
        }
    }
    let walked = survey_rust(&rust).unwrap_or_else(|error| panic!("{error}"));
    merge(&mut survey.named, walked.named);
    merge(&mut survey.parents, walked.parents);
    survey.holders = walked.holders;
    survey.references = walked.references;
    survey.defined = walked.defined;
    (survey, files.len())
}

/// Scans every tracked file in scope and returns the mentions of the locked
/// directory and the number of files scanned.
fn scan_scope(root: &Path) -> (Found, usize) {
    let (survey, scanned) = survey_scope(root);
    (survey.named, scanned)
}

fn shown(text: &str) -> String {
    const LIMIT: usize = 160;
    if text.chars().count() <= LIMIT {
        format!("{text:?}")
    } else {
        let head: String = text.chars().take(LIMIT).collect();
        format!("{head:?}...")
    }
}

/// Compares what the scan found with the table and returns one line per
/// problem.
fn problems(found: &Found, table: &[Entry]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut listed: BTreeMap<(&str, &str), &Entry> = BTreeMap::new();
    for entry in table {
        if listed.insert((entry.file, entry.at), entry).is_some() {
            problems.push(format!("listed twice: {} {:?}", entry.file, entry.at));
        }
        if let Reader(reader) = entry.class
            && !(1..=8).contains(&reader)
        {
            problems.push(format!(
                "not an ADR-0028 reader: C{reader} for {} {:?}",
                entry.file, entry.at
            ));
        }
        if entry.why.trim().is_empty() {
            problems.push(format!("no justification: {} {:?}", entry.file, entry.at));
        }
    }
    for ((file, at), mentions) in found {
        match listed.get(&(file.as_str(), at.as_str())) {
            None => {
                for mention in mentions {
                    problems.push(format!(
                        "unlisted: {file}:{} in {at:?}: {}",
                        mention.line,
                        shown(&mention.text)
                    ));
                }
            }
            Some(entry) if entry.count != mentions.len() => {
                problems.push(format!(
                    "count: {file} {at:?} is listed with {} and has {}:",
                    entry.count,
                    mentions.len()
                ));
                for mention in mentions {
                    problems.push(format!(
                        "  {file}:{}: {}",
                        mention.line,
                        shown(&mention.text)
                    ));
                }
            }
            Some(_) => {}
        }
    }
    let keys: BTreeSet<(&str, &str)> = found
        .keys()
        .map(|(file, at)| (file.as_str(), at.as_str()))
        .collect();
    for entry in table {
        if !keys.contains(&(entry.file, entry.at)) {
            problems.push(format!(
                "stale: {} {:?} is listed with {} and matched nothing",
                entry.file, entry.at, entry.count
            ));
        }
    }
    problems
}

/// Compares the uses of the pinned names with their table and returns one
/// line per problem.
fn reference_problems(found: &Referenced, table: &[Reference]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut listed: BTreeMap<(&str, &str, &str), &Reference> = BTreeMap::new();
    for entry in table {
        if listed
            .insert((entry.file, entry.at, entry.name), entry)
            .is_some()
        {
            problems.push(format!(
                "listed twice: {} {:?} {}",
                entry.file, entry.at, entry.name
            ));
        }
        if let Reader(reader) = entry.class
            && !(1..=8).contains(&reader)
        {
            problems.push(format!(
                "not an ADR-0028 reader: C{reader} for {} {:?} {}",
                entry.file, entry.at, entry.name
            ));
        }
        if entry.why.trim().is_empty() {
            problems.push(format!(
                "no justification: {} {:?} {}",
                entry.file, entry.at, entry.name
            ));
        }
    }
    for ((file, at, name), lines) in found {
        match listed.get(&(file.as_str(), at.as_str(), name.as_str())) {
            None => {
                for line in lines {
                    problems.push(format!("unlisted: {file}:{line} in {at:?} uses {name}"));
                }
            }
            Some(entry) if entry.count != lines.len() => {
                let at_lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
                problems.push(format!(
                    "count: {file} {at:?} uses {name} {} times and is listed with {}, at lines {}",
                    lines.len(),
                    entry.count,
                    at_lines.join(", ")
                ));
            }
            Some(_) => {}
        }
    }
    for entry in table {
        let key = (
            entry.file.to_owned(),
            entry.at.to_owned(),
            entry.name.to_owned(),
        );
        if !found.contains_key(&key) {
            problems.push(format!(
                "stale: {} {:?} {} is listed with {} and matched nothing",
                entry.file, entry.at, entry.name, entry.count
            ));
        }
    }
    problems
}

/// The item path of every fn a Rust source defines, or `None` when syn
/// cannot parse it.
fn defined_items(file: &str, source: &str) -> Option<BTreeSet<String>> {
    let parsed = syn::parse_file(source).ok()?;
    let mut survey = Survey::default();
    walk_file(file, &parsed, &BTreeSet::new(), &mut survey);
    Some(survey.defined.into_iter().map(|(_, at)| at).collect())
}

/// Checks that every reader in `table` is where it names, reading each file
/// through `read`, and returns one line per reader that is not.
fn definition_problems(read: &dyn Fn(&str) -> Option<String>, table: &[Definition]) -> Vec<String> {
    let mut sources: BTreeMap<&str, Option<String>> = BTreeMap::new();
    let mut items: BTreeMap<&str, Option<BTreeSet<String>>> = BTreeMap::new();
    let mut problems = Vec::new();
    for definition in table {
        let source = sources
            .entry(definition.file)
            .or_insert_with(|| read(definition.file));
        let present = match (definition.kind, source.as_deref()) {
            (_, None) => false,
            (Defined::Line, Some(text)) => text.lines().any(|line| line.trim() == definition.at),
            (Defined::Item, Some(text)) => items
                .entry(definition.file)
                .or_insert_with(|| defined_items(definition.file, text))
                .as_ref()
                .is_some_and(|defined| defined.contains(definition.at)),
        };
        if !present {
            problems.push(format!(
                "a sanctioned reader was moved or renamed: ADR-0028 needs a new ADR \
                 (C{}: {} {:?} is not there)",
                definition.reader, definition.file, definition.at
            ));
        }
    }
    problems
}

/// ADR-0028's guard over the real checkout: every mention of the locked
/// directory in scope is listed, with its count and class.
#[test]
fn every_code_path_naming_the_locked_corpus_is_listed() {
    let (found, scanned) = scan_scope(&repository_root());
    let problems = problems(&found, LISTED);
    let mentions: usize = found.values().map(Vec::len).sum();
    let files: BTreeSet<&str> = found.keys().map(|(file, _)| file.as_str()).collect();
    assert!(
        problems.is_empty(),
        "ADR-0028: code naming conformance/corpora/heldout must be one of readers C1-C8 or a \
         listed exclusion, fixture or text ({mentions} mentions under {} keys in {} of {scanned} \
         files scanned):\n{}",
        found.len(),
        files.len(),
        problems.join("\n")
    );
}

/// The Rust matcher: a path component or `corpora/heldout`, never a word in a
/// message or part of a longer name.
#[test]
fn a_literal_names_the_locked_corpus_only_as_a_path_component() {
    for named in [
        "conformance/corpora/heldout",
        "corpora/heldout/v1",
        "heldout",
        "HeldOut/x",
        "conformance\\corpora\\heldout\\v1",
        ":(top,exclude)conformance/corpora/heldout",
        "corpora/heldout-notes",
    ] {
        assert!(literal_names_the_locked_corpus(named), "{named:?} names it");
    }
    for not_named in [
        "heldout replay must succeed",
        "scorecard-heldout-v1.json",
        "heldout-notes/x",
        "heldout_run",
        "conformance/corpora/dev",
    ] {
        assert!(
            !literal_names_the_locked_corpus(not_named),
            "{not_named:?} does not name it"
        );
    }
}

/// The line matcher: `heldout` as a token, never part of a longer name.
#[test]
fn a_script_line_names_the_locked_corpus_only_as_a_token() {
    for named in [
        "*heldout*|*conformance/corpora*) return 1 ;;",
        "git ls-files -z -- ':!conformance/corpora/heldout/**'",
        "HELDOUT/v1",
        "dir=$heldout",
    ] {
        assert!(line_names_the_locked_corpus(named), "{named:?} names it");
    }
    for not_named in [
        "conformance/golden/scorecard-heldout-v1.json",
        "heldout_run",
        "cargo test heldout-notes",
        "withheldout",
        "corpora/dev",
    ] {
        assert!(
            !line_names_the_locked_corpus(not_named),
            "{not_named:?} does not name it"
        );
    }
}

/// The scan keys each literal by its enclosing item, walks macro bodies and
/// attribute arguments, reads byte, C and raw strings, and skips doc comments,
/// ordinary comments and message text; comment lines in a script are skipped.
#[test]
fn the_scan_keys_literals_by_their_item_and_skips_comments() {
    let source = r#"
//! conformance/corpora/heldout in an inner doc comment
/// heldout/v1 in a doc comment
const LOCKED: &str = "conformance/corpora/heldout";
// "heldout/x" in an ordinary comment
mod outer {
    struct Walker;
    impl Walker {
        fn walk(&self) {
            let _ = ("corpora/heldout/v1", b"heldout/a", c"heldout/c", r"x\heldout");
            println!("{}", "heldout/{name}");
            assert!(true, "the heldout replay must succeed");
        }
    }
    #[should_panic(expected = "heldout/v2")]
    fn panics() {
        body! {
            /// heldout/doc inside a macro
            "HeldOut"
        }
    }
}
"#;
    let mut found = Found::new();
    scan_rust("x.rs", source, &mut found).expect("parse the fixture");
    let counts: BTreeMap<&str, usize> = found
        .iter()
        .map(|((_, item), mentions)| (item.as_str(), mentions.len()))
        .collect();
    assert_eq!(
        counts,
        BTreeMap::from([
            ("LOCKED", 1),
            ("outer::Walker::walk", 5),
            ("outer::panics", 2)
        ])
    );
    let locked = &found[&("x.rs".to_owned(), "LOCKED".to_owned())];
    assert_eq!(locked[0].line, 4);

    let mut lines = Found::new();
    scan_lines(
        "s.sh",
        "# heldout in a comment\n  git ls-files -- ':!conformance/corpora/heldout'\necho heldout-notes\n",
        &mut lines,
    );
    let keys: Vec<&str> = lines.keys().map(|(_, line)| line.as_str()).collect();
    assert_eq!(keys, ["git ls-files -- ':!conformance/corpora/heldout'"]);
}

/// ADR-0028's guard on the parent: every literal and line in scope whose path
/// ends at the corpora tree is listed, with its count and class.
#[test]
fn every_path_ending_at_the_corpora_tree_is_listed() {
    let (survey, scanned) = survey_scope(&repository_root());
    let problems = problems(&survey.parents, PARENT_LISTED);
    let mentions: usize = survey.parents.values().map(Vec::len).sum();
    let files: BTreeSet<&str> = survey
        .parents
        .keys()
        .map(|(file, _)| file.as_str())
        .collect();
    assert!(
        problems.is_empty(),
        "ADR-0028: code reaching conformance/corpora/heldout through the corpora tree must be \
         one of readers C1-C8, a C4 caller, or a listed exclusion, fixture or text ({mentions} \
         mentions under {} keys in {} of {scanned} files scanned):\n{}",
        survey.parents.len(),
        files.len(),
        problems.join("\n")
    );
}

/// ADR-0028's guard on reuse: every use of a const or static that holds a
/// locked path, and of a sanctioned reader's function, is listed, with its
/// count and class.
#[test]
fn every_use_of_a_locked_path_or_a_reader_is_listed() {
    let (survey, _) = survey_scope(&repository_root());
    let problems = reference_problems(&survey.references, REFERENCED);
    let uses: usize = survey.references.values().map(Vec::len).sum();
    assert!(
        problems.is_empty(),
        "ADR-0028: a use of a locked path's const or static, or of a sanctioned reader's \
         function, must be listed ({uses} uses under {} keys; the consts and statics found: \
         {:?}):\n{}",
        survey.references.len(),
        survey.holders,
        problems.join("\n")
    );
}

/// ADR-0028's readers are where it names them, and the tables agree: each of
/// C1–C8 has a definition, and each pinned reader function is one.
#[test]
fn every_sanctioned_reader_is_defined_where_adr_0028_names_it() {
    let root = repository_root();
    let mut problems = definition_problems(
        &|file: &str| fs::read_to_string(root.join(file)).ok(),
        DEFINED,
    );
    for reader in 1..=8 {
        if !DEFINED.iter().any(|definition| definition.reader == reader) {
            problems.push(format!("C{reader} has no definition"));
        }
    }
    for definition in DEFINED {
        if !(1..=8).contains(&definition.reader) {
            problems.push(format!(
                "not an ADR-0028 reader: C{} for {} {:?}",
                definition.reader, definition.file, definition.at
            ));
        }
    }
    for name in READER_FUNCTIONS {
        if !DEFINED.iter().any(|definition| {
            matches!(definition.kind, Defined::Item)
                && definition.at.rsplit("::").next() == Some(name)
        }) {
            problems.push(format!("{name} is pinned but no reader defines it"));
        }
    }
    assert!(
        problems.is_empty(),
        "ADR-0028's readers must stay where it names them:\n{}",
        problems.join("\n")
    );
}

/// The parent matcher: a path whose last component is `corpora`, never a
/// path below it, a longer name or a word in a message.
#[test]
fn a_literal_ends_at_the_corpora_tree_only_as_a_path() {
    for parent in [
        "conformance/corpora",
        "conformance/corpora/",
        "!/conformance/corpora/",
        ":(top,exclude)conformance/corpora",
        "{}:conformance/corpora",
        "corpora",
        "CONFORMANCE\\Corpora\\",
        "dropped without conformance/corpora\n",
        "conformance/corpora/**",
    ] {
        assert!(literal_ends_at_the_corpora(parent), "{parent:?} ends there");
    }
    for not_parent in [
        "conformance/corpora/dev",
        "conformance/corpora/heldout",
        "conformance/corpora/Cargo.toml",
        "conformance/corpora must be exactly one tree",
        "the copy must hold no corpora",
        "incorporated",
        "locked_acceptance_corpora",
    ] {
        assert!(
            !literal_ends_at_the_corpora(not_parent),
            "{not_parent:?} does not end there"
        );
    }
}

/// The parent line matcher: `corpora` as a token that ends a path.
#[test]
fn a_script_line_ends_at_the_corpora_tree_only_as_a_token() {
    for parent in [
        "git -C \"$BUILD_ROOT\" sparse-checkout set --no-cone '/*' '!/conformance/corpora/'",
        "if [ -e \"$BUILD_ROOT/conformance/corpora\" ]; then",
        "*heldout*|*conformance/corpora*) return 1 ;;",
        "ls corpora",
        "git ls-files -- conformance/corpora/**",
    ] {
        assert!(line_ends_at_the_corpora(parent), "{parent:?} ends there");
    }
    for not_parent in [
        "git ls-files -- ':!conformance/corpora/heldout/**'",
        "cat conformance/corpora/dev/x",
        "every byte is incorporated",
        "packet[\"locked_acceptance_corpora_touched\"]",
        "corpora.md",
    ] {
        assert!(
            !line_ends_at_the_corpora(not_parent),
            "{not_parent:?} does not end there"
        );
    }
}

/// A `#[doc]` attribute is skipped only when its value is a plain string, as
/// a doc comment's is; `include_str!` and the list form are walked, inside a
/// macro too.
#[test]
fn a_doc_attribute_is_prose_only_when_its_value_is_a_plain_string() {
    let source = r#"
#[doc = include_str!("../../conformance/corpora/heldout/x")]
fn included() {}
#[doc = "conformance/corpora/heldout in a plain doc string"]
/// heldout/v1 in a doc comment
fn plain() {}
#[doc(alias = "heldout")]
fn aliased() {}
outer! {
    #[doc = include_str!("../../conformance/corpora/heldout/y")]
    /// heldout/z in a doc comment inside a macro
    #[doc = "heldout/w in a plain doc string inside a macro"]
    fn nested() {}
}
"#;
    let mut found = Found::new();
    scan_rust("x.rs", source, &mut found).expect("parse the fixture");
    let counts: BTreeMap<&str, usize> = found
        .iter()
        .map(|((_, item), mentions)| (item.as_str(), mentions.len()))
        .collect();
    assert_eq!(
        counts,
        BTreeMap::from([("aliased", 1), ("included", 1), ("outer!", 1)])
    );
    let included = &found[&("x.rs".to_owned(), "included".to_owned())];
    assert_eq!(included[0].text, "../../conformance/corpora/heldout/x");
}

/// The scan finds the consts and statics that hold a matched literal and
/// counts every use of them and of the reader functions, by item: a path, a
/// call's callee, a method call, an identifier in a macro's tokens and a
/// format string's inline capture, but not an escaped brace.
#[test]
fn the_scan_counts_every_use_of_a_locked_path_or_a_reader() {
    let source = r#"
const LOCKED_CORPUS: &str = "conformance/corpora/heldout";
static PARENT: &str = "conformance/corpora/";
const UNRELATED: &str = "conformance/corpora/dev";
fn walk(root: &Path, harness: &Harness) {
    let _ = root.join(LOCKED_CORPUS);
    let _ = crate::haq::verify_locked_corpus_has_no_aliases(root);
    let _ = format!(":(exclude){LOCKED_CORPUS}");
    let _ = format!("{}", PARENT);
    let _ = harness.verify_heldout_manifest();
    let _ = format!("{{LOCKED_CORPUS}} {UNRELATED}");
    let _ = UNRELATED;
}
mod tests {
    fn uses() {
        assert!(super::LOCKED_CORPUS.len() > 0, "{PARENT:?}");
    }
}
"#;
    let survey = survey_rust(&[("x.rs".to_owned(), source.to_owned())]).expect("parse the fixture");
    assert_eq!(
        survey.holders,
        BTreeSet::from(["LOCKED_CORPUS".to_owned(), "PARENT".to_owned()])
    );
    let counts: BTreeMap<(&str, &str), usize> = survey
        .references
        .iter()
        .map(|((_, at, name), lines)| ((at.as_str(), name.as_str()), lines.len()))
        .collect();
    assert_eq!(
        counts,
        BTreeMap::from([
            (("tests::uses", "LOCKED_CORPUS"), 1),
            (("tests::uses", "PARENT"), 1),
            (("walk", "LOCKED_CORPUS"), 2),
            (("walk", "PARENT"), 1),
            (("walk", "verify_heldout_manifest"), 1),
            (("walk", "verify_locked_corpus_has_no_aliases"), 1),
        ])
    );
    let parents: Vec<&str> = survey.parents.keys().map(|(_, at)| at.as_str()).collect();
    assert_eq!(parents, ["PARENT"]);
}

/// A reader renamed, moved into another item, dropped with its file, or a
/// script line edited, is reported by the definition check.
#[test]
fn a_moved_or_renamed_reader_fails_the_definition_check() {
    let table = [
        defined(1, "a.rs", "heldout_run"),
        defined(4, "a.rs", "checks::Scan::aliases"),
        defined(7, "b.rs", "main"),
        line(
            6,
            "s.sh",
            "git sparse-checkout set '!/conformance/corpora/'",
        ),
    ];
    let intact = BTreeMap::from([
        (
            "a.rs",
            "fn heldout_run() {}\nmod checks { struct Scan; impl Scan { fn aliases(&self) {} } }\n",
        ),
        ("b.rs", "fn main() {}\n"),
        (
            "s.sh",
            "  git sparse-checkout set '!/conformance/corpora/'\n",
        ),
    ]);
    let read_intact = |file: &str| intact.get(file).map(|text| (*text).to_owned());
    assert_eq!(
        definition_problems(&read_intact, &table),
        Vec::<String>::new()
    );

    let moved = BTreeMap::from([
        (
            "a.rs",
            "fn heldout_runs() {}\nstruct Scan;\nimpl Scan { fn aliases(&self) {} }\n",
        ),
        ("s.sh", "  git sparse-checkout set '/*'\n"),
    ]);
    let read_moved = |file: &str| moved.get(file).map(|text| (*text).to_owned());
    let problems = definition_problems(&read_moved, &table);
    assert_eq!(problems.len(), 4, "{problems:#?}");
    for problem in &problems {
        assert!(
            problem
                .starts_with("a sanctioned reader was moved or renamed: ADR-0028 needs a new ADR"),
            "{problem}"
        );
    }
    assert!(
        problems[0].ends_with("(C1: a.rs \"heldout_run\" is not there)"),
        "{}",
        problems[0]
    );
}

/// A `use` of a pinned name is a use where it stands, each name of a group
/// included. `use ... as` pins the alias in its own file, and a re-export pins
/// it in every file, through a re-export of that re-export too. A private
/// alias stays in its file: `check` in c.rs is another name.
#[test]
fn a_renamed_or_re_exported_import_of_a_pinned_name_is_pinned() {
    let sources = [
        (
            "c.rs",
            "use crate::b::again;\nfn h(root: &Path) {\n    again(root);\n    check(root);\n}\n",
        ),
        (
            "b.rs",
            "pub use crate::a::no_aliases as again;\n\
             fn g(root: &Path) {\n    crate::a::no_aliases(root);\n}\n",
        ),
        (
            "a.rs",
            r#"use crate::x::verify_heldout_manifest as check;
use crate::harness::{collect_hashes, generate_heldout_manifest as generate};
pub use crate::haq::verify_locked_corpus_has_no_aliases as no_aliases;
use crate::slo::heldout_run as _;
const LOCKED_CORPUS: &str = "conformance/corpora/heldout";
fn f(root: &Path) {
    check(..);
    let _ = generate(root);
    use self::LOCKED_CORPUS as LC;
    let _ = root.join(LC);
}
"#,
        ),
    ];
    let sources: Vec<(String, String)> = sources
        .iter()
        .map(|(file, source)| ((*file).to_owned(), (*source).to_owned()))
        .collect();
    let survey = survey_rust(&sources).expect("parse the fixture");
    let counts: BTreeMap<(&str, &str, &str), usize> = survey
        .references
        .iter()
        .map(|((file, at, name), lines)| ((file.as_str(), at.as_str(), name.as_str()), lines.len()))
        .collect();
    assert_eq!(
        counts,
        BTreeMap::from([
            (("a.rs", "<file>", "collect_hashes"), 1),
            (("a.rs", "<file>", "generate_heldout_manifest"), 1),
            (("a.rs", "<file>", "heldout_run"), 1),
            (("a.rs", "<file>", "verify_heldout_manifest"), 1),
            (("a.rs", "<file>", "verify_locked_corpus_has_no_aliases"), 1),
            (("a.rs", "f", "LC"), 1),
            (("a.rs", "f", "LOCKED_CORPUS"), 1),
            (("a.rs", "f", "check"), 1),
            (("a.rs", "f", "generate"), 1),
            (("b.rs", "<file>", "no_aliases"), 1),
            (("b.rs", "g", "no_aliases"), 1),
            (("c.rs", "<file>", "again"), 1),
            (("c.rs", "h", "again"), 1),
        ])
    );
}

/// A path through a glob, a format placeholder, `.` or `..` below the corpora
/// tree reaches the locked directory without naming it, so the scan takes it
/// as a parent walk; a path through a plain name below the tree does not. A
/// script line through a `.` or `..` component is taken too.
#[test]
fn a_wildcard_below_the_corpora_tree_is_a_parent_walk() {
    let source = r#"
fn walk(v: &str) {
    let _ = glob("conformance/corpora/*/x");
    let _ = format!("conformance/corpora/{v}/x");
    let _ = Path::new("conformance/corpora/./[h]*");
    let _ = Path::new("conformance/corpora/..");
}
fn stays(v: &str) {
    let _ = glob("conformance/corpora/dev/*");
    let _ = format!("conformance/corpora/dev/{v}");
    let _ = Path::new("conformance/corpora/./dev");
    let _ = Path::new("conformance/corpora/../x");
}
"#;
    let survey = survey_rust(&[("x.rs".to_owned(), source.to_owned())]).expect("parse the fixture");
    let parents: BTreeMap<&str, Vec<&str>> = survey
        .parents
        .iter()
        .map(|((_, at), mentions)| {
            (
                at.as_str(),
                mentions
                    .iter()
                    .map(|mention| mention.text.as_str())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        parents,
        BTreeMap::from([(
            "walk",
            vec![
                "conformance/corpora/*/x",
                "conformance/corpora/{v}/x",
                "conformance/corpora/./[h]*",
                "conformance/corpora/..",
            ]
        )])
    );

    let mut scripts = Survey::default();
    survey_lines(
        "s.sh",
        "find conformance/corpora/. -type f\nls conformance/corpora/../\n\
         cat conformance/corpora/./dev/x\ncat conformance/corpora/../x\n",
        &mut scripts,
    );
    let keys: Vec<&str> = scripts
        .parents
        .keys()
        .map(|(_, line)| line.as_str())
        .collect();
    assert_eq!(
        keys,
        [
            "find conformance/corpora/. -type f",
            "ls conformance/corpora/../"
        ]
    );
}

/// A const or static that a macro's tokens declare holds the matched literals
/// up to its `;`, as a syn-parsed one does: in `lazy_static!`,
/// `thread_local!` and a `macro_rules!` body. A const fn, a `*const` type, a
/// `'static` lifetime and a declaration with no matched literal declare no
/// holder, and the declaration itself is not a use.
#[test]
fn a_const_or_static_a_macro_declares_is_a_holder() {
    let source = r#"
lazy_static! {
    static ref P: &str = "conformance/corpora/heldout";
    static ref Q: usize = 1;
}
thread_local! {
    pub static T: RefCell<&'static str> = RefCell::new("conformance/corpora");
}
macro_rules! m {
    () => {
        const M: &str = "conformance/corpora/heldout/v1";
        const fn n(_: *const u8) -> &'static str { "conformance/corpora/heldout" }
    };
}
fn f() {
    let _ = P.len();
    T.with(|t| println!("{t}"));
    m!();
    let _ = (M, Q);
}
"#;
    let survey = survey_rust(&[("x.rs".to_owned(), source.to_owned())]).expect("parse the fixture");
    assert_eq!(
        survey.holders,
        BTreeSet::from(["M".to_owned(), "P".to_owned(), "T".to_owned()])
    );
    let counts: BTreeMap<(&str, &str), usize> = survey
        .references
        .iter()
        .map(|((_, at, name), lines)| ((at.as_str(), name.as_str()), lines.len()))
        .collect();
    assert_eq!(
        counts,
        BTreeMap::from([(("f", "M"), 1), (("f", "P"), 1), (("f", "T"), 1)])
    );
}

/// The parent matcher below the tree: a `corpora` component followed by open
/// components that run to the end or hold a wildcard, never by a plain name
/// first, and never a longer name or a word in a message.
#[test]
fn a_literal_walks_below_the_corpora_tree_only_through_a_wildcard() {
    for below in [
        "conformance/corpora/*/x",
        "conformance/corpora/{v}/x",
        "conformance/corpora/{}",
        "conformance/corpora/?eldout/v1",
        "conformance/corpora/[h]*/v1",
        "conformance/corpora/.",
        "conformance/corpora/..",
        "conformance/corpora/./*",
        "conformance/corpora//{v}",
        "CONFORMANCE\\Corpora\\{version}\\x",
        "{}/corpora/**/*.json",
        "copy conformance/corpora/{v} first",
        "openat(AT_FDCWD, \"{root}/conformance/corpora/{v}\", O_RDONLY) = 3",
    ] {
        assert!(
            literal_walks_below_the_corpora(below),
            "{below:?} walks below it"
        );
        assert!(literal_reaches_the_corpora(below), "{below:?} reaches it");
    }
    for not_below in [
        "conformance/corpora/dev/*",
        "conformance/corpora/dev/{v}",
        "conformance/corpora/./dev",
        "conformance/corpora/../x",
        "conformance/corpora/heldout",
        "conformance/corpora.md/*",
        "conformance/{tree}/x",
        "conformance/corpora/",
        "the corpora are counted",
        "outside the canonical conformance/corpora/heldout: [\"other/heldout\"]. ",
        "4242 chdir(\"{root}/conformance/corpora/heldout\") = 0\n4242 openat(7, \"x.md\") = 8\n{exit}",
    ] {
        assert!(
            !literal_walks_below_the_corpora(not_below),
            "{not_below:?} does not walk below it"
        );
    }
}

/// The parent line matcher below the tree: `corpora`, then `.` or `..`
/// components, each after a `/`, before a character that ends the name. A
/// glob or a placeholder after the `/` already ends it.
#[test]
fn a_script_line_walks_below_the_corpora_tree_through_a_dot_component() {
    for below in [
        "find conformance/corpora/. -type f",
        "ls conformance/corpora/../",
        "tar cf x.tar conformance/corpora/./*",
        "du -s CONFORMANCE/CORPORA/.",
    ] {
        assert!(
            line_walks_below_the_corpora(below),
            "{below:?} walks below it"
        );
        assert!(line_reaches_the_corpora(below), "{below:?} reaches it");
    }
    for not_below in [
        "cat conformance/corpora/./dev/x",
        "cat conformance/corpora/../x",
        "ls conformance/corpora/.hidden",
        "ls conformance/corpora/...",
        "the corpora. end",
        "corpora.md",
    ] {
        assert!(
            !line_walks_below_the_corpora(not_below),
            "{not_below:?} does not walk below it"
        );
    }
    for wildcard in [
        "ls conformance/corpora/*/x",
        "ls conformance/corpora/{a,b}/x",
        "ls conformance/corpora/$v/x",
        "ls conformance/corpora/?eldout",
    ] {
        assert!(
            line_reaches_the_corpora(wildcard),
            "{wildcard:?} reaches it"
        );
    }
}
