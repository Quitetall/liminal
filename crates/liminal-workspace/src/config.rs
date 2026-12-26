//! `Liminal.toml`: the settings of a site, in the directory it is built
//! from. Every key is optional, and a site without the file builds as it
//! always has. `docs/guide/config.md` describes each key.
//!
//! The file is untrusted input, since a cloned repository carries its own.
//! [`find`] reads only the one in the directory given, or, given none, the
//! nearest at or above the current directory and below the home directory
//! (or above a directory given to search from, for the language server),
//! and on Unix refuses one that others may write. `[build] out` must stay
//! inside the root ([`check_out`]). A flag on the command line wins over
//! the file: a flag with one value replaces the file's, and one that may be
//! given more than once adds to the file's list.
//!
//! A key the file should not have, or a value of the wrong type, is a
//! problem at that key, and the key is left out; a file that is not TOML
//! stops the command.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::line_index::{Encoding, LineIndex};
use liminal_dialect::problem::Span;
use liminal_dialect::{Code, Problem};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::Problems;
use crate::load::Markdown;

/// The name of the settings file.
pub const FILE: &str = "Liminal.toml";

/// The settings read from a `Liminal.toml`, or none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// The file they were read from; `None` when there is none.
    pub file: Option<Utf8PathBuf>,
    /// `[site]`: what the site says about itself.
    pub site: SiteConfig,
    /// Whether the settings have a `[site]` table, even an empty one: the
    /// directory is a site, checked by a site's rules, not a repository's
    /// (see [`crate::Rules`]).
    pub is_site: bool,
    /// `[build]`: what is read, and how.
    pub build: BuildConfig,
    /// `[style]`: the stylesheets of every page.
    pub style: StyleConfig,
    /// `[scripts]`: whether pages carry the scripts `lim` ships.
    pub scripts: ScriptsConfig,
    /// `[nav]`: the order navigation lists pages in.
    pub nav: NavConfig,
    /// `[links]`: which links are not checked.
    pub links: LinksConfig,
    /// `[cite]`: the bibliographies citations cite.
    pub cite: CiteConfig,
    /// `[classes]`: what each class an author gives nodes declares of
    /// their attributes, by class name.
    pub classes: BTreeMap<String, ClassDecl>,
    /// `[run]`: the limits `lim run` runs code blocks under.
    pub run: RunConfig,
    /// `[languages]`: the languages the project defines.
    pub languages: LanguagesConfig,
    /// `[programs.NAME]`: the programs `lim make` builds from the
    /// project's files, by name.
    pub programs: BTreeMap<String, ProgramDecl>,
    /// The problems found in reading the file: keys it should not have, and
    /// values of the wrong type or not allowed.
    pub problems: Vec<Problem>,
    /// Where each key that was read is in the file, by `section.key`, to
    /// place a problem found later with what it names.
    pub spans: BTreeMap<String, Span>,
}

impl Config {
    /// A problem with `[section] key`: in the file, at the key when it was
    /// read from one.
    #[must_use]
    pub fn problem_with(&self, section: &str, key: &str, problem: Problem) -> Problem {
        let Some(file) = &self.file else {
            return problem;
        };
        let problem = problem.in_file(file);
        match self.spans.get(&format!("{section}.{key}")) {
            Some(span) => problem.placed(span.clone()),
            None => problem,
        }
    }
}

/// `[site]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SiteConfig {
    /// The site's name, shown in each page's title and its first
    /// breadcrumb.
    pub title: Option<String>,
    /// The URL the site is served from.
    pub base_url: Option<String>,
    /// The language of its pages, as a BCP 47 tag such as `en`.
    pub lang: Option<String>,
    /// A sentence about the site.
    pub description: Option<String>,
    /// Its icon: a path from the root, or a URL.
    pub favicon: Option<String>,
    /// A file in the root whose text goes at the end of every page's
    /// `<head>`, as it is.
    pub head: Option<String>,
    /// A file in the root whose text goes in every page's `<footer>`, as
    /// it is.
    pub footer: Option<String>,
    /// Whether the site writes index pages: one for the site when no page
    /// is `index.html`, and one for each directory with no index or README
    /// page. On unless `"off"`.
    pub index: Option<IndexPages>,
    /// Whether the site writes an Atom feed of its dated pages.
    pub feed: Option<bool>,
}

/// `[site] index`: whether the site writes index pages where it has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexPages {
    /// `"auto"`: an index page for the site and each directory that has
    /// none of its own.
    Auto,
    /// `"off"`: none.
    Off,
}

/// `[build]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildConfig {
    /// The Markdown that Markdown files are read as.
    pub markdown: Option<Markdown>,
    /// Patterns of files and directories not to read. One that matches
    /// nothing is not a problem.
    pub exclude: Vec<String>,
    /// The directory the site is written to, relative to the root.
    pub out: Option<Utf8PathBuf>,
    /// Patterns of files to read as pages even though no dialect claims
    /// them; they are read as plain text.
    pub pages: Vec<String>,
    /// Patterns of files to copy as they are, even if a dialect claims them.
    pub copy: Vec<String>,
    /// Whether pages whose front matter says `draft: true` are built.
    pub drafts: Option<bool>,
}

/// `[style]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StyleConfig {
    /// Stylesheets every page links after the default one: a path from the
    /// root to a `.css` file in it, or a URL.
    pub css: Vec<String>,
    /// Whether every page carries the default stylesheet.
    pub default: Option<bool>,
}

/// `[scripts]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptsConfig {
    /// Whether pages may run scripts.
    pub enabled: Option<bool>,
}

/// `[run]`: how `lim run` runs the code blocks marked `run`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunConfig {
    /// How many seconds a block may take, compiling included.
    pub timeout: Option<u64>,
    /// The most bytes of each of a block's standard output and standard
    /// error that are kept.
    pub max_output: Option<u64>,
}

/// `[languages]`: languages the project defines in grammar files, read
/// with Liminal's own dialects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LanguagesConfig {
    /// The grammar files, from the root.
    pub grammars: Vec<String>,
}

/// `[programs.NAME]`: a program `lim make` builds from files of the
/// project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgramDecl {
    /// Its source files, from the root, in the order they are joined.
    pub sources: Vec<String>,
}

/// Whether `name` may name a program: letters, digits, `-` and `_`, not
/// starting with `-`, at most 64 bytes.
#[must_use]
pub fn program_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The longest `[run] timeout`, in seconds: a day.
pub const MAX_RUN_TIMEOUT: u64 = 24 * 60 * 60;

/// The largest `[run] max_output`, in bytes: 1 MiB.
pub const MAX_RUN_OUTPUT: u64 = 1 << 20;

/// `[nav]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavConfig {
    /// Paths of pages, from the root, in the order navigation lists them.
    pub order: Vec<String>,
}

/// `[links]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinksConfig {
    /// Patterns of link paths, as written, that are not checked: links
    /// into a deployed site or another one, such as `"*.html"` or
    /// `"/docs/**"` (see [`crate::glob`]). A leading `/` is optional.
    pub ignore: Vec<String>,
}

/// `[cite]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CiteConfig {
    /// The CSL-JSON files whose items are works a citation can cite, each
    /// a path from the root with `/` between its parts. A BibTeX file
    /// (`.bib`) is a bibliography without being listed.
    pub bibliography: Vec<String>,
    /// The CSL style (`.csl`) a site formats citations and bibliographies
    /// in, a path from the root; `None` for the citation processor's
    /// default author-date style.
    pub style: Option<String>,
}

/// `[classes.NAME]`: what the nodes an author gives the class `NAME`
/// (`{.NAME}` in the Markdown superset) say in their attributes.
///
/// ```toml
/// [classes.task]
/// attributes = { status = ["open", "done"], due = "date", estimate = "number" }
/// required = ["status"]
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassDecl {
    /// The type of each attribute it declares, by key. A node's other
    /// attributes are not checked.
    pub attributes: BTreeMap<String, AttributeType>,
    /// The attributes every node of the class has, in the order written.
    pub required: Vec<String>,
}

/// The type `[classes]` declares for an attribute's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributeType {
    /// `"string"`: any text.
    String,
    /// `"date"`: a calendar date written `YYYY-MM-DD`.
    Date,
    /// `"number"`: a decimal number, such as `3`, `-1.5` or `2e3`.
    Number,
    /// `"bool"`: `true` or `false`.
    Bool,
    /// A list of the values allowed, such as `["open", "done"]`.
    OneOf(Vec<String>),
}

impl AttributeType {
    /// Whether `value` is of this type.
    #[must_use]
    pub fn allows(&self, value: &str) -> bool {
        match self {
            Self::String => true,
            Self::Date => is_date(value),
            Self::Number => is_number(value),
            Self::Bool => matches!(value, "true" | "false"),
            Self::OneOf(values) => values.iter().any(|allowed| allowed == value),
        }
    }

    /// The type as `[classes]` writes it, such as `"date"` or `["open",
    /// "done"]`.
    #[must_use]
    pub fn written(&self) -> String {
        match self {
            Self::String => "\"string\"".to_owned(),
            Self::Date => "\"date\"".to_owned(),
            Self::Number => "\"number\"".to_owned(),
            Self::Bool => "\"bool\"".to_owned(),
            Self::OneOf(values) => {
                let quoted: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
                format!("[{}]", quoted.join(", "))
            }
        }
    }
}

