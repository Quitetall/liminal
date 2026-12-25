//! `lim`, the Liminal command line.

mod fmt;
mod output;
mod print;
mod query;
mod run;
mod streaming;

use std::process::ExitCode;
use std::time::Instant;

use camino::{Utf8Path, Utf8PathBuf};
use clap::{CommandFactory as _, Parser, Subcommand};
use liminal_dialect::{Problem, Severity};

use liminal_cli::report::slashed;
use output::Output;
use print::{counted, fail, note, say, seconds};

/// Where a crash is reported.
const ISSUES: &str = "https://github.com/Quitetall/liminal/issues";

const ABOUT: &str = "Liminal, a compiler for your own documents";

const LONG_ABOUT: &str = "\
Liminal, a compiler for your own documents.

lim reads a directory of plain files (Markdown, Org, Tessel, chess games
and positions in PGN and FEN, JSON, CSV and plain text) into one graph,
checks the links between them, and builds a site, programs or other
formats from it. A grammar file adds a language of your own, read when
lim starts.";

const AFTER_HELP: &str = "\
Start a site with `lim init notes`, then `cd notes` and `lim serve`.
`lim help COMMAND` explains a command. The guide:
https://quitetall.github.io/liminal/

Exit status:
  0    Done. Problems do not change it, but in `lim check` and under --strict
  1    Failed: a file could not be read or written, a name is unknown,
       `lim fmt --check` found a file to format, `lim query` found nothing,
       or a block `lim run` ran failed
  2    The command line is wrong, or the query of `lim query` does not parse
  3    Refused, because something would be lost: `lim convert` without
       --accept-loss, `lim compile --to canonical`, or `lim fmt`
  4    Done, with problems: `lim check` found an error, or a command run
       with --strict found an error or a warning
  101  lim itself failed. This is a bug: please report it
`lim serve` and `lim build --watch` run until stopped by a signal (Ctrl-C).";

#[derive(Parser)]
#[command(
    name = "lim",
    version,
    about = ABOUT,
    long_about = LONG_ABOUT,
    after_help = AFTER_HELP,
)]
struct Lim {
    #[command(subcommand)]
    cmd: Cmd,
    #[command(flatten)]
    global: Global,
}

/// Options every command takes: how it writes to standard error.
#[derive(clap::Args)]
#[command(next_help_heading = "Output")]
struct Global {
    /// When to colour problems and tables (auto honours NO_COLOR and
    /// CLICOLOR_FORCE)
    #[arg(long, value_enum, default_value_t, value_name = "WHEN", global = true)]
    color: print::Colour,
    /// Print only problems and errors: no notes or summary lines
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    quiet: bool,
    /// Print more: how long each file took, and a crash in full
    #[arg(short, long, global = true)]
    verbose: bool,
    /// Write problems and other messages as text, or as JSON lines for
    /// editors and CI
    #[arg(
        long,
        value_enum,
        default_value = "human",
        value_name = "FORMAT",
        global = true
    )]
    message_format: Format,
}

const INIT_ABOUT: &str = "\
Start a site.

Writes a commented Liminal.toml, index.md, notes/first-note.md and a
.gitignore into DIR (made if need be), or into the current directory.
Writes nothing if any of them is there already.";

const INIT_EXAMPLES: &str = "\
Examples:
  lim init notes
  cd notes && lim serve";

const CHECK_ABOUT: &str = "\
Report a directory's problems, and write nothing.

Reads, resolves and renders every file as `lim build` does, and reports
broken links, missing anchors and files that do not read. Exits 4 if a
problem is an error, and with --strict if one is a warning.";

const CHECK_EXAMPLES: &str = "\
Examples:
  lim check
  lim check docs --strict
  lim check --message-format json";

const QUERY_ABOUT: &str = "\
Find headings, tasks, records and nodes with classes or attributes across a
directory.

Reads the directory as `lim check` does and writes what QUERY finds: a
table on a terminal, else the path of each file with a match. Exits 0 with
matches, 1 with none, and 2 if QUERY does not parse. The guide's query page
describes the language: class:NAME, kind:KIND, attr.KEY=VALUE, text, sort:
and limit: among others.";

const QUERY_EXAMPLES: &str = "\
Examples:
  lim query 'class:task attr.status!=done'
  lim query 'kind:task attr.done=false' notes
  lim query 'attr.due<2027-01-01 sort:attr.due' --format json
  lim query 'links-to:index.md' --format paths";

const RUN_ABOUT: &str = "\
Run the code blocks a page marks `run`, and keep their output.

A block is marked by `run` after its language, as in ```python run. Each
block runs in the page's directory, with a clean environment (--env
adds to it), an empty standard input and a time limit (`[run]` in
Liminal.toml). Its output is
kept under .liminal/receipts at the site's root, where `lim build`, `lim
serve`, `lim compile` and editors show it under the block. Nothing else in
lim runs a block.

Runs sh, bash, python, c, rust, lean and tessel blocks.";

const RUN_EXAMPLES: &str = "\
Examples:
  lim run notes/stats.md
  lim run notes/stats.md --block tally
  lim run notes/stats.md --env PYTHONPATH";

const BUILD_ABOUT: &str = "\
Build a directory into a site of linked HTML pages.

Each file a dialect reads becomes a page, with backlinks and an index;
links between files are checked and point at the pages. Any other file
is copied as it is.";

const BUILD_EXAMPLES: &str = "\
Examples:
  lim build                 the site Liminal.toml describes
  lim build docs -o site
  lim build --watch         build again after each change";

const SERVE_ABOUT: &str = "\
Build a site and serve it on this machine, rebuilding on each change.

Builds as `lim build --watch` does and serves the site over HTTP. Open
pages reload after each build. Runs until stopped with Ctrl-C.";

const SERVE_EXAMPLES: &str = "\
Examples:
  lim serve
  lim serve docs --port 8080";

const FMT_ABOUT: &str = "\
Format Markdown files in place.

Rewrites each file as `lim convert` writes its dialect. A file that
cannot be rewritten without losing something is named, with why, and
left as it is (exit 3). Without PATHS, formats every Markdown page of
the site, found as `lim check` finds it, honouring its Liminal.toml. A
path given is formatted with the settings of the site it is in: the
nearest Liminal.toml in its directory or above.";

const FMT_EXAMPLES: &str = "\
Examples:
  lim fmt
  lim fmt notes/ideas.md
  lim fmt --check           list what would change; exit 1 if anything would";

const COMPILE_ABOUT: &str = "\
Compile one file to HTML, or show its tree, Human IR or graph.

The file's extension picks its dialect (see `lim dialects`). To rewrite a
file in another dialect, use `lim convert`.";

const COMPILE_EXAMPLES: &str = "\
Examples:
  lim compile notes.md
  lim compile game.pgn -o game.html
  lim compile notes.md --to graph
  cat notes.org | lim compile - --dialect org";

const CONVERT_ABOUT: &str = "\
Rewrite one file in another dialect.

Reads the file into the graph and writes it in the dialect --to names.
Anything that dialect cannot carry is listed, and the conversion is
refused (exit 3) unless --accept-loss is given.";

const CONVERT_EXAMPLES: &str = "\
Examples:
  lim convert notes.org --to md
  lim convert notes.org --to md -o notes.md
  lim convert data.csv --to json";

const BINDINGS_ABOUT: &str = "\
Declare the functions code Liminal compiles defines, for a language
Liminal does not read: a C header, a Rust `unsafe extern \"C\"` block, or
Lean `@[extern]` declarations.

