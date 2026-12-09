# Liminal build plan: graph backends, convert, new dialects, workspace, robustness (D1-D5)

Repository: sparse worktree `/mnt/4tb/tmp/liminal-worktrees/build-commonmark`, branch `build/commonmark`, base commit `6641d1f2`.
Paths below are relative to that root unless they start with `/`.

This plan starts from Design 3 ("author-first"), which scored highest overall. It takes the track split and file-ownership discipline from Design 2, and the risk reducers from Design 1: the raw-HTML emphasis fallback, a tree-path oracle, an embed fallback during the transition, and parse-time nesting caps. Every must-fix item from both judgments has been applied. The ones that could be checked against the code were checked:
- `crates/liminal-text` already exists, so the new crate is `liminal-plaintext`.
- `graft` reads `attributes.get("id")` at `crates/liminal-dialect/src/lib.rs:437,504,542`, so `id` must stay.
- The resolve walk is last-wins (`cir lib.rs:498-514`).
- `conformance/tests/*` reference `heldout`, so `cargo test --workspace` and `-p liminal-conformance` are forbidden.
- `canonical_output_is_refused_where_the_dialect_has_none` is at `crates/liminal-cli/tests/compile.rs:57`.
- CI runs `scripts/run_ci_tests.sh host`, `just test-threaded`, `just haq-inventory` and `just haq-canaries` (`.github/workflows/ci.yml:183-192`).

---

## 0. Global rules for every track

- **Forbidden paths.** Never read, list, search, hash or copy anything under `conformance/corpora/heldout/`. Never run `cargo test --workspace`, `cargo test -p liminal-conformance`, `just test-threaded` or `scripts/run_ci_tests.sh` locally; those reach the conformance crate. Run `rg` only over named directories (`crates/ dialects/ examples/ docs/`).
- **Files nobody edits.** `crates/liminal-cli/src/format.rs`, `crates/liminal-format/**` and `crates/liminal-source/src/view.rs` are line-pinned by `crates/liminal-xtask/src/haq.rs`. Leave their `TransactionId::new()` in place. Put new CLI code in new modules.
- **Lints and dependencies.** Clippy `all + pedantic` runs with `-D warnings`, and `missing_docs` applies, so every new `pub` item needs a doc comment. `unsafe_code = forbid`. Add no new external crates. The only external crates allowed are those already in `[workspace.dependencies]`: serde, serde_json, thiserror, uuid, proptest, camino and anyhow (anyhow in binaries only).
- **Builds and commands.** Build with `priority-build cargo …` and put a `timeout` on every command.
- **Determinism.** No `TransactionId::new()`, no `HashMap` iteration and no wall-clock time may reach any output of compile, convert or build. HashMaps are allowed for lookup only.
- **Naming.**
  - Kind and attribute names must satisfy `liminal_hir::is_ident`, which core makes `pub`.
  - No `@` in names.
  - Prose kinds keep today's bare names (`paragraph`, `heading`, …).
  - Dialect-only kinds and attributes are namespaced with `.` (`chess.*`, `org.*`, `data.*`).
  - `liminal.*` attributes are reserved. Only `liminal-dialect` lowering and the pipeline write them.
- **Commits.** Commit and push the track branch often. Each track works in its own worktree under `/mnt/4tb/tmp/liminal-worktrees/` on branch `build/<track>`, created from `build/commonmark` after its dependencies have merged.

---

## 1. Contract and types

### 1.1 Invariants added

- **I1 Reserved attributes.** All are written by lowering or the pipeline, never by a dialect's `form()`.
  - `liminal.shared = Bool(true)` goes on every node made by `Lowering::shared_node`, next to the existing `id = "{name}:{key}"`. `id` stays, because `graft` (lib.rs:437,504,542), `liminal_effect::attach` (lib.rs:315-322) and `Results` subjects all key on it.
  - `liminal.embedded = String(embed_name)` goes on a host node whose `embedded()` region was lowered by a guest dialect. It is set **even when the guest produced zero roots**, because today an empty pgn block still renders STYLE.
    - `Lowering::node` replaces `item.attributes` wholesale at lib.rs:394-399, so the marker must be inserted **after** that assignment.
  - Document node attributes come from `resolve_with`: `liminal.dialect = "commonmark@0.31.2"` and `liminal.path = "notes/a.md"`.
- **I2 Workspace-scoped shared identity.** An item whose effective attributes have `liminal.shared == Bool(true)` and a unique string `id` gets `shared_node_id(id)`. That is UUIDv5 over `b"liminal:shared:v1\0" ++ id`, with no SourceId. Its flags are `DERIVED|HAS_DURABLE_ID` and its grade is Explicit.
  - Other `id` attributes keep `explicit_node_id(source, id)`, so `liminal-format`, `conformance` and old HIR resolve exactly as before.
  - Shared nodes keep their `contains` edge from each document that reaches them. In a merged graph a shared node therefore has one `contains` parent per document, which is what "reached from files X, Y, Z" means.
- **I3 Determinism.**
  - `TransactionId::from_uuid(v5(b"liminal:basis:v1\0" ++ for each sorted (path, hash): path ++ "\0" ++ hash-hex ++ "\0"))`.
  - SourceId comes from `source_name`, a **lexical** root-relative, `/`-separated, `.`/`..`-folded name. It never uses `fs::canonicalize`, because that resolves symlinks and adds `\\?\` on Windows.
- **I4 Depth.**
  - Every parser caps syntactic nesting at `liminal_dialect::limits::MAX_NESTING = 128`. Deeper openers are read as text, and the parser emits one diagnostic: "nesting deeper than 128 levels is read as text".
    - This also bounds the recursive `Drop` of syntax trees, which no iterative walker can fix.
  - Embedding recursion is capped at `MAX_EMBED_DEPTH = 4`.
  - resolve's walk and `GraphView::new` are iterative.
  - `GraphView::new` rejects contains-cycles and contains-depth > `MAX_DEPTH = 768`.
  - With these bounds, renderers, emitters and `Lowering::node` may stay recursive. `Lowering::node` also gets a defensive guard: it stops descending past `4 * MAX_NESTING`.
  - CLI subcommands run on a spawned thread with an 8 MiB stack. Hostile tests run on a **1 MiB** thread (`std::thread::Builder::new().stack_size(1 << 20)`), which simulates the Windows main thread.

### 1.2 `liminal-hir` (crates/liminal-hir/src/schema.rs, lib.rs)

```rust
pub fn is_ident(s: &str) -> bool;                     // was private (schema.rs:791); re-export from lib.rs
pub mod reserved {                                    // new crates/liminal-hir/src/reserved.rs
    pub const SHARED: &str = "liminal.shared";
    pub const EMBEDDED: &str = "liminal.embedded";
    pub const DIALECT: &str = "liminal.dialect";
    pub const PATH: &str = "liminal.path";
    pub const DOCUMENT: &str = "document";
    pub const LITERAL: &str = "literal";
    pub const CONTAINS: &str = "contains";
    pub const LINKS_TO: &str = "liminal.links-to";
    pub fn is_reserved(name: &str) -> bool { name.starts_with("liminal.") }
}
```

### 1.3 `liminal-id`

The existing `TransactionId::from_uuid` is enough. Only `liminal_dialect::pipeline::workspace_basis` mints transactions for new code paths; no other new code may.

### 1.4 `liminal-cir` (crates/liminal-cir/src/lib.rs, new view.rs, new workspace.rs)

```rust
pub fn kind_id(name: &str) -> KindId;                       // was private (:887)
pub fn shared_node_id(spelling: &str) -> NodeId;            // I2
pub fn document_node_id(source: SourceId) -> NodeId;        // = derived_node_id(source,"node-construction",&[])
#[derive(Debug, Clone, Default)]
pub struct ResolveOptions { pub document_attributes: BTreeMap<String, HirValue> }
pub fn resolve_with(hir: &HirDocument, basis: &WorkspaceBasis, options: &ResolveOptions)
    -> Result<ResolvedGraph, ResolveError>;