/// Whether `text` is a calendar date written `YYYY-MM-DD`, such as
/// `2026-02-28`: a month from 1 to 12 and a day that month has.
#[must_use]
pub fn is_date(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let number = |range: Range<usize>| {
        b[range].iter().try_fold(0_u32, |n, &c| {
            c.is_ascii_digit().then(|| n * 10 + u32::from(c - b'0'))
        })
    };
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// Whether `text` is a decimal number: an optional sign, digits with an
/// optional fraction (`3`, `-1.5`, `.5`, `2.`), and an optional exponent
/// (`2e3`). Not `inf` or `NaN`.
#[must_use]
pub fn is_number(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - start
    };
    let mut count = digits(&mut i);
    if b.get(i) == Some(&b'.') {
        i += 1;
        count += digits(&mut i);
    }
    if count == 0 {
        return false;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == b.len()
}

/// What a key holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Flag,
    List,
    Markdown,
    /// A whole number above zero.
    Count,
}

impl Kind {
    fn wanted(self) -> &'static str {
        match self {
            Kind::Text => "a string",
            Kind::Flag => "true or false",
            Kind::Count => "a whole number above 0",
            Kind::List => "a list of strings",
            Kind::Markdown => "one of \"gfm\", \"commonmark\" and \"gfmx\"",
        }
    }
}

/// A key of a section: its name, what it holds and an example.
type Key = (&'static str, Kind, &'static str);

/// Every section and its keys.
/// The name of `names` closest to `name`, a mistyped one: no more than
/// two edits away, or a third of the longer name's length.
fn near<'n>(name: &str, names: &[&'n str]) -> Option<&'n str> {
    let distance = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut diagonal = row[0];
            row[0] = i + 1;
            for (j, &cb) in b.iter().enumerate() {
                let above = row[j + 1];
                row[j + 1] = if ca == cb {
                    diagonal
                } else {
                    1 + diagonal.min(above).min(row[j])
                };
                diagonal = above;
            }
        }
        row[b.len()]
    };
    let wanted = name.to_lowercase();
    names
        .iter()
        .map(|candidate| (distance(&wanted, candidate), *candidate))
        .filter(|&(d, candidate)| {
            d > 0 && d <= (wanted.chars().count().max(candidate.len()) / 3).max(2)
        })
        .min()
        .map(|(_, candidate)| candidate)
}

const SECTIONS: &[(&str, &[Key])] = &[
    (
        "site",
        &[
            ("title", Kind::Text, "title = \"My notes\""),
            (
                "base_url",
                Kind::Text,
                "base_url = \"https://example.com/\"",
            ),
            ("lang", Kind::Text, "lang = \"en\""),
            (
                "description",
                Kind::Text,
                "description = \"Notes on chess openings\"",
            ),
            ("favicon", Kind::Text, "favicon = \"favicon.ico\""),
            ("head", Kind::Text, "head = \"_head.html\""),
            ("footer", Kind::Text, "footer = \"_footer.html\""),
            ("index", Kind::Text, "index = \"off\""),
            ("feed", Kind::Flag, "feed = true"),
        ],
    ),
    (
        "build",
        &[
            ("markdown", Kind::Markdown, "markdown = \"gfm\""),
            ("exclude", Kind::List, "exclude = [\"drafts\"]"),
            ("out", Kind::Text, "out = \"site\""),
            ("pages", Kind::List, "pages = [\"*.log\"]"),
            ("copy", Kind::List, "copy = [\"downloads/*\"]"),
            ("drafts", Kind::Flag, "drafts = true"),
        ],
    ),
    (
        "style",
        &[
            ("css", Kind::List, "css = [\"style.css\"]"),
            ("default", Kind::Flag, "default = false"),
        ],
    ),
    ("scripts", &[("enabled", Kind::Flag, "enabled = false")]),
    (
        "nav",
        &[("order", Kind::List, "order = [\"index.md\", \"guide.md\"]")],
    ),
    ("links", &[("ignore", Kind::List, "ignore = [\"*.html\"]")]),
    (
        "cite",
        &[
            (
                "bibliography",
                Kind::List,
                "bibliography = [\"references.json\"]",
            ),
            ("style", Kind::Text, "style = \"chicago-author-date.csl\""),
        ],
    ),
    ("classes", &[]),
    ("programs", &[]),
    (
        "languages",
        &[(
            "grammars",
            Kind::List,
            "grammars = [\"languages/toy.grammar\"]",
        )],
    ),
    (
        "run",
        &[
            ("timeout", Kind::Count, "timeout = 30"),
            ("max_output", Kind::Count, "max_output = 65536"),
        ],
    ),
];

/// A value read for a key.
enum Read {
    Text(String),
    Flag(bool),
    List(Vec<String>),
    Count(u64),
}

/// What a TOML value is, for a message.
fn what(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "a string",
        DeValue::Integer(_) => "an integer",
        DeValue::Float(_) => "a float",
        DeValue::Boolean(_) => "a boolean",
        DeValue::Datetime(_) => "a date",
        DeValue::Array(_) => "a list",
        DeValue::Table(_) => "a table",
    }
}

/// Reads one file's settings, noting problems as they are found.
struct Reader<'a> {
    file: &'a Utf8Path,
    lines: LineIndex,
    config: Config,
    /// Where `[site] feed` is, to say it needs `base_url`.
    feed_at: Option<Range<usize>>,
}

