//! Writing a graph as `text@1`.
//!
//! Text carries paragraphs of lines and nothing else. A paragraph's
//! literals are written as they are and its line breaks as line endings.
//! Any other block (a heading, a list item, a quote, a code block) is
//! written as its text in a paragraph of its own; any other inline node is
//! written as its text, and a footnote reference as its number in
//! brackets. A node of a kind that is not `prose@1`'s, such as
//! a data value, is a block too, so the texts of two values are not run
//! together. Those kinds are reported as lost by the coverage
//! check, so the emitter reports only what that check cannot see: a hard
//! break, an empty paragraph, and paragraph content that does not read back
//! as written. A
//! `text@1` graph has no line ending, NUL or line-final space or tab in a
//! literal, no empty line and no break at the end of a paragraph, so those
//! are reported when another graph has them.

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;
use liminal_prose::kinds::{
    CITATION, CODE, CODE_BLOCK, EMPH, FOOTNOTE_REFERENCE, FRONT_MATTER, HARD_BREAK, HTML_BLOCK,
    HTML_INLINE, IMAGE, LINK, MATH, PARAGRAPH, SOFT_BREAK, SPAN, STRIKE, STRONG, THEMATIC_BREAK,
    UNDERLINE,
};

use crate::fold;

/// Writes any graph as `text@1`.
#[derive(Debug)]
pub struct TextEmitter;

/// The `text@1` emitter.
pub static TEXT_EMITTER: TextEmitter = TextEmitter;

static COVERAGE: Coverage = Coverage {
    dialect: "text@1",
    kinds: &[
        Covered {
            kind: PARAGRAPH,
            attributes: &[],
        },
        Covered {
            kind: "literal",
            attributes: &[],
        },
        Covered {
            kind: SOFT_BREAK,
            attributes: &[],
        },
        Covered {
            kind: HARD_BREAK,
            attributes: &[],
        },
    ],
};

/// One step of the walk over a document.
enum Step<'v> {
    /// Write a node.
    Node(NodeRef<'v>),
    /// End the paragraph being written.
    End,
}

/// What was last written to the paragraph being written.
#[derive(Clone, Copy)]
enum Last<'v> {
    /// Nothing: the paragraph is empty.
    Start,
    /// A non-empty literal; `lost` if a loss was already reported for it.
    Literal { node: NodeRef<'v>, lost: bool },
    /// The text of a node the coverage check reports as lost.
    Other,
    /// A line break.
    Break(NodeRef<'v>),
}

/// Paragraphs as they are written, joined by blank lines.
struct Writer<'v> {
    text: String,
    paragraph: String,
    last: Last<'v>,
}

impl<'v> Writer<'v> {
    fn new() -> Self {
        Self {
            text: String::new(),
            paragraph: String::new(),
            last: Last::Start,
        }
    }

    /// Write a literal, reporting what in it does not read back as
    /// written.
    fn literal(&mut self, node: NodeRef<'v>, text: &str, out: &mut Emission<'_>) {
        if text.is_empty() {
            return;
        }
        let mut lost = false;
        if text.contains(['\n', '\r']) {
            out.lose(
                node,
                "a line ending inside a literal is written as a line break",
            );
            lost = true;
        }
        if text.contains('\0') {
            out.lose(node, "NUL is written as U+FFFD");
            lost = true;
        }
        self.paragraph.push_str(text);
        self.last = Last::Literal { node, lost };
    }

    /// Write the text of a node the coverage check reports as lost.
    fn other(&mut self, text: &str) {
        if !text.is_empty() {
            self.paragraph.push_str(text);
            self.last = Last::Other;
        }
    }

    /// Report spaces or tabs that end the current line, which reading the
    /// text back drops.
    fn end_line(&self, out: &mut Emission<'_>) {
        if let Last::Literal { node, lost: false } = self.last
            && self.paragraph.ends_with([' ', '\t'])
        {
            out.lose(node, "spaces and tabs at the end of a line are dropped");
        }
    }

    /// Write a line break.
    fn line_break(&mut self, node: NodeRef<'v>, out: &mut Emission<'_>) {
        self.end_line(out);
        if node.kind() == HARD_BREAK {
            out.lose(node, "a hard line break is written as a plain line break");
        } else if matches!(self.last, Last::Start | Last::Break(_)) {
            out.lose(
                node,
                "a line break with no text before it on its line is dropped or splits the paragraph",
            );
        }
        self.paragraph.push('\n');
        self.last = Last::Break(node);
    }

    /// End the paragraph being written. Blank lines and blank paragraphs
    /// are left for [`fold`].
    fn end(&mut self, out: &mut Emission<'_>) {
        self.end_line(out);
        if let Last::Break(node) = self.last
            && node.kind() != HARD_BREAK
        {
            out.lose(node, "a line break at the end of a paragraph is dropped");
        }
        self.last = Last::Start;
        if self.paragraph.is_empty() {
            return;
        }
        if !self.text.is_empty() {
            self.text.push_str("\n\n");
        }
        self.text.push_str(&self.paragraph);
        self.paragraph.clear();
    }
}

impl Emitter for TextEmitter {
    fn coverage(&self) -> &'static Coverage {
        &COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        let mut writer = Writer::new();
        // Front matter (GFM's) is not text; coverage reports it lost.
        let mut stack: Vec<Step<'_>> = out
            .content_children(document)
            .into_iter()
            .filter(|node| !node.is(FRONT_MATTER))
            .rev()
            .map(Step::Node)
            .collect();
        while let Some(step) = stack.pop() {
            let node = match step {
                Step::End => {
                    writer.end(out);
                    continue;
                }
                Step::Node(node) => node,
            };
            if let Some(text) = node.literal() {
                writer.literal(node, text, out);
                continue;
            }
            if let Some((_, text)) = out.region_text(node) {
                writer.end(out);
                writer.other(text);
                writer.end(out);
                continue;
            }
            match node.kind() {
                SOFT_BREAK | HARD_BREAK => writer.line_break(node, out),
                // A citation is its text as written; coverage reports it
                // lost.
                CODE | HTML_INLINE | CITATION => writer.other(node.own_literal().unwrap_or("")),
                // A footnote reference is its number in brackets, as HTML
                // shows it, in the paragraph it is in.
                FOOTNOTE_REFERENCE => writer.other(&match node.int_attr("number") {
                    Some(number) => format!("[{number}]"),
                    None => format!("[{}]", node.str_attr("label").unwrap_or("")),
                }),
                CODE_BLOCK | HTML_BLOCK => {
                    writer.end(out);
                    writer.other(node.own_literal().unwrap_or(""));
                    writer.end(out);
                }
                THEMATIC_BREAK => writer.end(out),
                // The superset's span and math are their text: math its
                // TeX. Coverage reports both kinds lost.
                EMPH | STRONG | STRIKE | UNDERLINE | LINK | IMAGE | SPAN | MATH => {
                    stack.extend(out.content_children(node).into_iter().rev().map(Step::Node));
                }
                kind => {
                    writer.end(out);
                    let children = out.content_children(node);
                    if kind == PARAGRAPH
                        && children
                            .iter()
                            .all(|child| child.literal().is_some_and(str::is_empty))
                    {
                        out.lose(node, "an empty paragraph cannot be written in plain text");
                    }
                    stack.push(Step::End);
                    stack.extend(children.into_iter().rev().map(Step::Node));
                }
            }
        }
        writer.end(out);
        out.text.push_str(&fold(&writer.text, 0));
    }
}
