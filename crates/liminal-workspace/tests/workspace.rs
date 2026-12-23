//! The workspace's answers across files: link targets, problems,
//! references, incremental updates, rename edits, completion and hover.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use camino::Utf8PathBuf;
use liminal_workspace::{
    Changed, Item, Location, Rename, RenameError, Target, TextEdit, Via, Workspace,
    WorkspaceOptions,
};

fn workspace_with(options: WorkspaceOptions, files: &[(&str, &str)]) -> Workspace {
    let mut workspace = Workspace::new(common::registry(), options);
    workspace.load(
        files
            .iter()
            .map(|(name, text)| ((*name).to_owned(), Arc::from(*text)))
            .collect(),
    );
    workspace
}

fn workspace(files: &[(&str, &str)]) -> Workspace {
    workspace_with(WorkspaceOptions::default(), files)
}

/// Every problem of the workspace, as `lim` prints it.
/// Every problem as printed, with Windows' path separators in its file
/// name written as `/` so one expectation serves every system. The message
/// is left as it is: it may hold escapes such as `\u{1b}`.
fn said(workspace: &Workspace) -> Vec<String> {
    workspace
        .all_problems()
        .iter()
        .map(|problem| {
            let text = problem.to_string();
            match text.split_once(": ") {
                Some((place, rest)) if cfg!(windows) => {
                    format!("{}: {rest}", place.replace('\\', "/"))
                }
                _ => text,
            }
        })
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// `text` with `edits` made.
fn apply(text: &str, edits: &[TextEdit]) -> String {
    let mut out = text.to_owned();
    for edit in edits.iter().rev() {
        out.replace_range(edit.range.clone(), &edit.new_text);
    }
    out
}

/// The texts of `workspace`'s files after `rename`, for the files it edits.
fn edited(workspace: &Workspace, rename: &Rename) -> Vec<(String, String)> {
    rename
        .edits
        .iter()
        .map(|(name, edits)| {
            let text = &workspace.file(name).expect("a page").text;
            (name.clone(), apply(text, edits))
        })
        .collect()
}

/// The target of the first link of `from` whose destination is
/// `destination`.
fn target<'w>(workspace: &'w Workspace, from: &str, destination: &str) -> &'w Target {
    let file = workspace.file(from).expect("a page");
    let at = file
        .links
        .iter()
        .position(|link| link.destination == destination)
        .unwrap_or_else(|| panic!("no link to {destination}"));
    workspace.target(from, at).expect("a target")
}

fn file(name: &str, via: Via) -> Target {
    Target::File {
        name: name.to_owned(),
        via,
    }
}

#[test]
fn links_resolve_as_the_site_builder_resolves_them_without_its_false_positives() {
    let links = [
        "notes/b.md",
        "notes/b.html",
        "notes/",
        "guide",
        "/guide/index.html",
        "index.html",
        "/",
        "empty/",
        "notes/b.md?x=1#y",
        "src/main.rs:42",
        "src/main.rs:42:7",
        "a.md:3",
        "drafts/x.md",
        ".github/x.md",
        "../up.md",
        "https://e.com",
        "#top",
        "?q",
        "gone.md",
        "img/x.png",
        "report.json.html",
        "%ff.md",
    ];
    let a: String = links.iter().fold(String::new(), |mut text, link| {
        text.push_str("[l](");
        text.push_str(link);
        text.push_str(
            ")

",
        );
        text
    });
    let mut workspace = workspace(&[
        ("a.md", &a),
        ("notes/b.md", "# B\n"),
        ("notes/README.md", "# Notes\n"),
        ("guide/index.md", "# Guide\n"),
        ("empty/c.md", "# C\n"),
        ("report.json", "{}"),
        ("report.md", "# Report\n"),
    ]);
    workspace.add_asset("img/x.png");
    workspace.add_asset("src/main.rs");
    workspace.exclude("drafts");
    let expected = [
        file("notes/b.md", Via::Source),
        file("notes/b.md", Via::Page),
        file("notes/README.md", Via::Directory),
        file("guide/index.md", Via::Directory),
        file("guide/index.md", Via::Page),
        Target::SiteIndex,
        Target::SiteIndex,
        Target::Missing {
            path: "empty".to_owned(),
            directory: true,
        },
        file("notes/b.md", Via::Source),
        file("src/main.rs", Via::LineSuffix),
        file("src/main.rs", Via::LineSuffix),
        file("a.md", Via::LineSuffix),
        Target::Excluded {
            path: "drafts/x.md".to_owned(),
        },
        Target::Excluded {
            path: ".github/x.md".to_owned(),
        },
        Target::Beyond,
        Target::External,
        Target::SamePage,
        Target::Empty,
        Target::Missing {
            path: "gone.md".to_owned(),
            directory: false,
        },
        file("img/x.png", Via::Source),
        file("report.json", Via::Page),
        Target::Missing {
            path: "%ff.md".to_owned(),
            directory: false,
        },
    ];
    for (link, expected) in links.iter().zip(&expected) {
        assert_eq!(&workspace.resolve("a.md", link), expected, "{link}");
    }
    assert_eq!(workspace.page_of("report.json"), Some("report.json.html"));
    assert_eq!(workspace.page_of("report.md"), Some("report.html"));
    // An index page takes over the site's index.
    workspace.update("index.md", "# Home\n");
    assert_eq!(
        workspace.resolve("a.md", "/"),
        file("index.md", Via::Directory)
    );
    assert_eq!(
        workspace.resolve("a.md", "index.html"),
        file("index.md", Via::Page)
    );
}

