//! Bounds on nesting, so that every recursive walk in the pipeline is
//! bounded.
//!
//! Parsers read openers nested deeper than [`MAX_NESTING`] as text and say
//! so in one diagnostic. Regions embedded in other regions are lowered at
//! most [`MAX_EMBED_DEPTH`] deep. A graph view refuses `contains` nesting
//! deeper than [`MAX_DEPTH`].

/// The deepest syntactic nesting a parser opens. Deeper openers are read as
/// text, with the diagnostic "nesting deeper than 128 levels is read as
/// text".
pub const MAX_NESTING: usize = 128;

/// The deepest chain of embedded regions that is lowered or rendered.
pub const MAX_EMBED_DEPTH: usize = 4;

/// The deepest `contains` nesting a graph view accepts.
pub use liminal_cir::view::MAX_DEPTH;

/// The diagnostic a parser gives once when it reads deep openers as text.
pub const NESTING_MESSAGE: &str = "nesting deeper than 128 levels is read as text";
