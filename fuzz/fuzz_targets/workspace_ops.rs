//! A run of operations on a `liminal_workspace::Workspace`, as the language
//! server and `lim serve` make them: pages added, changed and removed,
//! assets, files left out, files moved with the edits a rename makes, and
//! headings and ids renamed. See `liminal_fuzz::ops` for the input.
//!
//! Checks:
//! - rename edits are sorted, do not overlap, and are slices of the texts
//!   they edit (`liminal_workspace::Edits`);
//! - a move, with its edits made, leaves every link that named the moved
//!   file by its name or page pointing at it under its new name, but those
//!   it lists as skipped (when the file keeps its extension, nothing is
//!   left out, and the new name has no `?`, `#` or `%`: see below);
//! - after every operation, the workspace answers as one made at once from
//!   the same files: the tables across files are made from the analyses,
//!   so what it says cannot depend on the order the files came in.

#![no_main]

use std::collections::BTreeMap;
use std::sync::Arc;

use camino::Utf8PathBuf;
use libfuzzer_sys::fuzz_target;
use liminal_commonmark::{Gfm, Gfmx};
use liminal_dialect::Dialect;
use liminal_fuzz::ops::{self, Op};
use liminal_workspace::{Target, Via, Workspace, WorkspaceOptions, dialects};

/// A workspace at `/w/site`, reading Markdown as the superset if
/// `superset`.
fn site(superset: bool) -> Workspace {
    let mut workspace = Workspace::new(
        dialects(),
        WorkspaceOptions {
            root: Some(Utf8PathBuf::from("/w/site")),
            ..WorkspaceOptions::default()
        },
    );
    if superset {
        workspace.read_as(Gfm.id(), &Gfmx);
    }
    workspace
}

/// The pages and their texts.
fn texts(workspace: &Workspace) -> BTreeMap<String, String> {
    workspace
        .files()
        .map(|file| (file.name.clone(), file.text.to_string()))
        .collect()
}

/// How many links point at `name` by its name, its page or with a line
/// after it.
fn links_to(workspace: &Workspace, name: &str) -> usize {
    let mut count = 0;
    for file in workspace.files() {
        for link in 0..file.links.len() {
            if let Some(Target::File { name: target, via }) = workspace.target(&file.name, link)
                && target == name
                && *via != Via::Directory
            {
                count += 1;
            }
        }
    }
    count
}

/// What the workspace says, file by file and across files.
fn answers(workspace: &Workspace) -> Vec<String> {
    let mut said = Vec::new();
    for file in workspace.files() {
        let name = &file.name;
        let targets: Vec<_> = (0..file.links.len())
            .map(|link| workspace.target(name, link))
            .collect();
        said.push(format!(
            "{name} {:?} page {:?}\n  targets {targets:?}\n  backlinks {:?}\n  problems {:?}",
            file.hash,
            workspace.page_of(name),
            workspace.backlinks(name),
            workspace.problems(name),
        ));
    }
    said.push(format!(
        "assets {:?}",
        workspace.assets().collect::<Vec<_>>()
    ));
    said.push(format!("renamed {:?}", workspace.renamed_pages()));
    said.push(format!("all {:?}", workspace.all_problems()));
    said.push(format!("site {:?}", workspace.site_problems()));
    said
}

fuzz_target!(|data: &[u8]| {
    let text = liminal_fuzz::text(data);
    let superset = ops::superset(&text);
    let mut workspace = site(superset);
    let mut excluded = Vec::new();
    for op in ops::parse(&text) {
        match op {
            Op::Update(name, text) => {
                workspace.update(&name, Arc::<str>::from(text));
            }
            Op::Remove(name) => {
                workspace.remove(&name);
            }
            Op::Asset(name) => {
                workspace.add_asset(&name);
            }
            Op::Exclude(path) => {
                workspace.exclude(&path);
                excluded.push(path);
            }
            Op::Move(from, to) => {
                let Ok(rename) = workspace.rename_file(&from, &to) else {
                    continue;
                };
                let texts = texts(&workspace);
                liminal_fuzz::check_edits(&texts, &rename.edits);
                let extension = |name: &str| name.rsplit_once('.').map(|(_, e)| e.to_owned());
                let follow = excluded.is_empty()
                    && texts.contains_key(&from)
                    && extension(&from) == extension(&to);
                let before = links_to(&workspace, &from);
                let page = texts.get(&from).cloned();
                for (file, edits) in &rename.edits {
                    if *file != from {
                        workspace.update(file, liminal_fuzz::apply(&texts[file], edits));
                    }
                }
                workspace.remove(&from);
                match page {
                    Some(text) => {
                        let edits = rename.edits.get(&from).map_or(&[][..], Vec::as_slice);
                        workspace.update(&to, liminal_fuzz::apply(&text, edits));
                    }
                    None => {
                        workspace.add_asset(&to);
                    }
                }
                if follow {
                    let after = links_to(&workspace, &to);
                    assert!(
                        after + rename.skipped.len() >= before,
                        "moving {from} to {to}: {before} links pointed at it, {after} do now, \
                         {} skipped; edits {:?}",
                        rename.skipped.len(),
                        rename.edits
                    );
                }
            }
            Op::Heading(name, heading, new_text) => {
                if let Ok(rename) = workspace.rename_heading(&name, heading, &new_text) {
                    let texts = texts(&workspace);
                    liminal_fuzz::check_edits(&texts, &rename.edits);
                    for (file, edits) in &rename.edits {
                        workspace.update(file, liminal_fuzz::apply(&texts[file], edits));
                    }
                }
            }
            Op::Anchor(name, id, new_id) => {
                if let Ok(rename) = workspace.rename_anchor(&name, &id, &new_id) {
                    let texts = texts(&workspace);
                    liminal_fuzz::check_edits(&texts, &rename.edits);
                    for (file, edits) in &rename.edits {
                        workspace.update(file, liminal_fuzz::apply(&texts[file], edits));
                    }
                }
            }
            Op::Query(name, offset) => {
                std::hint::black_box((
                    workspace.definition(&name, offset),
                    workspace.references(&name, None),
                    workspace.path_completions(&name),
                    workspace.summary(&name),
                    workspace.footnote_labels(&name),
                    workspace.anchors(&name).len(),
                ));
                if let Some(file) = workspace.file(&name) {
                    let ids: Vec<String> = file.anchors.iter().map(|a| a.id.clone()).collect();
                    for id in ids.iter().take(4) {
                        std::hint::black_box(workspace.references(&name, Some(id)));
                    }
                }
            }
        }
    }

    // The same files, all at once.
    let mut fresh = site(superset);
    for path in &excluded {
        fresh.exclude(path);
    }
    let pages = workspace
        .files()
        .map(|file| (file.name.clone(), Arc::clone(&file.text)))
        .collect();
    let assets = workspace.assets().map(str::to_owned).collect();
    fresh.change(pages, assets, Vec::new());
    assert_eq!(
        answers(&workspace),
        answers(&fresh),
        "the workspace and one made at once differ"
    );
});