#[test]
fn a_link_out_of_the_root_and_back_in_finds_its_file() {
    let workspace = workspace_with(
        WorkspaceOptions {
            root: Some(Utf8PathBuf::from("/w/docs")),
            ..WorkspaceOptions::default()
        },
        &[
            ("notes/a.md", "[b](../../docs/b.md) [c](../../c.md)\n"),
            ("b.md", ""),
        ],
    );
    assert_eq!(
        target(&workspace, "notes/a.md", "../../docs/b.md"),
        &file("b.md", Via::Source)
    );
    assert_eq!(
        target(&workspace, "notes/a.md", "../../c.md"),
        &Target::Beyond
    );
    assert_eq!(
        said(&workspace),
        [
            "/w/docs/notes/a.md:1:22: error[L0303]: local link leaves the directory being built: \
          ../../c.md"
        ]
    );
}

/// The site builder's test `an_unmatched_fragment_is_a_diagnostic`, with
/// the same problems.
#[test]
fn an_unmatched_fragment_is_a_problem() {
    let workspace = workspace_with(
        WorkspaceOptions {
            root: Some(Utf8PathBuf::from("src")),
            ..WorkspaceOptions::default()
        },
        &[
            (
                "a.md",
                "See [top](#top-section) and [b](b.md#part).\n\n## Top section\n\n\
                 [here](b.md#here) [t](#top) [i](#in-a) <span id=\"in-a\"></span> \
                 [n](#nowhere) [P](b.md#Part)\n",
            ),
            ("b.md", "# B\n\n## Part\n\n<a id=\"here\"></a>\n"),
        ],
    );
    assert_eq!(
        said(&workspace),
        [
            "src/a.md:5:64: error[L0302]: link fragment #nowhere matches nothing in a.md",
            "src/a.md:5:78: error[L0302]: link fragment #Part matches nothing in b.md",
        ]
    );
}

/// A fragment that matches nothing says what it was likely meant to be:
/// an id that differs only in case or in `.`s (GitHub drops them from
/// heading ids), or a `{#id}` that GFM does not read. Else it names the
/// ids the page has, the first five.
#[test]
fn an_unmatched_fragment_names_what_was_likely_meant() {
    let workspace = workspace(&[
        (
            "a.md",
            "[P](b.md#Part) [v](b.md#version-0.1.0) [o](c.md#options) [n](b.md#nope) \
             [d](d.md#x) [e](e.md#x)\n",
        ),
        ("b.md", "# B\n\n## Part\n\n## Version 0.1.0\n"),
        ("c.md", "# C\n\n## Options {#options}\n"),
        ("d.md", "Only text.\n"),
        ("e.md", "# 1\n# 2\n# 3\n# 4\n# 5\n# 6\n# 7\n"),
    ]);
    let helps: Vec<String> = workspace
        .problems("a.md")
        .iter()
        .map(|problem| problem.help.clone().unwrap_or_default())
        .collect();
    assert_eq!(helps.len(), 6, "{helps:?}");
    assert!(helps[0].starts_with("did you mean #part?"), "{helps:?}");
    assert!(
        helps[1].starts_with("did you mean #version-010?"),
        "{helps:?}"
    );
    assert!(
        helps[2].starts_with("c.md writes {#options}, which only the Markdown superset reads"),
        "{helps:?}"
    );
    assert_eq!(
        helps[3..],
        [
            "link to an id b.md has: #b, #part and #version-010",
            "d.md has no ids to link to; link to the page itself",
            "link to an id e.md has: #1, #2, #3, #4, #5 and 2 more",
        ]
    );
}

