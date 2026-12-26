//! A small language for finding [`Element`]s across a workspace, for `lim
//! query`, `lim-query` blocks and the language server's `liminal.query`.
//!
//! A query is terms separated by white space, and an element matches when
//! every term does. A `-` before a term negates it.
//!
//! | Term | Matches an element that… |
//! |---|---|
//! | `class:NAME` | has the class `NAME` |
//! | `kind:KIND` | is of that kind: `heading`, `task`, `list-item`, `paragraph`, `div`, `span`, `code`, `link`, `table` or `record` |
//! | `path:GLOB` | is in a file the pattern matches, or under a directory it matches (see [`Glob`]) |
//! | `id:NAME` | has the id `NAME` |
//! | `attr.KEY` | has the attribute `KEY` |
//! | `attr.KEY=V`, `attr.KEY!=V` | has `KEY` with the value `V`; or does not |
//! | `attr.KEY<V`, `<=`, `>`, `>=` | has `KEY` with a value before or after `V`: compared as numbers when both are, else as text, so ISO dates compare as dates |
//! | `links-to:PATH`, `links-to:PATH#ID` | holds a link to the file `PATH` (to its id `ID`); a heading holds its section's links |
//! | `linked-from:PATH` | is linked to from the file `PATH`: by its id, or as part of a page linked without one |
//! | `cites:KEY` | holds a citation of the work `KEY` (`@KEY` too); a heading holds its section's citations |
//! | `text:WORD`, or `WORD` alone | has `WORD` in its text, in any case |
//!
//! A comma in a value means any of them: `class:task,bug`. A value in
//! double quotes may hold spaces and commas, and `\"` and `\\` for a quote
//! and a backslash: `text:"fix login"`. Two more terms shape the results:
//! `sort:FIELD` or `sort:-FIELD` (descending), where `FIELD` is `path`,
//! `text` or `attr.KEY`, and `limit:N`. Without `sort:`, elements come in
//! file order, then in source order.
//!
//! [`Query::parse`] never panics: a query that does not parse is a
//! [`QueryError`] with the bytes of the query it is about and a hint.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::ops::Range;

use crate::analysis::FileAnalysis;
use crate::config::is_number;
use crate::element::{Element, ElementKind};
use crate::glob::Glob;
use crate::target::Target;
use crate::workspace::{Workspace, fragment_names};

/// A query, parsed (see the [module](self) for the language).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    terms: Vec<Term>,
    sort: Vec<SortKey>,
    limit: Option<usize>,
}

/// A query that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError {
    /// The bytes of the query the error is about.
    pub at: Range<usize>,
    /// What is wrong.
    pub message: String,
    /// What to write instead.
    pub hint: String,
}

impl QueryError {
    fn new(at: Range<usize>, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            at,
            message: message.into(),
            hint: hint.into(),
        }
    }

    /// The column where the error starts in `query`, the text it was
    /// parsed from, counted in characters from 1.
    #[must_use]
    pub fn column(&self, query: &str) -> usize {
        query
            .get(..self.at.start)
            .map_or(1, |before| before.chars().count() + 1)
    }
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for QueryError {}

/// One term: a test, maybe negated.
#[derive(Debug, Clone, PartialEq)]
struct Term {
    negated: bool,
    test: Test,
}

/// What [`Parser::term`] read.
enum Step {
    /// A term.
    Term(Term),
    /// `sort:` or `limit:`.
    Shaped,
    /// The end of the query.
    End,
}

/// What a term tests. Each list means any of its values.
#[derive(Debug, Clone, PartialEq)]
enum Test {
    Class(Vec<String>),
    Kind(Vec<ElementKind>),
    Path(Vec<Glob>),
    Id(Vec<String>),
    Has(String),
    Compare {
        key: String,
        op: Op,
        values: Vec<String>,
    },
    /// Paths, each with a fragment or none.
    LinksTo(Vec<(String, Option<String>)>),
    LinkedFrom(Vec<String>),
    /// The keys of works.
    Cites(Vec<String>),
    /// Words, in lower case.
    Text(Vec<String>),
}