impl Reader<'_> {
    fn problem(&mut self, code: Code, span: Range<usize>, message: String, help: String) {
        let problem = Problem::new(code, message)
            .in_file(self.file)
            .at(span, &self.lines)
            .with_help(help);
        self.config.problems.push(problem);
    }

    /// The section a key belongs to, if it is a key of any.
    fn home(key: &str) -> Option<&'static str> {
        SECTIONS
            .iter()
            .find(|(_, keys)| keys.iter().any(|(name, ..)| *name == key))
            .map(|(section, _)| *section)
    }

    fn unknown_section(&mut self, key: &Spanned<std::borrow::Cow<'_, str>>) {
        let name = key.get_ref();
        let help = if let Some(section) = Self::home(name) {
            format!("put it under [{section}]")
        } else {
            let names: Vec<&str> = SECTIONS.iter().map(|(section, _)| *section).collect();
            let listed: Vec<String> = names.iter().map(|name| format!("[{name}]")).collect();
            let all = match listed.split_last() {
                Some((last, [])) => last.clone(),
                Some((last, first)) => format!("{} and {last}", first.join(", ")),
                None => String::new(),
            };
            match near(name, &names) {
                Some(near) => format!("did you mean [{near}]? The sections are {all}"),
                None => format!("the sections are {all}"),
            }
        };
        let says = format!("`{name}` is not a section of {FILE}");
        self.problem(Code::UnknownConfigKey, key.span(), says, help);
    }

    fn unknown_key(
        &mut self,
        section: &str,
        keys: &[Key],
        key: &Spanned<std::borrow::Cow<'_, str>>,
    ) {
        let name = key.get_ref();
        let help = match Self::home(name) {
            Some(home) if home != section => format!("put it under [{home}]"),
            _ => {
                let names: Vec<&str> = keys.iter().map(|(name, ..)| *name).collect();
                let all = names.join(", ");
                match near(name, &names) {
                    Some(near) => {
                        format!("did you mean `{near}`? The keys of [{section}] are {all}")
                    }
                    None => format!("the keys of [{section}] are {all}"),
                }
            }
        };
        let says = format!("`{name}` is not a key of [{section}]");
        self.problem(Code::UnknownConfigKey, key.span(), says, help);
    }

    /// The value of `[section] key`, if it is of `kind`; else a problem at
    /// `at`, the key.
    fn read(
        &mut self,
        section: &str,
        (key, kind, example): Key,
        at: Range<usize>,
        value: &Spanned<DeValue<'_>>,
    ) -> Option<Read> {
        let wrong = |reader: &mut Self, span: Range<usize>, found: &str| {
            let says = format!("`[{section}] {key}` must be {}, not {found}", kind.wanted());
            reader.problem(
                Code::ConfigType,
                span,
                says,
                format!("write it like {example}"),
            );
        };
        match (kind, value.get_ref()) {
            (Kind::Text | Kind::Markdown, DeValue::String(text)) => {
                Some(Read::Text(text.to_string()))
            }
            (Kind::Flag, DeValue::Boolean(flag)) => Some(Read::Flag(*flag)),
            (Kind::Count, DeValue::Integer(number)) => {
                // A number too large for 64 bits is read as the largest,
                // which every key's own bound then refuses.
                match i128::from_str_radix(number.as_str(), number.radix()) {
                    Ok(count) if count > 0 => {
                        Some(Read::Count(u64::try_from(count).unwrap_or(u64::MAX)))
                    }
                    Err(_) if !number.as_str().starts_with('-') => Some(Read::Count(u64::MAX)),
                    _ => {
                        let says = format!("`[{section}] {key}` must be above 0, not {number}");
                        self.problem(
                            Code::ConfigValue,
                            value.span(),
                            says,
                            format!("write it like {example}"),
                        );
                        None
                    }
                }
            }
            (Kind::List, DeValue::Array(items)) => {
                let mut list = Vec::with_capacity(items.len());
                for item in &**items {
                    match item.get_ref() {
                        DeValue::String(text) => list.push(text.to_string()),
                        other => wrong(self, item.span(), &format!("a list with {}", what(other))),
                    }
                }
                Some(Read::List(list))
            }
            (_, other) => {
                wrong(self, at, what(other));
                None
            }
        }
    }

    /// Keep `value`, read for `[run] key`.
    fn keep_run(&mut self, key: &str, at: Range<usize>, value: Read) {
        let run = &mut self.config.run;
        match (key, value) {
            ("timeout", Read::Count(seconds)) if seconds > MAX_RUN_TIMEOUT => self.problem(
                Code::ConfigValue,
                at,
                format!("`[run] timeout` must be at most {MAX_RUN_TIMEOUT} seconds, not {seconds}"),
                "give the seconds a block may take, such as timeout = 30".to_owned(),
            ),
            ("timeout", Read::Count(seconds)) => run.timeout = Some(seconds),
            ("max_output", Read::Count(bytes)) if bytes > MAX_RUN_OUTPUT => self.problem(
                Code::ConfigValue,
                at,
                format!("`[run] max_output` must be at most {MAX_RUN_OUTPUT} bytes, not {bytes}"),
                "give the bytes of output kept, such as max_output = 65536".to_owned(),
            ),
            ("max_output", Read::Count(bytes)) => run.max_output = Some(bytes),
            _ => {}
        }
    }

    /// Keep `value`, read for `[cite] key`.
    fn keep_cite(&mut self, key: &str, at: Range<usize>, value: Read) {
        if let ("style", Read::Text(text)) = (key, &value) {
            match outside_root(Utf8Path::new(text)) {
                Some(why) => self.problem(
                    Code::ConfigValue,
                    at,
                    format!("`[cite] style` {why}: {text}"),
                    "name a CSL style inside the directory being built, such as \
                     \"chicago-author-date.csl\""
                        .to_owned(),
                ),
                None => {
                    self.config.cite.style = Some(text.trim_start_matches("./").replace('\\', "/"));
                }
            }
            return;
        }
        if let ("bibliography", Read::List(list)) = (key, value) {
            let help = "name a CSL-JSON file inside the directory being built, such as \
                        \"references.json\"";
            // Each file once, by its name from the root.
            let mut seen = BTreeSet::new();
            self.config.cite.bibliography = self
                .inside_root("cite", "bibliography", &at, list, help)
                .into_iter()
                .map(|file| file.trim_start_matches("./").replace('\\', "/"))
                .filter(|file| seen.insert(file.clone()))
                .collect();
        }
    }

    /// The files of `list`, the value of `[section] key`, that are inside
    /// the root; each other is a problem at `at`, with `help`.
    fn inside_root(
        &mut self,
        section: &str,
        key: &str,
        at: &Range<usize>,
        list: Vec<String>,
        help: &str,
    ) -> Vec<String> {
        let mut inside = Vec::with_capacity(list.len());
        for file in list {
            match outside_root(Utf8Path::new(&file)) {
                Some(why) => self.problem(
                    Code::ConfigValue,
                    at.clone(),
                    format!("`[{section}] {key}` {why}: {file}"),
                    help.to_owned(),
                ),
                None => inside.push(file),
            }
        }
        inside
    }

    /// Keep `value`, read for `[section] key`.
    fn keep(&mut self, section: &str, key: &str, at: Range<usize>, value: Read) {
        let config = &mut self.config;
        match (section, key, value) {
            ("site", "title", Read::Text(text)) => config.site.title = Some(text),
            ("site", "lang", Read::Text(text)) => config.site.lang = Some(text),
            ("languages", "grammars", Read::List(list)) => {
                let help =
                    "name a grammar file inside the project, such as \"languages/toy.grammar\"";
                self.config.languages.grammars =
                    self.inside_root("languages", "grammars", &at, list, help);
            }
            ("site", "description", Read::Text(text)) => config.site.description = Some(text),
            ("site", "favicon", Read::Text(text)) => config.site.favicon = Some(text),
            ("site", "base_url", Read::Text(text)) if !is_http_url(&text) => self.problem(
                Code::ConfigValue,
                at,
                format!("`[site] base_url` must be an http or https URL, not {text:?}"),
                "write it like base_url = \"https://example.com/notes/\"".to_owned(),
            ),
            ("site", "base_url", Read::Text(text)) => config.site.base_url = Some(text),
            ("site", key @ ("head" | "footer"), Read::Text(text)) => {
                match outside_root(Utf8Path::new(&text)) {
                    Some(why) => self.problem(
                        Code::ConfigValue,
                        at,
                        format!("`[site] {key}` {why}: {text}"),
                        "name a file inside the directory being built, such as \"_head.html\""
                            .to_owned(),
                    ),
                    None if key == "head" => config.site.head = Some(text),
                    None => config.site.footer = Some(text),
                }
            }
            ("site", "index", Read::Text(text)) => match text.as_str() {
                "auto" => config.site.index = Some(IndexPages::Auto),
                "off" => config.site.index = Some(IndexPages::Off),
                _ => self.problem(
                    Code::ConfigValue,
                    at,
                    format!("`[site] index` must be \"auto\" or \"off\", not {text:?}"),
                    "auto writes an index page where the site has none; off writes none"
                        .to_owned(),
                ),
            },
            ("site", "feed", Read::Flag(flag)) => {
                config.site.feed = Some(flag);
                self.feed_at = Some(at);
            }
            ("build", "markdown", Read::Text(text)) => match text.as_str() {
                "gfm" => config.build.markdown = Some(Markdown::Gfm),
                "commonmark" => config.build.markdown = Some(Markdown::CommonMark),
                "gfmx" => config.build.markdown = Some(Markdown::Gfmx),
                _ => self.problem(
                    Code::ConfigValue,
                    at,
                    format!(
                        "`[build] markdown` must be \"gfm\", \"commonmark\" or \"gfmx\", not {text:?}"
                    ),
                    "gfm is GitHub Flavored Markdown, commonmark is strict CommonMark, and \
                     gfmx is the Markdown superset"
                        .to_owned(),
                ),
            },
            ("build", "out", Read::Text(text)) if text.is_empty() => self.problem(
                Code::ConfigValue,
                at,
                "`[build] out` is empty".to_owned(),
                "name the directory the site is written to, such as out = \"site\"".to_owned(),
            ),
            ("build", "out", Read::Text(text)) => match leaves_root(Utf8Path::new(&text)) {
                Some(why) => {
                    let says = format!("`[build] out` {why}: {text}");
                    let problem = Problem::new(Code::OutLeavesRoot, says)
                        .in_file(self.file)
                        .at(at, &self.lines);
                    self.config.problems.push(problem);
                }
                None => config.build.out = Some(text.into()),
            },
            ("build", "exclude", Read::List(list)) => config.build.exclude = list,
            ("build", "pages", Read::List(list)) => config.build.pages = list,
            ("build", "copy", Read::List(list)) => config.build.copy = list,
            ("build", "drafts", Read::Flag(flag)) => config.build.drafts = Some(flag),
            ("style", "css", Read::List(list)) => config.style.css = list,
            ("style", "default", Read::Flag(flag)) => config.style.default = Some(flag),
            ("scripts", "enabled", Read::Flag(flag)) => config.scripts.enabled = Some(flag),
            ("nav", "order", Read::List(list)) => config.nav.order = list,
            ("links", "ignore", Read::List(list)) => config.links.ignore = list,
            ("cite", key, value) => self.keep_cite(key, at, value),
            ("run", key, value) => self.keep_run(key, at, value),
            _ => {}
        }
    }

    fn section(&mut self, key: &Spanned<std::borrow::Cow<'_, str>>, value: &Spanned<DeValue<'_>>) {
        let name = key.get_ref().as_ref();
        let Some(&(section, keys)) = SECTIONS.iter().find(|(section, _)| *section == name) else {
            self.unknown_section(key);
            return;
        };
        let DeValue::Table(table) = value.get_ref() else {
            let says = format!("`{section}` must be a table, not {}", what(value.get_ref()));
            let help = format!("write [{section}] on a line of its own, with its keys below it");
            self.problem(Code::ConfigType, key.span(), says, help);
            return;
        };
        if section == "classes" {
            for (name, value) in table {
                if let Some(class) = self.class(name, value) {
                    self.config
                        .classes
                        .insert(name.get_ref().to_string(), class);
                }
            }
            return;
        }
        if section == "programs" {
            for (name, value) in table {
                if let Some(program) = self.program(name, value) {
                    self.config
                        .programs
                        .insert(name.get_ref().to_string(), program);
                }
            }
            return;
        }
        for (key, value) in table {
            let name = key.get_ref().as_ref();
            let Some(&entry) = keys.iter().find(|(known, ..)| *known == name) else {
                self.unknown_key(section, keys, key);
                continue;
            };
            if let Some(read) = self.read(section, entry, key.span(), value) {
                let range = key.span();
                let span = Span {
                    start: self.lines.line_col(range.start, Encoding::Utf32),
                    end: self.lines.line_col(range.end, Encoding::Utf32),
                    range,
                };
                self.config.spans.insert(format!("{section}.{name}"), span);
                self.keep(section, name, key.span(), read);
            }
        }
    }
}

