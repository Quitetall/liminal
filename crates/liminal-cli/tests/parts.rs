//! A long file is rendered, and written in its canonical form where the
//! emitter allows, a part at a time, so the memory it takes does not grow
//! with a graph of the whole file. The output is the one the whole file
//! would give.

use std::fmt::Write as _;

use camino::Utf8PathBuf;
use liminal_cir::take_largest_graph;
use liminal_cli::{CompileTarget, compile_file, dialects};
use liminal_dialect::emit::{Conversion, Emitter, Loss};
use liminal_dialect::view::GraphView;
use liminal_dialect::{Dialect, Part, parts_of, pipeline, whole_roots};
use proptest::prelude::*;

/// Part sizes that split every document as far as it goes, and a few that
/// put several nodes in a part.
const SIZES: [usize; 4] = [0, 1, 20, 300];

fn dialect(name: &str) -> &'static dyn Dialect {
    dialects().by_id(name).expect(name)
}

/// The HTML of `source`, and what is found wrong in it, are the same from
/// its parts as from the whole. Rendering by parts also reports duplicate
/// author ids, which lowering does not; those are left out here and tested
/// in `tests/superset.rs`.
fn html_is_the_same_in_parts(dialect: &'static dyn Dialect, source: &str) {
    let registry = dialects();
    let whole = pipeline::html(&registry, dialect, "input", source).expect("renders");
    let lowered = pipeline::lower(&registry, dialect, "input", source, None).expect("lowers");
    let parsed = dialect.parse(source);
    for size in SIZES {
        let (parts, found) =
            pipeline::html_by_parts(&registry, dialect, "input", source, &*parsed, size)
                .expect("renders in parts");
        assert_eq!(parts, whole, "{} at {size}: {source:?}", dialect.id());
        let found = found
            .into_iter()
            .filter(|d| !d.message.ends_with(" is given to more than one element"))
            .collect();
        assert_eq!(
            liminal_dialect::in_source_order(parsed.diagnostics(), found),
            lowered.diagnostics,
            "{} at {size}: {source:?}",
            dialect.id()
        );
    }
}

/// Losses without their node ids, which differ between the two ways.
fn lines(losses: &[Loss]) -> Vec<String> {
    losses
        .iter()
        .map(|loss| format!("{:?} {} {:?}", loss.range, loss.kind, loss.what))
        .collect()
}

fn text_is_the_same_in_parts(from: &'static dyn Dialect, source: &str, to: &'static dyn Dialect) {
    assert!(to.emitter().is_some_and(Emitter::by_parts));
    let registry = dialects();
    let parsed = from.parse(source);
    let write = |list: &[Part]| {
        let parts = pipeline::Parts::new(&registry, from, "input", source, &*parsed);
        let mut conversion = Conversion::new(&registry, to).expect("an emitter");
        for part in list {
            let (resolved, _) = parts.graph(part).expect("a graph");
            let view = GraphView::new(&resolved.graph).expect("a view");
            conversion.write(view.documents().next().expect("a document"));
        }
        let (text, losses) = conversion.finish();
        (text, lines(&losses))
    };
    let whole = write(&[Part::whole()]);
    for size in SIZES {
        let parts = write(&whole_roots(parsed.parts(size)));
        assert_eq!(parts, whole, "{} to {} at {size}", from.id(), to.id());
    }
}

fn read(path: &str) -> String {
    let root = Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).expect(path)
}

/// Every example of the CommonMark specification, alone and all together.
#[test]
fn the_commonmark_examples_render_the_same_in_parts() {
    let examples: serde_json::Value =
        serde_json::from_str(&read("dialects/commonmark/tests/data/spec-0.31.2.json")).unwrap();
    let mut all = String::new();
    for example in examples.as_array().unwrap() {
        let markdown = example["markdown"].as_str().unwrap();
        html_is_the_same_in_parts(dialect("commonmark"), markdown);
        all.push_str(markdown);
        all.push_str("\n\n");
    }
    html_is_the_same_in_parts(dialect("commonmark"), &all);
}