/// How `attr.KEY` compares its value with the query's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// One key of `sort:`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SortKey {
    field: SortField,
    descending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SortField {
    Path,
    Text,
    Attribute(String),
}

/// The fields a term can name before `:`.
const FIELDS: &str = "class, kind, path, id, links-to, linked-from, cites, text, sort and \
                      limit, and attr.KEY";

/// One element a query found: the file it is in and the element.
#[derive(Debug, Clone, Copy)]
pub struct Match<'w> {
    /// The file.
    pub file: &'w FileAnalysis,
    /// The element.
    pub element: &'w Element,
}

/// A value of a term, as written, and the bytes it was written in.
type Value = (String, Range<usize>);

/// Reads a query's text.
struct Parser<'q> {
    text: &'q str,
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    /// Whether the term ends here: at white space or the end.
    fn at_end_of_term(&self) -> bool {
        self.peek().is_none_or(char::is_whitespace)
    }

    /// A value in double quotes, the opening quote next.
    fn quoted(&mut self) -> Result<Value, QueryError> {
        let start = self.at;
        self.bump();
        let mut value = String::new();
        loop {
            match self.bump() {
                None => {
                    return Err(QueryError::new(
                        start..self.at,
                        "a quoted value is not closed",
                        "end it with a double quote: text:\"fix login\"",
                    ));
                }
                Some('"') => return Ok((value, start..self.at)),
                Some('\\') if matches!(self.peek(), Some('"' | '\\')) => {
                    value.extend(self.bump());
                }
                Some(c) => value.push(c),
            }
        }
    }

    /// One or more values separated by commas, up to the end of the term.
    /// `what` names the term, for errors.
    fn values(&mut self, what: &str, term: usize) -> Result<Vec<Value>, QueryError> {
        let mut values = Vec::new();
        loop {
            let start = self.at;
            if self.peek() == Some('"') {
                values.push(self.quoted()?);
            } else {
                while let Some(c) = self.peek() {
                    if c.is_whitespace() || c == ',' {
                        break;
                    }
                    if c == '"' {
                        return Err(QueryError::new(
                            self.at..self.at + 1,
                            "a double quote inside a value",
                            "put the whole value in double quotes: text:\"say \\\"hi\\\"\"",
                        ));
                    }
                    self.bump();
                }
                if self.at == start {
                    let message = if values.is_empty() {
                        format!("`{what}` needs a value")
                    } else {
                        format!("an empty value in `{what}`")
                    };
                    let hint = if values.is_empty() {
                        format!("write a value right after it, with no space: {what}VALUE")
                    } else {
                        "write a value after each comma, or leave the comma out".to_owned()
                    };
                    return Err(QueryError::new(term..self.at.max(term + 1), message, hint));
                }
                values.push((self.text[start..self.at].to_owned(), start..self.at));
            }
            match self.peek() {
                Some(',') => {
                    self.bump();
                }
                None => return Ok(values),
                Some(c) if c.is_whitespace() => return Ok(values),
                Some(_) => {
                    return Err(QueryError::new(
                        self.at..self.at + self.peek().map_or(1, char::len_utf8),
                        "a quoted value must be followed by a space or a comma",
                        "put a space between terms, and a comma between values",
                    ));
                }
            }
        }
    }

    /// `attr.KEY`, then maybe an operator and values; `attr.` read.
    fn attribute(&mut self, term: usize) -> Result<Test, QueryError> {
        let start = self.at;
        while let Some(c) = self.peek() {
            if c.is_whitespace() || matches!(c, '=' | '!' | '<' | '>' | '"' | ',') {
                break;
            }
            self.bump();
        }
        let key = self.text[start..self.at].to_owned();
        if key.is_empty() {
            return Err(QueryError::new(
                term..self.at,
                "`attr.` needs the key of an attribute",
                "write attr.status, attr.status=open or attr.due<2027-01-01",
            ));
        }
        if self.at_end_of_term() {
            return Ok(Test::Has(key));
        }
        let op_start = self.at;
        let op = match self.bump() {
            Some('=') => Op::Eq,
            Some('!') if self.peek() == Some('=') => {
                self.bump();
                Op::Ne
            }
            Some('<') if self.peek() == Some('=') => {
                self.bump();
                Op::Le
            }
            Some('<') => Op::Lt,
            Some('>') if self.peek() == Some('=') => {
                self.bump();
                Op::Ge
            }
            Some('>') => Op::Gt,
            _ => {
                return Err(QueryError::new(
                    op_start..self.at,
                    format!("`attr.{key}` is followed by something that is not an operator"),
                    "compare with =, !=, <, <=, > or >=, as in attr.status!=done",
                ));
            }
        };
        let written = &self.text[term..self.at];
        let values = self.values(written, term)?;
        if !matches!(op, Op::Eq | Op::Ne) && values.len() > 1 {
            return Err(QueryError::new(
                values[1].1.start - 1..self.at,
                format!("`{written}` compares with one value"),
                "a comma means any of several values only after = and !=",
            ));
        }
        Ok(Test::Compare {
            key,
            op,
            values: values.into_iter().map(|(value, _)| value).collect(),
        })
    }

    /// The next term: a test, `sort:` or `limit:` (written into `query`),
    /// or the end.
    fn term(&mut self, query: &mut Query) -> Result<Step, QueryError> {
        self.skip_space();
        let start = self.at;
        if self.peek().is_none() {
            return Ok(Step::End);
        }
        let mut negated = false;
        if self.peek() == Some('-') {
            self.bump();
            if self.at_end_of_term() {
                return Err(QueryError::new(
                    start..self.at,
                    "a `-` with nothing after it",
                    "write the term to leave out right after it: -class:done",
                ));
            }
            negated = true;
        }
        let head = self.at;
        if self.text[head..].starts_with("attr.") {
            self.at += "attr.".len();
            let test = self.attribute(start)?;
            return Ok(Step::Term(Term { negated, test }));
        }
        // A field's name: up to `:`, or else the term is text.
        let mut name_end = head;
        for (offset, c) in self.text[head..].char_indices() {
            if c.is_whitespace() || matches!(c, ':' | '"' | ',') {
                name_end = head + offset;
                break;
            }
            name_end = head + offset + c.len_utf8();
        }
        let name = &self.text[head..name_end];
        if self.text[name_end..].starts_with(':') && !name.is_empty() {
            self.at = name_end + 1;
            let written = &self.text[head..self.at];
            let test = match name {
                "sort" | "limit" => {
                    if negated {
                        return Err(QueryError::new(
                            start..self.at,
                            format!("`{written}` cannot be negated"),
                            "leave the - out; to reverse the order, write sort:-FIELD",
                        ));
                    }
                    let values = self.values(written, head)?;
                    if name == "sort" {
                        sort_keys(values, &mut query.sort)?;
                    } else {
                        query.limit = Some(limit(&values, query.limit, head..self.at)?);
                    }
                    return Ok(Step::Shaped);
                }
                "class" | "id" | "path" | "text" | "links-to" | "linked-from" | "cites"
                | "kind" => field(name, self.values(written, head)?)?,
                _ => {
                    return Err(QueryError::new(
                        head..name_end,
                        format!("`{name}` is not a field"),
                        format!(
                            "the fields are {FIELDS}; to look for text with a colon, put it in \
                             double quotes"
                        ),
                    ));
                }
            };
            return Ok(Step::Term(Term { negated, test }));
        }
        // A bare word means `text:`; one that looks like a comparison
        // probably meant an attribute.
        if let Some(op) = name.find(['=', '<', '>']) {
            let key = name[..op].trim_end_matches('!');
            let hint = if key.is_empty() {
                "to look for this text, put it in double quotes".to_owned()
            } else {
                format!(
                    "to test an attribute, write attr.{key}{}",
                    &name[key.len()..]
                )
            };
            return Err(QueryError::new(
                head..name_end,
                format!("`{name}` is not a term"),
                hint,
            ));
        }
        let values = self.values("text:", head)?;
        Ok(Step::Term(Term {
            negated,
            test: Test::Text(
                values
                    .into_iter()
                    .map(|(value, _)| value.to_lowercase())
                    .collect(),
            ),
        }))
    }
}