// resolve(hir, basis) == resolve_with(hir, basis, &ResolveOptions::default()), byte-identical to today.
// New ResolveError variants: Cycle(HirId), TooLarge { visits: usize }.
```

Changes inside resolve:
- **Walk.** Replace the recursive `walk` (:498-514) with an explicit-stack preorder that visits items in exactly the same order as today.
  - **Keep last-wins semantics.** `paths` and `parents` are overwritten when an item is reached again (a DAG), as today, so derived NodeIds for DAG HIR do not change.
  - Detect cycles with an on-path set (the ancestors of the current frame). A cycle is `ResolveError::Cycle`.
  - Bound total visits at `16 * items.len() + 16`. Exceeding it is `TooLarge`, which stops exponential DAG blow-up.
  - Store paths as `(parent_path_slot, index)` and rebuild the `Vec<u32>` only when hashing an id. Ids must stay byte-identical.
- **Contains index.** Replace the O(n²) `position()` (:688-689) with a `HashMap<HirId, u32>` filled in one pass over each item's `children` and over `roots`. It must use **first occurrence**, as `position()` does today. Output must be identical.
- **Shared ids.** Apply the I2 id rule.
- **Document attributes.** The document node's payload attributes are `options.document_attributes`, empty by default.

`view.rs` (`pub mod view`) is the **only** graph read interface:

```rust
pub const MAX_DEPTH: usize = 768;
#[derive(Debug, thiserror::Error)]
pub enum ViewError {
    #[error("node {0} payload is not DerivedPayloadV1: {1}")] Payload(NodeId, String),
    #[error("relation {0} contains index is not a number")] ContainsIndex(RelationId),
    #[error("relation {0} has an endpoint that is not in the graph")] Dangling(RelationId),
    #[error("contains cycle at {0}")] Cycle(NodeId),
    #[error("graph nests deeper than {MAX_DEPTH}")] TooDeep,
}
pub struct GraphView<'g> { /* graph, per-node decoded data parsed ONCE (kind name, attributes, literal),
    index: HashMap<NodeId,u32>, CSR children sorted by (numeric contains index, NodeId) (gaps allowed),
    CSR parents (>1 only for liminal.shared nodes), CSR out/in non-contains relations,
    relation kind names (from payload; "contains"/"reference"/"liminal.links-to" by kind_id),
    documents sorted by (liminal.path, id) */ }
