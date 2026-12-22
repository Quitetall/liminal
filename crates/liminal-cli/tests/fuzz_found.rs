//! Bugs the fuzz targets (`fuzz/`) found in code being changed elsewhere
//! when they were found, each pinned by a test that fails until it is
//! fixed: ignored, with the bug named. The shrunk inputs are in
//! `fuzz/regressions/`. Run them with
//! `cargo test -p liminal-cli --test fuzz_found -- --ignored`, and drop the
//! `#[ignore]` with the fix.

use std::collections::BTreeSet;
use std::sync::Arc;

use liminal_commonmark::Gfm;
use liminal_dialect::html::SiteOptions;
use liminal_workspace::{AnalyzeOptions, Target, Via, Workspace, WorkspaceOptions, analyze};

/// The values of the `id` attributes of `html`, which holds no raw HTML.
fn ids(html: &str) -> BTreeSet<String> {
    html.split(" id=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect()
}

/// liminal-workspace: a footnote reference inside a footnote definition
/// that nothing references is an anchor of the page (`fnref-e`), but the
/// page does not render that definition, so it has no such id, and a link
/// to `#fnref-e` passes the check. (The page lists footnote `e` with a back
/// link to `#fnref-e`, as cmark-gfm does.) Found by the `analyze` target;
/// `fuzz/regressions/analyze/footnote-reference-in-unreferenced-definition`.
#[test]
#[ignore = "liminal-workspace: anchors of footnote references the page does not render"]
fn a_footnote_reference_the_page_does_not_render_is_no_anchor() {
    let text = "[^n]:[^e]\n[^e]:";
    let options = AnalyzeOptions {
        body: Some(SiteOptions::default()),
        ..AnalyzeOptions::default()
    };
    let registry = liminal_workspace::dialects();
    let file = analyze(&registry, "input.md", Arc::from(text), &Gfm, &options);
    let body = file.body.as_ref().expect("a body");
    let anchors: BTreeSet<String> = file.anchors.iter().map(|a| a.id.clone()).collect();
    assert_eq!(anchors, ids(&body.html), "the page {:?}", body.html);
}

/// liminal-workspace: moving a file to a name with `?` writes the name into
/// links as it is, so `[x](c?.md)` points at `c` with a query and no longer
/// at the file. `rename.rs`'s `raw_destination` encodes white space,
/// controls, `<` and `>`, but not `?`, `#` or `%` (its comment says `%` is
/// encoded). Found by the `workspace_ops` target;
/// `fuzz/regressions/workspace_ops/move-to-name-with-question-mark`.
#[test]
#[ignore = "liminal-workspace: a rename writes `?`, `#` and `%` of a new name unencoded"]
fn a_move_to_a_name_with_a_query_mark_keeps_its_links() {
    for new in ["c?.md", "c#.md", "c%41.md"] {
        let mut workspace =
            Workspace::new(liminal_workspace::dialects(), WorkspaceOptions::default());
        workspace.update("a.md", "[x](b.md)\n");
        workspace.update("b.md", "# B\n");
        let rename = workspace.rename_file("b.md", new).expect("a rename");
        let edits = &rename.edits["a.md"];
        let mut text = "[x](b.md)\n".to_owned();
        for edit in edits.iter().rev() {
            text.replace_range(edit.range.clone(), &edit.new_text);
        }
        workspace.remove("b.md");
        workspace.update(new, "# B\n");
        workspace.update("a.md", text.clone());
        assert_eq!(
            workspace.target("a.md", 0),
            Some(&Target::File {
                name: new.to_owned(),
                via: Via::Source,
            }),
            "moved to {new}, the link is {text:?}"
        );
    }
}
