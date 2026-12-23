//! The merged graph of a site: every page's graph, made again and merged,
//! with a `liminal.links-to` relation from each link to the page it
//! points at. Only `--graph` and [`super::Built::graph`] ask for it; the
//! site is rendered page by page.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use liminal_cir::DerivedGraph;
use liminal_cir::view::GraphView;
use liminal_cir::workspace::{self, DebugSourceV2, Merger};
use liminal_dialect::pipeline;
use liminal_hir::reserved;
use liminal_id::{JurisdictionKey, PathId, SourceId};
use liminal_workspace::{Loaded, Target};

/// The merged graph of every page of `site`.
pub(super) fn merged_graph(site: &Loaded) -> Result<DerivedGraph> {
    let workspace = &site.workspace;
    let registry = workspace.registry();
    let mut merger = Merger::default();
    for file in workspace.files() {
        let graph = workspace
            .graph(&file.name)
            .with_context(|| format!("resolve {}", site.path(&file.name)))?;
        merger.add(Arc::unwrap_or_clone(graph));
    }
    let basis = pipeline::workspace_basis(
        workspace
            .files()
            .map(|file| (file.name.as_str(), file.hash)),
    );
    let mut graph = merger.finish(basis).graph;
    let links = {
        let view = GraphView::new(&graph).context("view the merged graph")?;
        let mut links = Vec::new();
        // Each page's links, by where they were read.
        let mut at: HashMap<&str, HashMap<(usize, usize), usize>> = HashMap::new();
        for node in view.nodes() {
            let Some(href) = registry
                .schema_for_kind(node.kind())
                .and_then(|schema| schema.kind(node.kind()))
                .and_then(|kind| kind.href)
            else {
                continue;
            };
            if node.str_attr(href).is_none() {
                continue;
            }
            let Some(document) = node.document() else {
                continue;
            };
            let Some(name) = document.str_attr(reserved::PATH) else {
                continue;
            };
            let Some(file) = workspace.file(name) else {
                continue;
            };
            let by_range = at.entry(name).or_insert_with(|| {
                file.links
                    .iter()
                    .enumerate()
                    .map(|(index, link)| ((link.range.start, link.range.end), index))
                    .collect()
            });
            let Some(provenance) = node.provenance().or_else(|| document.provenance()) else {
                continue;
            };
            let range = node.provenance().map_or((0, 0), |p| {
                (
                    usize::try_from(p.range.start).unwrap_or(usize::MAX),
                    usize::try_from(p.range.end).unwrap_or(usize::MAX),
                )
            });
            let Some(&index) = by_range.get(&range) else {
                continue;
            };
            if let Some(Target::File { name: target, .. }) = workspace.target(name, index)
                && workspace.file(target).is_some()
            {
                let target = liminal_cir::document_node_id(SourceId::from_name(target));
                links.push((node.id(), target, provenance));
            }
        }
        links
    };
    workspace::add_relations(&mut graph, reserved::LINKS_TO, links);
    Ok(graph)
}

/// `graph.json`: the merged graph of `site` as compact debug JSON, on one
/// line.
pub(super) fn graph_json(site: &Loaded) -> Result<Vec<u8>> {
    let graph = merged_graph(site)?;
    let sources = site
        .workspace
        .files()
        .map(|file| DebugSourceV2 {
            holder: JurisdictionKey::Path(PathId(file.name.clone().into())),
            source: pipeline::source_basis(&file.name, file.text.as_bytes()),
        })
        .collect();
    let json = workspace::serialize_debug_v2_compact(&workspace::to_debug_v2(&graph, sources))
        .map_err(|error| anyhow::anyhow!("graph.json: {error}"))?;
    Ok(json)
}