The files are in the languages grammars define (Tessel's among them, and
those a project's [languages] names), whose `export` functions are
declared, and interface files (.iface), whose functions are. Lean cannot
declare a function that gives no value or takes none; those are named in
a comment.";

const BINDINGS_EXAMPLES: &str = "\
Examples:
  lim bindings steps.tessel -o steps.h
  lim bindings steps.tessel mean.plumb --for rust
  lim bindings bridge.iface --for lean";

const MAKE_ABOUT: &str = "\
Build the program a document asks for, or a project's programs.

C, Rust, Lean 4 and Tessel blocks, and blocks in the languages a
project's grammars define, are linked into one executable. A Markdown
document names its program in its front matter (`program: NAME`); a
file in Tessel or a defined language that has an entry, such as `main`,
is a program named after the file.

Liminal compiles Tessel and the defined languages itself, with Cranelift
or, with --backend llvm, with LLVM through `clang`.

With no FILE, or a directory, it builds the [programs] of the project
there, each from its source files, and first checks the calls their
parts make to one another.

--target builds for another machine. Its C is compiled and the program
linked by $CC, or else a GNU or MinGW compiler named for the target
(such as aarch64-linux-gnu-gcc), or else `zig cc`; its Rust needs that
target's standard library (`rustup target add`). Lean is built for this
machine only.";

const MAKE_EXAMPLES: &str = "\
Examples:
  lim make fib.md
  lim make fib.md -o bin
  lim make answer.tessel --backend llvm
  lim make --target aarch64-unknown-linux-gnu -o bin/arm64";

const DIALECTS_ABOUT: &str = "\
List the dialects lim reads, with the file extensions each claims.

A name or extension listed is what --dialect takes in `lim compile`,
`lim convert`, `lim make` and `lim effects`, and what --to takes in
`lim convert`. A file no dialect claims is read as text@1 by
`lim compile` and `lim convert`; `lim build` copies it as it is.";

/// What `lim lsp --help` says.
const LSP_ABOUT: &str = "\
Run the language server on standard input and output, for editors

Problems as you type, go to definition, backlinks, completion and
rename across a directory of documents. See
https://quitetall.github.io/liminal/editors.html";

const COMPLETIONS_EXAMPLES: &str = "\
Examples:
  lim completions bash > ~/.local/share/bash-completion/completions/lim
  lim completions zsh > ~/.zfunc/_lim
  lim completions fish > ~/.config/fish/completions/lim.fish";

#[derive(Subcommand)]
enum Cmd {
    #[command(
        about = "Start a site: settings, two linked pages and a .gitignore",
        long_about = INIT_ABOUT,
        after_help = INIT_EXAMPLES,
    )]
    Init {
        /// The directory [default: the current one]
        dir: Option<Utf8PathBuf>,
    },
    #[command(
        about = "Report a directory's problems, and write nothing",
        long_about = CHECK_ABOUT,
        after_help = CHECK_EXAMPLES,
    )]
    Check {
        #[command(flatten)]
        site: SiteArgs,
        /// Exit 4 for a warning too, not only for an error
        #[arg(long)]
        strict: bool,
    },
    #[command(
        about = "Find headings, tasks, records and nodes with classes or attributes",
        long_about = QUERY_ABOUT,
        after_help = QUERY_EXAMPLES,
    )]
    Query {
        /// What to find, such as 'class:task attr.status=open'
        // A query may start with a negated term: `-path:archive`.
        #[arg(allow_hyphen_values = true, value_parser = QueryText)]
        query: String,
        #[command(flatten)]
        site: SiteArgs,
        /// How to write what is found [default: table on a terminal, else
        /// paths]
        #[arg(long, value_enum, value_name = "FORMAT")]
        format: Option<query::QueryFormat>,
    },
    #[command(
        about = "Build a directory into a site of linked HTML pages",
        long_about = BUILD_ABOUT,
        after_help = BUILD_EXAMPLES,
    )]
    Build {
        #[command(flatten)]
        site: SiteArgs,
        /// Where to write the site [default: `out` under `[build]`]
        #[arg(short = 'o', long, value_name = "SITE")]
        out: Option<Utf8PathBuf>,
        /// Also write the merged graph to SITE/graph.json (its format will
        /// change)
        #[arg(long)]
        graph: bool,
        /// Exit 4 if an error or warning was found, after writing the site
        #[arg(long)]
        strict: bool,
        /// Build again after each change under DIR, until stopped
        #[arg(long)]
        watch: bool,
    },
    #[command(
        about = "Build a site, serve it on this machine, rebuild it on each change",
        long_about = SERVE_ABOUT,
        after_help = SERVE_EXAMPLES,
    )]
    Serve {
        #[command(flatten)]
        site: SiteArgs,
        /// Where to write the site [default: `out` under `[build]`, else a
        /// temporary directory]
        #[arg(short = 'o', long, value_name = "SITE")]
        out: Option<Utf8PathBuf>,
        /// The port; if it is taken, the next free one of the 19 after it
        #[arg(long, default_value_t = 8000)]
        port: u16,
        /// The address to listen on
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Mark each build with an error or warning as failing
        #[arg(long)]
        strict: bool,
        /// Open the site in the web browser once it is listening
        #[arg(long)]
        open: bool,
    },
    #[command(
        about = "Format Markdown files in place",
        long_about = FMT_ABOUT,
        after_help = FMT_EXAMPLES,
    )]
    Fmt {
        /// Files and directories to format [default: the whole site]
        paths: Vec<Utf8PathBuf>,
        /// Change nothing: list the files that would change, and exit 1 if
        /// any would
        #[arg(long)]
        check: bool,
        #[command(flatten)]
        settings: SettingsArgs,
        /// Read and write .md files as this Markdown [default: `markdown`
        /// under `[build]`, else gfm]
        #[arg(long, value_enum, visible_alias = "dialect", value_name = "MARKDOWN")]
        markdown: Option<Markdown>,
        /// Leave out what this pattern matches (may be repeated)
        #[arg(long, value_name = "GLOB")]
        exclude: Vec<String>,
    },
    #[command(
        about = "Compile one file to HTML, or show its tree, Human IR or graph",
        long_about = COMPILE_ABOUT,
        after_help = COMPILE_EXAMPLES,
    )]
    Compile {
        /// The file; `-` reads standard input, and needs --dialect
        file: Utf8PathBuf,
        /// What to write
        #[arg(long, default_value = "html", value_parser = CompileTo, value_name = "TARGET")]
        to: Target,
        /// Read the file as this dialect (a name or extension from
        /// `lim dialects`)
        #[arg(long)]
        dialect: Option<String>,
        /// Write to this file instead of standard output
        #[arg(short = 'o', long, value_name = "FILE")]
        out: Option<Utf8PathBuf>,
        /// Show the results in this receipts file (from `lim effects run`)
        #[arg(long, value_name = "FILE")]
        receipts: Option<Utf8PathBuf>,
        /// Exit 4 if an error or warning was found, after writing
        #[arg(long)]
        strict: bool,
        /// With --to canonical: write text that reads naturally (Org only)
        #[arg(long)]
        readable: bool,
    },
    #[command(
        about = "Rewrite one file in another dialect",
        long_about = CONVERT_ABOUT,
        after_help = CONVERT_EXAMPLES,
    )]
    Convert {
        /// The file; `-` reads standard input, and needs --dialect
        file: Utf8PathBuf,
        /// The dialect to write: a name or extension, such as gfm, md or
        /// pgn
        #[arg(long, value_name = "DIALECT")]
        to: String,
        /// Read the file as this dialect
        #[arg(long)]
        dialect: Option<String>,
        /// Write to this file instead of standard output (not the source;
        /// `./-` names a file called `-`)
        #[arg(short = 'o', long, visible_alias = "output", value_name = "FILE")]
        out: Option<Utf8PathBuf>,
        /// Write the output even if something is lost
        #[arg(long)]
        accept_loss: bool,
        /// Exit 4 if reading the file found an error or warning, after
        /// writing
        #[arg(long)]
        strict: bool,
        /// Write text that reads naturally rather than exactly (Org only)
        #[arg(long)]
        readable: bool,
    },
    #[command(
        about = "Build the program a document asks for, or a project's programs",
        long_about = MAKE_ABOUT,
        after_help = MAKE_EXAMPLES,
    )]
    Make {
        /// The document, or the project's directory (by default the one
        /// with the Liminal.toml at or above this one), whose `[programs]`
        /// are built
        file: Option<Utf8PathBuf>,
        /// The directory to write the program to
        #[arg(short = 'o', long, default_value = ".", value_name = "DIR")]
        out: Utf8PathBuf,
        /// Read the file as this dialect
        #[arg(long)]
        dialect: Option<String>,
        /// The backend that compiles code in Tessel and the languages
        /// grammars define
        #[arg(long, value_enum, default_value_t = BackendArg::Cranelift)]
        backend: BackendArg,
        /// The machine to build for, as a target triple, such as
        /// aarch64-unknown-linux-gnu [default: this one]
        #[arg(long, value_name = "TRIPLE", value_parser = target_triple)]
        target: Option<liminal_codegen::Target>,
    },
    #[command(
        about = "Declare the functions code Liminal compiles defines, for C, Rust or Lean",
        long_about = BINDINGS_ABOUT,
        after_help = BINDINGS_EXAMPLES,
    )]
    Bindings {
        /// Files in the languages grammars define, Tessel's among them, and
        /// interface files (.iface)
        #[arg(required = true)]
        files: Vec<Utf8PathBuf>,
        /// The language to declare them in
        #[arg(long = "for", value_enum, default_value_t = BindingsArg::C, value_name = "LANGUAGE")]
        to: BindingsArg,
        /// Write the declarations to this file, not standard output
        #[arg(short = 'o', long, value_name = "FILE")]
        out: Option<Utf8PathBuf>,
    },
    #[command(
        about = "Run the code blocks a page marks `run`, and keep their output",
        long_about = RUN_ABOUT,
        after_help = RUN_EXAMPLES,
    )]
    Run {
        /// The page
        file: Utf8PathBuf,
        /// Run only the block with this name: its id, or its place among
        /// the page's blocks marked run, from 1 (may be repeated)
        #[arg(long = "block", value_name = "NAME")]
        blocks: Vec<String>,
        /// The site's root, where output is kept [default: the directory of
        /// the nearest Liminal.toml]
        #[arg(long, value_name = "DIR")]
        root: Option<Utf8PathBuf>,
        /// Pass this environment variable on to the blocks too, besides
        /// PATH, HOME, the locale and a few more (may be repeated)
        #[arg(long, value_name = "NAME", value_parser = run::env_name)]
        env: Vec<String>,
    },
    #[command(
        about = "List the dialects lim reads, and their file extensions",
        long_about = DIALECTS_ABOUT,
    )]
    Dialects,
    /// Write or run the work a document calls for, such as chess analysis
    Effects {
        #[command(subcommand)]
        cmd: EffectsCmd,
    },
    #[command(
        about = "Run the language server on standard input and output, for editors",
        long_about = LSP_ABOUT,
    )]
    Lsp,
    #[command(
        about = "Print shell completions for bash, zsh, fish, elvish or PowerShell",
        after_help = COMPLETIONS_EXAMPLES,
    )]
    Completions {
        /// The shell
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Write the manual pages, lim.1 and one for each command
    Man {
        /// The directory to write them to; the current one if not given
        #[arg(short = 'o', long, default_value = ".", value_name = "DIR")]
        out: Utf8PathBuf,
    },
}

