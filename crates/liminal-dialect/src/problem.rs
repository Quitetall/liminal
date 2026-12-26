//! Problems: what Liminal reports about the files it reads, each with a
//! stable [`Code`].
//!
//! A [`Problem`] says where it is (a file, and a byte range in it with the
//! lines and columns of its ends), how bad it is ([`Severity`]), which
//! kind of problem it is ([`Code`]), what is wrong and, where it can, what
//! to do about it. `lim` prints problems in one place, as text or as JSON,
//! and the language server sends them to editors.
//!
//! Every code is documented in `docs/guide/problems.md`. A code, once
//! given, keeps its meaning: one that is no longer used is retired, never
//! given to another kind of problem.

use std::fmt;
use std::ops::Range;

use camino::Utf8PathBuf;

use crate::line_index::{Encoding, LineCol, LineIndex};

/// How bad a problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// The output does not say what the author meant, or a command could
    /// not do its work.
    Error,
    /// The output may not be what the author meant.
    Warning,
    /// Something worth knowing that is not wrong.
    Note,
}

impl Severity {
    /// The word `lim` prints: `error`, `warning` or `note`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Declares [`Code`] and its table.
macro_rules! codes {
    ($(
        $(#[$doc:meta])*
        $name:ident = $code:literal, $severity:ident, $help:expr;
    )*) => {
        /// Which kind of problem a [`Problem`] is: a stable code such as
        /// `L0301`, grouped by the hundred:
        ///
        /// - `L00xx`: reading files;
        /// - `L01xx`: parsing, by dialect (`L0100`–`L0109` for every
        ///   dialect);
        /// - `L02xx`: resolving a document to a graph;
        /// - `L03xx`: links;
        /// - `L04xx`: building a site;
        /// - `L05xx`: converting;
        /// - `L06xx`: effects and their receipts;
        /// - `L07xx`: settings;
        /// - `L08xx`: classes and queries.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[non_exhaustive]
        pub enum Code {
            $(
                $(#[$doc])*
                $name,
            )*
        }

        impl Code {
            /// Every code, in order.
            pub const ALL: &'static [Code] = &[$(Code::$name),*];

            /// The code as `lim` prints it, such as `L0301`.
            #[must_use]
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$name => $code,)*
                }
            }

            /// The severity of a problem of this kind, unless its producer
            /// says otherwise.
            #[must_use]
            pub fn severity(self) -> Severity {
                match self {
                    $(Self::$name => Severity::$severity,)*
                }
            }

            /// What to do about a problem of this kind, when one thing
            /// fits every case.
            #[must_use]
            pub fn help(self) -> Option<&'static str> {
                match self {
                    $(Self::$name => $help,)*
                }
            }
        }
    };
}

