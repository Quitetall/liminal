//! Bibliographies for citations: the works a citation can cite, as CSL
//! items.
//!
//! A BibTeX entry is converted to a CSL item ([`bibtex::item`]) as Pandoc
//! converts one, and a CSL-JSON bibliography is read with where each item
//! is written ([`csljson::items`]). [`summary`] says what a work is in a
//! few words, for an editor to show. [`format()`] writes a page's citations
//! and its bibliography in a CSL style ([`Style`]), as Pandoc does.

use std::ops::Range;

use serde_json::Value;

mod case;
mod dates;
mod format;
mod html;
mod names;
mod summary;
mod tex;

pub mod bibtex;
pub mod csljson;

pub use format::{Citation, Cite, Formatted, Style, format};
pub use summary::{Summary, summary};

/// A work of a bibliography: its key, where it is written, and it as a
/// CSL item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its key, which a citation names it by: a BibTeX entry's key, a
    /// CSL-JSON item's `id`.
    pub key: String,
    /// Where it is written in its file: the whole entry or object.
    pub range: Range<usize>,
    /// It as a CSL item, its `id` the key.
    pub csl: Value,
}
