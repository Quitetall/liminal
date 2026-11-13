//! `lim compile`: one CommonMark file through the dialect pipeline
//! (bytes → tree → Human IR → graph) to a chosen output.

use std::collections::BTreeMap;
use std::fs;

use anyhow::{Context, Result};
use camino::Utf8Path;
use liminal_id::{ContentHash, JurisdictionKey, PathId, SourceId, TransactionId};
use liminal_revision::{BasisComponent, BasisPerspective, WorkspaceBasis};

/// What `lim compile` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileTarget {
    /// HTML, as the CommonMark specification renders it.
    Html,
    /// An indented outline of the syntax tree with source byte ranges.
    Tree,
    /// The Human IR document as JSON.
    Hir,
    /// The resolved graph as stable debug JSON.
    Graph,
}

/// Compile the CommonMark file at `path` to `target`.
///
/// # Errors
///
/// Fails if the file cannot be read, is not UTF-8, or cannot be lowered or
/// resolved.
pub fn compile_file(path: &Utf8Path, target: CompileTarget) -> Result<Vec<u8>> {
    let bytes = fs::read(path).with_context(|| format!("read {path}"))?;
    let source =
        std::str::from_utf8(&bytes).with_context(|| format!("{path}: source must be UTF-8"))?;
    let tree = liminal_commonmark::parse(source);
    match target {
        CompileTarget::Html => return Ok(liminal_commonmark::to_html(&tree).into_bytes()),
        CompileTarget::Tree => return Ok(liminal_commonmark::outline(&tree).into_bytes()),
        CompileTarget::Hir | CompileTarget::Graph => {}
    }
    let name = path.as_str().trim_start_matches("./").to_owned();
    let path_id = PathId(name.clone().into());
    let holder = JurisdictionKey::Path(path_id.clone());
    let source_basis = liminal_source::SourceBasis {
        source: SourceId::from_name(&name),
        content_hash: ContentHash::of(&bytes),
    };
    let hir = liminal_commonmark::lower(&tree, source_basis.clone(), bytes.len() as u64)
        .with_context(|| format!("lower {path}"))?;
    if target == CompileTarget::Hir {
        let mut json = serde_json::to_vec_pretty(&hir)?;
        json.push(b'\n');
        return Ok(json);
    }
    let basis = WorkspaceBasis {
        transaction: TransactionId::new(),
        perspective: BasisPerspective::DurableOnly,
        components: BTreeMap::from([(
            holder.clone(),
            BasisComponent::FileContent {
                path: path_id,
                hash: source_basis.content_hash,
            },
        )]),
    };
    let resolved = liminal_cir::resolve(&hir, &basis).with_context(|| format!("resolve {path}"))?;
    let graph = liminal_cir::to_debug_v1(&resolved.graph, holder, source_basis);
    liminal_cir::serialize_debug_v1(&graph).map_err(|error| anyhow::anyhow!(error))
}
