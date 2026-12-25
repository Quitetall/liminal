//! The normal form of a Markdown graph, which `tools/gfmx-reference.py`
//! also makes of pandoc's AST, so that the two can be compared. Section 6
//! of `docs/design/superset-plan.md` gives the rules. In short: blocks and
//! inlines are JSON arrays headed by a name; adjacent text merges and runs
//! of spaces and tabs become one space; a paragraph is `para` whether
//! pandoc says `Plain` or `Para`, and tightness is a list's or definition
//! item's; author attributes are `{"id", "classes", "kv"}` with classes and
//! pairs sorted; a footnote reference becomes the note it points at.
//!
//! This file is shared by `tests/gfmx_reference.rs` and
//! `examples/gfmx_norm.rs` through `#[path]`, so the corpus tool and the
//! tests compare with one normaliser.

use std::collections::{BTreeMap, BTreeSet};

use liminal_dialect::view::{GraphView, NodeRef};
use liminal_dialect::{Dialect, HirValue, Registry, pipeline};
use serde_json::{Map, Value, json};

/// The normal form of `markdown` read as `dialect` (which must write
/// `prose@1`), or the pipeline's error.
pub(crate) fn normal_form(dialect: &'static dyn Dialect, markdown: &str) -> Result<Value, String> {
    let mut registry = Registry::new();
    registry.register(dialect);
    let resolved = pipeline::graph(&registry, dialect, "example.md", markdown)
        .map_err(|error| error.to_string())?;
    let view = GraphView::new(&resolved.graph).map_err(|error| error.to_string())?;
    let document = view.documents().next().ok_or("no document")?;
    let mut notes = BTreeMap::new();
    collect_notes(document, &mut notes);
    let mut normaliser = Normaliser {
        notes,
        open: BTreeSet::new(),
    };
    Ok(Value::Array(normaliser.blocks(document)))
}

fn collect_notes<'v>(node: NodeRef<'v>, notes: &mut BTreeMap<String, NodeRef<'v>>) {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if node.is("footnote-definition")
            && let Some(label) = node.str_attr("label")
        {
            notes.entry(label.to_owned()).or_insert(node);
        }
        stack.extend(node.children());
    }
}

struct Normaliser<'v> {
    /// Footnote definitions by label.
    notes: BTreeMap<String, NodeRef<'v>>,
    /// Labels of the notes being written, so that a note referring to
    /// itself is not written forever.
    open: BTreeSet<String>,
}