codes! {
    /// A file no dialect claims, read as plain text.
    NoDialect = "L0001", Warning, Some(
        "name a dialect with --dialect, or give the file an extension a dialect claims \
         (see `lim dialects`)"
    );
    /// A file a dialect claims that is not UTF-8, copied as it is.
    NotUtf8 = "L0002", Warning, Some("save it as UTF-8 to have it rendered as a page");
    /// A file whose name is not UTF-8, left out.
    NameNotUtf8 = "L0003", Warning, Some("rename it to a UTF-8 name to have it read");
    /// A file too large to read as a page, copied as it is.
    TooLarge = "L0004", Warning, Some(
        "split it into smaller files, or list it under [build] copy in Liminal.toml to copy \
         it without this warning"
    );

    /// Nesting deeper than a dialect reads, read as text.
    TooDeep = "L0100", Warning, Some("nest fewer levels; what is deeper is shown as text");
    /// More problems than a dialect reports in one file.
    MoreProblems = "L0101", Note, Some("fix the problems above, then run again to see the rest");
    /// A problem found by a dialect that has no code of its own for it.
    Parse = "L0102", Error, None;
    /// A problem in a PGN file: a tag, a move or a result that is not
    /// right.
    Pgn = "L0110", Error, None;
    /// A problem in a FEN or EPD record.
    Fen = "L0111", Error, None;
    /// A problem in a JSON file.
    Json = "L0120", Error, Some(
        "fix the JSON at this place; a file that is not plain JSON, such as JSON with \
         comments, can be left out with --exclude or [build] exclude"
    );
    /// A problem in a CSV file.
    Csv = "L0121", Error, Some(
        "give each row as many cells as the header has, and close each quoted field; a \
         file that is not plain CSV, such as one with comment lines, can be left out with \
         --exclude or [build] exclude"
    );
    /// Org text read in a way other than it may have been meant.
    Org = "L0130", Warning, None;
    /// Code that does not parse: Tessel, or any language a grammar file
    /// defines, a language of code or of documents.
    CodeSyntax = "L0140", Error, None;
    /// Code that parses but does not check: a name that is not defined, a
    /// value of the wrong type, a call given the wrong number of values,
    /// or in a document language a name the grammar says to use that is
    /// not defined.
    CodeCheck = "L0141", Error, None;
    /// A grammar file that does not read.
    Grammar = "L0142", Error, None;
    /// A function one part of a program calls with a different number of
    /// values than the part that defines or describes it takes.
    CallArity = "L0143", Error, None;
    /// A function one part of a program calls with types other than the
    /// part that defines or describes it takes or gives.
    CallTypes = "L0144", Error, None;
    /// A function two parts of a program both define.
    DefinedTwice = "L0145", Error, None;
    /// A Markdown footnote definition the page leaves out: no reference
    /// uses it, or another with its label comes first.
    FootnoteLeftOut = "L0150", Warning, Some(
        "refer to it where the note belongs, or delete it; a page shows only the footnotes \
         its references use, and of two with one label only the first"
    );

    /// A reference to an id nothing has.
    UnresolvedReference = "L0201", Error, Some(
        "give the node it means that id, or fix the name in the reference"
    );
    /// An id two nodes of the graph claim.
    DuplicateExplicitId = "L0202", Error, Some("give each node an id of its own");

    /// A link to a file that is not in the directory being built.
    BrokenLink = "L0301", Error, Some(
        "fix the path, which is relative to this file (or, with a leading /, to the \
         directory being built), or add the file"
    );
    /// A link's `#fragment` that matches no id of the page it names.
    MissingFragment = "L0302", Error, Some(
        "link to an id the page has, such as a heading's as GitHub makes it; see the page's \
         HTML for its ids"
    );
    /// A link out of the directory being built.
    LinkOutsideRoot = "L0303", Error, Some(
        "build a directory that holds both files, or link with a full URL"
    );
    /// An Org heading or search link, which is left as written.
    OrgSearchLink = "L0304", Note, Some(
        "link to the file itself; Org heading and search links are not resolved yet"
    );
    /// A citation's key that no bibliography of the workspace gives an
    /// entry.
    UnknownCitation = "L0305", Error, Some(
        "cite a key a bibliography of the workspace gives, or add the work to one: an entry \
         of a BibTeX file (.bib), or an item of a CSL-JSON file `[cite] bibliography` lists"
    );
    /// A file `[cite] bibliography` lists that is not a CSL-JSON
    /// bibliography, or an item of one without the key a citation names
    /// it by.
    NotABibliography = "L0306", Error, Some(
        "list a CSL-JSON file, an array of items each with an \"id\"; a BibTeX file (.bib) \
         is a bibliography without being listed"
    );
    /// A file `[cite] style` names that is not a CSL style.
    NotAStyle = "L0307", Error, Some(
        "name a CSL style (.csl), such as one of the Zotero Style Repository's: XML whose \
         root is <style> in the CSL namespace"
    );
    /// A page's citations that the citation processor could not format,
    /// or formatted with a warning, such as of a date that is not one.
    CitationsNotFormatted = "L0308", Warning, Some(
        "give each variable the style shows a value of its kind in the works the page \
         cites: a date such as `issued` a CSL date, {\"date-parts\": [[2020]]}, and a name \
         such as `author` a list of names"
    );

    /// An id given to more than one element of a page.
    DuplicateId = "L0401", Error, Some("give each element an id of its own");
    /// Two or more sources that would write the same file of the site.
    ConflictingOutputs = "L0402", Error, Some(
        "rename one of the files, move it to another directory, or leave it out with \
         --exclude, so that each writes a page of its own"
    );
    /// A `--style` that names no file the site copies.
    StyleNotFound = "L0403", Error, Some(
        "give a path from the directory being built to a .css file in it, or a URL"
    );
    /// An `--exclude` pattern that matches nothing.
    ExcludeUnused = "L0404", Warning, Some(
        "check the pattern: one without / matches a name at any depth, one with / the \
         path from the directory being built"
    );
    /// A shared node that differs between the pages that have it.
    SharedNodeDiffers = "L0405", Warning, Some(
        "make the node the same in every page that has it"
    );
    /// An output directory `lim build` may not clear.
    UnsafeOutput = "L0406", Error, None;
    /// An output directory that holds the directory being built.
    OutputHoldsRoot = "L0407", Error, Some(
        "give --out a directory outside the one being built, or one inside it"
    );
    /// TeX math that is not rendered, so the page shows its source.
    MathNotRendered = "L0408", Warning, Some(
        "fix the TeX; if it is not meant as math, write it in a code span or escape its `$`"
    );
    /// A file the settings name for the site that the site does not have.
    SiteFileNotFound = "L0409", Error, Some(
        "give a path from the directory being built to a file in it"
    );
    /// A value in a page's front matter that the site cannot read.
    FrontMatterValue = "L0410", Warning, None;

    /// Something the target dialect cannot carry.
    Lost = "L0501", Warning, None;
    /// Something a readable emitter wrote to read naturally, so that it
    /// does not read back exactly.
    Changed = "L0502", Note, None;
    /// A conversion refused because something would be lost.
    NotConverted = "L0503", Error, Some("pass --accept-loss to convert anyway");
    /// A canonical form refused because it would not be faithful.
    NoCanonicalForm = "L0504", Error, None;

    /// A request with no receipt yet.
    NoReceipt = "L0601", Warning, Some(
        "run the work (`lim effects run`) and pass its receipts file with --receipts"
    );
    /// A receipt that reports a failure.
    FailedReceipt = "L0602", Warning, Some(
        "the receipts file says why each failed; fix that and run the work again"
    );
    /// A receipt for work nothing asks for.
    UnusedReceipt = "L0603", Warning, Some(
        "make the receipts file again from the requests as they are now \
         (`lim effects requests`)"
    );
    /// Receipts that answer the same request differently.
    ConflictingReceipts = "L0604", Warning, Some(
        "keep one receipt for each request in the receipts file"
    );
    /// A code block marked `run` whose code changed since it was run: the
    /// output shown is from before.
    StaleRun = "L0605", Warning, Some(
        "run it again with `lim run`, or the editor's Run command"
    );
    /// A code block marked `run` in a language `lim run` cannot run.
    UnrunnableBlock = "L0606", Warning, Some(
        "lim run runs sh, bash, python, c, rust, lean and tessel blocks; take `run` out of \
         the info string to show the block as code alone"
    );
    /// Two code blocks marked `run` on one page with one name.
    SharedRunName = "L0607", Warning, Some(
        "give each block marked run an id of its own, such as {#tally}; an id of digits \
         alone may be another block's place"
    );

    /// A `Liminal.toml` that is not TOML.
    ConfigSyntax = "L0701", Error, Some(
        "fix the TOML at this place; docs/guide/config.md shows every key"
    );
    /// A section or key `Liminal.toml` does not have.
    UnknownConfigKey = "L0702", Error, None;
    /// A value of the wrong type in `Liminal.toml`.
    ConfigType = "L0703", Error, None;
    /// A value of the right type that is not allowed in `Liminal.toml`.
    ConfigValue = "L0704", Error, None;
    /// A file `lim init` would overwrite.
    InitWouldOverwrite = "L0705", Error, Some(
        "run lim init in a new or empty directory, or move the file away first"
    );
    /// A `[build] out` in `Liminal.toml` that leads out of the site's root.
    OutLeavesRoot = "L0706", Error, Some(
        "name a directory inside the root, such as out = \"site\"; to write the site \
         elsewhere, pass --out"
    );
    /// A `Liminal.toml` found by looking for one that another user could
    /// have written, and so is not read.
    UnsafeConfig = "L0707", Error, None;

    /// An attribute whose value is not of the type its class declares in
    /// `[classes]`: a date, a number or true or false.
    ClassAttributeType = "L0801", Warning, None;
    /// An attribute whose value is not one of those its class allows in
    /// `[classes]`.
    ClassAttributeValue = "L0802", Warning, Some(
        "write one of the values the class allows, or add this one to its list in Liminal.toml"
    );
    /// A node with a class whose declaration in `[classes]` requires an
    /// attribute it does not have.
    MissingClassAttribute = "L0803", Warning, None;
    /// A query that does not parse: in a `lim-query` block, or given to
    /// `lim query`.
    MalformedQuery = "L0804", Error, None;
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<liminal_cir::ResolveDiagnosticCode> for Code {
    fn from(code: liminal_cir::ResolveDiagnosticCode) -> Self {
        match code {
            liminal_cir::ResolveDiagnosticCode::UnresolvedReference => Self::UnresolvedReference,
            liminal_cir::ResolveDiagnosticCode::DuplicateExplicitId => Self::DuplicateExplicitId,
        }
    }
}

/// Where in its file a problem is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// The byte range.
    pub range: Range<usize>,
    /// The line and column of its start, from 0, the column in characters.
    pub start: LineCol,
    /// The line and column of its end, as `start`.
    pub end: LineCol,
}

