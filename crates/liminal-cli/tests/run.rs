//! `lim run`: it runs the blocks a page marks `run` under its limits and
//! keeps their output, which `lim build`, `lim compile` and `lim check`
//! then show; and nothing but `lim run` ever runs a block.

#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use camino::{Utf8Path, Utf8PathBuf};
use liminal_workspace::run::{self, LastRun, RECEIPTS};

/// A fresh, empty scratch directory for one test.
fn scratch(name: &str) -> Utf8PathBuf {
    let dir = std::env::temp_dir().join("lim-run-tests").join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    Utf8PathBuf::from_path_buf(dir).unwrap()
}

fn write(root: &Utf8Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn lim(dir: &Utf8Path, args: &[&str]) -> Output {
    lim_with(dir, args, &[])
}

fn lim_with(dir: &Utf8Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lim"));
    command.current_dir(dir).args(args).env("NO_COLOR", "1");
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The receipts kept under `root`, by file name.
fn receipts(root: &Utf8Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(RECEIPTS))
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The output kept for the block `block` of `file` under `root`.
fn kept(root: &Utf8Path, file: &str, block: &str) -> serde_json::Value {
    let last: LastRun =
        serde_json::from_slice(&std::fs::read(run::last_run_path(root, file, block)).unwrap())
            .unwrap();
    let receipts: serde_json::Value =
        serde_json::from_slice(&std::fs::read(run::receipt_path(root, &last.request)).unwrap())
            .unwrap();
    assert_eq!(receipts["version"], 1);
    receipts["receipts"][0].clone()
}

#[test]
fn blocks_run_and_their_output_shows_in_the_site() {
    let root = scratch("show");
    write(
        &root,
        &[
            ("Liminal.toml", "[site]\ntitle = \"t\"\n"),
            ("data.txt", "top\n"),
            (
                "notes/a.md",
                "# A\n\n```sh run {#tally}\necho \"<$(basename \"$PWD\")>\"\necho oops >&2\n```\n\n\
                 ```sh run\nexit 3\n```\n\nAfter.\n",
            ),
        ],
    );
    let output = lim(&root, &["run", "notes/a.md"]);
    // The second block exits 3.
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "<notes>\n");
    assert!(
        text(&output.stderr).contains("oops"),
        "{}",
        text(&output.stderr)
    );
    assert!(
        text(&output.stderr).contains("2: exit status 3"),
        "{}",
        text(&output.stderr)
    );
    let tally = kept(&root, "notes/a.md", "tally");
    assert_eq!(tally["status"], "ok");
    assert_eq!(tally["output"]["stdout"], "<notes>\n");
    assert_eq!(tally["output"]["stderr"], "oops\n");
    assert_eq!(tally["output"]["exit"], 0);
    assert_eq!(tally["output"]["file"], "notes/a.md");
    assert_eq!(kept(&root, "notes/a.md", "2")["output"]["exit"], 3);
    // Two receipts and what each block was last run for.
    assert_eq!(receipts(&root).len(), 2);

    let out = root.join("site");
    let built = lim(&root, &["build", "-o", out.as_str(), "--strict"]);
    assert_eq!(built.status.code(), Some(0), "{}", text(&built.stderr));
    let page = std::fs::read_to_string(out.join("notes/a.html")).unwrap();
    assert!(page.contains("<samp>&lt;notes&gt;\n</samp>"), "{page}");
    assert!(page.contains("liminal-run-stderr"), "{page}");
    assert!(page.contains("Exit status 3."), "{page}");
    // The receipts are not part of the site.
    assert!(!out.join(".liminal").exists());

    let compiled = lim(&root.join("notes"), &["compile", "a.md"]);
    assert!(text(&compiled.stdout).contains("<samp>&lt;notes&gt;\n</samp>"));

    // The block changes: its old output shows, out of date, until it runs
    // again; then the old receipt goes.
    write(
        &root,
        &[(
            "notes/a.md",
            "# A\n\n```sh run {#tally}\necho changed\n```\n\n```sh run\nexit 3\n```\n",
        )],
    );
    let checked = lim(&root, &["check", "--strict"]);
    assert_eq!(checked.status.code(), Some(4));
    assert!(
        text(&checked.stderr).contains("warning[L0605]"),
        "{}",
        text(&checked.stderr)
    );
    let again = lim(&root, &["run", "notes/a.md", "--block", "tally"]);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert_eq!(text(&again.stdout), "changed\n");
    assert_eq!(receipts(&root).len(), 2, "the old receipt is removed");
    let checked = lim(&root, &["check", "--strict"]);
    assert_eq!(checked.status.code(), Some(0), "{}", text(&checked.stderr));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn what_cannot_be_run_is_said() {
    let root = scratch("cannot");
    write(
        &root,
        &[
            ("a.md", "```ruby run\nputs 1\n```\n\n```sh run\ntrue\n```\n"),
            ("b.md", "# Nothing to run\n"),
        ],
    );
    let output = lim(&root, &["run", "a.md", "--block", "nope"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output.stderr).contains("the blocks are 1, 2"),
        "{}",
        text(&output.stderr)
    );
    let output = lim(&root, &["run", "a.md"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(
        text(&output.stderr).contains("warning[L0606]"),
        "{}",
        text(&output.stderr)
    );
    let output = lim(&root, &["run", "a.md", "--block", "1"]);
    assert_eq!(output.status.code(), Some(1));
    let output = lim(&root, &["run", "b.md"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("no code block is marked run"));
    // A program that is not there: the receipt says so, and so does the
    // page.
    write(
        &root,
        &[("c.md", "```c run\nint main(void) { return 0; }\n```\n")],
    );
    let output = lim_with(&root, &["run", "c.md"], &[("CC", "/nonexistent/cc")]);
    assert_eq!(output.status.code(), Some(1));
    let receipt = kept(&root, "c.md", "1");
    assert_eq!(receipt["status"], "failed");
    assert!(
        receipt["output"]["reason"]
            .as_str()
            .unwrap()
            .contains("/nonexistent/cc"),
        "{receipt}"
    );
    let checked = lim(&root, &["check"]);
    assert!(
        text(&checked.stderr).contains("warning[L0602]"),
        "{}",
        text(&checked.stderr)
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_block_runs_with_a_clean_environment() {
    let root = scratch("env");
    write(
        &root,
        &[(
            "a.md",
            "```sh run\necho \"token=${LIM_TEST_TOKEN-unset} kept=${LIM_TEST_KEPT-unset} \
             home=${HOME:+set}\"\n```\n",
        )],
    );
    let env = [("LIM_TEST_TOKEN", "secret"), ("LIM_TEST_KEPT", "yes")];
    let output = lim_with(&root, &["run", "a.md"], &env);
    assert_eq!(text(&output.stdout), "token=unset kept=unset home=set\n");
    // Only the command line passes more on, and says so; a repository's
    // settings cannot.
    write(
        &root,
        &[("Liminal.toml", "[run]\nenv = [\"LIM_TEST_TOKEN\"]\n")],
    );
    let output = lim_with(&root, &["run", "a.md", "--env", "LIM_TEST_KEPT"], &env);
    assert_eq!(text(&output.stdout), "token=unset kept=yes home=set\n");
    let said = text(&output.stderr);
    assert!(
        said.contains("error[L0702]: `env` is not a key of [run]"),
        "{said}"
    );
    assert!(said.contains("passing on LIM_TEST_KEPT"), "{said}");
    let output = lim(&root, &["run", "a.md", "--env", "A=B"]);
    assert_eq!(output.status.code(), Some(2));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_compiler_sees_the_clean_environment_too() {
    if Command::new("rustc").arg("--version").output().is_err() {
        return;
    }
    let root = scratch("compiler-env");
    write(
        &root,
        &[(
            "a.md",
            "```rust run\nfn main() { println!(\"{:?}\", option_env!(\"LIM_TEST_TOKEN\")); }\n```\n",
        )],
    );
    let output = lim_with(&root, &["run", "a.md"], &[("LIM_TEST_TOKEN", "secret")]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "None\n");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_name_two_blocks_have_is_refused() {
    let root = scratch("names");
    write(
        &root,
        &[(
            "a.md",
            "```sh run {#t}\necho a\n```\n\n```sh run {#t}\necho b\n```\n\n\
             ```sh run {#4}\necho c\n```\n\n```sh run\necho d\n```\n",
        )],
    );
    let output = lim(&root, &["run", "a.md", "--block", "t"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        text(&output.stderr).contains("blocks at lines 1, 5 are all named \"t\""),
        "{}",
        text(&output.stderr)
    );
    // An id of digits alone is the fourth block's place.
    let output = lim(&root, &["run", "a.md", "--block", "4"]);
    assert_eq!(output.status.code(), Some(2));
    let checked = lim(&root, &["check"]);
    let said = text(&checked.stderr);
    assert!(said.contains("a.md:5:1: warning[L0607]"), "{said}");
    assert!(said.contains("a.md:13:1: warning[L0607]"), "{said}");
    // Run all at once, they run; none keeps a last run that could be the
    // other's.
    let output = lim(&root, &["run", "a.md"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "a\nb\nc\nd\n");
    assert!(!run::last_run_path(&root, "a.md", "t").exists());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn limits_stop_a_block_and_cut_its_output() {
    let root = scratch("limits");
    let marker = root.join("left-behind");
    write(
        &root,
        &[
            ("Liminal.toml", "[run]\ntimeout = 1\nmax_output = 100\n"),
            (
                "a.md",
                &format!(
                    "```sh run {{#slow}}\n(sleep 2; touch {marker}) &\necho started\nsleep 30\n```\n\n\
                     ```sh run {{#loud}}\nyes | head -c 100000\n```\n"
                ),
            ),
        ],
    );
    let started = Instant::now();
    let output = lim(&root, &["run", "a.md"]);
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(output.status.code(), Some(1));
    let slow = kept(&root, "a.md", "slow");
    assert_eq!(slow["status"], "gap");
    assert_eq!(slow["output"]["timed_out"], true);
    assert_eq!(slow["output"]["stdout"], "started\n");
    let loud = kept(&root, "a.md", "loud");
    let stdout = loud["output"]["stdout"].as_str().unwrap();
    assert!(stdout.starts_with(&"y\n".repeat(50)), "{stdout}");
    assert!(stdout.contains("[output cut"), "{stdout}");
    assert!(stdout.len() < 200, "{stdout}");
    // What the block left running was stopped with it.
    std::thread::sleep(Duration::from_secs(3));
    assert!(!marker.exists(), "a process the block started outlived it");
    let out = root.join("site");
    lim(&root, &["build", "-o", out.as_str()]);
    let page = std::fs::read_to_string(out.join("a.html")).unwrap();
    assert!(page.contains("Stopped after 1 s."), "{page}");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn receipts_are_not_written_through_a_link() {
    let root = scratch("link");
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let site = root.join("site");
    write(&site, &[("a.md", "```sh run\necho hi\n```\n")]);
    std::os::unix::fs::symlink(&elsewhere, site.join(".liminal")).unwrap();
    let output = lim(&site, &["run", "a.md"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stderr).contains("not a directory"),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    // Nor through a receipt that is a link.
    std::fs::remove_file(site.join(".liminal")).unwrap();
    assert_eq!(lim(&site, &["run", "a.md"]).status.code(), Some(0));
    let name = receipts(&site).remove(0);
    let target = elsewhere.join("target.txt");
    std::fs::write(&target, "mine").unwrap();
    let receipt = site.join(RECEIPTS).join(&name);
    std::fs::remove_file(&receipt).unwrap();
    std::os::unix::fs::symlink(&target, &receipt).unwrap();
    let output = lim(&site, &["run", "a.md"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "mine");
    std::fs::remove_dir_all(&root).unwrap();
}

/// A directory of programs named as those `lim run` would start, each
/// leaving a mark in `marks` if it is ever run.
fn traps(dir: &Utf8Path, marks: &Utf8Path) -> Utf8PathBuf {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["python3", "bash", "cc", "rustc", "lean"] {
        let path = bin.join(name);
        // Written whole before it is made executable, then copied, so no
        // writer holds it open when it is run.
        let staged = dir.join(format!("{name}.staged"));
        std::fs::write(&staged, format!("#!/bin/sh\ntouch {marks}/{name}\n")).unwrap();
        let mut permissions = std::fs::metadata(&staged).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&staged, permissions).unwrap();
        std::fs::copy(&staged, &path).unwrap();
    }
    bin
}

fn no_marks(marks: &Utf8Path, after: &str) {
    let left: Vec<PathBuf> = std::fs::read_dir(marks)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    assert!(left.is_empty(), "{after} ran a block: {left:?}");
}

#[test]
fn nothing_but_lim_run_runs_a_block() {
    let root = scratch("never");
    let marks = root.join("marks");
    std::fs::create_dir_all(&marks).unwrap();
    let bin = traps(&root, &marks);
    let site = root.join("site");
    write(
        &site,
        &[
            ("Liminal.toml", "[build]\nmarkdown = \"gfmx\"\n"),
            (
                "a.md",
                &format!(
                    "# A {{.page}}\n\n```sh run\ntouch {marks}/sh\n```\n\n```python run\nx\n```\n\n\
                     ```bash run\nx\n```\n\n```c run\nx\n```\n\n```rust run\nx\n```\n\n\
                     ```lean run\nx\n```\n\n```tessel run\nfn main = 0\n```\n"
                ),
            ),
            (
                "b.org",
                &format!("#+begin_src sh run\ntouch {marks}/org\n#+end_src\n"),
            ),
        ],
    );
    // A receipts directory, so pages look their blocks up.
    std::fs::create_dir_all(site.join(RECEIPTS)).unwrap();
    let path = format!("{bin}:{}", std::env::var("PATH").unwrap_or_default());
    let env = [
        ("PATH", path.as_str()),
        ("CC", "cc"),
        ("RUSTC", "rustc"),
        ("LEAN", "lean"),
    ];
    let out = root.join("out");
    for args in [
        &["check"][..],
        &["check", "--strict"],
        &["build", "-o", out.as_str()],
        &["query", "kind:heading"],
        &["compile", "a.md"],
        &["compile", "b.org"],
        &["compile", "a.md", "--to", "hir"],
        &["fmt", "--check"],
    ] {
        let output = lim_with(&site, args, &env);
        assert!(output.status.code().is_some(), "{args:?}");
        no_marks(&marks, &args.join(" "));
    }
    // `lim serve` builds, serves and watches: still nothing runs.
    let mut serve = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&site)
        .args(["serve", "--port", "0", "-o", root.join("served").as_str()])
        .envs(env)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !root.join("served/a.html").exists() && started.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(root.join("served/a.html").exists());
    std::fs::write(
        site.join("a.md"),
        std::fs::read_to_string(site.join("a.md")).unwrap() + "\nMore.\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    serve.kill().unwrap();
    serve.wait().unwrap();
    no_marks(&marks, "serve");
    // `lim run` does run them.
    let output = lim_with(
        &site,
        &["run", "a.md", "--block", "1", "--block", "2"],
        &env,
    );
    assert!(output.status.code().is_some());
    assert!(Path::new(marks.join("sh").as_str()).exists());
    assert!(Path::new(marks.join("python3").as_str()).exists());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_site_being_served_shows_output_once_it_is_kept() {
    use liminal_cli::watch::Watcher;
    use liminal_cli::{BuildOptions, Markdown, SiteBuilder};
    let root = scratch("served");
    write(&root, &[("a.md", "# A\n\n```sh run\necho served\n```\n")]);
    let out = root.join("site");
    let options = BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: out.clone(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    };
    let mut watcher = Watcher::new(&options).with_interval(Duration::from_millis(20));
    let (mut builder, _) = SiteBuilder::new(&options).unwrap();
    let page = || std::fs::read_to_string(out.join("a.html")).unwrap();
    assert!(!page().contains("liminal-run"));
    assert!(lim(&root, &["run", "a.md"]).status.success());
    let changed = watcher
        .wait_for_changes(Some(Duration::from_secs(5)))
        .expect("the receipts are a change");
    builder.rebuild(&changed).unwrap();
    assert!(page().contains("<samp>served\n</samp>"), "{}", page());
    // Run again with other code: the page follows.
    write(&root, &[("a.md", "# A\n\n```sh run\necho again\n```\n")]);
    assert!(lim(&root, &["run", "a.md"]).status.success());
    let changed = watcher
        .wait_for_changes(Some(Duration::from_secs(5)))
        .expect("a change");
    builder.rebuild(&changed).unwrap();
    assert!(page().contains("<samp>again\n</samp>"), "{}", page());
    std::fs::remove_dir_all(&root).unwrap();
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// However `lim run` ends, even killed outright, what its block started
/// ends with it.
#[test]
fn a_block_dies_with_lim_run() {
    let root = scratch("killed");
    write(
        &root,
        &[(
            "a.md",
            "```sh run\nsleep 600 &\necho $! > child\nsleep 600\n```\n",
        )],
    );
    let mut running = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(&root)
        .args(["run", "a.md"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let child = root.join("child");
    let pid = loop {
        let pid = std::fs::read_to_string(&child).unwrap_or_default();
        if !pid.trim().is_empty() {
            break pid.trim().to_owned();
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the block did not start"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(alive(&pid));
    running.kill().unwrap();
    running.wait().unwrap();
    let killed = Instant::now();
    while alive(&pid) && killed.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!alive(&pid), "the block's own child is killed too");
    std::fs::remove_dir_all(&root).unwrap();
}

/// Compilers run in a scratch directory, and rustup and elan look for a
/// toolchain file in every directory above it: one that other users can
/// write to, such as `/tmp`, is passed over for a private one, and when
/// there is none, refused, and nothing runs.
#[test]
fn a_scratch_directory_others_can_write_to_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let root = scratch("shared-tmp");
    write(
        &root,
        &[
            ("a.md", "```sh run\necho ran\n```\n"),
            (
                "doc.md",
                "---\nprogram: p\n---\n\n```c\nint main(void) { return 0; }\n```\n",
            ),
            (
                "shared/rust-toolchain.toml",
                "[toolchain]\npath = \"/nowhere\"\n",
            ),
        ],
    );
    let shared = root.join("shared");
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o777)).unwrap();
    // Every place a scratch directory could go is in the shared one.
    let cache = shared.join("cache");
    let everywhere_shared = |tmpdir: &str| {
        [
            ("TMPDIR", tmpdir.to_owned()),
            ("XDG_RUNTIME_DIR", String::new()),
            ("XDG_CACHE_HOME", cache.to_string()),
            ("HOME", shared.to_string()),
        ]
    };
    let env = everywhere_shared(shared.as_str());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let output = lim_with(&root, &["run", "a.md"], &env);
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(said.contains("can be written by other users"), "{said}");
    assert!(said.contains("set TMPDIR to a private directory"), "{said}");
    assert_eq!(text(&output.stdout), "", "no block ran");
    assert!(!root.join(RECEIPTS).exists());
    let made = lim_with(&root, &["make", "doc.md", "-o", "out"], &env);
    let said = text(&made.stderr);
    assert_eq!(made.status.code(), Some(1), "{said}");
    assert!(said.contains("set TMPDIR to a private directory"), "{said}");
    // A directory that is not there is refused, not taken as safe.
    let missing = root.join("missing");
    let env = everywhere_shared(missing.as_str());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let output = lim_with(&root, &["run", "a.md"], &env);
    let said = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{said}");
    assert!(
        said.contains("cannot make scratch directories in"),
        "{said}"
    );
    assert_eq!(text(&output.stdout), "", "no block ran");
    // A private directory, in one only this user can write to, is used:
    // given as TMPDIR, or in place of a TMPDIR others can write to.
    let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else {
        eprintln!("no XDG_RUNTIME_DIR: the private half is not checked");
        std::fs::remove_dir_all(&root).unwrap();
        return;
    };
    let private = liminal_scratch::private_dir(Path::new(&runtime), "lim-run-test-").unwrap();
    let output = lim_with(
        &root,
        &["run", "a.md"],
        &[("TMPDIR", private.to_str().unwrap())],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "ran\n");
    std::fs::remove_dir_all(root.join(RECEIPTS)).unwrap();
    let output = lim_with(
        &root,
        &["run", "a.md"],
        &[
            ("TMPDIR", shared.as_str()),
            ("XDG_RUNTIME_DIR", private.to_str().unwrap()),
            ("XDG_CACHE_HOME", cache.as_str()),
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "ran\n");
    assert!(
        std::fs::read_dir(&shared).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("lim-")),
        "nothing was made in the shared TMPDIR"
    );
    std::fs::remove_dir_all(&private).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}