/// Links whose path, as written, matches a `[links] ignore` pattern are
/// not checked: links into a deployed site or another one.
#[test]
fn ignored_links_are_not_checked() {
    let workspace = workspace_with(
        WorkspaceOptions {
            root: Some(Utf8PathBuf::from("book")),
            ignore_links: ["*.html", "/copilot/**", "../reference/**"]
                .into_iter()
                .map(liminal_workspace::glob::Glob::new)
                .collect(),
            ..WorkspaceOptions::default()
        },
        &[(
            "a.md",
            "[a](../appendix-00.html) [b](/copilot/how-tos/x) [c](../reference/items/unions.html#u) \
             [d](/codespaces/x) [e](gone.md)\n",
        )],
    );
    let said = said(&workspace);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("/codespaces/x"), "{said:?}");
    assert!(said[1].contains("gone.md"), "{said:?}");
}

/// The site builder's tests of Org links and of ids in the superset, with
/// the same problems.
#[test]
fn org_links_and_written_ids_have_the_builders_problems() {
    let org = workspace(&[
        (
            "a.org",
            "* Home\n- [[file:sub/page.org][page]]\n- [[file:nope.org][missing]]\n- \
             [[sub/page.org][bare]]\n- [[file:sub/page.org::*Page][search]]\n- [[*Home][heading]]\n",
        ),
        ("sub/page.org", "* Page\n"),
    ]);
    assert_eq!(
        said(&org),
        [
            "a.org:3:3: error[L0301]: broken local link to nope.org",
            "a.org:5:3: note[L0304]: Org heading and search links are not resolved; left as \
             written: file:sub/page.org::*Page",
            "a.org:6:3: note[L0304]: Org heading and search links are not resolved; left as \
             written: *Home",
        ]
    );
    // A control character, encoded in the link, is shown escaped.
    let escape = workspace(&[("a.org", "* Home\n- [[*Home%1b%5B2J%07][heading]]\n")]);
    assert_eq!(
        said(&escape),
        [
            "a.org:2:3: note[L0304]: Org heading and search links are not resolved; left as \
          written: *Home\\u{1b}[2J\\u{7}"
        ]
    );
    let mut gfmx = Workspace::new(common::registry(), WorkspaceOptions::default());
    gfmx.read_as("gfm@0.29", &liminal_commonmark::Gfmx);
    gfmx.update(
        "a.md",
        "# B\n\n# X {#b}\n\n::: {#choice .decision status=done}\nText[^1]\n:::\n\n\
         [d]{#twice} and [e]{#twice} and [f]{#fn-1}\n\n[^1]: Note.\n",
    );
    gfmx.update(
        "c.md",
        "[to](a.md#choice) [slug](a.md#b-1) [none](a.md#nope)\n",
    );
    assert_eq!(
        said(&gfmx),
        [
            "a.md:9:1: error[L0401]: id #twice is given to more than one element of a.html",
            "a.md:9:17: error[L0401]: id #twice is given to more than one element of a.html",
            "a.md:9:33: error[L0401]: id #fn-1 is given to more than one element of a.html",
            "c.md:1:36: error[L0302]: link fragment #nope matches nothing in a.md",
        ]
    );
}

#[test]
fn links_left_out_or_to_bare_directories_say_so() {
    let mut workspace = workspace(&[
        ("a.md", "[d](drafts/x.md) [h](.hidden/y.md) [e](empty/)\n"),
        ("empty/c.md", ""),
    ]);
    workspace.exclude("drafts/");
    let problems = workspace.all_problems();
    let says: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        says,
        [
            "a.md:1:1: warning[L0301]: link to a file left out of the build: drafts/x.md",
            "a.md:1:18: warning[L0301]: link to a file left out of the build: .hidden/y.md",
            "a.md:1:36: error[L0301]: broken local link to empty/",
        ]
    );
    assert!(
        problems[2]
            .help
            .as_deref()
            .unwrap()
            .contains("no index or README")
    );
}

