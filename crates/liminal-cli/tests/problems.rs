//! Every problem code `lim` reports: each is produced by a small input,
//! read back from `--message-format json`, and explained in
//! `docs/guide/problems.md`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Output;

use liminal_dialect::Code;
use serde_json::Value;

/// Codes no command here can produce from a file, each with the test that
/// produces it.
const ELSEWHERE: &[(&str, &str)] = &[
    // A dialect's own problems have codes of their own; the generic one is
    // for dialects outside this repository.
    ("L0102", "liminal-dialect tests/contract.rs"),
    // No dialect here writes a reference by name.
    (
        "L0201",
        "liminal-dialect problem::tests::resolving_problems_are_placed_at_their_subject",
    ),
    // No dialect here gives two pages one shared node with different payloads.
    (
        "L0405",
        "liminal-cli site::tests::a_shared_node_that_differs_names_the_page_kept",
    ),
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fresh scratch directory holding `files`.
fn scratch(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("problems")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, bytes) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    dir
}

/// `lim ARGS --message-format json`, run in `dir`.
fn lim(dir: &Path, args: &[&str]) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(dir)
        .args(args)
        .args(["--message-format", "json"])
        .output()
        .unwrap()
}

/// Each line of standard error, which must be a JSON object.
fn objects(output: &Output) -> Vec<Value> {
    String::from_utf8(output.stderr.clone())
        .expect("standard error is UTF-8")
        .lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line)
                .unwrap_or_else(|error| panic!("{line:?} is not JSON: {error}"));
            assert!(value.is_object(), "{line}");
            value
        })
        .collect()
}

/// The codes of the problems on standard error, checking each problem's
/// fields as it goes.
fn codes(output: &Output) -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    for value in objects(output) {
        match value["type"].as_str() {
            Some("problem") => {}
            Some("note" | "error") => {
                assert!(value["message"].is_string(), "{value}");
                continue;
            }
            other => panic!("unknown type {other:?}: {value}"),
        }
        let code = value["code"].as_str().expect("a code");
        let known = Code::ALL
            .iter()
            .find(|known| known.as_str() == code)
            .unwrap_or_else(|| panic!("unknown code {code}"));
        assert_eq!(value["severity"], known.severity().as_str(), "{value}");
        assert!(value["message"].as_str().is_some_and(|m| !m.is_empty()));
        let range = &value["range"];
        if range.is_null() {
            assert!(
                value["line"].is_null() && value["column"].is_null(),
                "{value}"
            );
        } else {
            let start = &range["start"];
            let end = &range["end"];
            assert_eq!(value["line"], start["line"].as_u64().unwrap() + 1);
            assert_eq!(value["column"], start["column"].as_u64().unwrap() + 1);
            assert!(start["byte"].as_u64() <= end["byte"].as_u64(), "{value}");
        }
        codes.insert(code.to_owned());
    }
    codes
}