impl<'g> GraphView<'g> {
    pub fn new(graph: &'g DerivedGraph) -> Result<Self, ViewError>;   // iterative; cycle + depth checks
    pub fn graph(&self) -> &'g DerivedGraph;
    pub fn node(&self, id: NodeId) -> Option<NodeRef<'_>>;
    pub fn documents(&self) -> impl ExactSizeIterator<Item = NodeRef<'_>>;
    pub fn document_at(&self, path: &str) -> Option<NodeRef<'_>>;
}
#[derive(Clone, Copy)] pub struct NodeRef<'v> { /* view, index */ }
impl<'v> NodeRef<'v> {
    pub fn id(self) -> NodeId;  pub fn kind(self) -> &'v str;  pub fn is(self, kind: &str) -> bool;
    pub fn attributes(self) -> &'v BTreeMap<String, HirValue>;
    pub fn attr(self, name: &str) -> Option<&'v HirValue>;
    pub fn str_attr(self, name: &str) -> Option<&'v str>;
    pub fn int_attr(self, name: &str) -> Option<i64>;
    pub fn bool_attr(self, name: &str) -> Option<bool>;
    pub fn literal(self) -> Option<&'v str>;           // Some for kind "literal"
    pub fn own_literal(self) -> Option<&'v str>;       // first child if it is a literal (Form::Node{literal})
    pub fn children(self) -> impl DoubleEndedIterator<Item = NodeRef<'v>> + ExactSizeIterator + 'v;
    pub fn contains_index(self, parent: NodeRef<'v>) -> Option<u32>;
    pub fn parent(self) -> Option<NodeRef<'v>>;        // first parent
    pub fn parents(self) -> impl Iterator<Item = NodeRef<'v>> + 'v;
    pub fn document(self) -> Option<NodeRef<'v>>;      // first-parent chain up to kind "document"
    pub fn out(self, kind: &str) -> impl Iterator<Item = RelationRef<'v>> + 'v;
    pub fn incoming(self, kind: &str) -> impl Iterator<Item = RelationRef<'v>> + 'v;
    pub fn is_shared(self) -> bool;                    // liminal.shared == true
    pub fn provenance(self) -> Option<&'v SourceProvenance>;
    pub fn text(self) -> String;                       // iterative concat of descendant literals
}
#[derive(Clone, Copy)] pub struct RelationRef<'v> { /* … */ }
impl<'v> RelationRef<'v> { pub fn id(self) -> RelationId; pub fn kind(self) -> &'v str;
    pub fn source(self) -> NodeRef<'v>; pub fn target(self) -> NodeRef<'v>; }
```

`out` and `incoming` are ordered by `(source node's contains index under its first parent, relation id)`. This is attach order for effect results, so "first evaluation" matches `Results::about`'s first-found result (must-fix). The `DerivedGraph` struct itself is unchanged.

`workspace.rs` (`pub mod workspace`):

```rust
pub struct MergedGraph { pub graph: DerivedGraph, pub conflicts: Vec<MergeConflict> }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeConflict { SharedPayloadDiffers { node: NodeId, kept_source: SourceId } }
/// Inputs in sorted-path order. Nodes: union by id, first payload/provenance wins (conflict if a later
/// payload differs). Relations: union by id. Output re-sorted by id.
pub fn merge(basis: WorkspaceBasis, graphs: Vec<DerivedGraph>) -> MergedGraph;
pub fn workspace_relation_id(kind: &str, source: NodeId, target: NodeId) -> RelationId; // v5 "liminal:ws-relation:v1"
pub fn add_relation(graph: &mut DerivedGraph, kind: &str, source: NodeId, target: NodeId,
                    provenance: SourceProvenance);   // payload None; keeps relations sorted
pub struct DebugSourceV2 { pub holder: JurisdictionKey, pub source: SourceBasis }
pub struct DebugGraphV2 { pub schema_version: u32 /* 2 */, pub basis: WorkspaceBasis,
    pub sources: Vec<DebugSourceV2>, pub nodes: Vec<Node>, pub relations: Vec<Relation>,
    pub provenance: Vec<DebugProvenanceV1> }
pub fn to_debug_v2(graph: &DerivedGraph, sources: Vec<DebugSourceV2>) -> DebugGraphV2;
pub fn validate_debug_graph_v2(value: &DebugGraphV2) -> Result<(), DebugGraphError>; // its OWN validator:
    // every provenance source ∈ sources; one provenance per subject; no dangling endpoints. Never calls v1's.
pub fn serialize_debug_v2(value: &DebugGraphV2) -> Result<Vec<u8>, String>;
```

V1 is untouched, and single-file `--to graph` keeps emitting v1.

### 1.5 `liminal-dialect` (new modules limits.rs, schema.rs, html.rs, emit.rs, pipeline.rs)

Cargo additions are all internal: liminal-cir, liminal-graph, liminal-id, liminal-revision, liminal-source and liminal-jurisdiction (if needed for `JurisdictionKey`), plus the workspace dependencies serde_json and thiserror. There is no cycle, because cir does not depend on dialect.

```rust
// limits.rs
pub const MAX_NESTING: usize = 128;
pub const MAX_EMBED_DEPTH: usize = 4;
pub use liminal_cir::view::MAX_DEPTH;

// schema.rs
pub enum AttrType { Bool, Integer, String, StringList, Any }
pub struct AttrDecl { pub name: &'static str, pub ty: AttrType, pub required: bool }
pub enum Role { Content, Shared, Derived }      // Shared: link targets; Derived: effect results
pub struct KindDecl { pub name: &'static str, pub attributes: &'static [AttrDecl], pub literal: bool,
                      pub role: Role, pub href: Option<&'static str> /* attr holding a URI */ }
pub struct RelationDecl { pub name: &'static str, pub derived: bool }
pub struct ExtensionDecl { pub kind: &'static str, pub attributes: &'static [AttrDecl] }
pub struct Schema { pub id: &'static str, pub kinds: &'static [KindDecl],
    pub relations: &'static [RelationDecl], pub extensions: &'static [ExtensionDecl],
    pub html: &'static dyn HtmlBackend }
/// Undeclared kinds/attrs, wrong types, missing required, non-ident or '@' names. liminal.* ignored.
pub fn check(view: &GraphView<'_>, schemas: &[&Schema]) -> Vec<String>;
/// Every kind name of `schemas` plus reserved names; Err lists 31-bit kind_id collisions.
pub fn check_kind_ids(schemas: &[&Schema]) -> Result<(), Vec<(String, String)>>;

// html.rs
pub trait HtmlBackend: Sync {
    fn node(&self, node: NodeRef<'_>, page: &mut Page<'_>);
    /// Render a run of nodes as a whole document of this schema, or as an embedded region.
    fn region(&self, nodes: &[NodeRef<'_>], page: &mut Page<'_>) { for n in nodes { page.node(*n) } }
}
pub enum Links<'a> { Verbatim, Site { page: &'a str /* this page's output path */ } }
pub struct Page<'a> { pub out: String, /* registry, links, once: BTreeSet<&'static str>, depth */ }
impl<'a> Page<'a> {
    pub fn new(registry: &'a Registry, links: Links<'a>) -> Self;
    pub fn node(&mut self, n: NodeRef<'_>);   // literal → escape; else registry.schema_for_kind → html.node;
                                              // unknown kind → children (counted in `unrendered`)
    pub fn children(&mut self, n: NodeRef<'_>);              // content children only
    pub fn content_children<'v>(&self, n: NodeRef<'v>) -> Vec<NodeRef<'v>>; // skips Role::Shared/Derived
    /// If `host` has liminal.embedded: guest dialect's primary schema .region(children after own literal), true.
    /// Transition fallback (removed in `final`): host has no marker but its info word names a registered
    /// embed dialect → registry.embed(name, literal, &Results::empty()) and record `fallback_used`.
    pub fn region(&mut self, host: NodeRef<'_>) -> bool;
    pub fn href<'s>(&self, link: NodeRef<'_>, destination: &'s str) -> Cow<'s, str>; // Site: follows
                                              // out(LINKS_TO) → relative .html URL + original #fragment
    pub fn once(&mut self, key: &'static str) -> bool;
    pub fn escape_text(&mut self, s: &str);   // delegates to liminal_prose-compatible 4-char escaper
    pub fn finish(self) -> Rendered;
}
pub struct Rendered { pub html: String, pub unrendered: BTreeSet<String>, pub fallback_used: bool }
pub fn render_document(registry: &Registry, doc: NodeRef<'_>, links: Links<'_>) -> Rendered;
    // doc's liminal.dialect → registry.by_id → primary schema .region(content children)

// emit.rs
pub struct Covered { pub kind: &'static str, pub attributes: &'static [&'static str] /* ["*"] = all */ }
pub struct Coverage { pub dialect: &'static str, pub kinds: &'static [Covered] }
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum LossWhat { Kind, Attribute(String), Relation(String), Note(String) }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss { pub node: NodeId, pub kind: String, pub what: LossWhat, pub range: Option<SourceRange> }
pub trait Emitter: Sync {
    fn coverage(&self) -> &'static Coverage;
    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>);  // total: never panics on uncovered kinds
}
pub struct Emission<'a> { pub text: String, /* losses, registry */ }
impl Emission<'_> {
    pub fn lose(&mut self, n: NodeRef<'_>, note: impl Into<String>);
    pub fn content_children<'v>(&self, n: NodeRef<'v>) -> Vec<NodeRef<'v>>;
    pub fn region_text<'v>(&self, host: NodeRef<'v>) -> Option<(&'v str, &'v str)>; // (embed name, literal)
}
/// Iterative walk over content children. Skips Role::Shared/Derived kinds, liminal.shared nodes, guest
/// subtrees under liminal.embedded hosts (the host literal carries them), liminal.* attrs, contains and
/// derived relations. Reports uncovered kinds, uncovered attributes (values "", false, null, [] ignored),
/// non-derived non-contains relations.
pub fn coverage_loss(registry: &Registry, document: NodeRef<'_>, coverage: &Coverage) -> Vec<Loss>;
#[derive(Debug, thiserror::Error)] #[error("{0} has no emitter")] pub struct NoEmitter(pub &'static str);
/// coverage_loss ∪ emitter-reported losses, sorted by (range.start, node, what).
pub fn convert(registry: &Registry, document: NodeRef<'_>, target: &dyn Dialect)
    -> Result<(String, Vec<Loss>), NoEmitter>;
```

The `Dialect` trait gains two methods with defaults, so existing impls compile:

```rust
fn schemas(&self) -> &'static [&'static Schema] { &[] }   // [0] is the primary schema
fn emitter(&self) -> Option<&'static dyn Emitter> { None }
```

Registry additions:
- `set_fallback(&'static dyn Dialect)` and `fallback()`.
- `for_file_name_or_fallback(name) -> Option<(&'static dyn Dialect, bool /*fell back*/)>`. `for_file_name` itself is unchanged.
- `schema_for_kind(&str) -> Option<&'static Schema>`, built in `register` from a BTreeMap and deduplicated by schema id.
  - If two **different** schemas claim one kind, `register` panics. This is a programming error, and it is unit-tested. The `register` signature is unchanged.
- `primary_schema(&dyn Dialect) -> Option<&'static Schema>`.
- `lower_embedded` is capped by `MAX_EMBED_DEPTH`, tracked through a private depth counter. Past the cap it returns `None`.

Lowering changes, in core-contract:
- `shared_node` adds `liminal.shared=true`.
- `node()` sets `liminal.embedded` after the attribute assignment, whenever the guest lowered, even with zero roots.
- `node()` gets a depth guard.
- Replace `guest.roots.contains` in `graft` (:437, :505) with a `HashSet`.
- `Parsed::html`, the `Embed` type and `Registry::embed` stay until `final`.

`pipeline.rs` is the one place every caller goes through (CLI compile, convert, build and all dialect tests):

```rust
/// Lexical: '\\'→'/', strip root prefix if `path` is under `root` (both lexically normalized; relative
/// paths are joined to std::env::current_dir() first, never canonicalized), drop "./", fold "." and "a/..".
pub fn source_name(root: &Utf8Path, path: &Utf8Path) -> String;
pub fn source_basis(name: &str, bytes: &[u8]) -> SourceBasis;            // SourceId::from_name(name)
pub fn workspace_basis<'a>(files: impl IntoIterator<Item = (&'a str, ContentHash)>) -> WorkspaceBasis; // I3
pub struct Lowered { pub parsed: Box<dyn Parsed>, pub hir: HirDocument,
                     pub diagnostics: Vec<Diagnostic>, pub effects: Option<liminal_effect::Attached> }
#[derive(Debug, thiserror::Error)]
pub enum PipelineError { #[error(transparent)] Lower(HirError), #[error(transparent)] Resolve(ResolveError),
                         #[error(transparent)] View(ViewError) }
pub fn lower(registry: &Registry, dialect: &'static dyn Dialect, name: &str, text: &str,
             receipts: Option<(&[Request], &[Receipt])>) -> Result<Lowered, HirError>;
pub fn resolve(dialect: &dyn Dialect, name: &str, hir: &HirDocument, basis: &WorkspaceBasis)
    -> Result<ResolvedGraph, ResolveError>;          // resolve_with {liminal.dialect, liminal.path}
pub fn graph(registry: &Registry, dialect: &'static dyn Dialect, name: &str, text: &str)
    -> Result<ResolvedGraph, PipelineError>;         // one-file convenience, basis = workspace_basis([name])
pub fn html(registry: &Registry, dialect: &'static dyn Dialect, name: &str, text: &str)
    -> Result<Rendered, PipelineError>;              // graph → GraphView → render_document(Verbatim)
```

### 1.6 `liminal-prose` (new crate `crates/liminal-prose`; depends on liminal-dialect and liminal-hir)

- `pub mod kinds`: HEADING="heading", PARAGRAPH, LIST, ITEM, BLOCK_QUOTE, THEMATIC_BREAK, CODE_BLOCK, HTML_BLOCK, SOFT_BREAK, HARD_BREAK, CODE, EMPH, STRONG, LINK, IMAGE, HTML_INLINE, plus the new STRIKE="strike" and UNDERLINE="underline". Text is the bare `literal` kind.
- `pub static PROSE: Schema` (id `prose@1`) has these attributes:
  - `heading{level:Integer req}`
  - `list{ordered:Bool req, tight:Bool req, start:Integer, marker:String}`
  - `code-block{info:String req, fenced:Bool}` with a literal
  - `link{destination:String req, title:String req}` with href=destination
  - `image{…}` likewise
  - `html-block`, `html-inline` and `code`, each with a literal
- `pub fn escape_html(s: &str, out: &mut String)` and `pub fn escape_href(s: &str, out: &mut String)` are moved verbatim from `dialects/commonmark/src/scan.rs:134-160`. CommonMark then imports them, so there is one implementation.
- `pub static PROSE_HTML: ProseHtml` is a byte-exact port of `dialects/commonmark/src/html.rs:34-187` onto `NodeRef`:
  - It keeps the same `cr()` and container logic.
  - A paragraph is tight iff `parent.is(ITEM) && grandparent.bool_attr("tight") == Some(true)`.
  - `<ol start>` is written only when ordered and start != 1.
  - A code-block tries `page.region(node)` first, wrapped in the same `cr()` calls as today's embed branch. Otherwise it uses the first word of `info` plus `own_literal`.
  - A link's href is `page.href(node, destination)` through `escape_href`. An empty title gives no attribute.
  - An image's alt is `node.text()`.
  - `strike` renders as `<del>` and `underline` as `<u>`.

### 1.7 Per-dialect pieces (summary; details in the tracks)

| Dialect id | Crate (package) | Schemas | Emitter covers |
|---|---|---|---|
| `commonmark@0.31.2` | dialects/commonmark (liminal-commonmark) | [PROSE] | every prose kind except strike and underline |
| `chess.pgn@1`, `chess.fen@1` | dialects/chess (liminal-chess) | [CHESS] | PGN: game/tag/line/move/nag/comment/result. FEN: record{fen, legal, operations}. escape and unknown are loss. |
| `text@1` | dialects/plaintext (**liminal-plaintext**; `liminal-text` is taken) | [PROSE] | paragraph, literal, soft-break, hard-break |
| `org@0.1` | dialects/org (liminal-org) | [PROSE, ORG] | prose except html-block, html-inline, image, list.marker, code-block.fenced; plus org.* |
| `json@rfc8259`, `csv@rfc4180` | dialects/data (liminal-data) | [DATA] | JSON: all. CSV: array/object/member/string. Number, bool and null are Kind loss; non-tabular shape is a Note loss. |

CHESS (`chess@1`):
- Content kinds: chess.game/tag/line/move/nag/comment/escape/unknown/result/record.
- `chess.position` has Role::Shared and `chess.evaluation` has Role::Derived, with attributes `AttrType::Any`.
- Relations starts-from, position-after, describes and evaluates are all `derived`.

DATA (`data@1`): data.object, data.member{key}, data.array, data.string (literal), data.number (literal = lexeme, because HirValue has no float), data.bool{value}, data.null.

ORG (`org@0.1`): it adds `ExtensionDecl{heading: [org.todo String, org.tags StringList]}` and uses the PROSE kinds strike and underline. Its html backend delegates to `PROSE_HTML`.

---

## 2. Per-deliverable approach and test bar

### D1: Backends read the graph
- Approach:
  - `lim compile F --to html` runs `pipeline::lower` (with attach when `--receipts`), then `pipeline::resolve`, then `GraphView::new`, then `render_document(Links::Verbatim)`.
  - The diagnostics still come from `Results::new(requests, receipts)`, exactly as today, so the stale/recorded wording and counts in `tests/compile.rs:159-227` stay unchanged (must-fix). The Results value is no longer used for HTML.
  - **Transition fallback** (graft from Design 1): if the chosen dialect has `schemas().is_empty()`, the CLI uses `parsed.html` instead. `final` adds a test that forbids this for every registered dialect.
- Chess on the graph:
  - Pgn and Fen `region()` emits STYLE and then the games/records. STYLE stays once per region, which keeps today's bytes for mixed documents.
  - `final_fen`: for each `chess.line` child, take the last `chess.move` child. Its `fen` attribute is the board, and no `fen` means unplayed, which clears the board as `Some(None)` does today. With no moves, use `start`.
  - Evaluation: find the position via `last_move.out("chess.position-after")`, `game.out("chess.starts-from")` or `record.out("chess.describes")`. Then take the first `incoming("chess.evaluates")` source (ordered by contains index, which is attach order).
  - `score_text` and `line_text` are rebuilt from the flattened keys `score.cp|score.mate|pov|engine|depth|best|pv|runner|gap`. They use the **full** FEN of the move/game/record, never the 4-field shared key.
- Test bar:
  - `dialects/commonmark/tests/graph.rs`: 652/652 through `pipeline::html`, byte-identical to the spec. It prints failing example numbers before asserting.
  - Graph variants of `truncated_and_spliced` and `repository_examples`. `schema::check` is empty for all 652.
  - `check_kind_ids` across every registered schema.
  - Graph HTML == tree HTML for examples/chess/*, examples/mixed/chess-note.md and every game in dialects/chess/tests/games.rs, with and without receipts (2 receipts for one subject included).
  - Golden: `crates/liminal-cli/tests/golden/<example path>.html` for every file in examples/, generated by the **pre-change** binary at 6641d1f2. `lim compile` must stay byte-identical. `examples/commonmark/hello.html` is the golden for hello.md.
  - Every existing assertion in `crates/liminal-cli/tests/compile.rs` stays unchanged.
  - `Rendered.fallback_used == false` on all 652 and on all examples.

### D2: Convert
- Approach:
  - `lim convert FILE --to DIALECT [--dialect FROM] [--accept-loss] [-o PATH]` goes through `pipeline`, then `GraphView`, then `liminal_dialect::emit::convert`.
  - Losses are printed to stderr as `path:line:col: <kind>[.<attr>] is not carried by <dialect>` (Note: `… : <note>`). They are grouped and sorted, with a summary of counts per (kind, attr).
  - When there is loss and no `--accept-loss`, the command exits 2. Otherwise output goes to stdout, or to `-o` via temp file plus rename.
  - In `final`, `--to canonical` becomes "convert to own dialect; refuse if any loss".
- Loss is relative to the graph. Spellings that never reach the graph are out of scope, and the README says so: CM reference definitions, ATX vs setext, fence char, `*` vs `_`, entities and backslash escapes, autolink vs inline link, and the hard-break form.
- Laws, one test per owning track:
  - **L1 CommonMark** (`dialects/commonmark/tests/roundtrip.rs`), for all 652:
    - `coverage_loss == []`;
    - `html(G(emit(G(md)))) == example.html`;
    - `emit(G(emit(G(md)))) == emit(G(md))`;
    - a proptest (256 cases, markdown-ish alphabet, ≤ 2 KB) checks `html(md) == html(emit(G(md)))`.
  - **L2 Chess** (`dialects/chess/tests/graph.rs`), for examples/chess plus games.rs plus 256 proptest games (random legal play from the start through `rules.rs`, with comments, NAGs and variations):
    - `emit_pgn(G(x)) == Parsed::canonical(x)`;
    - `emit(G(emit(G(x)))) == emit(G(x))`;
    - the shared-position id sets of G(x) and G(emit(G(x))) are equal;
    - FEN likewise.
  - **L3 md↔org** (`dialects/org/tests/md_org.rs`):
    - for each spec example with `convert(md→org).losses.is_empty()`, `html(G_org(emit_org(G_md(md)))) == example.html`;
    - the lossless count N is **measured** once and pinned as `const LOSSLESS_MIN: usize = <measured>`, and it may never decrease (no guessed threshold);
    - `html(G_org(x)) == html(G_md(emit_md(G_org(x))))` over the org corpus.
  - **L4 data** (`dialects/data/tests/data.rs`):
    - csv→json→csv == canonical csv;
    - json (array of flat string objects)→csv→json == canonical json;
    - json with numbers→csv is refused unless loss is accepted.
  - **L5 text**: `emit(G(x)) == normalize(x)`, where normalize means LF, trailing spaces trimmed and blank-line runs collapsed. Emit is idempotent. For arbitrary strings, `html(txt) == html(G_md(emit_md(G_txt(x))))`, checked in `final`.

### D3: New dialects
- `text@1`, also the fallback. Unknown extensions and extensionless files compile as text@1 with the diagnostic `"{path}: no dialect claims this file; read as text@1"`.
- `org@0.1`:
  - Headings are lowered **flat**, like CM.
  - Lists `-`, `+`, `1.`, `1)` nest by indent. They are tight unless a blank line separates items.
  - `*b*`, `/i/`, `=v=`, `~c~`, `_u_`, `+s+`.
  - `[[url][desc]]` and `[[url]]` become `link{destination: normalize_uri(url), title: ""}`.
  - `#+BEGIN_SRC lang` becomes `code-block{info: lang, fenced: true}` with `embedded()`, so pgn and fen embed.
  - `#+BEGIN_QUOTE` becomes block-quote, and `-----` a thematic break.
  - **Escapes (must-fix).** Standard Org has no backslash escape. The subset defines an escape table, `org::ESCAPES`, of Org entities from `org-entities.el`.
    - The implementer must verify each name exists there. Expected candidates are `\ast{}`, `\lbrack{}`, `\rbrack{}`, `\tilde{}`, `\vert{}` and `\under{}`.
    - Any character without an entity is written as the subset extension `\x{HH}` (two hex digits, ASCII only). The parser decodes it, and the README documents it as a liminal-subset extension.
    - The writer escapes every literal `*`, `/`, `=`, `~`, `+` and `_` that could open or close markup, `[[`, a line-leading `*`, `#+` or `-` followed by a space, and a digit run followed by `.`/`)` and a space.
    - The parser decodes exactly the same table.
- `json@rfc8259` and `csv@rfc4180`. Both parsers are hand-written and keep spans; serde_json is not used because it loses spans and lexemes.
  - JSON is strict, depth-capped, keeps duplicate keys in order, and reports diagnostics with recovery.
  - CSV follows RFC 4180. The header row gives keys, and ragged rows produce a diagnostic. Extra cells get the key `column N`.
  - HTML: an array of uniform flat objects becomes a `<table>`, anything else nested `<dl>`/`<ol>`.

### D4: Workspace
- `lim build DIR --out SITE [--receipts FILE]` (`crates/liminal-cli/src/build.rs`):
  1. Walk DIR iteratively in sorted relative-path byte order. Skip dot-directories, `target` and SITE when it is inside DIR. Do not follow symlinks.
  2. UTF-8 files become pages, with the dialect from `for_file_name_or_fallback`. Non-UTF-8 files are copied verbatim as assets.
  3. Build one `workspace_basis` over all pages.
  4. Per page, run `pipeline::lower` and `pipeline::resolve` against that basis, then `workspace::merge`.
  5. Links pass:
     - for every node whose kind declares `href`, take the destination;
     - skip it if it has a scheme (`^[A-Za-z][A-Za-z0-9+.-]*:`) or starts with `//`;
     - strip `?…` and `#…` and percent-decode with a small local decoder;
     - resolve it lexically against the page's directory, with a leading `/` meaning DIR, and refuse it if it escapes the root;
     - if it names a page, call `add_relation(LINKS_TO, link, document_node_id(target))`; otherwise produce the diagnostic `path:line:col: broken local link to X`.
  6. Build a `GraphView` over the merged graph.
  7. Each page goes to `SITE/<rel path with extension replaced by .html>`. If two sources map to the same output, that is an error naming both.
     - The page is a minimal HTML5 frame. `<title>` is the text of the first heading, else the path.
     - It has a nav link to `index.html`, then `render_document(Links::Site{page})`.
     - `<nav class="liminal-backlinks">` lists the documents of `incoming(LINKS_TO)` link nodes, deduplicated and sorted by path, with relative hrefs.
     - `<section class="liminal-shared">` lists, for each shared node this document contains that also has other document parents, those documents.
  8. `index.html` lists pages sorted by path (path, dialect, title) and "Shared across files": shared nodes with ≥ 2 document parents, by `id` spelling.
  9. `graph.json` is written with `serialize_debug_v2`.
  10. Refuse when SITE exists, is non-empty and lacks a `.liminal-site` marker. Otherwise clear SITE, write the marker, and write every file in sorted order with LF line endings and no timestamps.
- `examples/site/` contains:
  - `index.md`, linking `notes/opening.md` and `games/opera.pgn`;
  - `notes/opening.md`, with a pgn fence of the Opera game reaching the mate position and a link back to `../index.md`;
  - `games/opera.pgn`;
  - `positions/mate.fen`, with the same final position;
  - `readme.txt`.

  The mate position therefore has **3** document parents: opening.md, opera.pgn and mate.fen (must-fix: not 4, and the fen is in a .fen file, not .org, so the track does not depend on org).
- Test bar (`crates/liminal-cli/tests/build.rs`):
  - one `chess.position` node for the mate key, with `contains` parents in exactly 3 documents;
  - `liminal.links-to` relations for each local link;
  - a backlinks entry in opening.html and in index.html with correct relative hrefs;
  - `.md` hrefs rewritten to `.html`;
  - a broken link gives a diagnostic;
  - index lists every page and the shared position;
  - `validate_debug_graph_v2` passes on graph.json;
  - two builds, plus one with an absolute DIR from a different cwd, give byte-identical trees (every file compared);
  - writing into a non-empty unmarked dir is refused.

### D5: Robustness
- Parser caps (I4):
  - CM `blocks.rs` opens no block quote or list item at container depth ≥ MAX_NESTING; the rest of the line becomes paragraph text.
  - CM `inlines.rs` keeps delimiters/brackets beyond 128 nested levels literal.
  - PGN `(` beyond 128 gives a diagnostic, and the rest of that variation is read as unknown text.
  - Org lists and quotes are capped, and so is JSON.
- Already-reproduced overflows that must exit 0 (debug build) on `--to html|tree|hir|graph`:
  - `'>'*50000+' a'`;
  - `'- '*20000+'a'`;
  - 20000 nested emphasis;
  - a PGN of 30000 nested `(`.
- Per-dialect `tests/hostile.rs` runs the whole pipeline (parse, outline, lower, resolve, view, html, emit) on a 1 MiB thread. Inputs:
  - 100 000-deep nesting per construct;
  - a 1 MB single line;
  - NUL/CRLF/lone-CR mixes;
  - every char-boundary truncation of the examples.

  It asserts no panic, identical output on two runs, and diagnostic ranges in bounds.
- A proptest per dialect: 256 cases, syntax alphabet, ≤ 2 KB, checking no panic and determinism.
- cir unit tests:
  - a 1 000 000-long HIR child chain resolves;
  - `GraphView::new` returns `TooDeep` on it;
  - a cyclic HIR returns `Cycle`;
  - a DAG HIR gives the same ids as the old recursive walk (golden ids computed before the change);
  - a wide parent (100k children) resolves in under 2 s.

### D6 notes (not delivered here; record blockers)
- Windows: lexical `source_name` normalizes `\`; tests compare `/`-names only; hostile tests use 1 MiB stacks. Add `.gitattributes eol=lf` for examples and test data if CI shows CRLF diffs.
- The HAQ pins are untouched. No new external crates means cargo-deny `bans`, `licenses` and `sources` are unaffected.
- Recorded by `final` (deviation from its done_when): `cargo deny check` fails on `advisories`, and `RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps` fails in `liminal-conformance`. Both failures were present at the base commit 6641d1f2 and are outside every track's files. The advisories are against external crate versions that `Cargo.lock` already held at the base (serde_json, zstd, zstd-safe, zstd-sys; pin-project-lite is yanked). The rustdoc errors are four links to private items in the doc comment of `run` in `conformance/src/pipeline.rs`, which is unchanged since the base. With `--exclude liminal-conformance` the rustdoc command exits 0. The README lists both under "What is not done".

---

## 3. Tracks

All `done_when` commands run from the track worktree root. `T` is short for `timeout 2400 priority-build`.

Ownership transfers are explicit (→). A file passes only after the earlier track has merged, and no other track may edit it meanwhile.

### Track `core-contract` (lands first; depends on nothing)

**Owns:**
- `Cargo.toml` (workspace dependencies for liminal-prose, liminal-plaintext, liminal-org, liminal-data);
- `crates/liminal-hir/src/{schema.rs,lib.rs,reserved.rs}`;
- `crates/liminal-cir/{Cargo.toml,src/lib.rs,src/view.rs,src/workspace.rs}` (→ `workspace` afterwards);
- `crates/liminal-dialect/**` (→ `core-render`);
- `crates/liminal-effect/src/lib.rs`;
- `crates/liminal-prose/**` (→ `core-render`);
- `dialects/plaintext/**` (→ `plaintext`), `dialects/org/**` (→ `org`), `dialects/data/**` (→ `data`), all as stubs;
- `crates/liminal-cli/{Cargo.toml,src/compile.rs,src/main.rs,src/lib.rs,src/convert.rs,src/build.rs}` (→ `core-render`);
- `crates/liminal-cli/tests/golden/**` and `crates/liminal-cli/tests/determinism.rs`;
- `dialects/commonmark/{Cargo.toml,src/lib.rs,src/lower.rs,src/scan.rs}` and `dialects/chess/Cargo.toml` (→ `core-render`).

**Work:**
1. **Goldens first, before any code change.** With the existing `target/debug/lim` built at 6641d1f2, write `lim compile F --to html` for every file in `examples/` to `crates/liminal-cli/tests/golden/<path>.html`.
   - Also write the `--to graph` output for examples/commonmark/hello.md and examples/mixed/chess-note.md with the `basis.transaction` field stripped, and the node and relation id lists, to `golden/ids/*.txt`. These prove that ids do not change for non-shared nodes.
   - Write a DAG-HIR id golden via a small test using the old `resolve`.
   - Commit.
2. hir: make `is_ident` pub; add `reserved`.
3. cir:
   - make `kind_id` pub;
   - add `shared_node_id`, `document_node_id`, `ResolveOptions`/`resolve_with` and the I2 id rule;
   - make the walk iterative with last-wins semantics, the on-path cycle check and the visit budget;
   - add the first-occurrence contains map;
   - write `view.rs` and `workspace.rs` exactly as in §1.4, with unit tests for each.
4. dialect:
   - add limits.rs, schema.rs, html.rs, emit.rs and pipeline.rs;
   - add `Dialect::{schemas, emitter}`;
   - add the Registry additions;
   - add the lowering markers, depth guard, HashSet in graft and embed depth cap.
5. effect: leave `attach` as it is. Role comes from the schema. Add `Results::empty()` if absent.
6. prose: add the kinds, `PROSE`, the escapes moved from CM `scan.rs` (CM re-imports them) and a `PROSE_HTML` port.
   - CommonMark gets `schemas() = &[&PROSE]`, and `lower.rs` uses the `liminal_prose::kinds` constants.
   - The CLI html path is **not** switched in this track.
7. Stub crates, each with its final id and extensions and a parse that returns an empty document with no diagnostics:
   - `liminal-plaintext` (dialects/plaintext, `text@1`, txt/text);
   - `liminal-org` (`org@0.1`, org);
   - `liminal-data` (`json@rfc8259` json, `csv@rfc4180` csv).

   Stubs return `schemas() = &[]`, so the transition fallback applies. Register all of them in `compile.rs::dialects()` and `set_fallback(&Text)`. `choose_dialect` uses `for_file_name_or_fallback` and adds the fallback diagnostic.
8. CLI determinism:
   - `--to hir|graph` use `pipeline::{source_name, workspace_basis, lower, resolve}`. The root for `source_name` is the global `--workspace`, default ".".
   - `main.rs` runs commands on an 8 MiB thread.
   - Add `Convert` and `Build` clap subcommands with their final arguments. They call `convert::convert_file` and `build::build_site` stubs that return `bail!("lim convert is not built yet")` and the build equivalent.
   - Signatures:
     - `pub fn convert_file(path:&Utf8Path,to:&str,from:Option<&str>,accept_loss:bool)->Result<Converted>`
     - `pub struct Converted{pub output:Vec<u8>,pub losses:Vec<String>,pub diagnostics:Vec<String>,pub refused:bool}`
     - `pub fn build_site(options:&BuildOptions)->Result<Built>`
     - `pub struct BuildOptions{pub root:Utf8PathBuf,pub out:Utf8PathBuf,pub receipts:Option<Utf8PathBuf>}`
     - `pub struct Built{pub pages:Vec<Utf8PathBuf>,pub assets:Vec<Utf8PathBuf>,pub diagnostics:Vec<String>,pub graph:liminal_cir::DerivedGraph}`
9. Tests:
   - `dialects/commonmark/tests/graph.rs` (652 through `pipeline::html`, `schema::check`, `check_kind_ids`);
   - cir unit tests (§D5);
   - `crates/liminal-cli/tests/determinism.rs`: `--to graph` of chess-note.md is byte-identical across two runs and across `examples/mixed/chess-note.md`, `./examples/mixed/chess-note.md` and the absolute path; ids of non-shared nodes equal the goldens;
   - a unit test that HIR without `liminal.*` resolves to the same ids as the goldens.

**done_when:**
```
T cargo test -p liminal-hir -p liminal-graph -p liminal-cir -p liminal-dialect -p liminal-effect -p liminal-prose -p liminal-commonmark -p liminal-chess -p liminal-plaintext -p liminal-org -p liminal-data -p liminal-cli
T cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
RUSTDOCFLAGS=-Dwarnings T cargo doc --no-deps -p liminal-cir -p liminal-dialect -p liminal-prose -p liminal-hir
target/debug/lim dialects | grep -c @   # prints 7
for f in $(cd examples && find . -type f \( -name '*.md' -o -name '*.pgn' -o -name '*.fen' \)); do target/debug/lim compile examples/$f --to html | cmp - crates/liminal-cli/tests/golden/$f.html || echo FAIL $f; done   # no FAIL
target/debug/lim compile examples/mixed/chess-note.md --to graph > /mnt/4tb/tmp/liminal-build-plan/a.json && target/debug/lim compile ./examples/mixed/chess-note.md --to graph | cmp - /mnt/4tb/tmp/liminal-build-plan/a.json && rm /mnt/4tb/tmp/liminal-build-plan/a.json
```
The `cargo test` run must include 652/652 in tests/graph.rs and the existing spec.rs.

### Track `core-render` (depends on core-contract)

**Owns** (handed over from core-contract):
- `crates/liminal-dialect/**` (→ `final`);
- `crates/liminal-prose/**` (→ `commonmark`);
- `crates/liminal-cli/src/{compile.rs,main.rs,lib.rs}` and `crates/liminal-cli/tests/compile.rs` (→ `convert-cli`);
- `dialects/chess/{Cargo.toml,src/lib.rs,src/graph_render.rs}` (→ `chess`);
- `dialects/commonmark/{src/lib.rs,src/lower.rs,src/scan.rs,Cargo.toml}` (→ `commonmark`).

**Work:**
1. Write the CHESS schema and `graph_render.rs` (ChessHtml) as described in §D1. Pgn and Fen return `[&CHESS]`.
2. Switch the CLI `--to html` to the graph path (§D1) with the transition fallback. Diagnostics still come from `Results::new`.
3. Write `dialects/chess/tests/graph_html.rs`: graph HTML == tree HTML for examples and games.rs, with and without receipts, including two receipts for one subject. Fix any drift in PROSE_HTML or ChessHtml.
4. Test that `Rendered.fallback_used` is false on all examples and on the 652.

**done_when:**
```
T cargo test -p liminal-dialect -p liminal-prose -p liminal-commonmark -p liminal-chess -p liminal-cli
T cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check
(the golden cmp loop from core-contract prints no FAIL)
```

**After core-render merges, these tracks run in parallel.**

### Track `commonmark` (depends on core-render)

**Owns:**
- `dialects/commonmark/src/{blocks.rs,inlines.rs,emit.rs,lib.rs,lower.rs,scan.rs,html.rs}`;
- `dialects/commonmark/tests/{spec.rs,graph.rs,roundtrip.rs,hostile.rs}`;
- `crates/liminal-prose/**`.

The parser caps live here, not in a separate robustness track, so the round trip is verified against the capped parser (must-fix).

**Work:**
1. Caps (§D5) with one diagnostic each, reported by `Parsed::diagnostics`.
2. `emit.rs`: `CommonMarkEmitter`, returned by `Dialect::emitter`. It covers all PROSE kinds except strike and underline: `heading.level`; `list.{ordered,tight,start,marker}`; `code-block.{info,fenced}`; `link`/`image.{destination,title}`. It is written for HTML equivalence on reparse, not source fidelity.
   - **Container prefix stack.** Prefixes (`> ` and item indentation by the marker width) are applied to **every** emitted line. That includes the embedded newlines of html-block, html-inline and code literals.
     - Blank lines inside a block quote are written as `>`, never empty, because `> a\n\n> b` would make two quotes.
   - **Blocks.** Blocks are separated by a blank line, except between items of a tight list and between blocks inside a tight item.
   - **Headings and breaks.** Headings are ATX. Thematic breaks are written `***` (with `* * *` when the previous list used `*`), never `---`, because `---` under paragraph text becomes a setext heading.
   - **Code.** Code blocks are always fenced with backticks: a fence one longer than the longest backtick run, minimum 3. If the info contains a backtick, use `~~~`. Backslash-escape every ASCII punctuation character in the info string.
   - **Lists.**
     - Bullet lists use the stored marker. Adjacent sibling lists alternate `-`/`*` (or `.`/`)` for ordered lists), so they do not merge.
     - Ordered lists write `start` on the first item and then increment.
     - An empty item is written as the marker alone.
   - **Text.**
     - Backslash-escape every ASCII punctuation character.
     - Write a space or tab at a line start or end as `&#32;` / `&#9;`, CR as `&#13;`, and NUL as U+FFFD.
     - A digit run that could start an ordered item is broken by escaping the following `.` or `)`.
   - **Code spans.** Use a fence longer than the longest internal run. Pad with one space when the content starts or ends with a backtick, or starts and ends with a space and is not all spaces.
   - **Links and images.** Write `[…](<dest> "title")`. Backslash-escape all punctuation in dest and title. Dest is already percent-encoded, and `normalize_uri` is idempotent. A dest containing a newline or `<`/`>` gives a `lose` note.
   - **Emphasis** (grafted from Design 1). Use `*`/`**` or `_`/`__`, chosen by a local flanking check against the previous and next emitted characters. If neither delimiter is valid, emit raw `<em>…</em>` / `<strong>…</strong>`, which renders to the same bytes.
   - **Raw HTML and breaks.** html-block is written verbatim, followed by a blank line. html-inline is written verbatim. A hard break is written as backslash-newline, a soft break as a newline.
3. `roundtrip.rs` (L1) and `hostile.rs` (§D5, 1 MiB thread).

**done_when:**
```
T cargo test -p liminal-commonmark -p liminal-prose      # spec 652, graph 652, roundtrip 652 + idempotent + proptest, hostile
T cargo clippy -p liminal-commonmark -p liminal-prose --all-targets -- -D warnings
python3 -c "print('>'*50000+' a')" > /mnt/4tb/tmp/liminal-build-plan/deep.md && for t in html tree hir graph; do timeout 60 target/debug/lim compile /mnt/4tb/tmp/liminal-build-plan/deep.md --to $t >/dev/null || echo FAIL $t; done; rm /mnt/4tb/tmp/liminal-build-plan/deep.md   # no FAIL (rebuild lim first)
```
The same check applies to `- `×20000 and 20000 nested `*`.

### Track `chess` (depends on core-render)

**Owns:**
- `dialects/chess/src/{pgn.rs,fen.rs,render.rs,rules.rs,lib.rs,graph_render.rs,emit.rs}`;
- `dialects/chess/tests/{games.rs,graph_html.rs,graph.rs,hostile.rs}`.

**Work:**
1. Cap the PGN variation depth. Bound `render::outline` and `line_tokens` recursion by the cap.
2. Write `emit.rs` with PGN and FEN emitters (§1.7). PGN movetext numbering is ported from `render.rs` `canonical()` (:400-480).
3. Write `graph.rs` (L2, including the proptest) and `hostile.rs` (`(`×100000, deep `{` comments, a 1 MB move list, on a 1 MiB thread).

**done_when:**
```
T cargo test -p liminal-chess && T cargo clippy -p liminal-chess --all-targets -- -D warnings
T cargo test -p liminal-cli --test compile          # incl. stockfish round trip when present
python3 -c "print('1. e4 '+'('*30000)" > /mnt/4tb/tmp/liminal-build-plan/deep.pgn && for t in html tree hir graph; do timeout 60 target/debug/lim compile /mnt/4tb/tmp/liminal-build-plan/deep.pgn --to $t >/dev/null || echo FAIL $t; done; rm /mnt/4tb/tmp/liminal-build-plan/deep.pgn
```

### Track `plaintext` (depends on core-render)

**Owns:** `dialects/plaintext/**`, `examples/text/readme.txt`.

**Work:**
- Write `text@1`. Blank-line-separated blocks become `paragraph[literal, soft-break, literal…]`, with CRLF and lone CR normalized and NUL turned into U+FFFD. Its schemas are `[&PROSE]`, so it has no HTML code.
- Write the emitter (§1.7). Headings and lists are flattened to text with a `lose` note.
- Tests:
  - L5 law;
  - `<p>` HTML;
  - hello.md→text reports heading, list and link losses;
  - `schema::check`;
  - hostile (a 10 MB line, 1M blank lines, on a 1 MiB thread);
  - proptest.

**done_when:**
```
T cargo test -p liminal-plaintext && T cargo clippy -p liminal-plaintext --all-targets -- -D warnings
printf 'a\nb\n\nc\n' > /mnt/4tb/tmp/liminal-build-plan/x.xyz && target/debug/lim compile /mnt/4tb/tmp/liminal-build-plan/x.xyz --to html; echo $?; rm /mnt/4tb/tmp/liminal-build-plan/x.xyz   # 0, <p>a\nb</p>\n<p>c</p>, fallback diagnostic on stderr
```

### Track `org` (depends on core-render; `md_org.rs` also needs `commonmark` merged, so run that test last and rebase before the final check)

**Owns:** `dialects/org/**` (parse.rs, emit.rs, lib.rs, tests/{org.rs,md_org.rs,hostile.rs}, tests/data/*.org), `examples/org/notes.org`.

**Work:**
- Write the parser and SyntaxNode (§D3) with nesting caps.
- Write the ORG schema and the escape table `org::ESCAPES` (§D3), verifying entity names against org-entities.el.
- Write the Org emitter.
- Tests:
  - notes.org (with a pgn src block) renders a board through the graph;
  - org→G→org→G HTML is stable;
  - canonical is idempotent;
  - L3 with the measured, pinned `LOSSLESS_MIN`;
  - hostile and proptest;
  - `schema::check` on the corpus.

**done_when:**
```
T cargo test -p liminal-org && T cargo clippy -p liminal-org --all-targets -- -D warnings
target/debug/lim compile examples/org/notes.org --to html | grep -c 'class="chess-board'   # ≥1 (rebuild lim)
```

### Track `data` (depends on core-render)

**Owns:** `dialects/data/**`, `examples/data/people.csv`, `examples/data/people.json`.

**Work:**
- Write the DATA schema and its HTML backend.
- Write the JSON and CSV parsers (§D3) and the emitters (§1.7).
- Tests:
  - L4;
  - an HTML table golden for people.csv;
  - hostile (`[`×100000, an unterminated quote 1 MB long, a 10 MB string, on a 1 MiB thread);
  - proptest.

**done_when:**
```
T cargo test -p liminal-data && T cargo clippy -p liminal-data --all-targets -- -D warnings
python3 -c "print('['*100000)" > /mnt/4tb/tmp/liminal-build-plan/deep.json && timeout 60 target/debug/lim compile /mnt/4tb/tmp/liminal-build-plan/deep.json --to graph >/dev/null; echo $?; rm /mnt/4tb/tmp/liminal-build-plan/deep.json   # 0
```

### Track `convert-cli` (depends on core-render)

**Owns:** `crates/liminal-cli/src/convert.rs` and `crates/liminal-cli/tests/convert.rs`. `crates/liminal-cli/src/{main.rs,lib.rs}` pass here and then → `final`.

**Work:**
- Implement `convert_file` and the CLI behaviour (§D2).
- Tests are **gated on `emitter().is_some()`**, so they pass before and after the emitter tracks land:
  - md→commonmark has zero loss, when the CM emitter exists;
  - pgn→commonmark is refused with exit 2 and a listing of chess kinds with `line:col`, and succeeds with `--accept-loss`;
  - an unknown target gives a clear error;
  - output is byte-identical across runs and path spellings;
  - stdout vs `-o` behave as specified.

**done_when:**
```
T cargo test -p liminal-cli --test convert && T cargo clippy -p liminal-cli --all-targets -- -D warnings
```

### Track `workspace` (depends on core-render)

**Owns:**
- `crates/liminal-cir/src/{lib.rs,view.rs,workspace.rs}` (no other track touches cir after core-contract);
- `crates/liminal-cli/src/build.rs`;
- `crates/liminal-cli/tests/build.rs`;
- `examples/site/**`.

**Work:** implement §D4. `Built.graph` exposes the merged graph to tests.

**done_when:**
```
T cargo test -p liminal-cir && T cargo test -p liminal-cli --test build
T cargo clippy -p liminal-cli -p liminal-cir --all-targets -- -D warnings
target/debug/lim build examples/site --out /mnt/4tb/tmp/liminal-build-plan/site1 && (cd /tmp && /mnt/4tb/tmp/liminal-worktrees/build-commonmark/target/debug/lim build /mnt/4tb/tmp/liminal-worktrees/build-commonmark/examples/site --out /mnt/4tb/tmp/liminal-build-plan/site2) && diff -r /mnt/4tb/tmp/liminal-build-plan/site1 /mnt/4tb/tmp/liminal-build-plan/site2 && /usr/bin/rm -r /mnt/4tb/tmp/liminal-build-plan/site1 /mnt/4tb/tmp/liminal-build-plan/site2
```
(Adjust the worktree path to the track's own worktree.)

### Track `final` (depends on all of the above)

**Owns:**
- `crates/liminal-dialect/**`;
- `crates/liminal-cli/src/{compile.rs,main.rs,lib.rs}` and `crates/liminal-cli/tests/{compile.rs,laws.rs,hostile.rs}`;
- `dialects/commonmark/src/html.rs` and `dialects/commonmark/tests/spec.rs`;
- `dialects/chess/src/render.rs`;
- `README.md` and `docs/**` (if needed).

**Work:**
1. Switch `--to canonical` to "convert to own dialect, refuse on loss". Update `canonical_output_is_refused_where_the_dialect_has_none` (tests/compile.rs:57): CommonMark canonical now succeeds, and a dialect without an emitter is still refused. This track is the one that changes that test (must-fix).
2. Remove the syntax-tree HTML path: `Parsed::html`, `Embed`, `Registry::embed`, the `Page::region` fallback and the CLI `parsed.html` fallback.
   - Keep CM `to_html` (tree) only under `#[cfg(test)]` as an oracle in spec.rs, or delete it once graph.rs covers it.
   - Chess `render.rs` keeps the outline, canonical and requests helpers only.
3. `laws.rs`:
   - every registered dialect has non-empty `schemas()` and `Some(emitter)`;
   - `check_kind_ids` over the registry;
   - md→org→md HTML on the lossless subset;
   - org→md→org canonical;
   - txt→md HTML for arbitrary strings (proptest);
   - csv↔json end to end through `convert_file`.
4. `hostile.rs`: for every registered dialect and an unknown extension, run deep and garbage inputs through `compile_file` for every `--to` value and through `convert_file` to every emitter with accept_loss, on a 1 MiB thread. Check no panic and identical output across two runs.
5. README, in a plain register:
   - the pipeline;
   - the dialect-author checklist (parser; `form`/`links`/`embedded`; `schemas`; optional emitter with Coverage);
   - the dialect list;
   - `lim convert` and the loss policy, including what never reaches the graph;
   - `lim build`;
   - determinism;
   - the nesting limit of 128;
   - the Org escape table.

   Record the D6 blockers in it.

**done_when:**
```
T cargo test -p liminal-hir -p liminal-graph -p liminal-cir -p liminal-dialect -p liminal-effect -p liminal-prose -p liminal-commonmark -p liminal-chess -p liminal-plaintext -p liminal-org -p liminal-data -p liminal-cli -p liminal-format -p liminal-source -p liminal-revision -p liminal-id
T cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
RUSTDOCFLAGS=-Dwarnings T cargo doc --workspace --no-deps
timeout 600 cargo deny check            # if cargo-deny is installed; else note it
T cargo run -q -p liminal-xtask -- haq baseline prepare   # HAQ pins untouched (just haq-inventory / haq-canaries if available)
rg -n 'fn html\(&self, embed|pub type Embed\b|pub fn embed\(' crates/liminal-dialect/src   # nothing
rg -n 'TransactionId::new' crates/liminal-cli/src/compile.rs crates/liminal-cli/src/convert.rs crates/liminal-cli/src/build.rs crates/liminal-dialect dialects   # nothing
```
CLI end-to-end, run under scratch `/mnt/4tb/tmp/liminal-build-plan/e2e` and deleted afterwards:
- `lim convert examples/site/notes/opening.md --to org --accept-loss` then `lim convert <that>.org --to commonmark`, and the HTML of the code-free prose matches;
- `lim convert examples/data/people.csv --to json` then `--to csv` equals the canonical csv.

---

## 4. Risks and the order to tackle them

1. **Byte-exact graph HTML (core-contract/core-render).** The `cr()`, tight and container port is where drift will show.
   - Mitigation: the tree renderers stay as oracles until `final`.
   - The goldens are generated **before** any edit.
   - Every failing spec example number is printed.
   - Chess keeps STYLE once per region.
   - Do this first, because every other track builds on the view and render API.
2. **Id stability in the resolve rewrite.** The iterative walk must reproduce today's preorder, last-wins paths and parents, and first-occurrence contains indices.
   - The id goldens and the DAG-HIR golden are taken before the change.
   - Only `liminal.shared` nodes change id, and that is intended.
3. **CommonMark round trip on all 652 (commonmark track).** This is the hardest item. The problem areas are html-block start and end conditions inside containers, lazy continuation, loose and tight lists with blank lines, flanking, entity-like text, tabs and code-span backticks.
   - Mitigations: the raw `<em>`/`<strong>` fallback, always-fenced code, escaping every punctuation character, `>` on blank quote lines, `***` thematic breaks, and prefixes on literal newlines.
   - If a few examples resist, the fallback is raw HTML that renders the same bytes. The bar stays at 652, with no silent exclusions.
4. **Stack depth.** Recursive renderers and emitters rely on the parser caps and on `MAX_DEPTH = 768`.
   - If a 1 MiB hostile test overflows in debug, lower `MAX_DEPTH`, or make the offending walker iterative. Do not raise the stack.
   - Nested embedding multiplies depth: at most 4 regions × 2 × 128 levels.
5. **Org escapes (org track).** Entity names must exist in org-entities.el. The `\x{HH}` extension is documented as non-standard.
   - The lossless count is measured, never guessed, and is pinned so it cannot decrease.
6. **Effects ordering.** The graph evaluation lookup must match `Results::about`'s first-found result. It does so by ordering by contains index, which is attach order. The tests cover 2 receipts for one subject.
7. **Diagnostics wording.** HTML diagnostics keep `Results::new` until `final`. The exact-line tests in tests/compile.rs guard against drift.
8. **Embedding divergence.** If `lower_embedded` fails, no region exists. During the transition the `Page::region` fallback keeps today's bytes, and a test shows the fallback is never taken on the corpora.
   - After `final`, such a block renders as plain code. This is an accepted divergence, because lowering fails only on out-of-range spans, which a reparse of the same text cannot produce.
9. **Merged provenance.** A shared node keeps the first file's provenance. "Reached from" comes from its several `contains` parents. V2 has its own validator, and v1 is unchanged.
10. **31-bit kind_id collisions.** `check_kind_ids` runs in core-contract and in `final` over every registered schema.
11. **CI (D6).**
    - Never edit the HAQ-pinned files.
    - Every new pub item needs docs and must pass pedantic clippy.
    - Never run workspace-wide tests locally, because the conformance tests touch the heldout corpus. Name packages instead.

**Order:**
1. core-contract (goldens first).
2. core-render.
3. In parallel: commonmark, chess, plaintext, org (run md_org last, after commonmark merges), data, convert-cli and workspace.
4. final.