impl Reader<'_> {
    /// What `[programs.NAME]` declares, with a problem at each key it
    /// should not have, value of the wrong type, or source outside the
    /// root; `None` if it is not a table or cannot name a program.
    fn program(
        &mut self,
        name: &Spanned<std::borrow::Cow<'_, str>>,
        value: &Spanned<DeValue<'_>>,
    ) -> Option<ProgramDecl> {
        let program = name.get_ref();
        if !program_name_ok(program) {
            self.problem(
                Code::ConfigValue,
                name.span(),
                format!("`{program}` cannot name a program"),
                "use letters, digits, `-` and `_`, such as [programs.demo]".to_owned(),
            );
            return None;
        }
        let DeValue::Table(table) = value.get_ref() else {
            self.problem(
                Code::ConfigType,
                name.span(),
                format!(
                    "`[programs] {program}` must be a table, not {}",
                    what(value.get_ref())
                ),
                format!(
                    "write [programs.{program}] on a line of its own, with sources = [ … ] below it"
                ),
            );
            return None;
        };
        let mut declared = ProgramDecl::default();
        for (key, value) in table {
            if key.get_ref().as_ref() != "sources" {
                self.problem(
                    Code::UnknownConfigKey,
                    key.span(),
                    format!("`{}` is not a key of [programs.{program}]", key.get_ref()),
                    "a program has `sources`, a list of its files".to_owned(),
                );
                continue;
            }
            let entry = (
                "sources",
                Kind::List,
                "sources = [\"main.c\", \"util.tessel\"]",
            );
            if let Some(Read::List(list)) =
                self.read(&format!("programs.{program}"), entry, key.span(), value)
            {
                for file in list {
                    match outside_root(Utf8Path::new(&file)) {
                        Some(why) => self.problem(
                            Code::ConfigValue,
                            key.span(),
                            format!("`[programs.{program}] sources` {why}: {file}"),
                            "name files inside the project".to_owned(),
                        ),
                        None => declared.sources.push(file),
                    }
                }
            }
        }
        if declared.sources.is_empty() {
            self.problem(
                Code::ConfigValue,
                name.span(),
                format!("[programs.{program}] has no sources"),
                "give it sources = [ … ], the files it is built from".to_owned(),
            );
            return None;
        }
        Some(declared)
    }

    /// What `[classes.NAME]` declares, with a problem at each key it should
    /// not have or value of the wrong type; `None` if it is not a table.
    fn class(
        &mut self,
        name: &Spanned<std::borrow::Cow<'_, str>>,
        value: &Spanned<DeValue<'_>>,
    ) -> Option<ClassDecl> {
        let class = name.get_ref();
        let DeValue::Table(table) = value.get_ref() else {
            let says = format!(
                "`[classes] {class}` must be a table, not {}",
                what(value.get_ref())
            );
            let help = format!(
                "write [classes.{class}] on a line of its own, with attributes = {{ … }} and \
                 required = [ … ] below it"
            );
            self.problem(Code::ConfigType, name.span(), says, help);
            return None;
        };
        let mut declared = ClassDecl::default();
        for (key, value) in table {
            match key.get_ref().as_ref() {
                "attributes" => declared.attributes = self.class_attributes(class, value),
                "required" => {
                    let entry = ("required", Kind::List, "required = [\"status\"]");
                    if let Some(Read::List(list)) =
                        self.read(&format!("classes.{class}"), entry, key.span(), value)
                    {
                        declared.required = list;
                    }
                }
                other => {
                    let says = format!("`{other}` is not a key of [classes.{class}]");
                    let help = format!("the keys of [classes.{class}] are attributes and required");
                    self.problem(Code::UnknownConfigKey, key.span(), says, help);
                }
            }
        }
        Some(declared)
    }

    /// The types `[classes.CLASS] attributes` declares, by key, with a
    /// problem at each value that is not one.
    fn class_attributes(
        &mut self,
        class: &str,
        value: &Spanned<DeValue<'_>>,
    ) -> BTreeMap<String, AttributeType> {
        let mut types = BTreeMap::new();
        let example = "attributes = { status = [\"open\", \"done\"], due = \"date\" }";
        let DeValue::Table(table) = value.get_ref() else {
            let says = format!(
                "`[classes.{class}] attributes` must be a table, not {}",
                what(value.get_ref())
            );
            self.problem(
                Code::ConfigType,
                value.span(),
                says,
                format!("write it like {example}"),
            );
            return types;
        };
        let wanted = "\"string\", \"date\", \"number\", \"bool\" or a list of the values allowed";
        for (key, value) in table {
            let name = key.get_ref();
            let found = match value.get_ref() {
                DeValue::String(text) => match text.as_ref() {
                    "string" => Some(AttributeType::String),
                    "date" => Some(AttributeType::Date),
                    "number" => Some(AttributeType::Number),
                    "bool" => Some(AttributeType::Bool),
                    other => {
                        let says = format!(
                            "`[classes.{class}] attributes.{name}` must be {wanted}, not {other:?}"
                        );
                        self.problem(
                            Code::ConfigValue,
                            value.span(),
                            says,
                            format!("write it like {example}"),
                        );
                        None
                    }
                },
                DeValue::Array(items) => {
                    let mut allowed = Vec::with_capacity(items.len());
                    for item in &**items {
                        match item.get_ref() {
                            DeValue::String(text) => allowed.push(text.to_string()),
                            other => {
                                let says = format!(
                                    "`[classes.{class}] attributes.{name}` must list strings, \
                                     not {}",
                                    what(other)
                                );
                                self.problem(
                                    Code::ConfigType,
                                    item.span(),
                                    says,
                                    format!("write it like {example}"),
                                );
                            }
                        }
                    }
                    if allowed.is_empty() {
                        let says = format!("`[classes.{class}] attributes.{name}` allows no value");
                        self.problem(
                            Code::ConfigValue,
                            value.span(),
                            says,
                            "list the values allowed, such as [\"open\", \"done\"], or write \
                             \"string\" to allow any"
                                .to_owned(),
                        );
                        None
                    } else {
                        Some(AttributeType::OneOf(allowed))
                    }
                }
                other => {
                    let says = format!(
                        "`[classes.{class}] attributes.{name}` must be {wanted}, not {}",
                        what(other)
                    );
                    self.problem(
                        Code::ConfigType,
                        value.span(),
                        says,
                        format!("write it like {example}"),
                    );
                    None
                }
            };
            if let Some(found) = found {
                types.insert(name.to_string(), found);
            }
        }
        types
    }
}

impl Config {
    /// The settings in `text`, the contents of the file at `file`.
    ///
    /// # Errors
    ///
    /// Fails with a [`Code::ConfigSyntax`] problem for each place `text` is
    /// not TOML.
    pub fn parse(file: &Utf8Path, text: &str) -> Result<Self, Problems> {
        let lines = LineIndex::new(text);
        let (table, errors) = DeTable::parse_recoverable(text);
        if !errors.is_empty() {
            let problems = errors
                .iter()
                .map(|error| {
                    let problem =
                        Problem::new(Code::ConfigSyntax, error.message().trim_end()).in_file(file);
                    match error.span() {
                        Some(span) => problem.at(span, &lines),
                        None => problem,
                    }
                })
                .collect();
            return Err(Problems(problems));
        }
        let mut reader = Reader {
            file,
            lines,
            feed_at: None,
            config: Config {
                file: Some(file.to_owned()),
                ..Config::default()
            },
        };
        for (key, value) in table.get_ref() {
            reader.config.is_site |= key.get_ref().as_ref() == "site";
            reader.section(key, value);
        }
        if let (Some(true), None, Some(at)) = (
            reader.config.site.feed,
            &reader.config.site.base_url,
            reader.feed_at.clone(),
        ) {
            reader.config.site.feed = None;
            reader.problem(
                Code::ConfigValue,
                at,
                "`[site] feed` needs `[site] base_url`: a feed names its pages by full URL"
                    .to_owned(),
                "add base_url = \"https://example.com/notes/\" under [site], or leave the \
                 feed out"
                    .to_owned(),
            );
        }
        let mut config = reader.config;
        let start = |problem: &Problem| problem.span.as_ref().map(|span| span.range.start);
        config.problems.sort_by_key(|problem| start(problem));
        Ok(config)
    }

    /// The settings in the file at `file`.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read, is not UTF-8 or is not TOML.
    pub fn read(file: &Utf8Path) -> Result<Self> {
        let text = std::fs::read_to_string(file).with_context(|| format!("read {file}"))?;
        Ok(Self::parse(file, &text)?)
    }
}

/// `name`, a path from `root`, as `lim` reads and shows it: `root` joined
/// with it, or `name` alone when `root` is `.`, so that a site built from
/// the current directory names its files `a.md`, not `./a.md`.
#[must_use]
pub fn under(root: &Utf8Path, name: impl AsRef<Utf8Path>) -> Utf8PathBuf {
    if root == "." {
        name.as_ref().to_owned()
    } else {
        root.join(name)
    }
}