/// The test of `name:` with `values`.
fn field(name: &str, values: Vec<Value>) -> Result<Test, QueryError> {
    let strings = |values: Vec<Value>| values.into_iter().map(|(value, _)| value).collect();
    Ok(match name {
        "class" => Test::Class(strings(values)),
        "id" => Test::Id(strings(values)),
        "path" => Test::Path(values.iter().map(|(value, _)| Glob::new(value)).collect()),
        "text" => Test::Text(
            values
                .into_iter()
                .map(|(value, _)| value.to_lowercase())
                .collect(),
        ),
        "kind" => {
            let mut kinds = Vec::with_capacity(values.len());
            for (value, at) in values {
                let Some(kind) = ElementKind::named(&value) else {
                    let names: Vec<&str> =
                        ElementKind::ALL.iter().map(|kind| kind.name()).collect();
                    let (last, rest) = names.split_last().expect("there are kinds");
                    return Err(QueryError::new(
                        at,
                        format!("`{value}` is not a kind"),
                        format!("the kinds are {} or {last}", rest.join(", ")),
                    ));
                };
                kinds.push(kind);
            }
            Test::Kind(kinds)
        }
        "cites" => {
            let mut keys = Vec::with_capacity(values.len());
            for (value, at) in values {
                let key = value.strip_prefix('@').unwrap_or(&value);
                if key.is_empty() {
                    return Err(QueryError::new(
                        at,
                        "`cites:` needs the key of a work",
                        "write the key a citation names it by: cites:knuth84",
                    ));
                }
                keys.push(key.to_owned());
            }
            Test::Cites(keys)
        }
        "links-to" => {
            let mut targets = Vec::with_capacity(values.len());
            for (value, at) in values {
                let (path, fragment) = match value.split_once('#') {
                    Some((path, fragment)) => (path, Some(fragment).filter(|f| !f.is_empty())),
                    None => (value.as_str(), None),
                };
                let path = clean_path(path);
                if path.is_empty() {
                    return Err(QueryError::new(
                        at,
                        "`links-to:` needs the path of a file",
                        "write it from the root: links-to:notes/a.md or links-to:notes/a.md#id",
                    ));
                }
                targets.push((path.to_owned(), fragment.map(str::to_owned)));
            }
            Test::LinksTo(targets)
        }
        _ => {
            let mut paths = Vec::with_capacity(values.len());
            for (value, at) in values {
                let path = clean_path(&value);
                if path.is_empty() || value.contains('#') {
                    return Err(QueryError::new(
                        at,
                        "`linked-from:` needs the path of a file, without a fragment",
                        "write it from the root: linked-from:index.md",
                    ));
                }
                paths.push(path.to_owned());
            }
            Test::LinkedFrom(paths)
        }
    })
}