#[test]
fn percent_encoded_and_query_fragments_match() {
    let workspace = workspace(&[
        ("a.md", "# Caf\u{e9} au lait\n"),
        (
            "b.md",
            "[x](a.md#caf%C3%A9-au-lait) [y](a.md?v=2#caf\u{e9}-au-lait) [z](<a.md#caf\u{e9} \
             au lait>)\n",
        ),
    ]);
    assert_eq!(
        said(&workspace),
        ["b.md:1:56: error[L0302]: link fragment #caf%C3%A9%20au%20lait matches nothing in a.md"]
    );
}

#[test]
fn references_and_backlinks_name_every_link() {
    let workspace = workspace(&[
        ("a.md", "# A\n\n## Part\n\n[self](#part) [b](b.md)\n"),
        ("b.md", "[a](a.md) [p](a.md#part) [q](a.md#Part)\n"),
        ("c.md", "[p][r]\n\n[r]: a.md#part\n"),
    ]);
    let files = |references: Vec<liminal_workspace::Reference>| {
        references
            .into_iter()
            .map(|reference| (reference.file, reference.link))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        files(workspace.references("a.md", None)),
        [
            ("b.md".to_owned(), 0),
            ("b.md".to_owned(), 1),
            ("b.md".to_owned(), 2),
            ("c.md".to_owned(), 0)
        ]
    );
    assert_eq!(
        files(workspace.references("a.md", Some("part"))),
        [
            ("a.md".to_owned(), 0),
            ("b.md".to_owned(), 1),
            ("c.md".to_owned(), 0)
        ]
    );
    assert_eq!(workspace.backlinks("a.md"), ["b.md", "c.md"]);
    assert_eq!(workspace.backlinks("b.md"), ["a.md"]);
}

#[test]
fn updates_say_what_changed() {
    let mut workspace = workspace(&[
        ("a.md", "# A\n\n[b](b.md#x) [c](c.md)\n"),
        ("b.md", "# X\n"),
    ]);
    // The same text is no work.
    assert!(workspace.update("b.md", "# X\n").is_empty());

    let changed = workspace.update("b.md", "# Y\n");
    assert_eq!(changed.files, set(&["b.md"]));
    assert_eq!(changed.titles_changed, set(&["b.md"]));
    assert_eq!(changed.anchors_changed, set(&["b.md"]));
    assert!(changed.problems_changed.contains("a.md"));
    assert!(!changed.names_changed);
    assert!(
        said(&workspace).contains(
            &"a.md:3:1: error[L0302]: link fragment #x matches nothing in b.md".to_owned()
        )
    );

    let changed = workspace.update("a.md", "# A\n\n[c](c.md)\n");
    assert_eq!(changed.backlinks_changed, set(&["b.md"]));
    assert_eq!(changed.titles_changed, set(&[]));

    let changed = workspace.update("c.md", "# C\n");
    assert!(changed.names_changed);
    assert_eq!(changed.links_changed, set(&["a.md"]));
    assert_eq!(changed.backlinks_changed, set(&["c.md"]));
    assert!(said(&workspace).is_empty(), "{:?}", said(&workspace));

    let changed = workspace.remove("c.md");
    assert_eq!(changed.removed, set(&["c.md"]));
    assert_eq!(changed.links_changed, set(&["a.md"]));
    assert_eq!(
        said(&workspace),
        ["a.md:3:1: error[L0301]: broken local link to c.md"]
    );

    let changed = workspace.add_asset("c.md");
    assert!(changed.links_changed.contains("a.md"));
    assert_eq!(said(&workspace), Vec::<String>::new());
    assert_eq!(workspace.assets().collect::<Vec<_>>(), ["c.md"]);

    // A source that takes another's page moves it.
    let mut pages = workspace_with(
        WorkspaceOptions::default(),
        &[("r.json", "{}"), ("x.md", "[r](r.html)\n")],
    );
    assert_eq!(pages.page_of("r.json"), Some("r.html"));
    let changed = pages.update("r.md", "# R\n");
    assert_eq!(pages.page_of("r.json"), Some("r.json.html"));
    assert!(changed.files.contains("r.json"));
    assert_eq!(target(&pages, "x.md", "r.html"), &file("r.md", Via::Page));
    assert!(changed.links_changed.contains("x.md"));

    let mut all = Changed::default();
    all.merge(changed);
    assert!(all.all().contains("r.md"));
}