/// The node's children that are content nodes, not text it carries
/// itself.
fn content(node: NodeRef<'_>) -> Vec<NodeRef<'_>> {
    let skip = usize::from(carries_literal(node) && node.own_literal().is_some());
    node.children().skip(skip).collect()
}

/// Kinds whose first child is their own text rather than content.
fn carries_literal(node: NodeRef<'_>) -> bool {
    matches!(
        node.kind(),
        "code-block" | "code" | "html-block" | "html-inline" | "front-matter" | "math" | "citation"
    )
}

/// The author attributes of a node: `id`, `class` and `attr.*`.
fn attributes(node: NodeRef<'_>) -> Value {
    let mut out = Map::new();
    if !node.is_shared()
        && let Some(id) = node.str_attr("id")
        && !id.is_empty()
    {
        out.insert("id".to_owned(), json!(id));
    }
    let mut classes: BTreeSet<&str> = BTreeSet::new();
    if let Some(HirValue::List(items)) = node.attr("class") {
        for item in items {
            if let HirValue::String(class) = item {
                classes.insert(class);
            }
        }
    }
    if node.is("code-block")
        && let Some(word) = node
            .str_attr("info")
            .and_then(|info| info.split_ascii_whitespace().next())
    {
        classes.insert(word);
    }
    if !classes.is_empty() {
        out.insert("classes".to_owned(), json!(classes));
    }
    let pairs: Vec<Value> = node
        .attributes()
        .filter_map(|(name, value)| match (name.strip_prefix("attr."), value) {
            (Some(key), HirValue::String(value)) => Some(json!([key, value])),
            _ => None,
        })
        .collect();
    if !pairs.is_empty() {
        out.insert("kv".to_owned(), Value::Array(pairs));
    }
    Value::Object(out)
}

/// Append `text` to `out`, merged with text before it, with each run of
/// spaces and tabs as one space and each line ending as a soft break.
fn push_text(out: &mut Vec<Value>, text: &str) {
    for (index, line) in text.split('\n').enumerate() {
        if index > 0
            && !matches!(out.last(), Some(Value::Array(a)) if a.first() == Some(&json!("soft-break")))
        {
            out.push(json!(["soft-break"]));
        }
        if line.is_empty() {
            continue;
        }
        let mut collapsed = String::new();
        let mut space = false;
        for c in line.chars() {
            if c == ' ' || c == '\t' {
                space = true;
            } else {
                if space {
                    collapsed.push(' ');
                    space = false;
                }
                collapsed.push(c);
            }
        }
        if space {
            collapsed.push(' ');
        }
        match out.last_mut() {
            Some(Value::Array(last)) if last.first() == Some(&json!("text")) => {
                if let Some(Value::String(previous)) = last.get_mut(1) {
                    if previous.ends_with(' ') && collapsed.starts_with(' ') {
                        collapsed.remove(0);
                    }
                    previous.push_str(&collapsed);
                }
            }
            _ => out.push(json!(["text", collapsed])),
        }
    }
}

/// `head` followed by `rest`, as one array.
fn array(head: Vec<Value>, rest: Vec<Value>) -> Value {
    let mut all = head;
    all.extend(rest);
    Value::Array(all)
}

/// Whether a list's or definition item's paragraphs are tight: `tight`
/// or `loose` as `tight` says, or `-` when no paragraph is a direct child
/// of one of `holders`.
fn tightness(tight: bool, holders: &[NodeRef<'_>]) -> &'static str {
    let has_paragraph = holders
        .iter()
        .any(|holder| holder.children().any(|child| child.is("paragraph")));
    match (has_paragraph, tight) {
        (false, _) => "-",
        (true, true) => "tight",
        (true, false) => "loose",
    }
}

impl<'v> Normaliser<'v> {
    fn blocks(&mut self, node: NodeRef<'v>) -> Vec<Value> {
        let mut out = Vec::new();
        for child in content(node) {
            if let Some(block) = self.block(child) {
                out.push(block);
            }
        }
        out
    }

    fn inlines(&mut self, node: NodeRef<'v>) -> Vec<Value> {
        let mut out = Vec::new();
        for child in content(node) {
            self.inline(child, &mut out);
        }
        out
    }

    #[allow(clippy::too_many_lines)]
    fn block(&mut self, node: NodeRef<'v>) -> Option<Value> {
        let literal = || {
            node.own_literal()
                .unwrap_or("")
                .trim_end_matches('\n')
                .to_owned()
        };
        Some(match node.kind() {
            "front-matter" | "footnotes" => return None,
            "paragraph" => array(vec![json!("para")], self.inlines(node)),
            "heading" => array(
                vec![
                    json!("heading"),
                    json!(node.int_attr("level").unwrap_or(1)),
                    attributes(node),
                ],
                self.inlines(node),
            ),
            "code-block" => {
                let code = node.own_literal().unwrap_or("");
                let code = code.strip_suffix('\n').unwrap_or(code);
                json!(["code-block", attributes(node), code])
            }
            "html-block" => json!(["html", literal()]),
            "block-quote" => array(vec![json!("quote")], self.blocks(node)),
            "thematic-break" => json!(["hr"]),
            "list" => {
                let items = content(node);
                let kind = if node.bool_attr("ordered") == Some(true) {
                    json!([
                        "ordered",
                        node.int_attr("start").unwrap_or(1),
                        node.str_attr("marker").unwrap_or(".")
                    ])
                } else {
                    json!("bullet")
                };
                let tight = tightness(node.bool_attr("tight") == Some(true), &items);
                let mut head = vec![json!("list"), kind, json!(tight)];
                for item in items {
                    head.push(array(
                        vec![json!("item"), json!(item.str_attr("task"))],
                        self.blocks(item),
                    ));
                }
                Value::Array(head)
            }
            "table" => {
                let align: Vec<String> = match node.attr("align") {
                    Some(HirValue::List(items)) => items
                        .iter()
                        .map(|item| match item {
                            HirValue::String(name) => name.clone(),
                            _ => "none".to_owned(),
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                let mut head = vec![json!("table"), attributes(node), json!(align)];
                for row in content(node) {
                    let mut cells: Vec<Value> = content(row)
                        .into_iter()
                        .map(|cell| Value::Array(self.inlines(cell)))
                        .collect();
                    cells.resize(align.len(), json!([]));
                    head.push(Value::Array(cells));
                }
                Value::Array(head)
            }
            "div" => array(vec![json!("div"), attributes(node)], self.blocks(node)),
            "alert" => array(
                vec![
                    json!("alert"),
                    json!(node.str_attr("type").unwrap_or("")),
                    attributes(node),
                ],
                self.blocks(node),
            ),
            "definition-list" => {
                let mut head = vec![json!("deflist")];
                for item in content(node) {
                    let parts = content(item);
                    let definitions: Vec<NodeRef<'v>> = parts
                        .iter()
                        .copied()
                        .filter(|part| part.is("definition"))
                        .collect();
                    let tight = tightness(item.bool_attr("tight") == Some(true), &definitions);
                    let mut entry = vec![json!("item"), json!(tight)];
                    for part in parts {
                        if part.is("term") {
                            entry.push(array(vec![json!("term")], self.inlines(part)));
                        } else {
                            entry.push(array(vec![json!("def")], self.blocks(part)));
                        }
                    }
                    head.push(Value::Array(entry));
                }
                Value::Array(head)
            }
            other => array(vec![json!(["unknown-block", other])], self.blocks(node)),
        })
    }

    fn inline(&mut self, node: NodeRef<'v>, out: &mut Vec<Value>) {
        if let Some(text) = node.literal() {
            push_text(out, text);
            return;
        }
        let literal = || node.own_literal().unwrap_or("").to_owned();
        let link = |name: &str| node.str_attr(name).unwrap_or("").to_owned();
        let value = match node.kind() {
            "soft-break" => json!(["soft-break"]),
            "hard-break" => json!(["hard-break"]),
            "code" => json!(["code", attributes(node), literal()]),
            "html-inline" => json!(["html", literal()]),
            "emph" | "strong" | "strike" => array(vec![json!(node.kind())], self.inlines(node)),
            // pandoc reads `[x]{.underline}` as a span; Org's underline is
            // the same thing.
            "underline" => array(
                vec![json!("span"), json!({"classes": ["underline"]})],
                self.inlines(node),
            ),
            "link" | "image" => array(
                vec![
                    json!(node.kind()),
                    attributes(node),
                    json!(link("destination")),
                    json!(link("title")),
                ],
                self.inlines(node),
            ),
            "span" => array(vec![json!("span"), attributes(node)], self.inlines(node)),
            // pandoc's `markdown` reads citations; its `commonmark_x` does
            // not (deviation 7). Each cite is `[prefix, key, suffix,
            // suppress-author]`.
            "citation" => array(
                vec![json!("cite")],
                content(node)
                    .into_iter()
                    .map(|cite| {
                        let text = |name: &str| cite.str_attr(name).unwrap_or("").to_owned();
                        json!([
                            text("prefix"),
                            text("key"),
                            text("suffix"),
                            cite.bool_attr("suppress-author") == Some(true)
                        ])
                    })
                    .collect(),
            ),
            "math" => json!([
                "math",
                if node.bool_attr("display") == Some(true) {
                    "display"
                } else {
                    "inline"
                },
                literal()
            ]),
            "footnote-reference" => {
                let label = link("label");
                match self.notes.get(&label).copied() {
                    Some(definition) if self.open.insert(label.clone()) => {
                        let blocks = self.blocks(definition);
                        self.open.remove(&label);
                        array(vec![json!("note")], blocks)
                    }
                    _ => json!(["note-again", label]),
                }
            }
            other => array(vec![json!(["unknown-inline", other])], self.inlines(node)),
        };
        out.push(value);
    }
}