/// A path from the root as a query may write it: without `./` or a
/// leading `/`.
fn clean_path(path: &str) -> &str {
    let mut path = path;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    path.trim_start_matches('/')
}

/// Add the keys of `sort:` to `keys`.
fn sort_keys(values: Vec<Value>, keys: &mut Vec<SortKey>) -> Result<(), QueryError> {
    for (value, at) in values {
        let (descending, field) = match value.strip_prefix('-') {
            Some(field) => (true, field),
            None => (false, value.as_str()),
        };
        let field = match field {
            "path" => SortField::Path,
            "text" => SortField::Text,
            _ => match field.strip_prefix("attr.").filter(|key| !key.is_empty()) {
                Some(key) => SortField::Attribute(key.to_owned()),
                None => {
                    return Err(QueryError::new(
                        at,
                        format!("cannot sort by `{field}`"),
                        "sort by path, text or attr.KEY, with a - before it to reverse: \
                         sort:-attr.due",
                    ));
                }
            },
        };
        keys.push(SortKey { field, descending });
    }
    Ok(())
}

/// The number `limit:` gives, `before` being one given already.
fn limit(values: &[Value], before: Option<usize>, term: Range<usize>) -> Result<usize, QueryError> {
    if before.is_some() {
        return Err(QueryError::new(
            term,
            "`limit:` is given twice",
            "give one limit",
        ));
    }
    let (value, at) = &values[0];
    match value.parse::<usize>() {
        Ok(limit) if limit > 0 && values.len() == 1 => Ok(limit),
        _ => Err(QueryError::new(
            at.start..values.last().map_or(at.end, |(_, last)| last.end),
            format!("`limit:{value}` is not a whole number above 0"),
            "write how many to show at most: limit:20",
        )),
    }
}