#[test]
fn a_heading_rename_follows_duplicate_slugs() {
    let workspace = workspace(&[
        ("d.md", "# A\n\n# A\n\n[self](#a-1)\n"),
        (
            "o.md",
            "[one](d.md#a) [two](d.md#a-1)\n\n| x | [cell](d.md#a) |\n|---|---|\n",
        ),
    ]);
    let rename = workspace.rename_heading("d.md", 0, "B").unwrap();
    assert_eq!(rename.skipped, []);
    assert_eq!(
        edited(&workspace, &rename),
        [
            ("d.md".to_owned(), "# B\n\n# A\n\n[self](#a)\n".to_owned()),
            (
                "o.md".to_owned(),
                "[one](d.md#b) [two](d.md#a)\n\n| x | [cell](d.md#b) |\n|---|---|\n".to_owned()
            ),
        ]
    );
}

#[test]
fn a_heading_rename_keeps_percent_encoding_and_edits_definitions_once() {
    let workspace = workspace(&[
        ("d.md", "## Caf\u{e9}\n"),
        (
            "o.md",
            "[x](d.md#caf%C3%A9) [y](d.md#caf\u{e9}) [r][ref] [s][ref]\n\n[ref]: <d.md#caf%C3%A9>\n",
        ),
    ]);
    let rename = workspace
        .rename_heading("d.md", 0, "R\u{e9}sum\u{e9}")
        .unwrap();
    assert_eq!(
        edited(&workspace, &rename),
        [
            ("d.md".to_owned(), "## R\u{e9}sum\u{e9}\n".to_owned()),
            (
                "o.md".to_owned(),
                "[x](d.md#r%C3%A9sum%C3%A9) [y](d.md#r\u{e9}sum\u{e9}) [r][ref] [s][ref]\n\n[ref]: \
                 <d.md#r%C3%A9sum%C3%A9>\n"
                    .to_owned()
            ),
        ]
    );
    assert_eq!(rename.edits["o.md"].len(), 3);
}

#[test]
fn a_heading_with_a_written_id_keeps_its_links() {
    let mut workspace = Workspace::new(common::registry(), WorkspaceOptions::default());
    workspace.read_as("gfm@0.29", &liminal_commonmark::Gfmx);
    workspace.update("d.md", "# Title {#keep}\n");
    workspace.update("o.md", "[t](d.md#keep)\n");
    let rename = workspace.rename_heading("d.md", 0, "Other").unwrap();
    assert_eq!(
        edited(&workspace, &rename),
        [("d.md".to_owned(), "# Other {#keep}\n".to_owned())]
    );
    // Renaming the written id edits it and its links.
    let rename = workspace.rename_anchor("d.md", "keep", "kept").unwrap();
    assert_eq!(
        edited(&workspace, &rename),
        [
            ("d.md".to_owned(), "# Title {#kept}\n".to_owned()),
            ("o.md".to_owned(), "[t](d.md#kept)\n".to_owned()),
        ]
    );
}

#[test]
fn written_ids_rename_and_made_ones_do_not() {
    let mut workspace = Workspace::new(common::registry(), WorkspaceOptions::default());
    workspace.read_as("gfm@0.29", &liminal_commonmark::Gfmx);
    workspace.update(
        "a.md",
        "# Slug\n\n::: {#choice .decision}\nText[^1]\n:::\n\n<a id=\"here\"></a>\n\n[^1]: N.\n",
    );
    workspace.update("b.md", "[c](a.md#choice) [h](a.md#here) [s](a.md#slug)\n");
    let rename = workspace.rename_anchor("a.md", "choice", "pick").unwrap();
    assert_eq!(
        edited(&workspace, &rename),
        [
            (
                "a.md".to_owned(),
                "# Slug\n\n::: {#pick .decision}\nText[^1]\n:::\n\n<a id=\"here\"></a>\n\n[^1]: N.\n"
                    .to_owned()
            ),
            ("b.md".to_owned(), "[c](a.md#pick) [h](a.md#here) [s](a.md#slug)\n".to_owned()),
        ]
    );
    let rename = workspace.rename_anchor("a.md", "here", "there").unwrap();
    assert_eq!(rename.edits["a.md"].len(), 1);
    assert_eq!(rename.edits["b.md"][0].new_text, "there");
    assert_eq!(
        workspace.rename_anchor("a.md", "slug", "x"),
        Err(RenameError::NotWritten("slug".to_owned()))
    );
    assert_eq!(
        workspace.rename_anchor("a.md", "fn-1", "x"),
        Err(RenameError::NotWritten("fn-1".to_owned()))
    );
    assert!(matches!(
        workspace.rename_anchor("a.md", "choice", "has space"),
        Err(RenameError::Invalid(_))
    ));
    assert!(matches!(
        workspace.rename_anchor("a.md", "choice", "here"),
        Err(RenameError::Invalid(_))
    ));
}