/// Which settings file `lim` reads.
#[derive(clap::Args)]
struct SettingsArgs {
    /// Read the settings from this file instead of looking for Liminal.toml
    #[arg(long, value_name = "FILE", conflicts_with = "no_config")]
    config: Option<Utf8PathBuf>,
    /// Read no Liminal.toml
    #[arg(long)]
    no_config: bool,
}

/// What `lim build`, `lim check`, `lim serve` and `lim query` read, and how.
#[derive(clap::Args)]
struct SiteArgs {
    /// The directory to read [default: the nearest one at or above this one
    /// with a Liminal.toml, else this one]
    dir: Option<Utf8PathBuf>,
    #[command(flatten)]
    settings: SettingsArgs,
    /// Read .md files as this Markdown [default: `markdown` under `[build]`,
    /// else gfm]
    #[arg(long, value_enum, visible_alias = "dialect", value_name = "MARKDOWN")]
    markdown: Option<Markdown>,
    /// Leave out what this pattern matches (may be repeated)
    #[arg(long, value_name = "GLOB")]
    exclude: Vec<String>,
    /// Link this stylesheet from every page: a .css file in DIR, or a URL
    /// (may be repeated)
    #[arg(long = "style", value_name = "CSS")]
    styles: Vec<String>,
    /// Leave the default stylesheet out
    #[arg(long)]
    no_default_style: bool,
    /// Show the results in this receipts file (from `lim effects run`)
    #[arg(long, value_name = "FILE")]
    receipts: Option<Utf8PathBuf>,
    /// Build pages whose front matter says `draft: true` too
    #[arg(long)]
    drafts: bool,
    /// Write pages without scripts: no search box, copy buttons or live
    /// reload [default: `enabled` under `[scripts]`, else on]
    #[arg(long)]
    no_scripts: bool,
}

/// The Markdown `.md` files are read as.
#[derive(Clone, Copy, clap::ValueEnum)]
enum Markdown {
    // Plain comments: clap would show doc comments as help, at length.
    // GitHub Flavored Markdown.
    #[value(alias = "gfm@0.29")]
    Gfm,
    // Strict CommonMark.
    #[value(alias = "commonmark@0.31.2")]
    Commonmark,
    // The Markdown superset: GFM with attributes, fenced divs, spans,
    // definition lists, math, alerts and citations.
    #[value(alias = "gfmx@1")]
    Gfmx,
}

impl From<Markdown> for liminal_cli::Markdown {
    fn from(markdown: Markdown) -> Self {
        match markdown {
            Markdown::Commonmark => Self::CommonMark,
            Markdown::Gfm => Self::Gfm,
            Markdown::Gfmx => Self::Gfmx,
        }
    }
}

/// How `lim` writes problems and the other lines of standard error.
#[derive(Clone, Copy, clap::ValueEnum)]
enum Format {
    // Text for people: `path:line:column: error[L0301]: message`.
    Human,
    // One JSON object a line, for editors and CI.
    Json,
}

impl From<Format> for liminal_cli::report::MessageFormat {
    fn from(format: Format) -> Self {
        match format {
            Format::Human => Self::Human,
            Format::Json => Self::Json,
        }
    }
}

/// What `lim compile` writes.
#[derive(Clone, Copy, clap::ValueEnum)]
enum Target {
    /// An HTML fragment, without a page around it; chess gets board
    /// diagrams, CSV a table
    Html,
    /// The syntax tree, with source byte ranges
    Tree,
    /// The Human IR, as JSON
    Hir,
    /// The resolved graph, as JSON
    Graph,
    /// The file in its own dialect, through the graph; refused if anything
    /// would be lost
    Canonical,
}