/// `path` built again from its parts, so that it names the same entry
/// wherever it is used: `site/` and `site/.` become `site`. A trailing `/`
/// or `/.` would make a check of the entry itself follow it when it is a
/// symbolic link, and the writes after the check go through it.
#[must_use]
pub fn normal(path: &Utf8Path) -> Utf8PathBuf {
    path.components().map(|part| part.as_str()).collect()
}

/// `dir` with its last `levels` parts taken off, as written: `docs/notes`
/// up one is `docs`, and `.` up one is `..`.
fn up(dir: &Utf8Path, levels: usize) -> Utf8PathBuf {
    let mut path: Utf8PathBuf = dir
        .components()
        .filter(|part| *part != camino::Utf8Component::CurDir)
        .collect();
    for _ in 0..levels {
        match path.components().next_back() {
            Some(camino::Utf8Component::Normal(_)) => {
                path.pop();
            }
            Some(camino::Utf8Component::RootDir | camino::Utf8Component::Prefix(_)) => {}
            _ => path.push(".."),
        }
    }
    if path.as_str().is_empty() {
        Utf8PathBuf::from(".")
    } else {
        path
    }
}

/// Why `path`, a file the settings name, would not be a file inside the
/// root that the site may show, if it would not: it must be a relative
/// path below the root, without `..`, and not in or of a file or directory
/// whose name starts with `.`, such as `.env` or `.git/config`.
fn outside_root(path: &Utf8Path) -> Option<&'static str> {
    use camino::Utf8Component;
    let mut below = false;
    for part in path.components() {
        match part {
            Utf8Component::Prefix(_) => return Some("names a drive or a share"),
            Utf8Component::RootDir => return Some("is an absolute path"),
            Utf8Component::ParentDir => return Some("climbs out of the root with `..`"),
            Utf8Component::CurDir => {}
            Utf8Component::Normal(name) if name.starts_with('.') => {
                return Some("names a file or directory whose name starts with `.`");
            }
            Utf8Component::Normal(_) => below = true,
        }
    }
    (!below).then_some("names the root itself")
}

/// Whether `text` is an `http:` or `https:` URL with a host, without
/// spaces or control characters.
fn is_http_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["http://", "https://"].iter().any(|scheme| {
        lower
            .strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
    }) && !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// What `[build] out` says when it leads into a dot directory.
const INTO_DOT: &str = "leads into a directory whose name starts with `.`, such as .git";

/// Why `out`, a `[build] out`, would lead out of the root, if it would: it
/// must be a relative path that names a directory below the root, without
/// `..`, and not in or into a directory whose name starts with `.`, such as
/// `.git`, which a build would clear.
fn leaves_root(out: &Utf8Path) -> Option<&'static str> {
    use camino::Utf8Component;
    let mut below = false;
    for part in out.components() {
        match part {
            Utf8Component::Prefix(_) => return Some("names a drive or a share"),
            Utf8Component::RootDir => return Some("is an absolute path"),
            Utf8Component::ParentDir => return Some("climbs out of the root with `..`"),
            Utf8Component::CurDir => {}
            Utf8Component::Normal(name) if name.starts_with('.') => return Some(INTO_DOT),
            Utf8Component::Normal(_) => below = true,
        }
    }
    (!below).then_some("names the root itself")
}