/// `a` and `b` compared as numbers if both are, else as text.
fn compare(a: &str, b: &str) -> Ordering {
    if is_number(a)
        && is_number(b)
        && let (Ok(x), Ok(y)) = (a.parse::<f64>(), b.parse::<f64>())
    {
        return x.total_cmp(&y);
    }
    a.cmp(b)
}

/// Whether `haystack` holds `needle`, which is in lower case, in any case.
fn contains_folded(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        let needle = needle.as_bytes();
        return haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle));
    }
    haystack.to_lowercase().contains(needle)
}

/// Whether `glob` matches the file `name` or a directory it is under.
fn path_matches(glob: &Glob, name: &str) -> bool {
    let mut at = name;
    loop {
        if glob.matches(at) {
            return true;
        }
        match at.rsplit_once('/') {
            Some((dir, _)) => at = dir,
            None => return false,
        }
    }
}

/// The links of each file that `linked-from:` names, by the file they
/// point at, each with its fragment (`None` for the page as a whole).
type LinkedFrom<'w> = HashMap<&'w str, Vec<Option<&'w str>>>;

/// What a run of a query works out once, rather than for each element.
struct Run<'w> {
    workspace: &'w Workspace,
    /// For each term, by index, the files a `linked-from:` term's files
    /// link to.
    linked_from: Vec<Option<LinkedFrom<'w>>>,
}

/// Where the links of a file each point, for `links-to:`.
struct FileLinks<'w> {
    /// The link indices, by where each link starts.
    by_start: Vec<usize>,
    file: &'w FileAnalysis,
}

impl<'w> FileLinks<'w> {
    fn new(file: &'w FileAnalysis) -> Self {
        let mut by_start: Vec<usize> = (0..file.links.len()).collect();
        by_start.sort_by_key(|&at| file.links[at].range.start);
        Self { by_start, file }
    }

    /// The indices of the links inside `range`.
    fn within(&self, range: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        let links = &self.file.links;
        let first = self
            .by_start
            .partition_point(|&at| links[at].range.start < range.start);
        self.by_start[first..]
            .iter()
            .copied()
            .take_while(move |&at| links[at].range.start < range.end)
            .filter(move |&at| links[at].range.end <= range.end)
    }
}

impl<'w> Run<'w> {
    fn new(query: &Query, workspace: &'w Workspace) -> Self {
        let linked_from = query
            .terms
            .iter()
            .map(|term| {
                let Test::LinkedFrom(paths) = &term.test else {
                    return None;
                };
                let mut found: LinkedFrom<'w> = HashMap::new();
                for path in paths {
                    let Some(file) = workspace.file(path) else {
                        continue;
                    };
                    for (at, link) in file.links.iter().enumerate() {
                        let target = match workspace.target(&file.name, at) {
                            Some(Target::File { name, .. }) => name.as_str(),
                            Some(Target::SamePage) => file.name.as_str(),
                            _ => continue,
                        };
                        found
                            .entry(target)
                            .or_default()
                            .push(link.fragment.as_deref());
                    }
                }
                Some(found)
            })
            .collect();
        Self {
            workspace,
            linked_from,
        }
    }