impl Target {
    fn name(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Tree => "tree",
            Self::Hir => "hir",
            Self::Graph => "graph",
            Self::Canonical => "canonical",
        }
    }
}

/// `lim compile --to`: a [`Target`]; a dialect's name there is a mistake
/// that `lim convert` puts right, and the error says so.
#[derive(Clone)]
struct CompileTo;

impl clap::builder::TypedValueParser for CompileTo {
    type Value = Target;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<Target, clap::Error> {
        clap::builder::EnumValueParser::<Target>::new()
            .parse_ref(cmd, arg, value)
            .map_err(|error| match value.to_str() {
                Some(name) if names_dialect(name) => cmd.clone().error(
                    clap::error::ErrorKind::InvalidValue,
                    format!(
                        "{name} is a dialect, and --to takes html, tree, hir, graph or \
                         canonical\n\n  tip: to rewrite the file in {name}, run `lim convert \
                         FILE --to {name}`"
                    ),
                ),
                _ => error,
            })
    }

    fn possible_values(
        &self,
    ) -> Option<Box<dyn Iterator<Item = clap::builder::PossibleValue> + '_>> {
        Some(Box::new(
            <Target as clap::ValueEnum>::value_variants()
                .iter()
                .filter_map(clap::ValueEnum::to_possible_value),
        ))
    }
}

/// `lim query`'s QUERY. It may start with a negated term, as in
/// `-path:archive`, so it takes a word that starts with `-`. Clap also
/// gives it an option it does not know, so a word that starts with `--`,
/// such as `--formt`, is refused as such an option is: as a usage error.
#[derive(Clone)]
struct QueryText;

impl clap::builder::TypedValueParser for QueryText {
    type Value = String;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<String, clap::Error> {
        let query = clap::builder::StringValueParser::new().parse_ref(cmd, arg, value)?;
        if query.starts_with("--") {
            return Err(cmd.clone().error(
                clap::error::ErrorKind::UnknownArgument,
                format!(
                    "unexpected argument '{query}' found\n\n  tip: one `-` before a term \
                     negates it, as in `-path:archive`"
                ),
            ));
        }
        Ok(query)
    }
}

/// Whether `name` names a dialect, by id or by an extension it claims, as
/// `--to` and `--dialect` take it.
fn names_dialect(name: &str) -> bool {
    let (registry, _) = liminal_cli::dialects_near(Utf8Path::new("."));
    let extension = name.strip_prefix('.').unwrap_or(name);
    registry.by_id(name).is_some()
        || (!extension.is_empty()
            && !extension.contains(['.', '/', '\\'])
            && registry
                .for_file_name(&format!("file.{extension}"))
                .is_some())
}

#[derive(Subcommand)]
enum EffectsCmd {
    /// Write the requests file: the work the document calls for
    Requests {
        /// The document
        file: Utf8PathBuf,
        /// Read the file as this dialect
        #[arg(long)]
        dialect: Option<String>,
    },
    /// Write the same work as a BLUT plan, for BLUT to run
    Plan {
        /// The document
        file: Utf8PathBuf,
        /// Read the file as this dialect
        #[arg(long)]
        dialect: Option<String>,
    },
    /// Do the work in a requests file, one request at a time, and write the
    /// receipts file
    Run {
        /// The requests file
        requests: Utf8PathBuf,
        /// The UCI chess engine for `chess.eval` requests
        #[arg(long, default_value = "stockfish", value_name = "PROGRAM")]
        engine: String,
        /// Build `program.build` requests into DIR. This runs compilers on
        /// the code in the requests, so it is done only when asked for
        #[arg(long, value_name = "DIR")]
        build_programs: Option<Utf8PathBuf>,
    },
}

/// Commands run on a thread with this much stack, the same on every
/// platform.
const STACK: usize = 8 << 20;

/// Exit status of a conversion refused because something would be lost.
/// Exit 2 is clap's, for a bad command line.
const REFUSED: u8 = 3;

/// Exit status of a command that did its work and reported problems,
/// under `--strict`.
const PROBLEMS: u8 = 4;

/// Whether `problems` fail a command that exits [`PROBLEMS`] for them:
/// any error does, and with `strict` any warning too. A note never does.
fn failing(problems: &[Problem], strict: bool) -> bool {
    problems.iter().any(|problem| match problem.severity {
        Severity::Error => true,
        Severity::Warning => strict,
        Severity::Note => false,
    })
}

/// `status`, or [`PROBLEMS`] if it is success and `strict` makes the
/// `problems` reported fail it: any error or warning, not a note.
fn strictly(status: ExitCode, strict: bool, problems: &[Problem]) -> ExitCode {
    if strict && failing(problems, true) && status == ExitCode::SUCCESS {
        ExitCode::from(PROBLEMS)
    } else {
        status
    }
}

/// What a site build made and how long it took, for its success line:
/// `214 pages, 3 files copied, in 0.41 s`, without the copies when there
/// are none: `214 pages in 0.41 s`.
fn made(built: &liminal_cli::Built, started: Instant) -> String {
    let pages = counted(built.pages.len(), "page");
    let elapsed = seconds(started.elapsed());
    match built.assets.len() {
        0 => format!("{pages} in {elapsed}"),
        n => format!("{pages}, {} copied, in {elapsed}", counted(n, "file")),
    }
}

/// With `--verbose`, how long each of `files` took to read, resolve and
/// render, the slowest first.
fn timings<'a>(files: impl Iterator<Item = &'a liminal_workspace::FileAnalysis>) {
    if !print::verbose() {
        return;
    }
    let mut files: Vec<_> = files.map(|file| (file.elapsed, &file.name)).collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    for (elapsed, name) in files {
        note(format_args!(
            "{:>9.2} ms  {name}",
            elapsed.as_secs_f64() * 1000.0
        ));
    }
}

/// The problems of a site built or checked, and the line that counts them.
fn report(built: &liminal_cli::Built) {
    built.diagnostics.iter().for_each(print::problem);
    if let Some(summary) = built.summary() {
        note(summary);
    }
}

/// The time of day for a line of watch mode: `HH:MM:SS` in local time, as
/// the system's `/bin/date` gives it (named in full, so no program on the
/// search path stands in for it), or else in UTC, marked so.
fn time_of_day() -> String {
    let local = cfg!(unix)
        .then(|| std::process::Command::new("/bin/date"))
        .and_then(|mut date| {
            date.arg("+%H:%M:%S")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()
        })
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|text| text.trim().to_owned())
        .filter(|text| text.len() == 8);
    local.unwrap_or_else(|| {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
            % 86_400;
        format!(
            "{:02}:{:02}:{:02} UTC",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    })
}