/// Every example of the GFM spec and of cmark-gfm's extension tests, read
/// as gfm, alone and all together, and a long table and many footnotes,
/// which are written from pieces.
#[test]
fn the_gfm_examples_render_the_same_in_parts() {
    let mut all = String::new();
    for file in ["gfm-spec-0.29.json", "gfm-extensions-0.29.json"] {
        let examples: serde_json::Value =
            serde_json::from_str(&read(&format!("dialects/commonmark/tests/data/{file}"))).unwrap();
        for example in examples.as_array().unwrap() {
            let markdown = example["markdown"].as_str().unwrap();
            html_is_the_same_in_parts(dialect("gfm"), markdown);
            all.push_str(markdown);
            all.push_str("\n\n");
        }
    }
    html_is_the_same_in_parts(dialect("gfm"), &all);
    let mut long = String::from("---\ntitle: Long\n---\n# Long\n\n| n | *n* | n |\n|:-|:-:|-:|\n");
    for n in 0..300 {
        let _ = writeln!(long, "| {n} | *{n}*{} |", " | x".repeat(n % 4));
    }
    long.push_str("\nText");
    for n in 0..300 {
        let _ = write!(long, " a[^{n}] b[^{}]", n / 2);
    }
    long.push_str("\n\n");
    for n in 0..300 {
        let _ = write!(long, "[^{n}]: Note {n}.\n\n");
        if n % 3 == 0 {
            let _ = write!(long, "    > quoted {n}\n\n");
        }
    }
    html_is_the_same_in_parts(dialect("gfm"), &long);
}

/// Every example of the superset's data, read as gfmx, alone and all
/// together, and a long div, alert and definition list, which are written
/// from pieces.
#[test]
fn the_gfmx_examples_render_the_same_in_parts() {
    let mut all = String::new();
    for file in ["gfmx-cmx-0.2.8.json", "gfmx-cases.json"] {
        let examples: serde_json::Value =
            serde_json::from_str(&read(&format!("dialects/commonmark/tests/data/{file}"))).unwrap();
        for example in examples.as_array().unwrap() {
            let markdown = example["markdown"].as_str().unwrap();
            html_is_the_same_in_parts(dialect("gfmx"), markdown);
            all.push_str(markdown);
            all.push_str("\n\n");
        }
    }
    html_is_the_same_in_parts(dialect("gfmx"), &all);
    let mut long = String::from("::: {#all .wrap}\n");
    for n in 0..200 {
        let _ = write!(long, "Paragraph {n} [x]{{.k}} $a_{n}$.\n\n");
    }
    long.push_str(":::\n\n> [!NOTE]\n");
    for n in 0..200 {
        let _ = write!(long, "> Note {n}.\n>\n");
    }
    long.push('\n');
    for n in 0..200 {
        let _ = write!(long, "Term {n}\n: Def {n}\n\n");
    }
    html_is_the_same_in_parts(dialect("gfmx"), &long);
    // An embedded block with attributes, wrapped in a div, inside a div.
    let embedded =
        "::: {.games}\n```pgn {#g .wide k=v}\n1. e4 e5 *\n```\n\n```pgn\n1. d4 *\n```\n:::\n";
    html_is_the_same_in_parts(dialect("gfmx"), embedded);
}

#[test]
fn the_example_files_are_the_same_in_parts() {
    for path in [
        "examples/commonmark/hello.md",
        "examples/mixed/chess-note.md",
        "examples/chess/opera.pgn",
        "examples/chess/positions.fen",
        "examples/text/readme.txt",
        "examples/org/notes.org",
        "examples/data/people.csv",
        "dialects/org/tests/data/structure.org",
        "dialects/org/tests/data/lists.org",
    ] {
        let source = read(path);
        let from = dialects().for_file_name(path).expect(path);
        html_is_the_same_in_parts(from, &source);
        html_is_the_same_in_parts(from, "");
        for to in ["chess.pgn", "chess.fen"] {
            text_is_the_same_in_parts(from, &source, dialect(to));
        }
    }
    // Games with problems, and things PGN text does not carry.
    let game = "% note\n[Event \"a\"]\n[Event \"b\"]\n\n1. e4 {x} e5 (1... c5) 2. Ke3 ) *\n\n";
    let games = format!("{game}{}{game}", read("examples/chess/opera.pgn"));
    html_is_the_same_in_parts(dialect("chess.pgn"), &games);
    text_is_the_same_in_parts(dialect("chess.pgn"), &games, dialect("chess.pgn"));
}

