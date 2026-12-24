# Roadmap: 0.4 to 1.0

Liminal began as a plan for everything a person writes, records and
computes, in one graph ([the v4 specification](../spec/v4/liminal_master_architecture_plan_v4.md),
cited here as §N). 0.2.0 and 0.3.0 built two parts of it: a compiler for
your own writing, and a compiler for languages of your own. This roadmap
brings in the rest.

## The shape

**Breadth first (0.4 to 0.8).** Every area of the original vision gets a
working first version on the shared core, usable on its own:
- writing domains;
- media;
- history, outside data and sync;
- AI, plugins and macros;
- clients of Liminal's own.

**Integration second (0.9 to 1.0).** The areas are tied into one graph, with
one history, one sync, one AI context and clients across all of them. 1.0's
exit test is the spec's "ultimate terminal state" (§135), run end to end.

**A parallel language track.** Every release also moves the compiler for
languages of your own forward.

### Decisions (Brian, 2026-12-24)
- **Order of the bands:** writing domains, media, state, AI and plugins,
  clients.
- **Clients:** one web app, with the core compiled to Wasm, installable on
  phone and tablet. A native wrapper comes later only if it is needed.
- **Ownership** (the spec's Jurisdiction, §7) grows as needed. In breadth,
  each domain declares a simple owner. The full crash-safe repair protocol
  returns in integration, when sync and the clients write across owners.
- **Languages:** a parallel track in every release, not paused.

### What "a first version" of an area means
Every slice in a breadth band:
- reads its files into the graph, through a dialect or a grammar file, with
  a declared schema;
- declares its owner (a file, the graph, a media object, an outside service,
  or derived) and how it merges (file-merged, replicated or single-writer;
  §123);
- reports its mistakes in `lim check` with problem codes, and in the editor
  wherever it is text;
- shows in `lim build` sites, and its fields work in `lim query`;
- has an example in `examples/`, a guide page and tests;
- runs heavy outside tools (Pandoc, Typst, Whisper, Tesseract, ffmpeg) only
  on an explicit command, under `lim run`'s rules, keeping the result as a
  receipt with provenance (§109);
- adds no third semantic primitive: only Nodes and Relations (Law 1).

### Rules for every release
- A polish pass and a fresh-eyes run through the new guide pages.
- Fuzz targets for new parsers.
- Accessibility for every new output (§111).
- A security review of new effects and network use (§108).
- Performance budgets for each new domain.
- Each new crate passes `cargo deny` and gets a line in `docs/decisions.md`.
  Heavy dependencies (wasmtime, a CRDT engine, media libraries) go behind
  cargo features or run as separate programs, so `lim` stays small.
- A band is large, several times 0.3.0's size. It ships as point releases
  (0.4.1, 0.4.2 and so on) as slices land, and closes when its exit test
  passes.

### Carried over from 0.3.0
- AUR packages: blocked until account registration reopens; Brian.
- The Zed registry PR: Brian, because the registry's rules forbid PRs
  opened by agents.
- Zed support for code languages (see the language track in 0.4).
- Not yet supported:
  - Lean parts when cross-building;
  - MSVC targets on Windows;
  - Org links of the form `[[*Heading]]` and `[[file:x.org::Heading]]`.
- The grammar file format is not yet stable (frozen in 0.7).

---

## 0.4: Writing domains

**Foundation: grammar files for documents.** Today a grammar file lowers
only to the IR, as code. In 0.4 a grammar can also lower to the document
graph, against the prose schema or a schema of its own. A new markup or
data language then needs no Rust, which makes the rest of breadth cheaper.
The proof is BibTeX, plus one more text format (for example Fountain
screenplays), written as grammar files.

**Planning (§67)**
- Tasks and `{.task}` classes exist. This adds:
  - scheduled time, deadline, recurrence, priority, effort and dependencies;
  - clocking (`lim clock`);
  - `lim agenda`, an agenda that is a query view, not a special file;
  - capture templates (`lim capture`);
  - iCalendar export.
- Flashcards with spaced repetition (`lim review`).

**Academic writing (§70)**
- Citations `[@key]` from BibTeX and CSL-JSON, and a bibliography in CSL
  styles.
- Numbered cross-references to figures, tables and equations.
- Abstracts and author metadata.
- Export to LaTeX, Typst, DOCX and PDF, through Pandoc or Typst run as
  outside programs.

**Books (§71)**
- Chapters and scenes, with a book manifest that gives their order.
- Character, place and event records as classes, with a timeline query.
- Word counts and goals (`lim stats`).
- EPUB and manuscript export.

**Prose (§66)**
- Comments and suggestions in the text.
- Transclusion: a section of another file embedded, keeping its identity.
- Word count.

**Slides (§73)**
- A deck from Markdown: slides, speaker notes and themes.
- HTML presentation output with a presenter view; PDF through print.

**Tables and spreadsheets (§72)**
- A spreadsheet dialect with typed columns, named ranges and formulas.
- Formulas compile through Liminal's IR, which ties the two halves of the
  product together.
- A dependency graph and recalculation; cycles and type errors are problems.
- A grid view in sites; CSV and XLSX import and export.

**Notebooks (§69)**
- Receipts exist. This adds:
  - environment identity;
  - Jupyter `.ipynb` reading and writing;
  - image and plot outputs kept;
  - charts drawn from tables at build time.

**Interop (§105, §107)**
- A Pandoc AST adapter, in both directions, and HTML import.
- Obsidian-style `[[wikilinks]]`.
- Constructs an importer does not know are kept as opaque nodes, with the
  loss declared.

**Language track**
- Structs, arrays and strings in the IR.
- Semantic highlighting from grammar files, for code and documents.
- Zed support for code languages, which may need a tree-sitter grammar for
  each language; finding that out is the first task.

**Done when** one workspace holds all of these, each checked by `lim check`
and live in the editor:
- notes;
- tasks, with an agenda;
- a paper with citations, exported to PDF;
- a book draft, exported to EPUB;
- a slide deck;
- a spreadsheet whose formulas recalculate.

## 0.5: Media

**Foundations**
- A content-addressed store for originals (`.liminal/objects/`, BLAKE3).
  The graph refers to large files and never copies them in.
- A protocol for outside tools (JSON over stdio), with declared
  capabilities, timeouts and receipts.
- A provenance record on every derived node (§109).

**Images (§74)**
- Alt text checked: missing alt text is a problem.
- Captions, crops and region references.
- Thumbnails and responsive sizes at build time.
- OCR text, made by Tesseract as an outside tool.

**PDFs**
- Page and region references, such as `paper.pdf#page=3`.
- Text extraction.
- Annotations as relations, citable from notes.
- Page previews at build time.

**Audio (§76)**
- Voice notes in Opus, MP3 and WAV.
- `lim transcribe`, using whisper.cpp as an outside tool. Each transcript
  node keeps its interval, model, confidence and correction state.
- Speaker segmentation.
- Search over speech.
- A player with its transcript in sites.

**Video (§78)**
- Time ranges and frame references.
- Captions: WebVTT and SRT, read and written.
- Thumbnails, through ffmpeg.
- Annotations linked to notes.

**Ink (§75)**
- A stroke format keeping coordinates, pressure, tilt, timing and groups.
- SVG preview, with page and canvas modes in sites.
- Import from SVG and Xournal++.
- Raw strokes are never discarded. Recognition of text and math, through
  outside tools, comes later.
- Until the pen client arrives in 0.8, ink comes from other apps.

**Diagrams**
- Text diagrams (Graphviz, Mermaid, D2) drawn to SVG at build time, through
  outside tools (§128).

**Language track**
- A Wasm backend, so languages and formulas run in the browser.
- DWARF line information, so gdb and lldb can debug compiled programs.

**Done when** each of these is:
- checked;
- transcribed or extracted on an explicit command;
- linked from notes by region or by time;
- built into an accessible site.

The items:
- a folder of images;
- a PDF;
- a recording;
- a video with captions;
- an ink page.

## 0.6: State (history, outside data, sync)

**Foundations**
- **Stable identity (§19):** an entity id separate from a version id,
  identity grades and aliases, and how ids survive edits to plain files
  (slugs, `{#id}`, sidecar ids).
- **A transaction log (§86):** every accepted change as a transaction, with
  its actor, parent revision, time, device and origin.

**History (§87)**
- Snapshots and append-only segments in `.liminal/state/`.
- Undo and redo across files.
- A semantic diff (`lim diff`) by node, not by line.
- Blame and provenance.
- Time travel (`lim build --as-of`) and replay.
- Compaction is never mandatory.
- Git integration: commits as milestones (`lim log`).

**Outside data (§36–42)**
- Relation modes:
  - pointer;
  - snapshot;
  - cache;
  - mirror;
  - live;
  - materialized;
  - derived;
  - transclusion;
  - copy.
- Freshness and availability shown in sites and in the editor.
- `lim refresh`, an explicit effect, and `lim freeze` for reproducible
  builds.
- HTTP and SQLite resolvers.
- Examples: a Wikipedia summary, a last-known stock price, reading progress.
- Deterministic mode (§110).

**Sync v1 (§88, §90)**
- A spike between Automerge and Loro, then a decision.
- Device identities.
- Encrypted transport through a relay that only stores blobs: S3-compatible
  storage, WebDAV or LAN.
- Files merge three-way. Documents that live in the graph merge through the
  CRDT.
- Conflicts are problems. Partial sync.

**Backup and crash safety (§91–92)**
- `lim backup` and integrity scans.
- `lim doctor`.
- Recovery drills and kill tests.

**Ownership, in its simple form**
- Every domain declares its owner and merge type.
- A merge across owners that is not supported fails visibly.

**Language track**
- Modules across the files of one language.
- `lim debug` through DAP.
- Grammar packages shared with a lock.

**Done when** (spec Phases 6 and 7):
- two offline replicas edit, reconnect and converge, with auditable
  history;
- a stock price shows its last known value offline, honestly marked stale;
- a frozen build replays exactly.

## 0.7: AI, plugins and macros

**AI compiler (§79–85)**
- `lim context` builds a context package for a task within a token budget:
  - in Markdown, tagged text, JSON or s-expressions;
  - with stable short ids, omission markers and provenance.
- Model profiles.
- `lim mcp`: an MCP server, so agents such as Claude Code can query the
  workspace, read it and propose edits. A read-only version can ship early,
  in any band.
- AI output is graph operations with revision preconditions. They are
  validated, applied only once approved, and marked derived until then.
- Provider adapters:
  - the Anthropic API, through a named secret handle;
  - local models, as an outside program;
  - no network use that is not asked for.
- An evaluation harness:
  - tokens per fact;
  - retrieval accuracy;
  - operation success;
  - hallucination rate.
  Its tasks are defined before any encoding is tuned (§129).

**Plugins (§93–98)**
- A Wasm component API (wasmtime) for dialects, renderers, resolvers and
  transforms.
- Lua for personal scripting.
- The outside-tool protocol from 0.5, made stable.
- Capabilities, logged and attributable.
- `Liminal.lock`.

**Macros and transforms (§28–35)**
- Declarative graph rewrite rules.
- Snippet and structural macros, as LSP completions and code actions.
- Stenographic command packs: Rust, prose and academic.
- Semantic macro recording and replay.

**Personal profile (§102–104)**
- Layered configuration: user, device, workspace and document.
- `lim config compile`:
  - precompiled macro tries;
  - ahead-of-time compiled Wasm plugins;
  - unused domains left out.

**Language track**
- The grammar format frozen as `grammar@1`, with migration.
- Formatters derived from grammars.
- Languages shipped as plugins.

**Done when**
- Claude Code, over MCP, answers a question about the workspace from the
  context package alone, and returns an edit that `lim` validates and
  applies with provenance.
- Someone else adds a dialect as a Wasm plugin, without touching Liminal's
  Rust internals (spec Phase 11).

## 0.8: Clients

**The daemon and the Document Protocol (§58)**
- `liminald` lets several clients share one workspace (editors, the web
  app, the phone), with graph transactions and subscriptions.
- The language server becomes one client among them.
- It is reached over a Unix socket and over WebSocket.

**Core in Wasm**
- Dialects, the checker, the renderer and the IR's Wasm backend run in a web
  worker.

**Rich editor (§61, §8.4, §124)**
- A ProseMirror-class editor in which every edit becomes a graph
  transaction.
- Each dialect declares a projection capability level.
- Round-trip laws are tested: parse(emit(graph)) and emit(parse(source)).

**Phone (§63)**
- An installable web app for capture first: type, speak, photo, scan, draw.
- An offline queue, quick tasks, search and reading.

**Tablet (§64)**
- Page and canvas modes, with pen pressure and tilt.
- PDF annotation.
- Typed blocks mixed with ink.
- Recording audio.

**Desktop (§62)**
- The web app beside Neovim, with preview, canvas and audio-timeline panes.

**Editors (§59–60)**
- A VS Code extension.
- Helix and Emacs configurations.
- Neovim views: agenda, timelines, a graph inspector and relation status.

**Language track**
- Languages run in the browser, with a playground for a grammar.

**Done when** (spec Phase 9):
- documents that live in the graph can be edited in the web editor, on the
  phone and on the tablet without their meaning diverging;
- documents owned by files offer only the capability level they have
  proved.

---

## 0.9: Integration, one graph

**Every domain under history and sync**, each with its declared merge
type. A pilot document that lives in the graph syncs across devices.

**Ownership in full (§7.5, §7.8, §7.10)**
- The crash-safe repair protocol returns where writes span owners:
  - a rename that spans files and the graph;
  - writing rich-editor edits back to Markdown;
  - transcript corrections.
- Each such write is logged as an intent first, can resume after a crash,
  and has kill tests at every step.
- Debt that is not yet repaired stays visible.
- When several buffers are unsaved, edits are computed from one consistent
  snapshot of the workspace, never from a mix of states.
- References to start from:
  - the toys at the `archive/governance` tag;
  - `liminal-revision`.

**Lecture mode (§77)**
- One command:
  - records audio;
  - timestamps typed notes and ink strokes;
  - captures slides, URLs and photos;
  - aligns the transcript with the note's sections.
- A pass after the lecture proposes summaries, tasks and flashcards, as
  derived nodes.

**Relations across domains**
- A table cited in a paper recalculates when its data changes.
- Notebook outputs feed tables and charts.
- Tasks come from transcripts.
- PDF regions are cited with their BibTeX entries.
- Ink diagrams link to text.
- AI context spans every domain, with multimodal bundles.
- The clients edit every domain, and phone captures land where their
  templates say.

**Specialized engines (spec Phase 12)**
- A table engine for large sheets.
- Constraint layout and an animation timeline for slides.
- Diagram routing.
- Handwriting recognition.
- Data visualizations.
- Cranelift for hot formulas.

**Language track**
- Formulas, notebooks and plugins all share the one IR.

## 1.0

**The exit test:** the 16 steps of §135, scripted in CI as far as they can
be and walked through by Brian.

**Stability**
- These are versioned, with migration (§127):
  - file formats;
  - the grammar format;
  - the plugin API;
  - the Document Protocol;
  - problem codes.

**Architecture checks (§132)**
- No third primitive.
- Common paths pay no generic graph overhead, shown by benchmarks.
- Lossy conversion is visible.
- Effects are explicit.

**Personal use (§133)** is the checklist for dogfooding. Liminal should be
Brian's default for each of:
- coding notes;
- project docs;
- papers;
- fiction;
- lectures;
- handwritten equations;
- tasks;
- tables;
- AI retrieval;
- phone and tablet use.

**Distribution:** AUR, the Zed registry, the VS Code marketplace, and the
installable web app.

---

## Questions left open, with when they get decided
- **0.6:** the sync engine, Automerge or Loro, after a spike (§123).
- **0.6:** the graph's serialization format (§121), and whether to adopt
  Salsa or keep an engine of Liminal's own (§122).
- **0.6:** the syntax for relation policies (§126).
- **0.6:** history retention, encryption and privacy (§130).
- **0.4–0.5:** which outputs Liminal lays out itself, and which it hands to
  browsers, Typst or LaTeX (§128).
- **First needed:** whether the crate policy needs widening for heavy
  dependencies (wasmtime, CRDT and media crates), or whether they stay
  behind features and outside programs.