#[test]
fn a_file_move_keeps_each_links_style() {
    let workspace = workspace(&[
        (
            "a.md",
            "[r](notes/b.md) [d](./notes/b.md#x) [root](/notes/b.md) [page](notes/b.html?v=1) \
             [p](<notes/b.md>)\n\n[dir](notes/) [line](src/main.rs:42)\n",
        ),
        (
            "notes/b.md",
            "# B\n\n[up](../a.md) [sib](c.md) [root](/a.md) [me](b.md#x)\n",
        ),
        ("notes/c.md", ""),
        ("notes/README.md", "# Notes\n"),
    ]);
    let rename = workspace
        .rename_file("notes/b.md", "archive/deep/b2.md")
        .unwrap();
    assert_eq!(
        edited(&workspace, &rename),
        [
            (
                "a.md".to_owned(),
                "[r](archive/deep/b2.md) [d](./archive/deep/b2.md#x) [root](/archive/deep/b2.md) \
                 [page](archive/deep/b2.html?v=1) [p](<archive/deep/b2.md>)\n\n[dir](notes/) \
                 [line](src/main.rs:42)\n"
                    .to_owned()
            ),
            (
                "notes/b.md".to_owned(),
                "# B\n\n[up](../../a.md) [sib](../../notes/c.md) [root](/a.md) [me](b2.md#x)\n"
                    .to_owned()
            ),
        ]
    );
}

#[test]
fn moves_of_directories_assets_and_odd_names() {
    let mut workspace = workspace(&[
        (
            "a.md",
            "[dir](notes/) [line](src/main.rs:42) [s](my%20file.md) [t](<my file.md>) \
             [i](img/x.png)\n",
        ),
        ("notes/README.md", "# Notes\n"),
        ("my file.md", ""),
        ("o.org", "[[file:my file.md][x]] [[./notes/README.md]]\n"),
    ]);
    workspace.add_asset("src/main.rs");
    workspace.add_asset("img/x.png");
    let rename = workspace
        .rename_files(&[
            ("notes/README.md", "guide/README.md"),
            ("src/main.rs", "lib/main.rs"),
            ("my file.md", "new [name].md"),
            ("img/x.png", "x.png"),
        ])
        .unwrap();
    assert!(rename.skipped.is_empty(), "{:?}", rename.skipped);
    assert_eq!(
        edited(&workspace, &rename),
        [
            (
                "a.md".to_owned(),
                "[dir](guide/) [line](lib/main.rs:42) [s](new%20%5Bname%5D.md) [t](<new [name].md>) \
                 [i](x.png)\n"
                    .to_owned()
            ),
            (
                "o.org".to_owned(),
                "[[file:new \\[name\\].md][x]] [[./guide/README.md]]\n".to_owned()
            ),
        ]
    );
    assert_eq!(
        workspace.rename_file("gone.md", "x.md"),
        Err(RenameError::NoSuchFile("gone.md".to_owned()))
    );
    assert_eq!(
        workspace.rename_file("a.md", "my file.md"),
        Err(RenameError::Taken("my file.md".to_owned()))
    );
    // Two files may swap names.
    assert!(
        workspace
            .rename_files(&[("a.md", "my file.md"), ("my file.md", "a.md")])
            .is_ok()
    );
}

