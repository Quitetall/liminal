//! Writing a graph as Tessel.
//!
//! A Tessel graph holds its source in its nodes' literals, so the emitter
//! writes them in order and a file reads back byte for byte. A node of
//! another schema has no Tessel form: its text is written as a comment,
//! and it is reported as lost by the coverage check.

use liminal_dialect::emit::{Coverage, Covered, Emission, Emitter};
use liminal_dialect::view::NodeRef;

use crate::kinds::{EXTERN, FUNCTION, TEXT, UNPARSED};

/// Writes any graph as `tessel@1`.
#[derive(Debug)]
pub struct TesselEmitter;

/// The `tessel@1` emitter.
pub static TESSEL_EMITTER: TesselEmitter = TesselEmitter;

const ALL: &[&str] = &["*"];

static COVERAGE: Coverage = Coverage {
    dialect: "tessel@1",
    kinds: &[
        Covered {
            kind: FUNCTION,
            attributes: ALL,
        },
        Covered {
            kind: EXTERN,
            attributes: ALL,
        },
        Covered {
            kind: TEXT,
            attributes: &[],
        },
        Covered {
            kind: UNPARSED,
            attributes: &[],
        },
        Covered {
            kind: "literal",
            attributes: &[],
        },
    ],
};

fn is_tessel(node: NodeRef<'_>) -> bool {
    [FUNCTION, EXTERN, TEXT, UNPARSED]
        .iter()
        .any(|k| node.is(k))
}

impl Emitter for TesselEmitter {
    fn coverage(&self) -> &'static Coverage {
        &COVERAGE
    }

    fn emit(&self, document: NodeRef<'_>, out: &mut Emission<'_>) {
        for node in out.content_children(document) {
            if is_tessel(node) {
                out.text.push_str(node.own_literal().unwrap_or(""));
                continue;
            }
            let text = node.text();
            if !out.text.is_empty() && !out.text.ends_with('\n') {
                out.text.push('\n');
            }
            // Every line ending the lexer knows (LF, CRLF, a lone CR) ends
            // the comment, so each piece gets its own `-- `: no text of
            // another graph can end a comment and become code.
            for line in text.split(['\n', '\r']).filter(|line| !line.is_empty()) {
                out.text.push_str("-- ");
                out.text.push_str(line);
                out.text.push('\n');
            }
        }
    }

    fn by_parts(&self) -> bool {
        true
    }
}