/// A problem found in what a command read, or that kept it from its work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The file it is in, as the command names it, if it is in one.
    pub file: Option<Utf8PathBuf>,
    /// Where in the file, if it is at one place.
    pub span: Option<Span>,
    /// How bad it is.
    pub severity: Severity,
    /// Which kind of problem it is.
    pub code: Code,
    /// What is wrong, in one line.
    pub message: String,
    /// What to do about it, in one line, if that can be said.
    pub help: Option<String>,
}

impl Problem {
    /// A problem of kind `code`, in no file yet, with the code's severity
    /// and help.
    #[must_use]
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            file: None,
            span: None,
            severity: code.severity(),
            code,
            message: message.into(),
            help: code.help().map(str::to_owned),
        }
    }

    /// The problem a dialect reported, at its place in `file`, whose lines
    /// `lines` indexes.
    #[must_use]
    pub fn of_diagnostic(
        file: impl Into<Utf8PathBuf>,
        lines: &LineIndex,
        diagnostic: &crate::Diagnostic,
    ) -> Self {
        Self::new(diagnostic.code, diagnostic.message.clone())
            .in_file(file)
            .at(diagnostic.range.clone(), lines)
    }

    /// The problem resolving reported, at its subject's place in `file`,
    /// whose lines `lines` indexes, if it has one.
    #[must_use]
    pub fn of_resolving(
        file: impl Into<Utf8PathBuf>,
        lines: &LineIndex,
        diagnostic: &liminal_cir::ResolveDiagnostic,
    ) -> Self {
        let problem = Self::new(diagnostic.code.into(), diagnostic.message.clone()).in_file(file);
        match diagnostic.range {
            Some(range) => problem.at(
                usize::try_from(range.start).unwrap_or(usize::MAX)
                    ..usize::try_from(range.end).unwrap_or(usize::MAX),
                lines,
            ),
            None => problem,
        }
    }

    /// The problem in `file`.
    #[must_use]
    pub fn in_file(mut self, file: impl Into<Utf8PathBuf>) -> Self {
        self.file = Some(file.into());
        self
    }

    /// The problem at byte range `range` of the file whose lines `lines`
    /// indexes.
    #[must_use]
    pub fn at(self, range: Range<usize>, lines: &LineIndex) -> Self {
        let start = lines.line_col(range.start, Encoding::Utf32);
        let end = lines.line_col(range.end.max(range.start), Encoding::Utf32);
        self.placed(Span { range, start, end })
    }

    /// The problem at `span`, placed by its producer.
    #[must_use]
    pub fn placed(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    /// The problem with `help` instead of the code's.
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// The problem with `severity` instead of the code's.
    #[must_use]
    pub fn with_severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }
}

