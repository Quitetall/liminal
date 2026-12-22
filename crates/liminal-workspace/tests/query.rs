//! Elements, queries over them, the problems of declared classes, and
//! links to nodes other than headings.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use liminal_workspace::config::{AttributeType, ClassDecl};
use liminal_workspace::{Element, ElementKind, Query, Workspace, WorkspaceOptions};

/// A workspace of `files`, Markdown read as the superset, with `options`.
fn gfmx_with(options: WorkspaceOptions, files: &[(&str, &str)]) -> Workspace {
    let mut workspace = Workspace::new(common::registry(), options);
    workspace.read_as(
        liminal_workspace::Markdown::Gfm.dialect().id(),
        liminal_workspace::Markdown::Gfmx.dialect(),
    );
    workspace.load(
        files
            .iter()
            .map(|(name, text)| ((*name).to_owned(), Arc::from(*text)))
            .collect(),
    );
    workspace
}

fn gfmx(files: &[(&str, &str)]) -> Workspace {
    gfmx_with(WorkspaceOptions::default(), files)
}

/// Each element as `kind id .classes key=value… | text`.
fn shown(element: &Element) -> String {
    let mut out = element.kind.name().to_owned();
    if let Some(id) = &element.id {
        let _ = write!(out, " #{id}");
    }
    for class in &element.classes {
        let _ = write!(out, " .{class}");
    }
    for (key, value) in &element.attributes {
        let _ = write!(out, " {key}={value}");
    }
    out.push_str(" | ");
    out.push_str(&element.text);
    out
}

/// What `query` finds, as `file: text`.
fn found(workspace: &Workspace, query: &str) -> Vec<String> {
    Query::parse(query)
        .unwrap_or_else(|error| panic!("{query}: {error}"))
        .run(workspace)
        .iter()
        .map(|found| format!("{}: {}", found.file.name, found.element.text))
        .collect()
}

const NOTES: &str = "\
# Notes {.log}