#[test]
fn completion_hover_and_definitions() {
    let workspace = workspace(&[
        (
            "notes/b.md",
            "---\ntitle: Bee\n---\n# B\n\nFirst *paragraph*\nof b.\n\nSee [a](../a.md#part)[^n].\n\n[^n]: The note.\n",
        ),
        ("a.md", "# A\n\n## Part\n"),
    ]);
    let completions: Vec<(String, bool)> = workspace
        .path_completions("notes/b.md")
        .into_iter()
        .map(|completion| (completion.path, completion.page))
        .collect();
    assert_eq!(completions, [("../a.md".to_owned(), true)]);
    assert_eq!(workspace.footnote_labels("notes/b.md"), ["n"]);
    let anchors: Vec<&str> = workspace
        .anchors("a.md")
        .iter()
        .map(|anchor| anchor.id.as_str())
        .collect();
    assert_eq!(anchors, ["a", "part"]);
    let summary = workspace.summary("notes/b.md").unwrap();
    assert_eq!(summary.title, "Bee");
    assert_eq!(
        summary.first_paragraph.as_deref(),
        Some("First paragraph of b.")
    );
    assert_eq!(workspace.summary("a.md").unwrap().title, "A");

    let b = workspace.file("notes/b.md").unwrap();
    let link = b.text.find("[a]").unwrap() + 1;
    assert_eq!(b.at(link), [Item::Link(0)]);
    let part = workspace
        .file("a.md")
        .unwrap()
        .text
        .find("## Part")
        .unwrap();
    assert_eq!(
        workspace.definition("notes/b.md", link),
        Some(Location {
            file: "a.md".to_owned(),
            range: part..part + "## Part".len()
        })
    );
    let note = b.text.find("[^n]").unwrap();
    let definition = b.text.rfind("[^n]").unwrap();
    assert_eq!(
        workspace.definition("notes/b.md", note + 1),
        Some(Location {
            file: "notes/b.md".to_owned(),
            range: definition..b.text.len() - 1
        })
    );
    assert_eq!(b.footnotes[0].text, "The note.");
}

#[test]
fn graphs_are_kept_or_made_again() {
    let text = "# A\n\n[b](b.md)\n";
    let kept = workspace_with(
        WorkspaceOptions {
            keep_graphs: true,
            ..WorkspaceOptions::default()
        },
        &[("a.md", text)],
    );
    let made = workspace(&[("a.md", text)]);
    assert!(kept.file("a.md").unwrap().graph.is_some());
    assert!(made.file("a.md").unwrap().graph.is_none());
    assert_eq!(kept.graph("a.md"), made.graph("a.md"));
    assert!(made.graph("b.md").is_none());
}

#[test]
fn a_missing_path_is_given_from_the_root_even_with_an_unreadable_escape() {
    let workspace = workspace(&[(
        "notes/a.md",
        "[a](b.md) [b](../docs/%ff.md) [c](/x/%FF%FE.md) [d](../../%ff.md)\n",
    )]);
    let missing = |path: &str| Target::Missing {
        path: path.to_owned(),
        directory: false,
    };
    assert_eq!(
        *target(&workspace, "notes/a.md", "b.md"),
        missing("notes/b.md")
    );
    assert_eq!(
        *target(&workspace, "notes/a.md", "../docs/%ff.md"),
        missing("docs/%ff.md")
    );
    assert_eq!(
        *target(&workspace, "notes/a.md", "/x/%FF%FE.md"),
        missing("x/%FF%FE.md")
    );
    assert_eq!(
        *target(&workspace, "notes/a.md", "../../%ff.md"),
        Target::Beyond
    );
}

#[test]
fn footnote_definitions_nothing_refers_to_are_known() {
    let workspace = workspace(&[(
        "a.md",
        "Text[^a].\n\n[^a]: Used.\n[^b]: Not yet used.\n\n```\n[^c]: Code.\n```\n",
    )]);
    let file = workspace.file("a.md").expect("a page");
    let labels = |footnotes: &[liminal_workspace::FootnoteDefinition]| -> Vec<String> {
        footnotes.iter().map(|f| f.label.clone()).collect()
    };
    assert_eq!(labels(&file.footnotes), ["a"]);
    assert_eq!(labels(&file.unused_footnotes), ["b"]);
    assert_eq!(file.unused_footnotes[0].text, "Not yet used.");
}

