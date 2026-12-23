//! `lim build` renders pages for the web: highlighted code, file captions,
//! MathML, heading anchors, tables that scroll and lazy images, with the
//! highlighting colours in the default stylesheet. `lim compile` writes
//! none of it, but reports TeX that a site would not render.

use std::path::PathBuf;
use std::process::Command;

use camino::Utf8PathBuf;
use liminal_cli::report::slashed;
use liminal_cli::{BuildOptions, Markdown, build_site};

/// A fresh, empty scratch directory for one test.
fn scratch(name: &str) -> Utf8PathBuf {
    let dir = Utf8PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("site-render-tests")
        .join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A page with code, math and a table, in the Markdown superset.
const PAGE: &str = "# Notes\n\n\
                    ## Code {#code}\n\n\
                    ```rust title=src/main.rs\nfn main() {\n    println!(\"hi\"); // greet\n}\n```\n\n\
                    ```toml\nkey = 1\n```\n\n\
                    ## Math\n\n\
                    Inline $e^{i\\pi} + 1 = 0$, display $$\\int_0^1 x\\,dx = \\frac{1}{2}$$ and \
                    broken $x^$.\n\n\
                    ```math\n\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}\n```\n\n\
                    ## Table\n\n\
                    | Name | Value |\n|------|------:|\n| a | 1 |\n\n\
                    ![A diagram](diagram.svg)\n";

#[test]
fn a_built_page_is_rendered_for_the_web() {
    let root = scratch("page-src");
    std::fs::write(root.join("notes.md"), PAGE).unwrap();
    std::fs::write(
        root.join("diagram.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    )
    .unwrap();
    let out = scratch("page-out");
    let built = build_site(&BuildOptions {
        styles: Vec::new(),
        default_style: true,
        root: root.clone(),
        out: out.clone(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfmx,
        exclude: Vec::new(),
        config: liminal_cli::Config::default(),
    })
    .unwrap();
    // TeX that is not rendered is a warning at its place.
    let said: Vec<String> = built.diagnostics.iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        [format!(
            "{}:17:80: warning[L0408]: TeX not rendered as math: parsing error: expected a \
             token",
            root.join("notes.md")
        )]
    );
    let page = std::fs::read_to_string(out.join("notes.html")).unwrap();
    let main = &page[page.find("<main").unwrap()..page.find("</main>").unwrap()];

    // Highlighted code with its caption; code no syntax claims stays plain.
    assert!(
        main.contains(
            "<figure class=\"liminal-code\">\n<figcaption>src/main.rs</figcaption>\n\
             <pre><code class=\"language-rust\"><span class=\"hl-"
        ),
        "{main}"
    );
    assert!(main.contains("<span class=\"hl-comment\">"), "{main}");
    assert!(
        main.contains(
            "<pre><code class=\"language-toml\"><span class=\"hl-entity hl-name hl-tag\">key</span> \
             <span class=\"hl-keyword hl-operator\">=</span> \
             <span class=\"hl-constant hl-numeric\">1</span>"
        ),
        "{main}"
    );

    // MathML, inline, display and a `math` block; broken TeX is its source.
    assert!(
        main.contains("Inline <span class=\"math inline\"><math display=\"inline\">"),
        "{main}"
    );
    assert!(
        main.contains("<span class=\"math display\"><math display=\"block\">"),
        "{main}"
    );
    assert!(
        main.contains("<div class=\"math display\"><math display=\"block\">"),
        "{main}"
    );
    assert!(main.contains("<mtable"), "{main}");
    assert!(
        main.contains("<code class=\"math-error\" title=\"parsing error:"),
        "{main}"
    );
    assert!(main.contains("\">x^</code>"), "{main}");

    // Anchors beside the headings, outside their text.
    assert!(
        main.contains(
            "<div class=\"liminal-heading\"><h2 id=\"code\">Code</h2>\
             <a class=\"liminal-anchor\" href=\"#code\" aria-label=\"Link to this section: Code\">#</a></div>"
        ),
        "{main}"
    );
    assert_eq!(
        main.matches("class=\"liminal-anchor\"").count(),
        4,
        "{main}"
    );

    // The table scrolls in its own box; the image loads lazily.
    assert!(
        main.contains("<div class=\"liminal-table\">\n<table>\n<thead>"),
        "{main}"
    );
    assert!(main.contains("</table>\n</div>"), "{main}");
    assert!(
        main.contains(
            "<img src=\"diagram.svg\" alt=\"A diagram\" loading=\"lazy\" decoding=\"async\" />"
        ),
        "{main}"
    );

    // The stylesheet colours the highlighting in both schemes.
    let style = &page[page.find("href=\"_liminal/site-").unwrap() + 6..];
    let style = std::fs::read_to_string(out.join(&style[..style.find('"').unwrap()])).unwrap();
    assert!(
        style.contains("@media (prefers-color-scheme: dark) { /* base16-ocean.dark */"),
        "the default style has the dark theme"
    );
}

/// The highlighting rules in `site.css` are the ones the highlighter's
/// themes give. After a syntect upgrade, replace the block at the end of
/// `site.css` with `liminal_prose::theme_css()`.
#[test]
fn the_stylesheet_has_the_highlighting_themes() {
    let css = include_str!("../src/site.css");
    let themes = liminal_prose::theme_css();
    assert!(
        css.ends_with(&themes),
        "site.css does not end with liminal_prose::theme_css()"
    );
}

fn repo() -> PathBuf {
    std::fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

/// What `lim compile` wrote for this page before site rendering existed,
/// checked against the binary at aff4aa44: the TeX for a script to find,
/// code as plain text, tables and headings as cmark-gfm writes them.
const COMPILED: &str = "<h1>Notes</h1>\n\
<h2 id=\"code\">Code</h2>\n\
<pre><code class=\"language-rust\">fn main() {\n    println!(&quot;hi&quot;); // greet\n}\n</code></pre>\n\
<pre><code class=\"language-toml\">key = 1\n</code></pre>\n\
<h2>Math</h2>\n\
<p>Inline <span class=\"math inline\">\\(e^{i\\pi} + 1 = 0\\)</span>, display \
<span class=\"math display\">\\[\\int_0^1 x\\,dx = \\frac{1}{2}\\]</span> and broken \
<span class=\"math inline\">\\(x^\\)</span>.</p>\n\
<pre><code class=\"language-math\">\\begin{aligned} a &amp;= b \\\\ c &amp;= d \\end{aligned}\n</code></pre>\n\
<h2>Table</h2>\n\
<table>\n<thead>\n<tr>\n<th>Name</th>\n<th align=\"right\">Value</th>\n</tr>\n</thead>\n\
<tbody>\n<tr>\n<td>a</td>\n<td align=\"right\">1</td>\n</tr>\n</tbody>\n</table>\n\
<p><img src=\"diagram.svg\" alt=\"A diagram\" /></p>\n";

#[test]
fn compile_output_is_unchanged() {
    let dir = scratch("compile");
    let file = dir.join("notes.md");
    std::fs::write(&file, PAGE).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(repo())
        .args(["compile", file.as_str(), "--dialect", "gfmx"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), COMPILED);
    // TeX that a site would not render as math is reported as `lim build`
    // and `lim check` report it, though `lim compile` writes all TeX as it
    // is written.
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!(
            "{}:17:80: warning[L0408]: TeX not rendered as math: parsing error: expected a \
             token\n  help: fix the TeX; if it is not meant as math, write it in a code span or \
             escape its `$`\n",
            slashed(file.as_str())
        )
    );
    // A long file, written in parts, says so too, at the place in the file.
    let long = dir.join("long.md");
    let filler = "A line of text.\n\n".repeat(20_000);
    std::fs::write(&long, format!("{filler}Broken $x^$ math.\n")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_lim"))
        .current_dir(repo())
        .args(["compile", long.as_str(), "--dialect", "gfmx"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with(&format!(
            "{}:40001:8: warning[L0408]",
            slashed(long.as_str())
        )),
        "{stderr}"
    );
}
