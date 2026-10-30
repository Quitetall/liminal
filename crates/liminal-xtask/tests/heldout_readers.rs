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
//! and ordinary comments are prose and do not count. A literal names the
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
//! C1–C8, and exclusions that keep a walk out of the directory. A reader's
//! helpers, and a test that runs a reader on the checkout, carry that reader's
//! class when they serve only it. Exclusion covers an exact-path skip
//! (AM-S0.1's and the later S0 fixes'), a pathspec exclude, and a check that
//! refuses a path, or a trace or manifest line, because it names the corpus.
//! Code also names the directory in two ways that touch nothing in it, and
//! the sentence does not speak to them:
//!
//! - Fixture: a test builds, or runs against, a scratch tree and names a path
//!   inside that tree: a fabricated corpus or placeholder, a doctored index
//!   entry, a fabricated trace in scratch evidence. The repository's
//!   directory is never involved.
//! - Text: nothing on any file system derives from the mention. It is a
//!   label, a message, a matcher's input, trace text parsed in memory, or a
//!   doctored record field refused before it is used as a path.
//!
//! This guard reads "a code path that names the locked directory" as one that
//! reaches the repository's directory, so a Fixture or Text mention needs no
//! ADR. Those mentions are still listed and counted, so a change to one is
//! seen.
//!
//! **What it cannot see.** The guard sees names, not behavior. A path built
//! without a literal that names the directory, or handed in from outside, is
//! out of its view. C5 and C6 name conformance/corpora, C7 and C8 take the
//! version directory as an argument, and C2's harness functions take it from
//! trace_replay.rs, so none of them has an entry of its own.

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
    entry(
        HAQ,
        "tests::the_locked_corpus_has_no_second_name",
        1,
        Reader(4),
        "runs C4 on the checkout (head_root); the mention is its expect message",
    ),
    entry(
        HAQ,
        "tests::the_locked_corpus_must_exist_to_be_shown_untouched",
        1,
        Reader(4),
        "runs C4 on the checkout (head_root), then on scratch trees; the mention builds a \
         scratch corpus",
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
        "no_trace_archive_is_tracked_outside_the_frozen_access_evidence",
        1,
        Exclusion,
        "B20: its index listing excludes the corpus by pathspec",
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
        "corpus_label",
        2,
        Text,
        "the scorecard label heldout/<version>, from the corpus path's parent name",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "locked_label",
        1,
        Text,
        "C1 fix: the component by which run calls a corpus locked and withholds its traces' \
         names and detail from its errors",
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
        "C1 follow-up: a fabricated locked corpus of failing traces below an unlocked root \
         in a scratch tree",
    ),
    entry(
        "conformance/src/pipeline.rs",
        "tests::an_empty_measurement_names_a_locked_corpus_by_its_label_only",
        1,
        Fixture,
        "C1 follow-up: an empty dir inside a fabricated locked corpus in a scratch tree",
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

/// One literal or line that names the locked directory.
#[derive(Debug)]
struct Mention {
    line: usize,
    text: String,
}

/// Mentions keyed by (file, item path) for Rust and (file, trimmed line) for
/// every other file.
type Found = BTreeMap<(String, String), Vec<Mention>>;

/// Collects every string literal in a parsed Rust file that names the locked
/// directory, keyed by the path of the item that encloses it.
struct LiteralScan<'a> {
    file: &'a str,
    item: Vec<String>,
    found: &'a mut Found,
}