/// Arrays and objects are written from runs of their children: a table
/// whose later rows are short, long, or not rows at all.
#[test]
fn data_renders_the_same_in_parts() {
    for json in [
        "[]",
        "{}",
        "[{}, {}]",
        "[{}, {\"a\": 1}, {}]",
        "[{\"a\": 1}, {\"a\": 2, \"b\": 3}, {}, {\"a\": null}]",
        "[{\"a\": 1}, {\"a\": 2}, 3]",
        "[{\"a\": 1}, {\"a\": 2}, {\"b\": 3}, {\"a\": [1, {\"x\": 2}]}]",
        "[[{\"a\": 1}, {\"a\": 2}], [{\"a\": 1}, 2], 5, \"s\"]",
        "{\"a\": [{\"b\": 1}, {\"b\": 2, \"c\": 3}], \"d\": {\"e\": {}}, \"a\": true}",
        "\"text\"",
    ] {
        html_is_the_same_in_parts(dialect("json"), json);
    }
    for csv in [
        "a,b\n",
        "a,b\n1\n2\n",
        "a,b\n1,2\n3\n4,5,6\n\"x\ny\",<b>\n",
        "a\n1,2,3\n4\n",
    ] {
        html_is_the_same_in_parts(dialect("csv"), csv);
    }
}

fn json() -> impl Strategy<Value = serde_json::Value> {
    let scalar = prop_oneof![
        Just(serde_json::Value::Null),
        any::<bool>().prop_map(serde_json::Value::from),
        (0..3_i64).prop_map(serde_json::Value::from),
        "[a<&]{0,2}".prop_map(serde_json::Value::from),
    ];
    scalar.prop_recursive(4, 40, 6, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..6).prop_map(serde_json::Value::from),
            proptest::collection::btree_map("[ab]", inner, 0..3)
                .prop_map(|map| map.into_iter().collect::<serde_json::Value>()),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn any_json_renders_the_same_in_parts(value in json()) {
        html_is_the_same_in_parts(dialect("json"), &value.to_string());
    }
}

/// The parts of a document have all of it, in order, each once.
#[test]
fn parts_cover_the_document() {
    let source = "a,b\n1,2\n3,4\n5,6\n";
    let document = liminal_data::parse_csv(source);
    let parts = parts_of(&document.nodes, 4);
    let children: Vec<_> = parts.iter().map(|part| part.children.clone()).collect();
    assert_eq!(children, [Some(0..2), Some(2..3)]);
    assert_eq!(
        whole_roots(parts),
        [Part {
            roots: 0..1,
            children: None
        }]
    );
    let text = "one\n\ntwo\n\nthree\n";
    let parts = dialect("text").parse(text).parts(4);
    let roots: Vec<_> = parts.iter().map(|part| part.roots.clone()).collect();
    assert_eq!(roots, [0..2, 2..3]);
    let none = dialect("text").parse("").parts(4);
    assert_eq!(none.len(), 1, "an empty document has one empty part");
}

/// The largest graph that compiling a file makes does not grow with the
/// file, once the file is longer than a part.
#[test]
fn the_largest_graph_does_not_grow_with_the_file() {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("parts");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let largest = |name: &str, text: &str, target| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let _ = take_largest_graph();
        let compiled = compile_file(&path, target, None).unwrap();
        assert_ne!(compiled.output, [] as [u8; 0]);
        take_largest_graph()
    };
    let game = "[Event \"x\"]\n\n1. e4 {[%clk 0:01:00]} e5 2. Nf3 Nc6 3. Bb5 a6 *\n\n";
    let row = |text: &mut String, n: usize| {
        let _ = writeln!(text, "{n},name {n},{}", n * 7);
    };
    let (mut few, mut many) = ("id,name,n\n".to_owned(), "id,name,n\n".to_owned());
    (0..4000).for_each(|n| row(&mut few, 10_000 + n));
    (0..16_000).for_each(|n| row(&mut many, 10_000 + n));
    for (name, target, few, many) in [
        ("a.csv", CompileTarget::Html, few, many),
        (
            "a.pgn",
            CompileTarget::Html,
            game.repeat(1000),
            game.repeat(4000),
        ),
        (
            "a.pgn",
            CompileTarget::Canonical,
            game.repeat(1000),
            game.repeat(4000),
        ),
        (
            "a.md",
            CompileTarget::Html,
            "# H\n\nsome *text*\n\n".repeat(4000),
            "# H\n\nsome *text*\n\n".repeat(16_000),
        ),
    ] {
        let (few, many) = (largest(name, &few, target), largest(name, &many, target));
        assert!(few > 100, "{name}: {few}");
        assert!(many <= few + few / 10, "{name} {target:?}: {few} to {many}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
