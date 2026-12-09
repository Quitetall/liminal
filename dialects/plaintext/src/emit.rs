//! Writing a graph as `text@1`.
//!
//! Text carries paragraphs of lines and nothing else. A paragraph's
//! literals are written as they are and its line breaks as line endings.
//! Any other block (a heading, a list item, a quote, a code block) is
//! written as its text in a paragraph of its own; any other inline node is
//! written as its text. Those kinds are reported as lost by the coverage
//! check, so the emitter reports only what that check cannot see.

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;
use liminal_prose::kinds::{
    BLOCK_QUOTE, CODE, CODE_BLOCK, HARD_BREAK, HEADING, HTML_BLOCK, HTML_INLINE, ITEM, LIST,
    PARAGRAPH, SOFT_BREAK, THEMATIC_BREAK,
};

use crate::normalize;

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

/// Paragraphs as they are written, joined by blank lines.
#[derive(Default)]
struct Writer {
    text: String,
    paragraph: String,
}

impl Writer {
    /// End the paragraph being written. Blank lines and blank paragraphs
    /// are left for [`normalize`] to fold.
    fn end(&mut self) {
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
        let mut writer = Writer::default();
        let mut stack: Vec<Step<'_>> = out
            .content_children(document)
            .into_iter()
            .rev()
            .map(Step::Node)
            .collect();
        while let Some(step) = stack.pop() {
            let node = match step {
                Step::End => {
                    writer.end();
                    continue;
                }
                Step::Node(node) => node,
            };
            if let Some(text) = node.literal() {
                writer.paragraph.push_str(text);
                continue;
            }
            if let Some((_, text)) = out.region_text(node) {
                writer.end();
                writer.paragraph.push_str(text);
                writer.end();
                continue;
            }
            match node.kind() {
                SOFT_BREAK => writer.paragraph.push('\n'),
                HARD_BREAK => {
                    out.lose(node, "a hard line break is written as a plain line break");
                    writer.paragraph.push('\n');
                }
                CODE | HTML_INLINE => {
                    writer.paragraph.push_str(node.own_literal().unwrap_or(""));
                }
                CODE_BLOCK | HTML_BLOCK => {
                    writer.end();
                    writer.paragraph.push_str(node.own_literal().unwrap_or(""));
                    writer.end();
                }
                THEMATIC_BREAK => writer.end(),
                PARAGRAPH | HEADING | LIST | ITEM | BLOCK_QUOTE => {
                    writer.end();
                    stack.push(Step::End);
                    stack.extend(out.content_children(node).into_iter().rev().map(Step::Node));
                }
                _ => stack.extend(out.content_children(node).into_iter().rev().map(Step::Node)),
            }
        }
        writer.end();
        out.text.push_str(&normalize(&writer.text));
    }
}