#[test]
fn the_classes_pages_use_are_counted() {
    let mut workspace = Workspace::new(common::registry(), WorkspaceOptions::default());
    workspace.read_as(
        liminal_workspace::Markdown::Gfm.dialect().id(),
        liminal_workspace::Markdown::Gfmx.dialect(),
    );
    workspace.load(vec![
        (
            "a.md".to_owned(),
            "# A {.note .task}\n\n[x]{.note}\n".into(),
        ),
        ("b.md".to_owned(), "::: {.task}\nText.\n:::\n".into()),
        ("c.md".to_owned(), "No classes {here}.\n".into()),
    ]);
    let a = workspace.file("a.md").expect("a page");
    assert_eq!(a.classes, ["note", "task"]);
    let classes: Vec<(&str, usize)> = workspace.classes().into_iter().collect();
    assert_eq!(classes, [("note", 1), ("task", 2)]);
}

/// Every link's target, every file's backlinks and problems, as one
/// string per file, to compare two workspaces.
fn state(workspace: &Workspace) -> Vec<String> {
    let mut names: Vec<String> = workspace.files().map(|f| f.name.clone()).collect();
    names.extend(workspace.assets().map(str::to_owned));
    names.sort();
    names
        .iter()
        .map(|name| {
            let targets: Vec<String> = workspace.file(name).map_or_else(Vec::new, |file| {
                (0..file.links.len())
                    .map(|at| format!("{:?}", workspace.target(name, at)))
                    .collect()
            });
            let problems: Vec<String> = workspace
                .problems(name)
                .iter()
                .map(ToString::to_string)
                .collect();
            format!(
                "{name}: {targets:?} <- {:?} {problems:?}",
                workspace.backlinks(name)
            )
        })
        .collect()
}

#[test]
fn links_resolved_again_after_names_change_are_those_a_fresh_load_makes() {
    let files = [
        (
            "index.md",
            "[a](a.md) [d](docs/) [r](/) [x](docs/x.md) [img](pic.png)\n",
        ),
        (
            "a.md",
            "# A\n\n[b](b.md) [up](../a.md) [line](c.md:3) [html](c.html)\n",
        ),
        ("c.md", "[a](a.md#a) [dir](docs) [gone](gone.md)\n"),
        ("docs/x.md", "[i](index.md) [root](../index.md) [y](y.md)\n"),
        ("other/z.md", "[q](../a.md)\n"),
    ];
    let mut workspace = workspace(&files);
    let _ = workspace.add_asset("pic.png");
    // Add the files links wait for, remove and move others.
    let _ = workspace.update("b.md", "# B\n\n[c](c.md)\n");
    let _ = workspace.update("docs/index.md", "# Docs\n\n[x](x.md)\n");
    let _ = workspace.update("gone.md", "# Gone\n");
    let _ = workspace.remove("gone.md");
    let _ = workspace.remove("other/z.md");
    let _ = workspace.remove("pic.png");
    let _ = workspace.update("c.html", "<p>c</p>\n");
    let _ = workspace.update("docs/y.md", "[a](../a.md)\n");
    let _ = workspace.add_asset("docs/y.md");
    let mut fresh = Workspace::new(common::registry(), WorkspaceOptions::default());
    fresh.load(
        workspace
            .files()
            .map(|file| (file.name.clone(), Arc::clone(&file.text)))
            .collect(),
    );
    let _ = fresh.add_asset("docs/y.md");
    assert_eq!(state(&workspace), state(&fresh));
}

#[test]
fn adding_a_file_resolves_again_only_the_links_that_name_it() {
    let mut files: Vec<(String, String)> = (0..200)
        .map(|at| {
            (
                format!("n{at}.md"),
                format!("# N{at}\n\n[next](n{}.md)\n", at + 1),
            )
        })
        .collect();
    files.push(("hub.md".to_owned(), "[new](new.md)\n".to_owned()));
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let mut workspace = workspace(&borrowed);
    let changed = workspace.update("new.md", "# New\n");
    assert!(changed.names_changed);
    assert_eq!(changed.links_changed, set(&["hub.md"]));
    assert_eq!(changed.backlinks_changed, set(&["new.md"]));
    let changed = workspace.remove("n200.md");
    assert_eq!(changed.links_changed, set(&[]));
    let changed = workspace.update("n200.md", "# Back\n");
    assert_eq!(changed.links_changed, set(&["n199.md"]));
}