/// Which settings to read, as the command line says.
#[derive(Debug, Clone, Copy)]
pub enum Settings<'a> {
    /// Look for a [`FILE`]: in `dir` alone if one is given, else in the
    /// current directory and the directories above it.
    Find(Option<&'a Utf8Path>),
    /// Read this file, with the root `dir` if one is given, else its
    /// directory. It is read even if [`find`] would refuse it.
    File(&'a Utf8Path, Option<&'a Utf8Path>),
    /// Read none, with the root `dir`, or else the current directory.
    None(Option<&'a Utf8Path>),
    /// Look for a [`FILE`] in `dir` and the directories above it, as
    /// `Find(None)` looks from the current directory: for the language
    /// server, which is given a folder that may be inside a site. A
    /// [`FILE`] that is a symbolic link is passed over, since nobody asked
    /// for this folder to be built.
    FindAbove(&'a Utf8Path),
    /// Look for a [`FILE`] in `dir` and the directories above it, as
    /// `FindAbove` does, but counting a [`FILE`] that is a symbolic link,
    /// as `Find(None)` counts one: for `lim fmt`, whose paths may be in a
    /// site other than the current directory's.
    FindFrom(&'a Utf8Path),
}

/// The root of a site and its settings, as `settings` asks.
///
/// With a directory given, the root is that directory and only the [`FILE`]
/// in it is read: one above it never widens the site. Without one, the
/// nearest [`FILE`] in the current directory or above it is read, and its
/// directory is the root, spelled from the current directory (`..`). The
/// search stops at the user's home directory, which it does not read, and
/// where the file system changes, as at a mount point. With none found, the
/// root is the current directory.
///
/// With [`Settings::FindAbove`] or [`Settings::FindFrom`], the search
/// starts at the directory given, with the same stops and checks, and the
/// root is the directory of the file found, spelled from the one given
/// when that names the same directory (`/site/notes` up one is `/site`),
/// and else with symbolic links resolved. With none found, the root is the
/// directory given.
///
/// # Errors
///
/// Fails if the file cannot be read or is not TOML, or, on Unix, with a
/// [`Code::UnsafeConfig`] problem if another user could have written the
/// file found, or which user this is cannot be told.
pub fn find(settings: Settings<'_>) -> Result<(Utf8PathBuf, Config)> {
    let given = |dir: Option<&Utf8Path>| match dir {
        Some(dir) if !dir.as_str().is_empty() => dir.to_owned(),
        _ => Utf8PathBuf::from("."),
    };
    match settings {
        Settings::None(dir) => Ok((given(dir), Config::default())),
        Settings::File(file, dir) => {
            let root = match (dir, file.parent()) {
                (Some(_), _) => given(dir),
                (None, Some(parent)) if !parent.as_str().is_empty() => parent.to_owned(),
                (None, _) => Utf8PathBuf::from("."),
            };
            Ok((root, Config::read(file)?))
        }
        Settings::Find(Some(dir)) => {
            let root = given(Some(dir));
            let file = under(&root, FILE);
            if !root.is_dir() || !file.is_file() {
                return Ok((root, Config::default()));
            }
            Ok((root, read_found(&file)?))
        }
        Settings::Find(None) => {
            let here = std::env::current_dir().context("read the current directory")?;
            // Spelled as `home()` is, so the two compare: on Windows both
            // take the `\\?\` form.
            let here = std::fs::canonicalize(&here).unwrap_or(here);
            match nearest(&here, true) {
                Some((levels, _)) => {
                    let root = up(Utf8Path::new("."), levels);
                    let file = under(&root, FILE);
                    Ok((root, read_found(&file)?))
                }
                None => Ok((Utf8PathBuf::from("."), Config::default())),
            }
        }
        Settings::FindAbove(dir) => above(&given(Some(dir)), false),
        Settings::FindFrom(dir) => above(&given(Some(dir)), true),
    }
}

/// [`find`] from the directory `given` and up: the root and settings of
/// [`Settings::FindAbove`], or with `links` of [`Settings::FindFrom`].
fn above(given: &Utf8Path, links: bool) -> Result<(Utf8PathBuf, Config)> {
    // Resolved, as `Find(None)` resolves the current directory.
    let Ok(start) = std::fs::canonicalize(given) else {
        return Ok((given.to_owned(), Config::default()));
    };
    let Some((levels, found)) = nearest(&start, links) else {
        return Ok((given.to_owned(), Config::default()));
    };
    let lexical = up(given, levels);
    let root = if std::fs::canonicalize(&lexical).is_ok_and(|real| real == found) {
        lexical
    } else {
        Utf8PathBuf::from_path_buf(found)
            .map_err(|found| anyhow::anyhow!("{} is not a UTF-8 path", found.display()))?
    };
    let file = under(&root, FILE);
    Ok((root, read_found(&file)?))
}

/// The nearest directory at or above `start`, a resolved path, that holds
/// a [`FILE`], with how many levels up it is: not above the user's home
/// directory, which is not read itself unless it is `start`, nor across a
/// file system boundary, as at a mount point. With `links`, a [`FILE`] that
/// is a symbolic link to a file counts; without, it is passed over.
fn nearest(start: &std::path::Path, links: bool) -> Option<(usize, std::path::PathBuf)> {
    let home = home();
    let device = device_of(start);
    for (levels, dir) in start.ancestors().enumerate() {
        let stop = levels > 0
            && (home.as_deref() == Some(dir) || device.is_some() && device != device_of(dir));
        if stop {
            return None;
        }
        let file = dir.join(FILE);
        let found = if links {
            file.is_file()
        } else {
            std::fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_file())
        };
        if found {
            return Some((levels, dir.to_owned()));
        }
    }
    None
}

/// The user's home directory, with symbolic links resolved.
fn home() -> Option<std::path::PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    std::fs::canonicalize(home).ok()
}

/// The device `dir` is on, where the system says.
fn device_of(dir: &std::path::Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::metadata(dir).ok().map(|meta| meta.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        None
    }
}

/// The settings in `file`, a [`FILE`] found by looking for one. On Unix it
/// is opened once, checked through that handle, and read from it, so it
/// cannot be swapped between the check and the read.
///
/// # Errors
///
/// Fails if the file cannot be read or is not TOML, or with a
/// [`Code::UnsafeConfig`] problem if another user could have written it
/// (see [`unsafe_because`]).
fn read_found(file: &Utf8Path) -> Result<Config> {
    #[cfg(unix)]
    {
        use std::io::Read as _;
        use std::os::unix::fs::MetadataExt as _;
        let owned = |meta: &std::fs::Metadata| Owned {
            uid: meta.uid(),
            gid: meta.gid(),
            mode: meta.mode(),
        };
        let link = std::fs::symlink_metadata(file).with_context(|| format!("read {file}"))?;
        let mut handle = std::fs::File::open(file).with_context(|| format!("read {file}"))?;
        let opened = handle.metadata().with_context(|| format!("read {file}"))?;
        let dir = match file.parent() {
            Some(parent) if !parent.as_str().is_empty() => parent,
            _ => Utf8Path::new("."),
        };
        let holder = std::fs::metadata(dir).with_context(|| format!("read {dir}"))?;
        let found = Found {
            link: owned(&link),
            file: owned(&opened),
            regular: opened.is_file(),
            dir: owned(&holder),
        };
        if let Some((why, fix)) = unsafe_because(user(), &found) {
            let fix = match fix {
                Fix::File(who) => format!("; chmod {who}-w {file} makes it safe to find"),
                Fix::Dir(who) => format!("; chmod {who}-w {dir} makes it safe to find"),
                Fix::None => String::new(),
            };
            let help = format!(
                "check what it says, then pass --config {file} to read it anyway, or \
                 --no-config to read none{fix}"
            );
            let problem = Problem::new(Code::UnsafeConfig, format!("not read, because {why}"))
                .in_file(file)
                .with_help(help);
            return Err(Problems(vec![problem]).into());
        }
        let mut text = String::new();
        handle
            .read_to_string(&mut text)
            .with_context(|| format!("read {file}"))?;
        Ok(Config::parse(file, &text)?)
    }
    #[cfg(not(unix))]
    Config::read(file)
}

/// Who owns a file and its mode.
#[cfg(unix)]
#[derive(Debug, Clone, Copy)]
struct Owned {
    uid: u32,
    gid: u32,
    mode: u32,
}

/// The user this process runs as, and their group when it is known.
#[cfg(unix)]
#[derive(Debug, Clone, Copy)]
struct User {
    uid: u32,
    gid: Option<u32>,
}

/// What [`read_found`] learns about a [`FILE`] it found.
#[cfg(unix)]
#[derive(Debug, Clone, Copy)]
struct Found {
    /// The name itself, a symbolic link or not.
    link: Owned,
    /// The file opened.
    file: Owned,
    /// Whether the file opened is a regular file.
    regular: bool,
    /// The directory that holds the name.
    dir: Owned,
}

/// How the help says to make a refused file safe to find.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fix {
    /// `chmod WHO-w` on the file, where WHO is `o` or `g`.
    File(&'static str),
    /// `chmod WHO-w` on its directory.
    Dir(&'static str),
    None,
}

/// Why a found [`FILE`] is not read, if it is not, when `me` is the user
/// this process runs as: the user is not known; the name, a symbolic link
/// or not, or the file it opens belongs to another user; the file is not a
/// regular file; everyone, or a group other than the user's own, may write
/// to it; or its directory belongs to someone other than the user or root,
/// or everyone or such a group may write to that. A file or directory
/// that only the user's own group may write to is read: systems that give
/// each user a group of their own (the group's id is the user's) use umask
/// 002, which makes every file so.
#[cfg(unix)]
fn unsafe_because(me: Option<User>, found: &Found) -> Option<(String, Fix)> {
    let Some(me) = me else {
        return Some((
            "lim cannot tell which user it runs as".to_owned(),
            Fix::None,
        ));
    };
    // Who besides the owner may write: everyone, or a group that is not
    // the user's own. A group of one's own (its id is the user's, and it
    // is the user's group) is how umask 002 systems work, and is read.
    let writers = |owned: &Owned| {
        if owned.mode & 0o002 != 0 {
            Some(("every user".to_owned(), "o"))
        } else if owned.mode & 0o020 != 0 && !(me.gid == Some(owned.gid) && owned.gid == me.uid) {
            Some((format!("its group (gid {})", owned.gid), "g"))
        } else {
            None
        }
    };
    let why = if found.link.uid != me.uid {
        (
            format!("it belongs to another user (uid {})", found.link.uid),
            Fix::None,
        )
    } else if found.file.uid != me.uid {
        (
            format!(
                "the file it names belongs to another user (uid {})",
                found.file.uid
            ),
            Fix::None,
        )
    } else if !found.regular {
        ("it is not a regular file".to_owned(), Fix::None)
    } else if let Some((who, chmod)) = writers(&found.file) {
        (
            format!("{who} may write to it (mode {:o})", found.file.mode & 0o777),
            Fix::File(chmod),
        )
    } else if found.dir.uid != me.uid && found.dir.uid != 0 {
        (
            format!(
                "its directory belongs to another user (uid {})",
                found.dir.uid
            ),
            Fix::None,
        )
    } else if let Some((who, chmod)) = writers(&found.dir) {
        let who = who.replacen("its group", "the directory's group", 1);
        (
            format!(
                "{who} may write to its directory (mode {:o})",
                found.dir.mode & 0o777
            ),
            Fix::Dir(chmod),
        )
    } else {
        return None;
    };
    Some(why)
}

/// The user this process runs as, without `unsafe`: on Linux, the owner
/// and group of `/proc/self`; elsewhere, the owner of a file made for the
/// purpose, with the group unknown. `None` if neither tells, and then no
/// found [`FILE`] is read.
#[cfg(unix)]
fn user() -> Option<User> {
    use std::os::unix::fs::MetadataExt as _;
    if let Ok(meta) = std::fs::metadata("/proc/self") {
        return Some(User {
            uid: meta.uid(),
            gid: Some(meta.gid()),
        });
    }
    let probe = std::env::temp_dir().join(format!("liminal-uid-{}", std::process::id()));
    let made = std::fs::File::create_new(&probe).ok()?;
    let uid = made.metadata().ok().map(|meta| meta.uid());
    drop(made);
    let _ = std::fs::remove_file(&probe);
    uid.map(|uid| User { uid, gid: None })
}

/// Fail with a [`Code::OutLeavesRoot`] problem, placed in `file`, unless
/// `out`, the `[build] out` of the settings joined to `root`, is a
/// directory inside the root once symbolic links are resolved: the deepest
/// part of it that exists, resolved, is inside the resolved root, is not
/// the root, and is not in a directory whose name starts with `.`.
///
/// # Errors
///
/// As above, or if the root cannot be resolved.
pub fn check_out(file: &Utf8Path, root: &Utf8Path, out: &Utf8Path) -> Result<(), Problems> {
    let refuse = |why: String| {
        Problems(vec![
            Problem::new(Code::OutLeavesRoot, format!("`[build] out` {why}")).in_file(file),
        ])
    };
    let Ok(real_root) = std::fs::canonicalize(root) else {
        return Err(refuse(format!(
            "cannot be checked: {root} cannot be resolved"
        )));
    };
    let mut rest = Vec::new();
    let mut deepest = out;
    let real = loop {
        let probe = if deepest.as_str().is_empty() {
            Utf8Path::new(".")
        } else {
            deepest
        };
        if let Ok(real) = std::fs::canonicalize(probe) {
            break real;
        }
        if std::fs::symlink_metadata(probe).is_ok() {
            return Err(refuse(format!(
                "is {out}, and {probe} is a symbolic link that leads nowhere"
            )));
        }
        match (deepest.file_name(), deepest.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name.to_owned());
                deepest = parent;
            }
            _ => {
                return Err(refuse(format!(
                    "cannot be checked: {out} cannot be resolved"
                )));
            }
        }
    };
    let real = rest.iter().rev().fold(real, |path, part| path.join(part));
    if let Ok(inside) = real.strip_prefix(&real_root)
        && real != real_root
    {
        // A link inside the root may lead into `.git` as well as out.
        let dot = inside
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with('.'));
        if !dot {
            return Ok(());
        }
        return Err(refuse(format!(
            "is {out}, which {INTO_DOT}: {}",
            real.display()
        )));
    }
    Err(refuse(format!(
        "is {out}, which leads to {}, not inside the root {}",
        real.display(),
        real_root.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Config {
        Config::parse(Utf8Path::new("Liminal.toml"), text).unwrap()
    }

    fn said(config: &Config) -> Vec<String> {
        config.problems.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn every_key_is_read() {
        let config = parse(
            "[site]\ntitle = \"T\"\nbase_url = \"https://e.com/\"\nlang = \"en\"\n\
             description = \"D\"\nfavicon = \"f.ico\"\nhead = \"_head.html\"\n\
             footer = \"parts/foot.html\"\nindex = \"off\"\nfeed = true\n\
             [build]\nmarkdown = \"gfmx\"\nexclude = [\"drafts\"]\nout = \"public\"\n\
             pages = [\"*.log\"]\ncopy = [\"raw/*\"]\ndrafts = true\n\
             [style]\ncss = [\"a.css\", \"b.css\"]\ndefault = false\n\
             [scripts]\nenabled = true\n\
             [nav]\norder = [\"index.md\"]\n\
             [classes.decision]\nattributes = { status = [\"open\", \"done\"], due = \"date\" }\n\
             required = [\"status\"]\n\
             [classes.aside]\n",
        );
        assert_eq!(said(&config), Vec::<String>::new());
        assert_eq!(config.site.title.as_deref(), Some("T"));
        assert_eq!(config.site.base_url.as_deref(), Some("https://e.com/"));
        assert_eq!(config.site.lang.as_deref(), Some("en"));
        assert_eq!(config.site.description.as_deref(), Some("D"));
        assert_eq!(config.site.favicon.as_deref(), Some("f.ico"));
        assert_eq!(config.site.head.as_deref(), Some("_head.html"));
        assert_eq!(config.site.footer.as_deref(), Some("parts/foot.html"));
        assert_eq!(config.site.index, Some(IndexPages::Off));
        assert_eq!(config.site.feed, Some(true));
        assert_eq!(config.build.drafts, Some(true));
        assert_eq!(config.build.markdown, Some(Markdown::Gfmx));
        assert_eq!(config.build.exclude, ["drafts"]);
        assert_eq!(config.build.out.as_deref(), Some(Utf8Path::new("public")));
        assert_eq!(config.build.pages, ["*.log"]);
        assert_eq!(config.build.copy, ["raw/*"]);
        assert_eq!(config.style.css, ["a.css", "b.css"]);
        assert_eq!(config.style.default, Some(false));
        assert_eq!(config.scripts.enabled, Some(true));
        assert_eq!(config.nav.order, ["index.md"]);
        assert_eq!(
            config.classes["decision"],
            ClassDecl {
                attributes: BTreeMap::from([
                    ("due".to_owned(), AttributeType::Date),
                    (
                        "status".to_owned(),
                        AttributeType::OneOf(vec!["open".to_owned(), "done".to_owned()])
                    ),
                ]),
                required: vec!["status".to_owned()],
            }
        );
        assert_eq!(config.classes["aside"], ClassDecl::default());
    }

    #[test]
    fn run_limits_are_read_and_checked() {
        let config = parse("[run]\ntimeout = 5\nmax_output = 0x400\n");
        assert_eq!(
            config.run,
            RunConfig {
                timeout: Some(5),
                max_output: Some(1024),
            }
        );
        // The settings of a repository cannot widen what a block sees of
        // the environment: only `lim run --env` can.
        let config =
            parse("[run]\ntimeout = 0\nmax_output = 99999999999999999999999\nenv = [\"TOKEN\"]\n");
        assert_eq!(config.run, RunConfig::default());
        assert_eq!(
            said(&config),
            [
                "Liminal.toml:2:11: error[L0704]: `[run] timeout` must be above 0, not 0",
                "Liminal.toml:3:1: error[L0704]: `[run] max_output` must be at most 1048576 \
                 bytes, not 18446744073709551615",
                "Liminal.toml:4:1: error[L0702]: `env` is not a key of [run]",
            ]
        );
        let config = parse("[run]\ntimeout = \"long\"\n");
        assert_eq!(config.run.timeout, None);
        assert_eq!(said(&config).len(), 1);
    }

    #[test]
    fn a_class_declaration_is_checked() {
        let config = parse(
            "[classes]\nnote = 3\n[classes.task]\nfields = [\"x\"]\nrequired = \"status\"\n\
             attributes = { due = \"datetime\", size = 4, state = [\"a\", 1], none = [], ok = \"bool\" }\n",
        );
        assert_eq!(
            said(&config),
            [
                "Liminal.toml:2:1: error[L0703]: `[classes] note` must be a table, not an integer",
                "Liminal.toml:4:1: error[L0702]: `fields` is not a key of [classes.task]",
                "Liminal.toml:5:1: error[L0703]: `[classes.task] required` must be a list of \
                 strings, not a string",
                "Liminal.toml:6:22: error[L0704]: `[classes.task] attributes.due` must be \
                 \"string\", \"date\", \"number\", \"bool\" or a list of the values allowed, \
                 not \"datetime\"",
                "Liminal.toml:6:41: error[L0703]: `[classes.task] attributes.size` must be \
                 \"string\", \"date\", \"number\", \"bool\" or a list of the values allowed, \
                 not an integer",
                "Liminal.toml:6:58: error[L0703]: `[classes.task] attributes.state` must list \
                 strings, not an integer",
                "Liminal.toml:6:69: error[L0704]: `[classes.task] attributes.none` allows no value",
            ]
        );
        assert_eq!(
            config.classes["task"].attributes,
            BTreeMap::from([
                ("ok".to_owned(), AttributeType::Bool),
                (
                    "state".to_owned(),
                    AttributeType::OneOf(vec!["a".to_owned()])
                ),
            ])
        );
        assert!(!config.classes.contains_key("note"));
    }

    #[test]
    fn attribute_types_allow_their_values() {
        for date in ["2026-12-22", "2024-02-29", "0001-01-01"] {
            assert!(AttributeType::Date.allows(date), "{date}");
        }
        for not in [
            "2026-2-1",
            "2026-13-01",
            "2023-02-29",
            "2026-04-31",
            "tomorrow",
            "2026-12-22T1",
        ] {
            assert!(!AttributeType::Date.allows(not), "{not}");
        }
        for number in ["3", "-1.5", ".5", "2.", "+7", "2e3", "1E-2"] {
            assert!(AttributeType::Number.allows(number), "{number}");
        }
        for not in ["", ".", "-", "1e", "inf", "NaN", "1,5", "0x1"] {
            assert!(!AttributeType::Number.allows(not), "{not}");
        }
        assert!(AttributeType::Bool.allows("true") && !AttributeType::Bool.allows("yes"));
        let one = AttributeType::OneOf(vec!["open".to_owned(), "done".to_owned()]);
        assert!(one.allows("done") && !one.allows("Done"));
        assert_eq!(one.written(), "[\"open\", \"done\"]");
        assert_eq!(AttributeType::Date.written(), "\"date\"");
    }

    #[test]
    fn a_wrong_key_or_type_is_a_problem_at_the_key() {
        let config = parse(
            "title = \"x\"\n[site]\ntitel = \"T\"\nlang = 3\n[build]\nmarkdown = \"rst\"\n\
             exclude = \"drafts\"\npages = [\"a\", 1]\nout = \"\"\n[theme]\n",
        );
        assert_eq!(
            said(&config),
            [
                "Liminal.toml:1:1: error[L0702]: `title` is not a section of Liminal.toml",
                "Liminal.toml:3:1: error[L0702]: `titel` is not a key of [site]",
                "Liminal.toml:4:1: error[L0703]: `[site] lang` must be a string, not an integer",
                "Liminal.toml:6:1: error[L0704]: `[build] markdown` must be \"gfm\", \
                 \"commonmark\" or \"gfmx\", not \"rst\"",
                "Liminal.toml:7:1: error[L0703]: `[build] exclude` must be a list of strings, \
                 not a string",
                "Liminal.toml:8:15: error[L0703]: `[build] pages` must be a list of strings, \
                 not a list with an integer",
                "Liminal.toml:9:1: error[L0704]: `[build] out` is empty",
                "Liminal.toml:10:2: error[L0702]: `theme` is not a section of Liminal.toml",
            ]
        );
        assert_eq!(
            config.problems[0].help.as_deref(),
            Some("put it under [site]")
        );
        assert_eq!(
            config.problems[1].help.as_deref(),
            Some(
                "did you mean `title`? The keys of [site] are title, base_url, lang, \
                 description, favicon, head, footer, index, feed"
            )
        );
        assert_eq!(
            config.problems[7].help.as_deref(),
            Some(
                "the sections are [site], [build], [style], [scripts], [nav], [links], \
                 [cite], [classes], [programs], [languages] and [run]"
            )
        );
        assert_eq!(
            config.problems[4].help.as_deref(),
            Some("write it like exclude = [\"drafts\"]")
        );
        // What is right is still read.
        assert_eq!(config.build.pages, ["a"]);
        assert_eq!(config.build.markdown, None);
    }

    #[test]
    fn site_values_are_checked() {
        let config = parse(
            "[site]\nbase_url = \"example.com\"\nhead = \"../h.html\"\n\
             footer = \"/etc/f.html\"\nindex = \"none\"\nfeed = true\n",
        );
        assert_eq!(
            said(&config),
            [
                "Liminal.toml:2:1: error[L0704]: `[site] base_url` must be an http or https \
                 URL, not \"example.com\"",
                "Liminal.toml:3:1: error[L0704]: `[site] head` climbs out of the root with \
                 `..`: ../h.html",
                "Liminal.toml:4:1: error[L0704]: `[site] footer` is an absolute path: \
                 /etc/f.html",
                "Liminal.toml:5:1: error[L0704]: `[site] index` must be \"auto\" or \"off\", \
                 not \"none\"",
                "Liminal.toml:6:1: error[L0704]: `[site] feed` needs `[site] base_url`: a \
                 feed names its pages by full URL",
            ]
        );
        assert_eq!(config.site, SiteConfig::default());
        // A hidden file or directory, such as `.env` or `.git`, is never
        // shown in a page.
        let config = parse("[site]\nhead = \".git/config\"\nfooter = \"a/.env\"\n");
        assert_eq!(
            said(&config),
            [
                "Liminal.toml:2:1: error[L0704]: `[site] head` names a file or directory whose \
                 name starts with `.`: .git/config",
                "Liminal.toml:3:1: error[L0704]: `[site] footer` names a file or directory whose \
                 name starts with `.`: a/.env",
            ]
        );
        assert_eq!(config.site, SiteConfig::default());
        let config =
            parse("[site]\nbase_url = \"https://e.com/n/\"\nhead = \"./parts/head.html\"\n");
        assert_eq!(said(&config), Vec::<String>::new());
        assert_eq!(config.site.head.as_deref(), Some("./parts/head.html"));
    }

    #[test]
    fn text_that_is_not_toml_is_refused() {
        let problems = Config::parse(Utf8Path::new("Liminal.toml"), "[site\ntitle = 1\n")
            .unwrap_err()
            .0;
        assert_ne!(problems, []);
        assert!(
            problems
                .iter()
                .all(|problem| problem.code == Code::ConfigSyntax),
            "{problems:?}"
        );
        assert!(
            problems[0].to_string().starts_with("Liminal.toml:1:"),
            "{}",
            problems[0]
        );
    }

    #[test]
    fn out_may_not_lead_into_a_dot_directory() {
        for out in [".git", ".GIT", "public/.git", "a/.site/b", ".well-known"] {
            assert_eq!(leaves_root(Utf8Path::new(out)), Some(INTO_DOT), "{out}");
        }
        for out in ["site", "public/html", "./site", "a.b/c"] {
            assert_eq!(leaves_root(Utf8Path::new(out)), None, "{out}");
        }
        let config = parse("[build]\nout = \".git\"\n");
        assert_eq!(config.build.out, None);
        assert_eq!(
            said(&config),
            [format!(
                "Liminal.toml:2:1: error[L0706]: `[build] out` {INTO_DOT}: .git"
            )]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_found_file_is_judged_by_owner_and_mode() {
        let mine = Owned {
            uid: 1000,
            gid: 1000,
            mode: 0o100_644,
        };
        let dir = Owned {
            uid: 1000,
            gid: 1000,
            mode: 0o040_755,
        };
        let safe = Found {
            link: mine,
            file: mine,
            regular: true,
            dir,
        };
        let why = |me: Option<u32>, found: Found| {
            let me = me.map(|uid| User {
                uid,
                gid: Some(uid),
            });
            unsafe_because(me, &found).map(|(why, _)| why)
        };
        assert_eq!(why(Some(1000), safe), None);
        // A directory of root's is fine.
        let rooted = Found {
            dir: Owned { uid: 0, ..dir },
            ..safe
        };
        assert_eq!(why(Some(1000), rooted), None);
        // Not knowing the user refuses, rather than reading.
        assert_eq!(
            why(None, safe).as_deref(),
            Some("lim cannot tell which user it runs as")
        );
        let other = Owned { uid: 1001, ..mine };
        for (found, says) in [
            (
                Found {
                    link: other,
                    ..safe
                },
                "it belongs to another user (uid 1001)",
            ),
            (
                Found {
                    file: other,
                    ..safe
                },
                "the file it names belongs to another user (uid 1001)",
            ),
            (
                Found {
                    regular: false,
                    ..safe
                },
                "it is not a regular file",
            ),
            (
                Found {
                    file: Owned {
                        mode: 0o100_666,
                        ..mine
                    },
                    ..safe
                },
                "every user may write to it (mode 666)",
            ),
            (
                Found {
                    dir: Owned { uid: 1001, ..dir },
                    ..safe
                },
                "its directory belongs to another user (uid 1001)",
            ),
            (
                Found {
                    dir: Owned {
                        mode: 0o041_777,
                        ..dir
                    },
                    ..safe
                },
                "every user may write to its directory (mode 777)",
            ),
        ] {
            assert_eq!(why(Some(1000), found).as_deref(), Some(says));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_group_of_ones_own_may_write() {
        let mine = Owned {
            uid: 1000,
            gid: 1000,
            mode: 0o100_644,
        };
        let dir = Owned {
            uid: 1000,
            gid: 1000,
            mode: 0o040_755,
        };
        let safe = Found {
            link: mine,
            file: mine,
            regular: true,
            dir,
        };
        let why = |me: Option<u32>, found: Found| {
            let me = me.map(|uid| User {
                uid,
                gid: Some(uid),
            });
            unsafe_because(me, &found).map(|(why, _)| why)
        };
        // Group-writable, as umask 002 makes them, is read.
        let grouped = Found {
            file: Owned {
                mode: 0o100_664,
                ..mine
            },
            link: Owned {
                mode: 0o100_664,
                ..mine
            },
            dir: Owned {
                mode: 0o040_775,
                ..dir
            },
            ..safe
        };
        assert_eq!(why(Some(1000), grouped), None);
        // A shared group that may write is refused, as is any group when
        // the user's own is not known.
        let shared = Found {
            file: Owned {
                gid: 100,
                mode: 0o100_664,
                ..mine
            },
            ..safe
        };
        assert_eq!(
            why(Some(1000), shared).as_deref(),
            Some("its group (gid 100) may write to it (mode 664)")
        );
        let shared_dir = Found {
            dir: Owned {
                gid: 100,
                mode: 0o040_775,
                ..dir
            },
            ..safe
        };
        assert_eq!(
            why(Some(1000), shared_dir).as_deref(),
            Some("the directory's group (gid 100) may write to its directory (mode 775)")
        );
        let unknown = User {
            uid: 1000,
            gid: None,
        };
        assert!(unsafe_because(Some(unknown), &grouped).is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_user_is_known_on_linux() {
        assert!(user().is_some_and(|user| user.gid.is_some()));
    }

    #[test]
    fn up_takes_parts_off_as_written() {
        assert_eq!(up(Utf8Path::new("docs/notes"), 0), "docs/notes");
        assert_eq!(up(Utf8Path::new("docs/notes"), 1), "docs");
        assert_eq!(up(Utf8Path::new("docs"), 1), ".");
        assert_eq!(up(Utf8Path::new("."), 1), "..");
        assert_eq!(up(Utf8Path::new("./a"), 2), "..");
        assert_eq!(up(Utf8Path::new("../a"), 2), "../..");
        assert_eq!(up(Utf8Path::new("/w/site"), 1), "/w");
    }

    #[cfg(unix)]
    #[test]
    fn a_search_from_a_directory_finds_the_nearest_trusted_file_above_it() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let dir = liminal_scratch::ScratchDir::new("config-above").expect("scratch");
        let real = std::fs::canonicalize(dir.path()).expect("canonical");
        let root = Utf8PathBuf::from_path_buf(real).expect("UTF-8");
        std::fs::create_dir_all(root.join("site/notes/deep")).expect("dirs");
        std::fs::write(root.join("site/Liminal.toml"), "[site]\ntitle = \"S\"\n").expect("file");
        let above = |dir: &Utf8Path| find(Settings::FindAbove(dir));
        for start in ["site/notes/deep", "site/notes", "site"] {
            let (found, config) = above(&root.join(start)).expect(start);
            assert_eq!(found, root.join("site"), "{start}");
            assert_eq!(config.site.title.as_deref(), Some("S"), "{start}");
        }
        // Through a symbolic link into the site: the site as resolved.
        symlink(root.join("site/notes"), root.join("notes-link")).expect("link");
        let (found, _) = above(&root.join("notes-link")).expect("link");
        assert_eq!(found, root.join("site"));
        // A file that is a symbolic link is passed over.
        std::fs::create_dir(root.join("other")).expect("dir");
        symlink(
            root.join("site/Liminal.toml"),
            root.join("other/Liminal.toml"),
        )
        .expect("link");
        let (found, config) = above(&root.join("other")).expect("other");
        assert_eq!((found, config.file), (root.join("other"), None));
        // Unless asked for as `Find(None)` looks for one, as `lim fmt` asks.
        let (found, config) = find(Settings::FindFrom(&root.join("other"))).expect("from");
        assert_eq!(found, root.join("other"));
        assert_eq!(config.site.title.as_deref(), Some("S"));
        let (found, _) = find(Settings::FindFrom(&root.join("site/notes"))).expect("from");
        assert_eq!(found, root.join("site"));
        // A directory that is gone is its own root, with no settings.
        let (found, config) = above(&root.join("gone")).expect("gone");
        assert_eq!((found, config.file), (root.join("gone"), None));
        // One anyone may write is refused, as `Find(None)` refuses it.
        let file = root.join("site/Liminal.toml");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).expect("mode");
        let error = above(&root.join("site/notes")).expect_err("refused");
        let problems = error.downcast_ref::<Problems>().expect("problems");
        assert_eq!(problems.0[0].code, Code::UnsafeConfig);
    }
}