    /// Whether `element` of `file` passes the test of term `at`, before
    /// negation. `links` are the file's links, made when first needed.
    fn passes(
        &self,
        at: usize,
        test: &Test,
        file: &'w FileAnalysis,
        element: &Element,
        links: &mut Option<FileLinks<'w>>,
    ) -> bool {
        match test {
            Test::Class(classes) => element.classes.iter().any(|class| classes.contains(class)),
            Test::Kind(kinds) => kinds.contains(&element.kind),
            Test::Path(globs) => globs.iter().any(|glob| path_matches(glob, &file.name)),
            Test::Id(ids) => element.id.as_ref().is_some_and(|id| ids.contains(id)),
            Test::Has(key) => element.attribute(key).is_some(),
            Test::Compare { key, op, values } => {
                let value = element.attribute(key);
                let equal = || {
                    value.is_some_and(|value| {
                        values
                            .iter()
                            .any(|wanted| compare(value, wanted) == Ordering::Equal)
                    })
                };
                match op {
                    Op::Eq => equal(),
                    Op::Ne => !equal(),
                    Op::Lt | Op::Le | Op::Gt | Op::Ge => value.is_some_and(|value| {
                        let order = compare(value, &values[0]);
                        match op {
                            Op::Lt => order == Ordering::Less,
                            Op::Le => order != Ordering::Greater,
                            Op::Gt => order == Ordering::Greater,
                            _ => order != Ordering::Less,
                        }
                    }),
                }
            }
            Test::Text(words) => words
                .iter()
                .any(|word| contains_folded(&element.text, word)),
            Test::LinksTo(targets) => {
                let links = links.get_or_insert_with(|| FileLinks::new(file));
                links.within(element.extent()).any(|link| {
                    let target = match self.workspace.target(&file.name, link) {
                        Some(Target::File { name, .. }) => name.as_str(),
                        Some(Target::SamePage) => file.name.as_str(),
                        _ => return false,
                    };
                    let fragment = file.links[link].fragment.as_deref();
                    targets.iter().any(|(path, id)| {
                        path == target
                            && id.as_deref().is_none_or(|id| {
                                fragment.is_some_and(|fragment| fragment_names(fragment, id))
                            })
                    })
                })
            }
            Test::Cites(keys) => {
                // The cites are in source order, and none holds another.
                let extent = element.extent();
                let from = file
                    .cites
                    .partition_point(|cite| cite.range.start < extent.start);
                file.cites[from..]
                    .iter()
                    .take_while(|cite| cite.range.start < extent.end)
                    .any(|cite| cite.range.end <= extent.end && keys.contains(&cite.key))
            }
            Test::LinkedFrom(_) => self.linked_from[at]
                .as_ref()
                .and_then(|found| found.get(file.name.as_str()))
                .is_some_and(|fragments| {
                    fragments.iter().any(|fragment| match fragment {
                        None => true,
                        Some(fragment) => element
                            .id
                            .as_deref()
                            .is_some_and(|id| fragment_names(fragment, id)),
                    })
                }),
        }
    }
}

impl Query {
    /// Parse `text` (see the [module](self) for the language). Empty text
    /// is the query that matches every element.
    ///
    /// # Errors
    ///
    /// A [`QueryError`] says where `text` does not parse, and what to
    /// write instead.
    pub fn parse(text: &str) -> Result<Self, QueryError> {
        let mut query = Self::default();
        let mut parser = Parser { text, at: 0 };
        loop {
            match parser.term(&mut query)? {
                Step::Term(term) => query.terms.push(term),
                Step::Shaped => {}
                Step::End => return Ok(query),
            }
        }
    }

    /// The most results the query asks for, with `limit:`.
    #[must_use]
    pub fn limit(&self) -> Option<usize> {
        self.limit
    }

