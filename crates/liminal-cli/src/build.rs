//! `lim build`: every file of a directory through its dialect into one
//! graph, written out as a site of linked HTML pages.
//!
//! Not built yet: [`build_site`] refuses every directory.

use anyhow::{Result, bail};
use camino::Utf8PathBuf;

/// What `lim build` reads and where it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOptions {
    /// The directory to read.
    pub root: Utf8PathBuf,
    /// The directory to write the site to.
    pub out: Utf8PathBuf,
    /// A receipts file from an effect runner, whose results are recorded.
    pub receipts: Option<Utf8PathBuf>,
}

/// The result of building a site.
#[derive(Debug, Clone)]
pub struct Built {
    /// The pages written, relative to the site root.
    pub pages: Vec<Utf8PathBuf>,
    /// The files copied as they are, relative to the site root.
    pub assets: Vec<Utf8PathBuf>,
    /// Problems found, one line each.
    pub diagnostics: Vec<String>,
    /// The merged graph of every page.
    pub graph: liminal_cir::DerivedGraph,
}

/// Build the site described by `options`.
///
/// # Errors
///
/// Always, for now: `lim build` is not built yet.
pub fn build_site(options: &BuildOptions) -> Result<Built> {
    let _ = options;
    bail!("lim build is not built yet")
}