/// The problem's first line, as `lim` prints it:
/// `path:line:column: error[L0301]: message`, the line and column from 1.
/// Without a place it starts `path: `, and without a file with the
/// severity. The help, if any, is not part of it.
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{file}")?;
            if let Some(span) = &self.span {
                let (line, column) = span.start.one_based();
                write!(f, ":{line}:{column}")?;
            }
            f.write_str(": ")?;
        }
        write!(f, "{}[{}]: {}", self.severity, self.code, self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_grouped() {
        let mut seen = std::collections::BTreeSet::new();
        for code in Code::ALL {
            let text = code.as_str();
            assert!(seen.insert(text), "{text} given twice");
            assert!(
                text.len() == 5
                    && text.starts_with('L')
                    && text[1..].bytes().all(|b| b.is_ascii_digit()),
                "{text}"
            );
        }
        let sorted: Vec<_> = Code::ALL.iter().map(|code| code.as_str()).collect();
        assert!(sorted.is_sorted(), "codes are declared in order");
    }

    #[test]
    fn a_problem_prints_its_place_severity_and_code() {
        let lines = LineIndex::new("# A\n\nSee [b](gone.md).\n");
        let problem = Problem::new(Code::BrokenLink, "broken local link to gone.md")
            .in_file("docs/a.md")
            .at(9..22, &lines);
        assert_eq!(
            problem.to_string(),
            "docs/a.md:3:5: error[L0301]: broken local link to gone.md"
        );
        let span = problem.span.as_ref().unwrap();
        assert_eq!(span.start, LineCol { line: 2, column: 4 });
        assert_eq!(
            span.end,
            LineCol {
                line: 2,
                column: 17
            }
        );
        assert_eq!(problem.help.as_deref(), Code::BrokenLink.help());
        let problem =
            Problem::new(Code::ExcludeUnused, "--exclude x matched nothing").in_file("docs");
        assert_eq!(
            problem.to_string(),
            "docs: warning[L0404]: --exclude x matched nothing"
        );
        let problem = Problem::new(
            Code::ConflictingOutputs,
            "a and b would both be written to a.html",
        )
        .with_severity(Severity::Warning);
        assert_eq!(
            problem.to_string(),
            "warning[L0402]: a and b would both be written to a.html"
        );
    }

    #[test]
    fn resolving_problems_are_placed_at_their_subject() {
        let lines = LineIndex::new("ab\ncd");
        let diagnostic = liminal_cir::ResolveDiagnostic {
            code: liminal_cir::ResolveDiagnosticCode::UnresolvedReference,
            subject: None,
            range: Some(liminal_hir::SourceRange { start: 3, end: 5 }),
            message: "nothing has the id \"x\"".to_owned(),
        };
        let problem = Problem::of_resolving("a.md", &lines, &diagnostic);
        assert_eq!(
            problem.to_string(),
            "a.md:2:1: error[L0201]: nothing has the id \"x\""
        );
        let unplaced = liminal_cir::ResolveDiagnostic {
            range: None,
            ..diagnostic
        };
        assert_eq!(
            Problem::of_resolving("a.md", &lines, &unplaced).to_string(),
            "a.md: error[L0201]: nothing has the id \"x\""
        );
    }
}