/// Run `lim ARGS` in `dir` and check that it exits `status` and reports at
/// least the problems `expected`; give back every code reported.
fn expect(dir: &Path, args: &[&str], status: i32, expected: &[&str]) -> BTreeSet<String> {
    let output = lim(dir, args);
    let codes = codes(&output);
    assert_eq!(
        output.status.code(),
        Some(status),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    for code in expected {
        assert!(
            codes.contains(*code),
            "{args:?} did not report {code}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    codes
}

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n";

/// Receipts for `start.fen` in `dir`: `entries` as `(request, status,
/// best move)`; a request of `None` is the file's own.
fn receipts(dir: &Path, name: &str, entries: &[(Option<&str>, &str, &str)]) {
    let file = camino::Utf8PathBuf::from_path_buf(dir.join("start.fen")).unwrap();
    let id = liminal_cli::requests_for(&file, None).unwrap().requests[0]
        .id
        .clone();
    let receipts: Vec<Value> = entries
        .iter()
        .map(|(request, status, best)| {
            serde_json::json!({
                "request": request.unwrap_or(&id), "status": status, "runner": "test",
                "output": {"score": {"cp": 10}, "pov": "side-to-move", "depth": 1,
                           "best": best, "pv": [best], "engine": "test"},
            })
        })
        .collect();
    let json = serde_json::json!({"version": 1, "receipts": receipts});
    std::fs::write(dir.join(name), json.to_string()).unwrap();
}

#[test]
#[allow(clippy::too_many_lines)]
fn every_code_is_produced() {
    let mut seen = BTreeSet::new();
    let deep = format!("{}1{}\n", "[".repeat(130), "]".repeat(130));
    let ragged = format!("a,b\n{}", "1,2,3\n".repeat(102));
    let files = scratch(
        "files",
        &[
            ("n.unclaimed", b"x\n"),
            ("deep.json", deep.as_bytes()),
            ("ragged.csv", ragged.as_bytes()),
            ("g.pgn", b"1. e4 e5 2. Ke3 *\n"),
            ("clean.pgn", b"1. e4 e5 *\n"),
            (
                "p.fen",
                b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNX w KQkq - 0 1\n",
            ),
            ("lines.json", b"{\"a\":1}\n{\"a\":2}\n"),
            ("deep.org", b"******* deep\n"),
            ("syntax.tessel", b"fn main( { 1 }\n"),
            ("check.tessel", b"fn main() { y }\n"),
            ("bad.grammar", b"language toy 1\nitems item\nitem = value\n"),
            ("left.md", b"Text.\n\n[^n]: A note.\n"),
            ("ids.md", b"# X {#b}\n\n# Y {#b}\n"),
            ("code.md", b"`a`/`b`\n"),
            ("start.fen", START.as_bytes()),
            ("ruby.md", b"```ruby run\nputs 1\n```\n"),
            (
                "twice.md",
                b"```sh run {#t}\ntrue\n```\n\n```sh run {#t}\nfalse\n```\n",
            ),
            ("stale.md", b"```sh run\necho 1\n```\n"),
        ],
    );
    // A block run, then changed.
    let ran = std::process::Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&files)
        .args(["run", "stale.md"])
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    std::fs::write(files.join("stale.md"), "```sh run\necho 2\n```\n").unwrap();
    let mut run = |args: &[&str], status: i32, expected: &[&str]| {
        seen.extend(expect(&files, args, status, expected));
    };
    // Reading files and parsing them.
    run(&["compile", "n.unclaimed"], 0, &["L0001"]);
    run(&["compile", "deep.json"], 0, &["L0100"]);
    run(&["compile", "ragged.csv"], 0, &["L0121", "L0101"]);
    run(&["compile", "g.pgn"], 0, &["L0110"]);
    run(&["compile", "p.fen"], 0, &["L0111"]);
    run(&["compile", "lines.json"], 0, &["L0120"]);
    run(&["compile", "deep.org"], 0, &["L0130"]);
    run(&["compile", "syntax.tessel"], 0, &["L0140"]);
    run(&["compile", "check.tessel"], 0, &["L0141"]);
    run(&["compile", "bad.grammar"], 0, &["L0142"]);
    run(&["compile", "left.md", "--dialect", "gfm"], 0, &["L0150"]);
    // Resolving, and ids in a page.
    run(
        &["compile", "ids.md", "--dialect", "gfmx", "--to", "graph"],
        0,
        &["L0202"],
    );
    run(&["compile", "ids.md", "--dialect", "gfmx"], 0, &["L0401"]);
    // Converting.
    run(
        &["convert", "clean.pgn", "--to", "commonmark"],
        3,
        &["L0501", "L0503"],
    );
    run(
        &["convert", "code.md", "--to", "org", "--readable"],
        0,
        &["L0502"],
    );
    run(
        &["compile", "deep.json", "--to", "canonical"],
        3,
        &["L0504"],
    );
    // Effects.
    receipts(&files, "other.json", &[(Some("other"), "ok", "e2e4")]);
    run(
        &["compile", "start.fen", "--receipts", "other.json"],
        0,
        &["L0601", "L0603"],
    );
    receipts(&files, "failed.json", &[(None, "failed", "e2e4")]);
    run(
        &["compile", "start.fen", "--receipts", "failed.json"],
        0,
        &["L0602"],
    );
    receipts(
        &files,
        "twice.json",
        &[(None, "ok", "e2e4"), (None, "ok", "d2d4")],
    );
    run(
        &["compile", "start.fen", "--receipts", "twice.json"],
        0,
        &["L0604"],
    );
    run(&["compile", "stale.md"], 0, &["L0605"]);
    run(&["compile", "ruby.md"], 0, &["L0606"]);
    run(&["compile", "twice.md"], 0, &["L0607"]);

    // Programs whose parts disagree on the functions they share.
    let programs = scratch(
        "programs",
        &[
            (
                "Liminal.toml",
                b"[programs.few]\nsources = [\"few.tessel\", \"two.iface\"]\n\n\
                  [programs.kind]\nsources = [\"kind.tessel\", \"real.iface\"]\n\n\
                  [programs.both]\nsources = [\"one.tessel\", \"other.same\"]\n\n\
                  [languages]\ngrammars = [\"same.grammar\"]\n",
            ),
            (
                "same.grammar",
                b"language same 1\nextensions same\ntoken space /[ \\t\\r\\n]+/ skip\n\
                  token name /[a-z]+/ name \"a name\"\nitems item\n\
                  item = \"export\" ~ f:name => (func $f export ((x i64)) i64 x)\n",
            ),
            ("few.tessel", b"extern fn two(x)\nfn main() = two(1)\n"),
            ("two.iface", b"fn two(x: i64, y: i64) -> i64\n"),
            ("kind.tessel", b"extern fn real(x)\nfn main() = real(1)\n"),
            ("real.iface", b"fn real(x: f64) -> f64\n"),
            ("one.tessel", b"export fn same(x) = x\n"),
            ("other.same", b"export same\n"),
        ],
    );
    seen.extend(expect(
        &programs,
        &["check", "."],
        4,
        &["L0143", "L0144", "L0145"],
    ));

    // A site.
    let site = scratch(
        "site",
        &[
            (
                "src/a.md",
                b"# A\n\n[x](gone.md) [y](b.md#nope) [z](../../up.md)\n",
            ),
            ("src/b.md", b"# B {#d}\n\n[q]{#d}\n"),
            ("src/o.org", b"* A\n[[*Home]]\n"),
            ("src/latin.md", b"# Caf\xe9\n"),
            ("src/fm.md", b"---\ndraft: maybe\n---\n# F\n"),
            ("src/math.md", b"$\\nocommand{x}$\n"),
            ("src/cites.md", b"# C\n\n[see @nobody, p. 3]\n"),
        ],
    );
    {
        let big = std::fs::File::create(site.join("src/big.md")).unwrap();
        big.set_len((8 << 20) + 1).unwrap();
    }
    let codes = expect(
        &site,
        &[
            "build",
            "src",
            "--out",
            "out",
            "--exclude",
            "nothing/*",
            "--style",
            "missing.css",
            "--markdown",
            "gfmx",
        ],
        0,
        &[
            "L0002", "L0004", "L0301", "L0302", "L0303", "L0304", "L0305", "L0401", "L0403",
            "L0404", "L0408", "L0410",
        ],
    );
    seen.extend(codes);
    // `r.json` beside `r.md` moves to `r.json.html`, which `r.json.md`
    // writes too.
    std::fs::write(site.join("src/r.md"), "# R\n").unwrap();
    std::fs::write(site.join("src/r.json"), "{}\n").unwrap();
    std::fs::write(site.join("src/r.json.md"), "# J\n").unwrap();
    seen.extend(expect(
        &site,
        &["build", "src", "--out", "o2"],
        0,
        &["L0402"],
    ));
    std::fs::remove_file(site.join("src/r.json.md")).unwrap();
    std::fs::create_dir_all(site.join("full")).unwrap();
    std::fs::write(site.join("full/keep.txt"), "mine\n").unwrap();
    seen.extend(expect(
        &site,
        &["build", "src", "--out", "full"],
        1,
        &["L0406"],
    ));
    seen.extend(expect(
        &site,
        &["build", "src", "--out", "."],
        1,
        &["L0407"],
    ));
    // macOS file systems refuse a name that is not UTF-8.
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.md");
        std::fs::write(site.join("src").join(name), "# x\n").unwrap();
        seen.extend(expect(
            &site,
            &["build", "src", "--out", "o3"],
            0,
            &["L0003"],
        ));
    }

    // Settings.
    let settings = scratch(
        "settings",
        &[
            (
                "Liminal.toml",
                b"[site]\ntitel = \"x\"\nlang = 1\n[build]\nmarkdown = \"rst\"\n",
            ),
            ("a.md", b"# A\n"),
        ],
    );
    #[cfg(unix)]
    {
        // Whatever the umask: a file others may write is not read.
        use std::os::unix::fs::PermissionsExt as _;
        let file = settings.join("Liminal.toml");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(&settings, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    seen.extend(expect(
        &settings,
        &["check"],
        4,
        &["L0702", "L0703", "L0704"],
    ));
    seen.extend(expect(&settings, &["init"], 1, &["L0705"]));
    std::fs::write(settings.join("Liminal.toml"), "[build]\nout = \"../x\"\n").unwrap();
    seen.extend(expect(&settings, &["check"], 4, &["L0706"]));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let file = settings.join("Liminal.toml");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
        seen.extend(expect(&settings, &["check"], 1, &["L0707"]));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    std::fs::write(
        settings.join("Liminal.toml"),
        "[site]\nhead = \"nope.html\"\n",
    )
    .unwrap();
    seen.extend(expect(&settings, &["check"], 4, &["L0409"]));
    std::fs::write(settings.join("Liminal.toml"), "[site\n").unwrap();
    seen.extend(expect(&settings, &["check"], 1, &["L0701"]));

    let classes = scratch(
        "classes",
        &[
            (
                "Liminal.toml",
                b"[build]\nmarkdown = \"gfmx\"\n\n[classes.task]\n\
                  attributes = { status = [\"open\", \"done\"], due = \"date\" }\n\
                  required = [\"status\"]\n",
            ),
            (
                "a.md",
                b"# A\n\n## One {.task status=closed due=soon}\n\n[Two]{.task}\n\n\
                  ```lim-query\nkind:nope\n```\n",
            ),
        ],
    );
    seen.extend(expect(
        &classes,
        &["check"],
        4,
        &["L0801", "L0802", "L0803", "L0804"],
    ));
    seen.extend(expect(&classes, &["query", "kind:nope"], 2, &["L0804"]));

    let cited = scratch(
        "cited",
        &[
            (
                "Liminal.toml",
                b"[build]\nmarkdown = \"gfmx\"\n\n[cite]\nbibliography = [\"refs.json\"]\n",
            ),
            ("refs.json", b"{}\n"),
        ],
    );
    seen.extend(expect(&cited, &["check"], 4, &["L0306"]));

    // A style that is not one; then one that shows a title as a date.
    let styled = scratch(
        "styled",
        &[
            (
                "Liminal.toml",
                b"[build]\nmarkdown = \"gfmx\"\n\n[cite]\nstyle = \"s.csl\"\n",
            ),
            ("s.csl", b"<style/>\n"),
            ("refs.bib", b"@book{k, title = {T}, year = 2020}\n"),
            ("a.md", b"# A\n\nText [@k].\n"),
        ],
    );
    seen.extend(expect(&styled, &["check"], 4, &["L0307"]));
    std::fs::write(
        styled.join("s.csl"),
        "<style xmlns=\"http://purl.org/net/xbiblio/csl\" class=\"in-text\" version=\"1.0\">\n\
         <info><title>Dates</title><id>dates</id>\
         <updated>2026-12-25T00:00:00+00:00</updated></info>\n\
         <citation><layout><date variable=\"title\" form=\"text\"/></layout></citation>\n\
         </style>\n",
    )
    .unwrap();
    seen.extend(expect(&styled, &["check"], 0, &["L0308"]));

    let elsewhere: BTreeSet<&str> = ELSEWHERE.iter().map(|(code, _)| *code).collect();
    let missing: Vec<&str> = Code::ALL
        .iter()
        .map(|code| code.as_str())
        .filter(|code| !seen.contains(*code) && !elsewhere.contains(code))
        .filter(|code| cfg!(all(unix, not(target_os = "macos"))) || *code != "L0003")
        .filter(|code| cfg!(unix) || *code != "L0707")
        .collect();
    assert!(missing.is_empty(), "no test here produces {missing:?}");
    for code in elsewhere {
        assert!(!seen.contains(code), "{code} is produced here after all");
    }
}

/// The format of standard error does not change the exit status.
#[test]
fn json_messages_keep_the_exit_status() {
    let dir = scratch("status", &[("g.pgn", b"1. e4 e5 2. Ke3 *\n")]);
    expect(&dir, &["compile", "g.pgn", "--strict"], 4, &["L0110"]);
    expect(
        &dir,
        &["compile", "g.pgn", "--to", "canonical"],
        3,
        &["L0504"],
    );
    let output = lim(&dir, &["compile", "missing.pgn"]);
    assert_eq!(output.status.code(), Some(1));
    let lines = objects(&output);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["type"], "error");
    assert!(
        lines[0]["message"]
            .as_str()
            .unwrap()
            .contains("missing.pgn")
    );
    let output = lim(&dir, &["compile", "g.pgn", "--message-format", "xml"]);
    assert_eq!(output.status.code(), Some(2));
}

/// A problem in JSON gives the place both ways: `line` and `column` from 1,
/// as people read them, and the range from 0, with its byte offsets.
#[test]
fn a_json_problem_is_placed_from_one_and_from_zero() {
    // A column counts characters: `é` is two bytes and one column.
    let pgn = "[Event \"x\"]\n\n1. e4 {é} e5 2. Ke3 *\n";
    let dir = scratch("place", &[("g.pgn", pgn.as_bytes())]);
    let output = lim(&dir, &["compile", "g.pgn"]);
    let lines = objects(&output);
    assert_eq!(
        lines,
        [serde_json::json!({
            "type": "problem",
            "file": "g.pgn",
            "line": 3,
            "column": 17,
            "range": {
                "start": {"byte": 30, "line": 2, "column": 16},
                "end": {"byte": 33, "line": 2, "column": 19},
            },
            "severity": "error",
            "code": "L0110",
            "message": "`Ke3` is not legal in this position; \
                        the moves after it in this line are not checked",
            "help": null,
        })]
    );
    // The human format says the same, from 1.
    let human = std::process::Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&dir)
        .args(["compile", "g.pgn"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&human.stderr).starts_with("g.pgn:3:17: error[L0110]: `Ke3`"),
        "{}",
        String::from_utf8_lossy(&human.stderr)
    );
}

/// Every code has an entry in the guide, and the guide lists no other.
#[test]
fn every_code_is_explained() {
    let guide = std::fs::read_to_string(root().join("docs/guide/problems.md")).unwrap();
    let headed: BTreeSet<&str> = guide
        .lines()
        .filter_map(|line| line.strip_prefix("### "))
        .filter_map(|heading| heading.split(':').next())
        .filter(|code| code.starts_with('L'))
        .collect();
    let codes: BTreeSet<&str> = Code::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(headed, codes);
    for code in Code::ALL {
        let heading = guide
            .lines()
            .find(|line| line.starts_with(&format!("### {code}:")))
            .unwrap();
        assert!(
            heading.ends_with(&format!("({})", code.severity())),
            "{heading} does not end with ({})",
            code.severity()
        );
    }
}