impl LiteralScan<'_> {
    fn within(&mut self, name: String, walk: impl FnOnce(&mut Self)) {
        self.item.push(name);
        walk(self);
        self.item.pop();
    }

    fn record(&mut self, line: usize, value: String) {
        if !literal_names_the_locked_corpus(&value) {
            return;
        }
        let item = if self.item.is_empty() {
            "<file>".to_owned()
        } else {
            self.item.join("::")
        };
        self.found
            .entry((self.file.to_owned(), item))
            .or_default()
            .push(Mention { line, text: value });
    }

    fn record_token(&mut self, literal: &Literal) {
        let line = literal.span().start().line;
        match syn::Lit::new(literal.clone()) {
            syn::Lit::Str(text) => self.record(line, text.value()),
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
    /// stream as `#[doc = "..."]` or `#![doc = "..."]`.
    fn scan_tokens(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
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
                        && is_doc(&group.stream())
                    {
                        index = next + 1;
                        continue;
                    }
                }
                TokenTree::Group(group) => self.scan_tokens(group.stream()),
                TokenTree::Literal(literal) => self.record_token(literal),
                TokenTree::Punct(_) | TokenTree::Ident(_) => {}
            }
            index += 1;
        }
    }
}

fn is_doc(attribute: &TokenStream) -> bool {
    matches!(attribute.clone().into_iter().next(), Some(TokenTree::Ident(ident)) if ident == "doc")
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

impl<'ast> Visit<'ast> for LiteralScan<'_> {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_item_mod(scan, node);
        });
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.within(node.sig.ident.to_string(), |scan| {
            visit::visit_item_fn(scan, node);
        });
    }

    fn visit_item_const(&mut self, node: &'ast syn::ItemConst) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_item_const(scan, node);
        });
    }

    fn visit_item_static(&mut self, node: &'ast syn::ItemStatic) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_item_static(scan, node);
        });
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_item_struct(scan, node);
        });
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_item_enum(scan, node);
        });
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_item_trait(scan, node);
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
        self.within(name, |scan| visit::visit_item_macro(scan, node));
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        self.within(type_name(&node.self_ty), |scan| {
            visit::visit_item_impl(scan, node);
        });
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.within(node.sig.ident.to_string(), |scan| {
            visit::visit_impl_item_fn(scan, node);
        });
    }

    fn visit_impl_item_const(&mut self, node: &'ast syn::ImplItemConst) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_impl_item_const(scan, node);
        });
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.within(node.sig.ident.to_string(), |scan| {
            visit::visit_trait_item_fn(scan, node);
        });
    }

    fn visit_trait_item_const(&mut self, node: &'ast syn::TraitItemConst) {
        self.within(node.ident.to_string(), |scan| {
            visit::visit_trait_item_const(scan, node);
        });
    }

    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        // Doc comments are prose, not code.
        if node.path().is_ident("doc") {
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

fn scan_rust(file: &str, source: &str, found: &mut Found) -> Result<(), syn::Error> {
    let parsed = syn::parse_file(source)?;
    LiteralScan {
        file,
        item: Vec::new(),
        found,
    }
    .visit_file(&parsed);
    Ok(())
}

fn scan_lines(file: &str, text: &str, found: &mut Found) {
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || !line_names_the_locked_corpus(trimmed) {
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

/// Scans every tracked file in scope and returns the mentions and the number
/// of files scanned. A symbolic link is never followed: its target is scanned
/// as one line.
fn scan_scope(root: &Path) -> (Found, usize) {
    let mut found = Found::new();
    let files = tracked_files(root);
    for file in &files {
        let path = root.join(file);
        let metadata =
            fs::symlink_metadata(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
        if metadata.file_type().is_symlink() {
            let target = fs::read_link(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
            scan_lines(file, &target.to_string_lossy(), &mut found);
            continue;
        }
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("{file}: {error}"));
        if Path::new(file)
            .extension()
            .is_some_and(|extension| extension == "rs")
        {
            let source = String::from_utf8(bytes)
                .unwrap_or_else(|error| panic!("{file}: not UTF-8: {error}"));
            scan_rust(file, &source, &mut found)
                .unwrap_or_else(|error| panic!("{file}: syn cannot parse it: {error}"));
        } else {
            scan_lines(file, &String::from_utf8_lossy(&bytes), &mut found);
        }
    }
    (found, files.len())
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