- [ ] Fix login {due=2026-12-30 .urgent}
- [x] Write tests {#tests}
- plain item
- {.idea #shelf}
  A shelf for books

{.quote author=\"Ann Lee\"}
A paragraph with [a span]{.term} in it.

## Fix the build {.task status=open estimate=3}

See [b](b.md#part) and `cargo`{.cmd}.

::: {.note}
A note.
:::

### Detail

```rust {.example}
fn main() {}
```

## Ship it {.task status=done estimate=10}

[Back](#notes)
";

#[test]
fn elements_are_headings_tasks_and_nodes_with_attributes() {
    let workspace = gfmx(&[("notes.md", NOTES), ("b.md", "# B\n\n## Part\n")]);
    let file = workspace.file("notes.md").expect("notes");
    let elements: Vec<String> = file.elements.iter().map(shown).collect();
    assert_eq!(
        elements,
        [
            "heading #notes .log | Notes",
            "task .urgent done=false due=2026-12-30 | Fix login",
            "task #tests done=true | Write tests",
            "list-item #shelf .idea | A shelf for books",
            "paragraph .quote author=Ann Lee | A paragraph with a span in it.",
            "span .term | a span",
            "heading #fix-the-build .task estimate=3 status=open | Fix the build",
            "code .cmd | cargo",
            "div .note | A note.",
            "heading #detail | Detail",
            "code .example | fn main() {}",
            "heading #ship-it .task estimate=10 status=done | Ship it",
        ]
    );
    // A heading's section runs to the next heading of its level or higher.
    let section = |text: &str| {
        let element = file.elements.iter().find(|e| e.text == text).unwrap();
        &file.text[element.extent()]
    };
    assert!(section("Fix the build").starts_with("## Fix the build"));
    assert!(
        section("Fix the build")
            .ends_with(":::\n\n### Detail\n\n```rust {.example}\nfn main() {}\n```\n\n")
    );
    assert!(section("Detail").ends_with("```\n\n"));
    assert!(section("Ship it").ends_with("[Back](#notes)\n"));
    assert_eq!(section("Notes"), &*file.text);
    // Long text is cut.
    let long = format!("# {}\n", "word ".repeat(60));
    let workspace = gfmx(&[("long.md", &long)]);
    let text = &workspace.file("long.md").unwrap().elements[0].text;
    assert!(text.ends_with('…') && text.chars().count() <= 121, "{text}");
}

#[test]
fn tasks_are_found_in_plain_gfm_too() {
    let mut workspace = Workspace::new(common::registry(), WorkspaceOptions::default());
    workspace.load(vec![(
        "todo.md".to_owned(),
        "# Todo\n\n- [ ] One\n  - [x] Two, inside\n- [X] Three\n".into(),
    )]);
    let elements: Vec<String> = workspace
        .file("todo.md")
        .unwrap()
        .elements
        .iter()
        .map(shown)
        .collect();
    assert_eq!(
        elements,
        [
            "heading #todo | Todo",
            "task done=false | One",
            "task done=true | Two, inside",
            "task done=true | Three",
        ]
    );
}

#[test]
fn queries_filter_compare_sort_and_limit() {
    let workspace = gfmx(&[
        ("notes.md", NOTES),
        (
            "b.md",
            "# B\n\n## Part\n\n- [ ] Read [notes](notes.md#tests)\n",
        ),
        (
            "sub/c.md",
            "# C {.task status=open estimate=12}\n\n[home](../notes.md)\n",
        ),
    ]);
    assert_eq!(
        found(&workspace, "class:task"),
        [
            "notes.md: Fix the build",
            "notes.md: Ship it",
            "sub/c.md: C",
        ]
    );
    assert_eq!(
        found(&workspace, "class:task attr.status!=done"),
        ["notes.md: Fix the build", "sub/c.md: C",]
    );
    assert_eq!(
        found(&workspace, "kind:task attr.done=false"),
        ["b.md: Read notes", "notes.md: Fix login",]
    );
    assert_eq!(
        found(&workspace, "kind:task -attr.done=true path:notes.md"),
        ["notes.md: Fix login"]
    );
    // Numbers compare as numbers, dates as text.
    assert_eq!(
        found(&workspace, "attr.estimate>=10"),
        ["notes.md: Ship it", "sub/c.md: C",]
    );
    assert_eq!(
        found(&workspace, "attr.due<2027-01-01"),
        ["notes.md: Fix login"]
    );
    assert_eq!(
        found(&workspace, "attr.estimate sort:-attr.estimate"),
        [
            "sub/c.md: C",
            "notes.md: Ship it",
            "notes.md: Fix the build",
        ]
    );
    assert_eq!(
        found(&workspace, "class:task sort:text limit:2"),
        ["sub/c.md: C", "notes.md: Fix the build",]
    );
    assert_eq!(
        found(&workspace, "kind:heading,div path:sub"),
        ["sub/c.md: C"]
    );
    assert_eq!(found(&workspace, "\"A NOTE\""), ["notes.md: A note."]);
    assert_eq!(
        found(&workspace, "text:shelf,quote"),
        ["notes.md: A shelf for books"]
    );
    assert_eq!(
        found(&workspace, "id:tests,shelf"),
        ["notes.md: Write tests", "notes.md: A shelf for books",]
    );
    assert_eq!(
        found(&workspace, "attr.author=\"Ann Lee\""),
        ["notes.md: A paragraph with a span in it."]
    );
    // A heading holds its section's links.
    assert_eq!(
        found(&workspace, "links-to:b.md kind:heading"),
        ["notes.md: Notes", "notes.md: Fix the build",]
    );
    assert_eq!(
        found(&workspace, "links-to:b.md#part class:task"),
        ["notes.md: Fix the build"]
    );
    assert_eq!(
        found(&workspace, "links-to:b.md#nothing"),
        Vec::<String>::new()
    );
    assert_eq!(
        found(&workspace, "links-to:notes.md -path:notes.md"),
        ["b.md: B", "b.md: Part", "b.md: Read notes", "sub/c.md: C",]
    );
    // An element is linked to by its id, or as part of a page linked
    // without one.
    assert_eq!(
        found(&workspace, "linked-from:b.md"),
        ["notes.md: Write tests"]
    );
    assert_eq!(
        found(&workspace, "linked-from:sub/c.md kind:heading").len(),
        4
    );
    assert_eq!(found(&workspace, "class:none"), Vec::<String>::new());
    assert_eq!(found(&workspace, "").len(), 16);
}

#[test]
fn declared_classes_are_checked() {
    let decl = ClassDecl {
        attributes: BTreeMap::from([
            ("due".to_owned(), AttributeType::Date),
            ("estimate".to_owned(), AttributeType::Number),
            ("blocked".to_owned(), AttributeType::Bool),
            (
                "status".to_owned(),
                AttributeType::OneOf(vec!["open".to_owned(), "done".to_owned()]),
            ),
        ]),
        required: vec!["status".to_owned()],
    };
    let options = WorkspaceOptions {
        classes: BTreeMap::from([("task".to_owned(), decl)]),
        ..WorkspaceOptions::default()
    };
    let workspace = gfmx_with(
        options,
        &[(
            "a.md",
            "# A\n\n## One {.task status=closed due=tomorrow}\n\n\
             ## Two {.task status=open estimate=3 blocked=yes}\n\n\
             [Three]{.task}\n",
        )],
    );
    let said: Vec<String> = workspace
        .problems("a.md")
        .iter()
        .map(|problem| format!("{problem} / {}", problem.help.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        said,
        [
            "a.md:3:15: warning[L0802]: `status` of .task must be \"open\" or \"done\", not \
             \"closed\" / write one of the values the class allows, or add this one to its list \
             in Liminal.toml",
            "a.md:3:29: warning[L0801]: `due` of .task must be a date, not \"tomorrow\" / write \
             the date as YYYY-MM-DD, such as due=2026-12-31",
            "a.md:5:38: warning[L0801]: `blocked` of .task must be true or false, not \"yes\" / \
             write blocked=true or blocked=false",
            "a.md:7:1: warning[L0803]: this span has the class .task, which needs the attribute \
             `status` / add status=… to its attributes, or take `status` out of `required` under \
             [classes.task] in Liminal.toml",
        ]
    );
    let one = &workspace.problems("a.md")[0];
    let span = one.span.as_ref().unwrap();
    assert_eq!(
        &workspace.file("a.md").unwrap().text[span.range.clone()],
        "status=closed"
    );
}

#[test]
fn a_malformed_query_block_is_a_problem_at_its_place() {
    let workspace = gfmx(&[(
        "q.md",
        "# Q\n\n```lim-query\nclass:task kind:nope\n```\n\n```lim-query title=\"Open\"\nclass:task\n```\n",
    )]);
    let file = workspace.file("q.md").unwrap();
    assert_eq!(file.query_blocks.len(), 2);
    assert!(file.query_blocks[0].query.is_err());
    assert_eq!(file.query_blocks[1].title.as_deref(), Some("Open"));
    let said: Vec<String> = workspace
        .problems("q.md")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        said,
        [
            "q.md:4:17: error[L0804]: the query of this lim-query block does not parse: `nope` is \
          not a kind; the block is shown as code"
        ]
    );
}

#[test]
fn changes_to_what_a_query_finds_are_told() {
    let mut workspace = gfmx(&[("a.md", "# A\n\nText.\n"), ("b.md", "# B\n")]);
    let changed = workspace.update("a.md", "# A\n\nOther text.\n");
    assert!(changed.items_changed.is_empty(), "{changed:?}");
    let changed = workspace.update("a.md", "# A {.x}\n\nOther text.\n");
    assert!(changed.items_changed.contains("a.md"), "{changed:?}");
    let changed = workspace.update("a.md", "# A {.x}\n\n[b](b.md)\n");
    assert!(changed.items_changed.contains("a.md"), "{changed:?}");
    let changed = workspace.remove("b.md");
    assert!(changed.items_changed.contains("b.md"), "{changed:?}");
}

#[test]
fn a_link_to_any_node_with_an_id_lands_on_it() {
    let workspace = gfmx(&[
        (
            "a.md",
            "# A\n\nSee [s](b.md#word), [d](b.md#box), [i](b.md#item) and [t](b.md#done).\n",
        ),
        (
            "b.md",
            "# B\n\nA [word]{#word} here.\n\n::: {#box}\nIn a box.\n:::\n\n- {#item}\n  An item\n- [x] Done {#done}\n",
        ),
    ]);
    assert!(
        workspace.problems("a.md").is_empty(),
        "{:?}",
        workspace.problems("a.md")
    );
    let a = workspace.file("a.md").unwrap();
    let b = workspace.file("b.md").unwrap();
    for (fragment, starts) in [
        ("#word", "[word]{#word}"),
        ("#box", "::: {#box}"),
        ("#item", "{#item}"),
        ("#done", " {#done}"),
    ] {
        let at = a.text.find(&format!("b.md{fragment}")).unwrap();
        let location = workspace.definition("a.md", at).expect(fragment);
        assert_eq!(location.file, "b.md");
        assert!(
            b.text[location.range.clone()].starts_with(starts),
            "{fragment}: {:?}",
            &b.text[location.range.clone()]
        );
    }
    let kinds: Vec<ElementKind> = b.elements.iter().map(|element| element.kind).collect();
    assert_eq!(
        kinds,
        [
            ElementKind::Heading,
            ElementKind::Span,
            ElementKind::Div,
            ElementKind::ListItem,
            ElementKind::Task,
        ]
    );
}