/// Builds once, then again after each change under the root, printing
/// each build's problems, or its error, as `lim build` does, and a line
/// with the time that says it was built. A change reads again only the
/// files that changed, renders again only the pages they affect and
/// writes only the files whose bytes changed; after an error the next
/// build starts anew. With `site`, raises the site's build counter after
/// each build. With `strict`, a build with an error or warning is marked
/// as failing. Runs until the process is stopped: it never returns.
fn watch_and_build(
    options: &liminal_cli::BuildOptions,
    site: Option<&liminal_cli::serve::Site>,
    strict: bool,
) -> ExitCode {
    let mut watcher = liminal_cli::watch::Watcher::new(options);
    let mut builder: Option<liminal_cli::SiteBuilder> = None;
    let mut changed = std::collections::BTreeSet::new();
    let mut first = true;
    loop {
        let started = Instant::now();
        let fresh = builder.is_none();
        let result = match builder.as_mut() {
            Some(builder) => builder.rebuild(&changed),
            None => liminal_cli::SiteBuilder::new(options).map(|(made, built)| {
                builder = Some(made);
                built
            }),
        };
        let stamp = time_of_day();
        match (result, &builder) {
            (Ok(built), Some(builder)) => {
                report(&built);
                timings(
                    builder
                        .workspace()
                        .files()
                        .filter(|file| fresh || changed.contains(&file.name)),
                );
                let to = if site.is_none() {
                    format!(" → {}/", slashed(options.out.as_str()))
                } else {
                    String::new()
                };
                let marked = if strict && failing(&built.diagnostics, true) {
                    " (failing --strict)"
                } else {
                    ""
                };
                note(format_args!(
                    "[{stamp}] built {}{to}{marked}",
                    made(&built, started)
                ));
            }
            (Ok(_), None) => {}
            (Err(error), _) => {
                builder = None;
                print::error(&error);
                note(format_args!(
                    "[{stamp}] not built; it is built again after the next change"
                ));
            }
        }
        if first {
            let stop = if site.is_none() {
                " (Ctrl-C to stop)"
            } else {
                ""
            };
            note(format_args!("watching {} for changes{stop}", options.root));
            first = false;
        }
        if let Some(site) = site {
            site.version
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        changed = watcher.wait_for_changes(None).unwrap_or_default();
    }
}

/// The options of `lim build`, `lim check` or `lim serve`: the root found
/// from `args.dir` and its settings, with the flags over them, and `out`,
/// the output directory given, or else the settings' (empty if neither
/// names one). Says why and gives the exit status if they cannot be made.
fn site_options(
    args: SiteArgs,
    out: Option<Utf8PathBuf>,
) -> Result<liminal_cli::BuildOptions, ExitCode> {
    use liminal_cli::config::Settings;
    let dir = args.dir.as_deref();
    let settings = match (&args.settings.config, args.settings.no_config) {
        (Some(file), _) => Settings::File(file, dir),
        (None, true) => Settings::None(dir),
        (None, false) => Settings::Find(dir),
    };
    let (root, mut config) = match liminal_cli::config::find(settings) {
        Ok(found) => found,
        Err(error) => {
            print::error(&error);
            return Err(ExitCode::from(1));
        }
    };
    if args.drafts {
        config.build.drafts = Some(true);
    }
    if args.no_scripts {
        config.scripts.enabled = Some(false);
    }
    // Said before anything is built, watched or served: a mistyped
    // directory is not one to wait for.
    match std::fs::metadata(&root) {
        Ok(found) if found.is_dir() => {}
        Ok(_) => {
            fail(format_args!("{root} is not a directory"));
            return Err(ExitCode::from(1));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fail(format_args!("{root} does not exist"));
            return Err(ExitCode::from(1));
        }
        Err(error) => {
            fail(format_args!("{root}: {error}"));
            return Err(ExitCode::from(1));
        }
    }
    if let (Some(file), None, None) = (&config.file, dir, &args.settings.config)
        && root != "."
    {
        note(format_args!(
            "reading {}, the directory of {}",
            slashed(root.as_str()),
            slashed(file.as_str())
        ));
    }
    // Built again from its parts, so that `site/` checks and writes the
    // same entry as `site`.
    let out = out
        .or_else(|| {
            let out = config.build.out.as_ref()?;
            Some(liminal_cli::config::under(&root, out))
        })
        .map_or_else(Utf8PathBuf::new, |out| liminal_cli::config::normal(&out));
    Ok(liminal_cli::BuildOptions {
        out,
        graph: false,
        receipts: args.receipts,
        markdown: args
            .markdown
            .map(Into::into)
            .or(config.build.markdown)
            .unwrap_or_default(),
        exclude: args.exclude,
        styles: args.styles,
        default_style: !args.no_default_style && config.style.default.unwrap_or(true),
        root,
        config,
    })
}

/// `lim init`: a new site in `dir`, then what was written and what to run
/// next.
fn init(dir: &Utf8Path) -> ExitCode {
    match liminal_cli::init(dir) {
        Ok(written) => {
            for file in written {
                note(format_args!("wrote {}", slashed(file.as_str())));
            }
            if dir == "." {
                note("next: run `lim serve`, then open the address it prints");
            } else {
                note(format_args!(
                    "next: `cd {dir}`, run `lim serve`, then open the address it prints"
                ));
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            print::error(&error);
            ExitCode::from(1)
        }
    }
}

/// `lim serve`: listens, then builds and serves until interrupted. The
/// site goes to `options.out`, or, if that is empty, a new temporary
/// directory, which then replaces it.
fn serve(
    mut options: liminal_cli::BuildOptions,
    host: &str,
    port: u16,
    strict: bool,
    open: bool,
) -> ExitCode {
    // Removed if this returns early; an interrupt leaves it in the
    // temporary directory, for the system to clear.
    let mut temp = None;
    let out = if options.out.as_str().is_empty() {
        let made = match liminal_cli::serve::TempSite::new() {
            Ok(made) => made,
            Err(error) => {
                fail(format_args!("cannot create a temporary directory: {error}"));
                return ExitCode::from(1);
            }
        };
        let Ok(path) = Utf8PathBuf::from_path_buf(made.path().to_owned()) else {
            fail("the temporary directory's name is not UTF-8; give --out");
            return ExitCode::from(1);
        };
        temp = Some(made);
        path
    } else {
        options.out.clone()
    };
    let listener = match liminal_cli::serve::bind(host, port, true) {
        Ok(listener) => listener,
        Err(error) => {
            fail(format_args!("cannot listen on {host}:{port}: {error}"));
            return ExitCode::from(1);
        }
    };
    let address = match listener.local_addr() {
        Ok(address) => address,
        Err(error) => {
            fail(format_args!("cannot listen on {host}:{port}: {error}"));
            return ExitCode::from(1);
        }
    };
    let site = liminal_cli::serve::Site {
        root: out.clone().into_std_path_buf(),
        version: std::sync::Arc::default(),
        live_reload: options.scripts(),
    };
    let served = site.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("lim-listen".to_owned())
        .spawn(move || {
            if let Err(error) = liminal_cli::serve::serve(&listener, &served) {
                fail(format_args!("stopped serving: {error}"));
            }
        })
    {
        fail(format_args!("cannot start the server: {error}"));
        return ExitCode::from(1);
    }
    say(format_args!(
        "serving {} at http://{address}/ (Ctrl-C to stop)",
        slashed(out.as_str())
    ));
    if !address.ip().is_loopback() {
        note(format_args!(
            "{host} is not this machine alone: anyone who can reach it on the network can read the site"
        ));
    }
    if open && let Err(error) = liminal_cli::serve::open_browser(&format!("http://{address}/")) {
        say(format_args!("cannot open a web browser: {error}"));
    }
    options.out = out;
    let _temp = temp;
    watch_and_build(&options, Some(&site), strict)
}

/// Replace the default panic message with a short one that says where to
/// report it, unless `--verbose` or `RUST_BACKTRACE` asks for it in full.
fn on_panic(verbose: bool) {
    if verbose || std::env::var_os("RUST_BACKTRACE").is_some() {
        return;
    }
    std::panic::set_hook(Box::new(|info| {
        let what = info.payload_as_str().unwrap_or("no message");
        let place = info
            .location()
            .map_or_else(String::new, |at| format!(" ({}:{})", at.file(), at.line()));
        match liminal_workspace::reading::current() {
            Some(file) => fail(format_args!(
                "lim crashed while reading {}: {what}{place}",
                liminal_cli::report::shown(&slashed(&file), false)
            )),
            None => fail(format_args!("lim crashed: {what}{place}")),
        }
        fail(format_args!(
            "this is a bug in lim {}; please report it, with the command you ran, at {ISSUES} \
             (-v or RUST_BACKTRACE=1 shows more)",
            env!("CARGO_PKG_VERSION")
        ));
    }));
}

fn main() -> ExitCode {
    let started = Instant::now();
    let Lim { cmd, global } = Lim::parse();
    print::set_up(print::Style {
        format: global.message_format.into(),
        colour: global.color,
        quiet: global.quiet,
        verbose: global.verbose,
    });
    on_panic(global.verbose);
    match std::thread::Builder::new()
        .name("lim".to_owned())
        .stack_size(STACK)
        .spawn(move || run(cmd, started))
    {
        Ok(handle) => handle.join().unwrap_or(ExitCode::from(101)),
        Err(error) => {
            fail(format_args!("cannot start: {error}"));
            ExitCode::from(1)
        }
    }
}

/// Exit 2, saying why, if `file` is standard input and no dialect is
/// named: it has no extension to choose one by.
fn needs_dialect(file: &Utf8Path, dialect: Option<&str>) -> Option<ExitCode> {
    (file.as_str() == "-" && dialect.is_none()).then(|| {
        fail("reading standard input (`-`) needs --dialect: name the dialect (see `lim dialects`)");
        ExitCode::from(2)
    })
}

/// The file `-o` names, checked, or `None` for standard output (no `-o`,
/// or `-o -`); exit 1, saying why, if it may not be written.
fn output_for(file: &Utf8Path, out: Option<&Utf8Path>) -> Result<Option<Output>, ExitCode> {
    out.filter(|path| path.as_str() != "-")
        .map(|path| Output::check(file, path))
        .transpose()
        .map_err(|message| {
            fail(message);
            ExitCode::from(1)
        })
}

#[allow(clippy::too_many_lines)]
fn run(cmd: Cmd, started: Instant) -> ExitCode {
    match cmd {
        Cmd::Compile {
            file,
            to,
            dialect,
            out,
            receipts,
            strict,
            readable,
        } => compile(
            &file,
            to,
            dialect.as_deref(),
            out.as_deref(),
            receipts.as_deref(),
            strict,
            readable,
            started,
        ),
        Cmd::Convert {
            file,
            to,
            dialect,
            out,
            accept_loss,
            strict,
            readable,
        } => convert(
            &file,
            &to,
            dialect.as_deref(),
            liminal_cli::ConvertOptions {
                accept_loss,
                readable,
            },
            out.as_deref(),
            strict,
            started,
        ),
        Cmd::Build {
            site,
            out,
            graph,
            strict,
            watch,
        } => {
            let mut options = match site_options(site, out) {
                Ok(options) => options,
                Err(code) => return code,
            };
            if options.out.as_str().is_empty() {
                options.config.problems.iter().for_each(print::problem);
                fail(format_args!(
                    "lim build needs a directory to write the site to: give -o SITE, or set \
                     `out` under [build] in {}",
                    liminal_cli::config::under(&options.root, liminal_cli::config::FILE)
                ));
                return ExitCode::from(2);
            }
            options.graph = graph;
            if watch {
                return watch_and_build(&options, None, strict);
            }
            match liminal_cli::build_site(&options) {
                Ok(built) => {
                    report(&built);
                    timings(
                        built
                            .workspace()
                            .into_iter()
                            .flat_map(liminal_workspace::Workspace::files),
                    );
                    note(format_args!(
                        "built {} → {}/",
                        made(&built, started),
                        slashed(options.out.as_str())
                    ));
                    strictly(ExitCode::SUCCESS, strict, &built.diagnostics)
                }
                Err(error) => {
                    print::error(&error);
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Check { site, strict } => {
            let options = match site_options(site, None) {
                Ok(options) => options,
                Err(code) => return code,
            };
            match liminal_cli::check_site(&options) {
                Ok(built) => {
                    report(&built);
                    timings(
                        built
                            .workspace()
                            .into_iter()
                            .flat_map(liminal_workspace::Workspace::files),
                    );
                    let files = counted(built.files_read, "file");
                    let elapsed = seconds(started.elapsed());
                    if built.diagnostics.is_empty() {
                        note(format_args!("checked {files}: no problems, in {elapsed}"));
                    } else {
                        note(format_args!("checked {files} in {elapsed}"));
                    }
                    if failing(&built.diagnostics, strict) {
                        ExitCode::from(PROBLEMS)
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(error) => {
                    print::error(&error);
                    ExitCode::from(1)
                }
            }
        }
        Cmd::Query {
            query,
            site,
            format,
        } => {
            let options = match site_options(site, None) {
                Ok(options) => options,
                Err(code) => return code,
            };
            query::query(&query, &options, format, started)
        }
        Cmd::Serve {
            site,
            out,
            port,
            host,
            strict,
            open,
        } => {
            let given = out.is_some();
            let mut options = match site_options(site, out) {
                Ok(options) => options,
                Err(code) => return code,
            };
            // An output directory from the settings is checked before
            // anything listens; one that fails is not used.
            if let (false, Some(file)) = (given, &options.config.file)
                && !options.out.as_str().is_empty()
                && let Err(problems) =
                    liminal_cli::config::check_out(file, &options.root, &options.out)
            {
                problems.0.iter().for_each(print::problem);
                say("serving from a temporary directory instead");
                options.out = Utf8PathBuf::new();
            }
            serve(options, &host, port, strict, open)
        }
        Cmd::Init { dir } => init(dir.as_deref().unwrap_or(Utf8Path::new("."))),
        Cmd::Fmt {
            paths,
            check,
            settings,
            markdown,
            exclude,
        } => fmt::fmt(
            &fmt::Fmt {
                paths,
                check,
                config: settings.config,
                no_config: settings.no_config,
                markdown: markdown.map(Into::into),
                exclude,
            },
            started,
        ),
        Cmd::Lsp => liminal_lsp::run_stdio(liminal_cli::dialects),
        Cmd::Make {
            file,
            out,
            dialect,
            backend,
            target,
        } => make(
            file.as_deref(),
            &out,
            dialect.as_deref(),
            (backend.into(), target.as_ref()),
        ),
        Cmd::Run {
            file,
            blocks,
            root,
            env,
        } => run::run(&run::Args {
            file,
            blocks,
            root,
            env,
        }),
        Cmd::Effects { cmd } => match effects(cmd) {
            Ok(json) => {
                use std::io::Write as _;
                print::result(|out| writeln!(out, "{json}"))
            }
            Err(error) => {
                fail(format_args!("{error:#}"));
                ExitCode::from(1)
            }
        },
        Cmd::Bindings { files, to, out } => bindings(&files, to, out.as_deref()),
        Cmd::Dialects => dialects(),
        Cmd::Completions { shell } => {
            use std::io::Write as _;
            let mut script = Vec::new();
            clap_complete::generate(shell, &mut Lim::command(), "lim", &mut script);
            print::result(|out| out.write_all(&script))
        }
        Cmd::Man { out } => man(&out),
    }
}

/// `lim bindings`: the declarations of the functions `files` define or
/// describe, in `to`, on standard output or in `out`.
fn bindings(files: &[Utf8PathBuf], to: BindingsArg, out: Option<&Utf8Path>) -> ExitCode {
    let files: Vec<&Utf8Path> = files.iter().map(Utf8PathBuf::as_path).collect();
    match liminal_cli::bindings::bindings(&files, to.into()) {
        Ok(Ok(text)) => match out {
            None => {
                use std::io::Write as _;
                print::result(|o| o.write_all(text.as_bytes()))
            }
            Some(out) => match std::fs::write(out, &text) {
                Ok(()) => {
                    note(format_args!(
                        "declared for {} in {}",
                        to.name(),
                        slashed(out.as_str())
                    ));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    fail(format_args!("write {out}: {error}"));
                    ExitCode::from(1)
                }
            },
        },
        Ok(Err(problems)) => {
            problems.iter().for_each(print::problem);
            ExitCode::from(PROBLEMS)
        }
        Err(error) => {
            print::error(&error);
            ExitCode::from(1)
        }
    }
}

/// `lim dialects`: one line a dialect on standard output, then a note on
/// what reads a file no dialect claims.
fn dialects() -> ExitCode {
    use std::io::Write as _;
    let printed = print::result(|out| {
        let (registry, languages) = liminal_cli::dialects_near(Utf8Path::new("."));
        languages.iter().for_each(print::problem);
        for dialect in registry.all() {
            // A project's grammar names these: shown, not obeyed, by the
            // terminal.
            let shown = |text: &str| liminal_cli::report::shown(text, false).into_owned();
            let extensions = dialect.extensions();
            let files = if extensions.is_empty() {
                "-".to_owned()
            } else {
                format!(".{}", extensions.join(" ."))
            };
            writeln!(
                out,
                "{:<20} {:<15} {}",
                shown(dialect.id()),
                shown(&files),
                shown(dialect.summary())
            )?;
        }
        Ok(())
    });
    if printed == ExitCode::SUCCESS {
        note(
            "a file no dialect claims is read as text@1 by lim compile and lim convert; \
             lim build copies it as it is",
        );
    }
    printed
}

/// `lim man`: the manual pages, into `out`.
fn man(out: &Utf8Path) -> ExitCode {
    let written = std::fs::create_dir_all(out)
        .and_then(|()| clap_mangen::generate_to(Lim::command(), out.as_std_path()));
    match written {
        Ok(()) => {
            note(format_args!(
                "wrote {} and a page for each command",
                slashed(out.join("lim.1").as_str())
            ));
            ExitCode::SUCCESS
        }
        Err(error) => {
            fail(format_args!("{out}: {error}"));
            ExitCode::from(1)
        }
    }
}

/// `lim compile`: problems and counts to standard error, the output to
/// standard output or to `out` (see [`Output`]). Exit 3 when a canonical
/// form is refused for loss; with `strict`, exit 4 after writing the
/// output if any problem was reported.
#[allow(clippy::too_many_arguments)]
fn compile(
    file: &Utf8Path,
    to: Target,
    dialect: Option<&str>,
    out: Option<&Utf8Path>,
    receipts: Option<&Utf8Path>,
    strict: bool,
    readable: bool,
    started: Instant,
) -> ExitCode {
    let _reading = liminal_workspace::reading::reading(file.as_str());
    let target = match to {
        Target::Canonical if readable => liminal_cli::CompileTarget::ReadableCanonical,
        _ if readable => {
            fail("lim compile: --readable needs --to canonical");
            return ExitCode::from(2);
        }
        Target::Html => liminal_cli::CompileTarget::Html,
        Target::Tree => liminal_cli::CompileTarget::Tree,
        Target::Hir => liminal_cli::CompileTarget::Hir,
        Target::Graph => liminal_cli::CompileTarget::Graph,
        Target::Canonical => liminal_cli::CompileTarget::Canonical,
    };
    if let Some(code) = needs_dialect(file, dialect) {
        return code;
    }
    let output = match output_for(file, out) {
        Ok(output) => output,
        Err(code) => return code,
    };
    let wrote = |code: ExitCode, output: &Option<Output>| {
        if let Some(output) = output
            && (code == ExitCode::SUCCESS || code == ExitCode::from(PROBLEMS))
        {
            note(format_args!(
                "compiled {} to {} in {} → {}",
                slashed(file.as_str()),
                to.name(),
                seconds(started.elapsed()),
                slashed(output.given.as_str())
            ));
        }
        code
    };
    if let Some(code) = streaming::compile(
        Utf8Path::new("."),
        file,
        target,
        dialect,
        receipts,
        output.as_ref(),
        strict,
    ) {
        return wrote(code, &output);
    }
    match liminal_cli::compile_streamed(Utf8Path::new("."), file, target, dialect, receipts) {
        Ok(compiled) => {
            compiled
                .diagnostics
                .iter()
                .chain(&compiled.changes)
                .for_each(print::problem);
            compiled.summary.iter().for_each(note);
            let written = match &output {
                None => print::result(|out| compiled.output.write_to(out)),
                Some(output) => match compiled.output.into_bytes() {
                    Ok(bytes) => match output.write(&bytes) {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(message) => {
                            fail(message);
                            ExitCode::from(1)
                        }
                    },
                    Err(error) => {
                        print::error(&error);
                        ExitCode::from(1)
                    }
                },
            };
            wrote(strictly(written, strict, &compiled.diagnostics), &output)
        }
        Err(error) => {
            print::error(&error);
            // A canonical form refused for loss exits as a refused
            // conversion does.
            if error
                .downcast_ref::<liminal_cli::NoCanonicalForm>()
                .is_some()
            {
                ExitCode::from(REFUSED)
            } else {
                ExitCode::from(1)
            }
        }
    }
}

/// `lim convert`: diagnostics, losses, changes (with `--readable`) and the
/// count of each kind of loss and change to standard error, the text to
/// standard output or to `out` (see [`Output`]). Exit 3 when the
/// conversion is refused for loss, in writing the text or already in
/// reading the file; nothing is written then. `out` is checked before
/// anything is read or written. With `strict`, exit 4 after writing the
/// text if reading the file reported any problem.
fn convert(
    file: &Utf8Path,
    to: &str,
    dialect: Option<&str>,
    options: liminal_cli::ConvertOptions,
    out: Option<&Utf8Path>,
    strict: bool,
    started: Instant,
) -> ExitCode {
    use std::io::Write as _;
    let _reading = liminal_workspace::reading::reading(file.as_str());
    let workspace = Utf8Path::new(".");
    if let Some(code) = needs_dialect(file, dialect) {
        return code;
    }
    if !names_dialect(to) && ["html", "tree", "hir", "graph", "canonical"].contains(&to) {
        fail(format_args!(
            "no dialect is called {to:?}: {to} is what `lim compile` writes; run `lim \
             compile {file} --to {to}`"
        ));
        return ExitCode::from(1);
    }
    let target = match output_for(file, out) {
        Ok(target) => target,
        Err(code) => return code,
    };
    let wrote = |code: ExitCode, target: &Option<Output>, to: &str| {
        if let Some(target) = target
            && (code == ExitCode::SUCCESS || code == ExitCode::from(PROBLEMS))
        {
            note(format_args!(
                "converted {} to {to} in {} → {}",
                slashed(file.as_str()),
                seconds(started.elapsed()),
                slashed(target.given.as_str())
            ));
        }
        code
    };
    // Only targets that have no readable form stream, so `--readable`
    // reads the file whole and is refused there.
    if !options.readable
        && let Some(code) = streaming::convert(
            workspace,
            file,
            to,
            dialect,
            options.accept_loss,
            target.as_ref(),
            strict,
        )
    {
        return wrote(code, &target, to);
    }
    let (registry, _) = liminal_cli::dialects_near(file);
    let converted =
        match liminal_cli::convert_with(&registry, workspace, file, to, dialect, options) {
            Ok(converted) => converted,
            Err(error) => {
                print::error(&error);
                return ExitCode::from(1);
            }
        };
    converted
        .diagnostics
        .iter()
        .chain(&converted.losses)
        .chain(&converted.changes)
        .for_each(print::problem);
    converted.summary.iter().for_each(note);
    if let Some(refusal) = converted.refusal(file) {
        print::problem(&refusal);
        return ExitCode::from(REFUSED);
    }
    let written = match &target {
        None => print::result(|out| out.write_all(&converted.output)),
        Some(target) => match target.write(&converted.output) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                fail(error);
                ExitCode::from(1)
            }
        },
    };
    wrote(
        strictly(written, strict, &converted.diagnostics),
        &target,
        converted.to,
    )
}

/// The language `lim bindings` declares functions in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum BindingsArg {
    /// A C header
    C,
    /// A Rust `unsafe extern "C"` block
    Rust,
    /// Lean `@[extern]` declarations
    Lean,
}

impl BindingsArg {
    fn name(self) -> &'static str {
        match self {
            Self::C => "C",
            Self::Rust => "Rust",
            Self::Lean => "Lean",
        }
    }
}

impl From<BindingsArg> for liminal_cli::bindings::Bindings {
    fn from(arg: BindingsArg) -> Self {
        match arg {
            BindingsArg::C => Self::C,
            BindingsArg::Rust => Self::Rust,
            BindingsArg::Lean => Self::Lean,
        }
    }
}

/// The target `--target` names, if Liminal compiles for it.
fn target_triple(triple: &str) -> Result<liminal_codegen::Target, String> {
    let target = liminal_codegen::Target::parse(triple).map_err(|e| e.to_string())?;
    match liminal_cli::make_refuses(&target) {
        Some(why) => Err(why),
        None => Ok(target),
    }
}

/// A backend `lim make` may compile with.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum BackendArg {
    /// Cranelift, in `lim`: no other tool needed.
    Cranelift,
    /// LLVM, through `clang` (or `$CLANG`): slower to compile, faster code.
    Llvm,
}

impl From<BackendArg> for liminal_codegen::Backend {
    fn from(arg: BackendArg) -> Self {
        match arg {
            BackendArg::Cranelift => Self::Cranelift,
            BackendArg::Llvm => Self::Llvm,
        }
    }
}

/// The programs the project at `dir`, or the one at or above the current
/// directory, declares in its `[programs]`; or why there are none.
fn project_programs(dir: Option<&Utf8Path>) -> Result<Vec<liminal_effect::Request>, ExitCode> {
    use liminal_cli::config::Settings;
    let settings = match dir {
        Some(dir) => Settings::Find(Some(dir)),
        None => Settings::FindAbove(Utf8Path::new(".")),
    };
    let (root, config) = liminal_cli::config::find(settings).map_err(|error| {
        print::error(&error);
        ExitCode::from(1)
    })?;
    config.problems.iter().for_each(print::problem);
    if config.programs.is_empty() {
        fail(format_args!(
            "{} declares no programs: give it [programs.NAME] with sources = [ … ], or give \
             lim make a document",
            config.file.as_deref().map_or_else(
                || format!(
                    "{} has no {} that",
                    slashed(root.as_str()),
                    liminal_cli::config::FILE
                ),
                |file| slashed(file.as_str()).into_owned()
            )
        ));
        return Err(ExitCode::from(1));
    }
    let (registry, languages) = liminal_workspace::dialects_for(&root, &config);
    languages.iter().for_each(print::problem);
    liminal_cli::project_requests(&root, &config, &registry).map_err(|error| {
        fail(format_args!("{error:#}"));
        ExitCode::from(1)
    })
}

/// `lim make`: build the programs `file` asks for into `out`, and say
/// where each one is.
fn make(
    file: Option<&Utf8Path>,
    out: &Utf8Path,
    dialect: Option<&str>,
    (backend, target): (liminal_codegen::Backend, Option<&liminal_codegen::Target>),
) -> ExitCode {
    use std::io::Write as _;
    let project = file.is_none_or(Utf8Path::is_dir);
    let requests = if project {
        match project_programs(file) {
            Ok(requests) => requests,
            Err(code) => return code,
        }
    } else {
        let file = file.unwrap_or(Utf8Path::new("."));
        match liminal_cli::requests_for(file, dialect) {
            Ok(requests) => requests.requests,
            Err(error) => {
                fail(format_args!("{error:#}"));
                return ExitCode::from(1);
            }
        }
    };
    let file = file.unwrap_or(Utf8Path::new("."));
    let programs: Vec<_> = requests
        .into_iter()
        .filter(|r| r.kind == liminal_cli::PROGRAM_BUILD)
        .map(|r| liminal_cli::with_backend(&r, backend))
        .map(|r| target.map_or(r.clone(), |target| liminal_cli::with_target(&r, target)))
        .collect();
    if programs.is_empty() {
        fail(format_args!(
            "{file} asks for no program: give a Markdown document `program: NAME` in its \
             front matter and C, Rust, Lean or Tessel code blocks, or give a Tessel file a \
             `main`"
        ));
        return ExitCode::from(1);
    }
    let receipts = match liminal_cli::run_directly(&programs, "", Some(out)) {
        Ok(receipts) => receipts,
        Err(error) => {
            fail(format_args!("{error:#}"));
            return ExitCode::from(1);
        }
    };
    let mut failed = false;
    let mut lines = Vec::new();
    for receipt in &receipts.receipts {
        let field = |key: &str| {
            receipt
                .output
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
        };
        if receipt.status == liminal_effect::Status::Ok {
            let languages: Vec<&str> = receipt
                .output
                .get("languages")
                .and_then(serde_json::Value::as_array)
                .map_or_default(|list| list.iter().filter_map(serde_json::Value::as_str).collect());
            let bytes = receipt
                .output
                .get("bytes")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            lines.push(format!(
                "built {} ({bytes} bytes; {})",
                field("binary"),
                languages.join(", ")
            ));
        } else {
            failed = true;
            fail(format_args!(
                "{file}: {} ({})",
                field("reason"),
                field("step")
            ));
            let log = field("log");
            if !log.is_empty() {
                say(format_args!("{}", log.trim_end()));
            }
        }
    }
    let printed = print::result(|stdout| {
        for line in &lines {
            writeln!(stdout, "{line}")?;
        }
        Ok(())
    });
    if failed { ExitCode::from(1) } else { printed }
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
        EffectsCmd::Run {
            requests,
            engine,
            build_programs,
        } => {
            let text =
                std::fs::read_to_string(&requests).with_context(|| format!("read {requests}"))?;
            let requests: liminal_effect::Requests =
                serde_json::from_str(&text).with_context(|| format!("parse {requests}"))?;
            serde_json::to_string_pretty(&liminal_cli::run_directly(
                &requests.requests,
                &engine,
                build_programs.as_deref(),
            )?)?
        }
    };
    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_well_formed() {
        Lim::command().debug_assert();
    }
}