    /// Every element of `workspace` the query matches, in the order it
    /// asks for.
    #[must_use]
    pub fn run<'w>(&self, workspace: &'w Workspace) -> Vec<Match<'w>> {
        self.run_where(workspace, |_| true)
    }

    /// As [`Query::run`], over the files for which `keep` is true, such as
    /// the pages a site writes.
    #[must_use]
    pub fn run_where<'w>(
        &self,
        workspace: &'w Workspace,
        keep: impl Fn(&FileAnalysis) -> bool,
    ) -> Vec<Match<'w>> {
        let run = Run::new(self, workspace);
        let mut found = Vec::new();
        for file in workspace.files().filter(|file| keep(file)) {
            if file.elements.is_empty() {
                continue;
            }
            // Tests of the file alone, once for all its elements.
            let mut file_wide = Vec::with_capacity(self.terms.len());
            for term in &self.terms {
                file_wide.push(match &term.test {
                    Test::Path(globs) => {
                        Some(globs.iter().any(|glob| path_matches(glob, &file.name)))
                    }
                    Test::Cites(_) if file.cites.is_empty() => Some(false),
                    _ => None,
                });
            }
            if self
                .terms
                .iter()
                .zip(&file_wide)
                .any(|(term, passed)| passed.is_some_and(|passed| passed == term.negated))
            {
                continue;
            }
            let mut links = None;
            for element in &file.elements {
                let all = self.terms.iter().enumerate().all(|(at, term)| {
                    let passed = file_wide[at]
                        .unwrap_or_else(|| run.passes(at, &term.test, file, element, &mut links));
                    passed != term.negated
                });
                if all {
                    found.push(Match { file, element });
                }
            }
        }
        if !self.sort.is_empty() {
            found.sort_by(|a, b| self.order(a, b));
        }
        if let Some(limit) = self.limit {
            found.truncate(limit);
        }
        found
    }

    /// The order `sort:` asks for, of two matches; elements without a
    /// sorting attribute come last either way. Matches the keys find equal
    /// keep their order, by file and then source position.
    fn order(&self, a: &Match<'_>, b: &Match<'_>) -> Ordering {
        for key in &self.sort {
            let order = match &key.field {
                SortField::Path => a.file.name.cmp(&b.file.name),
                SortField::Text => a
                    .element
                    .text
                    .to_lowercase()
                    .cmp(&b.element.text.to_lowercase())
                    .then_with(|| a.element.text.cmp(&b.element.text)),
                SortField::Attribute(name) => {
                    match (a.element.attribute(name), b.element.attribute(name)) {
                        (Some(x), Some(y)) => compare(x, y),
                        (Some(_), None) => return Ordering::Less,
                        (None, Some(_)) => return Ordering::Greater,
                        (None, None) => Ordering::Equal,
                    }
                }
            };
            let order = if key.descending {
                order.reverse()
            } else {
                order
            };
            if order != Ordering::Equal {
                return order;
            }
        }
        Ordering::Equal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(text: &str) -> (String, String, String) {
        let error = Query::parse(text).expect_err(text);
        let at = text.get(error.at.clone()).unwrap_or("?").to_owned();
        (at, error.message, error.hint)
    }

    #[test]
    fn terms_parse() {
        let query = Query::parse(
            "class:task,bug -kind:heading attr.status!=done attr.due<=2027-01-01 \
             text:\"fix \\\"the\\\" login\" word links-to:./a.md#x linked-from:/b.md \
             path:notes/** attr.owner sort:-attr.due,path limit:5",
        )
        .unwrap();
        assert_eq!(
            query.terms,
            [
                Term {
                    negated: false,
                    test: Test::Class(vec!["task".into(), "bug".into()])
                },
                Term {
                    negated: true,
                    test: Test::Kind(vec![ElementKind::Heading])
                },
                Term {
                    negated: false,
                    test: Test::Compare {
                        key: "status".into(),
                        op: Op::Ne,
                        values: vec!["done".into()]
                    }
                },
                Term {
                    negated: false,
                    test: Test::Compare {
                        key: "due".into(),
                        op: Op::Le,
                        values: vec!["2027-01-01".into()]
                    }
                },
                Term {
                    negated: false,
                    test: Test::Text(vec!["fix \"the\" login".into()])
                },
                Term {
                    negated: false,
                    test: Test::Text(vec!["word".into()])
                },
                Term {
                    negated: false,
                    test: Test::LinksTo(vec![("a.md".into(), Some("x".into()))])
                },
                Term {
                    negated: false,
                    test: Test::LinkedFrom(vec!["b.md".into()])
                },
                Term {
                    negated: false,
                    test: Test::Path(vec![Glob::new("notes/**")])
                },
                Term {
                    negated: false,
                    test: Test::Has("owner".into())
                },
            ]
        );
        assert_eq!(
            query.sort,
            [
                SortKey {
                    field: SortField::Attribute("due".into()),
                    descending: true
                },
                SortKey {
                    field: SortField::Path,
                    descending: false
                }
            ]
        );
        assert_eq!(query.limit(), Some(5));
        assert_eq!(Query::parse("  \n ").unwrap(), Query::default());
        assert_eq!(
            Query::parse("\"a,b\",C").unwrap().terms[0].test,
            Test::Text(vec!["a,b".into(), "c".into()])
        );
    }

    #[test]
    fn errors_say_where_and_what_to_write() {
        assert_eq!(
            error("class:task colour:x"),
            (
                "colour".into(),
                "`colour` is not a field".into(),
                format!(
                    "the fields are {FIELDS}; to look for text with a colon, put it in double \
                     quotes"
                )
            )
        );
        assert_eq!(error("kind:hedding").0, "hedding");
        assert!(
            error("kind:hedding")
                .2
                .starts_with("the kinds are heading, task")
        );
        assert_eq!(error("text:\"open").1, "a quoted value is not closed");
        assert_eq!(error("class:").1, "`class:` needs a value");
        assert_eq!(error("class:a,").1, "an empty value in `class:`");
        assert_eq!(error("class:a,,b").1, "an empty value in `class:`");
        assert_eq!(error("attr.").1, "`attr.` needs the key of an attribute");
        assert_eq!(error("attr.x=").1, "`attr.x=` needs a value");
        assert_eq!(
            error("attr.x!y").1,
            "`attr.x` is followed by something that is not an operator"
        );
        assert_eq!(error("attr.x<1,2").1, "`attr.x<` compares with one value");
        assert_eq!(
            error("status=open"),
            (
                "status=open".into(),
                "`status=open` is not a term".into(),
                "to test an attribute, write attr.status=open".into()
            )
        );
        assert_eq!(
            error("status!=open").2,
            "to test an attribute, write attr.status!=open"
        );
        assert_eq!(error("-").1, "a `-` with nothing after it");
        assert_eq!(error("-sort:path").1, "`sort:` cannot be negated");
        assert_eq!(error("sort:title").1, "cannot sort by `title`");
        assert_eq!(
            error("limit:0").1,
            "`limit:0` is not a whole number above 0"
        );
        assert_eq!(
            error("limit:x").1,
            "`limit:x` is not a whole number above 0"
        );
        assert_eq!(error("limit:1 limit:2").1, "`limit:` is given twice");
        assert_eq!(
            error("links-to:#x").1,
            "`links-to:` needs the path of a file"
        );
        assert_eq!(
            error("linked-from:a.md#x").1,
            "`linked-from:` needs the path of a file, without a fragment"
        );
        assert_eq!(error("a\"b").1, "a double quote inside a value");
        assert_eq!(
            error("\"a\"b").1,
            "a quoted value must be followed by a space or a comma"
        );
        let wide = "é class:x kind:é";
        let found = Query::parse(wide).unwrap_err();
        assert_eq!(found.column(wide), 16);
    }

    #[test]
    fn values_compare_as_numbers_or_text() {
        assert_eq!(compare("10", "9"), Ordering::Greater);
        assert_eq!(compare("10", "9a"), Ordering::Less);
        assert_eq!(compare("2.0", "2"), Ordering::Equal);
        assert_eq!(compare("2026-12-01", "2027-01-01"), Ordering::Less);
        assert!(contains_folded("Fix the LOGIN page", "login"));
        assert!(contains_folded("Ärger im Büro", "ärger"));
        assert!(!contains_folded("abc", "abx"));
    }

    #[test]
    fn a_path_matches_its_directories() {
        assert!(path_matches(&Glob::new("notes"), "notes/a/b.md"));
        assert!(path_matches(&Glob::new("notes/**"), "notes/a/b.md"));
        assert!(path_matches(&Glob::new("*.md"), "notes/a/b.md"));
        assert!(!path_matches(&Glob::new("notes/*.md"), "notes/a/b.md"));
        assert!(!path_matches(&Glob::new("other"), "notes/a/b.md"));
    }
}
