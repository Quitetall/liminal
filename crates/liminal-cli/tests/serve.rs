//! `lim serve` and `lim build --watch`: the server refuses paths outside
//! the site and labels what it serves, the watcher sees the changes a build
//! would read and only those, and a real request over TCP is answered.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::serve::{Resolved, Site, bind, content_type, resolve, serve};
use liminal_cli::watch::Watcher;
use liminal_cli::{BuildOptions, Markdown, build_site};

/// A fresh, empty scratch directory for one test, in the temporary
/// directory.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("lim-serve-tests").join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn utf8(path: &Path) -> Utf8PathBuf {
    Utf8PathBuf::from_path_buf(path.to_owned()).unwrap()
}

fn options(root: &Utf8Path, out: &Utf8Path) -> BuildOptions {
    BuildOptions {
        root: root.to_owned(),
        out: out.to_owned(),
        graph: false,
        receipts: None,
        markdown: Markdown::Gfm,
        exclude: Vec::new(),
        styles: Vec::new(),
        default_style: true,
        config: liminal_cli::Config::default(),
    }
}

/// A site: `index.html`, `a.html`, `sub/index.html`, `bare/` without an
/// index, the build marker, and (on Unix) a link out of the site.
fn site(name: &str) -> PathBuf {
    let dir = scratch(name);
    let site = dir.join("site");
    std::fs::create_dir_all(site.join("sub")).unwrap();
    std::fs::create_dir_all(site.join("bare")).unwrap();
    std::fs::write(site.join("index.html"), "<html><body>home</body></html>").unwrap();
    std::fs::write(site.join("a.html"), "<p>a</p>").unwrap();
    std::fs::write(site.join("bare/x.css"), "p{}").unwrap();
    std::fs::write(site.join("sub/index.html"), "sub").unwrap();
    std::fs::write(site.join(".liminal-site"), "marker").unwrap();
    std::fs::write(dir.join("secret.txt"), "secret").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("secret.txt"), site.join("link.html")).unwrap();
        std::os::unix::fs::symlink(&dir, site.join("up")).unwrap();
    }
    site
}

#[test]
fn paths_out_of_the_site_are_refused() {
    let site = site("refused");
    for target in [
        "/../secret.txt",
        "/a/../../secret.txt",
        "/%2e%2e/secret.txt",
        "/%2E%2E/secret.txt",
        "/sub/%2e%2e/%2e%2e/secret.txt",
        "/.%2e/secret.txt",
        "/..%5csecret.txt",
        "/sub\\..\\a.html",
        "/%5c",
        "//etc/passwd",
        "/%2fetc/passwd",
        "/C:/Windows",
        "/a.html%00",
        "/%zz",
        "/%e9",
        "/./a.html",
        "/.liminal-site",
        "http://example.com/a.html",
        "a.html",
        "",
    ] {
        assert_eq!(resolve(&site, target), Resolved::Refused, "{target:?}");
    }
}

#[test]
fn files_resolve_and_directories_are_not_listed() {
    let site = site("resolve");
    let real = std::fs::canonicalize(&site).unwrap();
    assert_eq!(resolve(&site, "/"), Resolved::File(real.join("index.html")));
    assert_eq!(
        resolve(&site, "/a.html?x=1#top"),
        Resolved::File(real.join("a.html"))
    );
    assert_eq!(
        resolve(&site, "/%61.html"),
        Resolved::File(real.join("a.html"))
    );
    assert_eq!(
        resolve(&site, "/sub"),
        Resolved::Redirect("/sub/".to_owned())
    );
    // The redirect's path is encoded again: a directory whose name has a
    // line break cannot add a header, nor one with a space break it.
    #[cfg(unix)]
    {
        std::fs::create_dir_all(site.join("a\r\nSet-Cookie: x=1")).unwrap();
        std::fs::create_dir_all(site.join("café menu")).unwrap();
        assert_eq!(
            resolve(&site, "/a%0D%0ASet-Cookie:%20x=1"),
            Resolved::Refused,
            "a colon is refused before any lookup"
        );
        std::fs::create_dir_all(site.join("a\r\nb")).unwrap();
        assert_eq!(
            resolve(&site, "/a%0D%0Ab"),
            Resolved::Redirect("/a%0D%0Ab/".to_owned())
        );
        assert_eq!(
            resolve(&site, "/caf%C3%A9%20menu"),
            Resolved::Redirect("/caf%C3%A9%20menu/".to_owned())
        );
    }
    assert_eq!(
        resolve(&site, "/sub/"),
        Resolved::File(real.join("sub/index.html"))
    );
    assert_eq!(resolve(&site, "/bare/"), Resolved::NotFound);
    assert_eq!(resolve(&site, "/a.html/"), Resolved::NotFound);
    assert_eq!(resolve(&site, "/missing.html"), Resolved::NotFound);
    #[cfg(unix)]
    {
        assert_eq!(resolve(&site, "/link.html"), Resolved::NotFound);
        assert_eq!(resolve(&site, "/up/secret.txt"), Resolved::NotFound);
        assert_eq!(resolve(&site, "/up/"), Resolved::NotFound);
    }
    std::fs::remove_dir_all(site.parent().unwrap()).unwrap();
}

#[test]
fn content_types() {
    for (name, kind) in [
        ("a.html", "text/html; charset=utf-8"),
        ("a.HTM", "text/html; charset=utf-8"),
        ("a.css", "text/css; charset=utf-8"),
        ("a.js", "text/javascript; charset=utf-8"),
        ("a.mjs", "text/javascript; charset=utf-8"),
        ("a.svg", "image/svg+xml"),
        ("a.png", "image/png"),
        ("a.jpg", "image/jpeg"),
        ("a.jpeg", "image/jpeg"),
        ("a.gif", "image/gif"),
        ("a.webp", "image/webp"),
        ("graph.json", "application/json"),
        ("a.txt", "text/plain; charset=utf-8"),
        ("a.woff2", "font/woff2"),
        ("a.woff", "font/woff"),
        ("favicon.ico", "image/x-icon"),
        ("a.pdf", "application/pdf"),
        ("sitemap.xml", "application/xml"),
        ("a.wasm", "application/wasm"),
        ("site.webmanifest", "application/manifest+json"),
        ("Makefile", "application/octet-stream"),
    ] {
        assert_eq!(content_type(Path::new(name)), kind, "{name}");
    }
}

#[test]
fn a_change_is_seen_and_rebuilt() {
    let dir = scratch("watch");
    let root = utf8(&dir);
    let out = root.join("site");
    std::fs::write(root.join("a.md"), "# One\n").unwrap();
    let options = options(&root, &out);
    let mut watcher = Watcher::new(&options).with_interval(Duration::from_millis(20));
    build_site(&options).unwrap();
    let a = || std::fs::read_to_string(out.join("a.html")).unwrap();
    assert!(a().contains("One"));
    assert!(
        !watcher.wait(Some(Duration::from_millis(100))),
        "the build itself is not a change"
    );

    std::fs::write(root.join("a.md"), "# Two and more\n").unwrap();
    assert!(watcher.wait(Some(Duration::from_secs(5))));
    build_site(&options).unwrap();
    assert!(a().contains("Two and more"));

    // What a build does not read is not a change.
    std::fs::write(out.join("stray.html"), "x").unwrap();
    std::fs::write(root.join(".hidden"), "x").unwrap();
    std::fs::create_dir_all(root.join("target")).unwrap();
    std::fs::write(root.join("target/x.md"), "x").unwrap();
    assert!(!watcher.wait(Some(Duration::from_millis(100))));

    std::fs::write(root.join("b.md"), "# B\n").unwrap();
    assert!(watcher.wait(Some(Duration::from_secs(5))));
    assert_eq!(watcher.seen().len(), 2);
    std::fs::remove_file(root.join("b.md")).unwrap();
    assert!(watcher.wait(Some(Duration::from_secs(5))));
    assert_eq!(watcher.seen().len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn excluded_files_are_not_watched() {
    let dir = scratch("exclude");
    let root = utf8(&dir);
    std::fs::write(root.join("a.md"), "# A\n").unwrap();
    let mut options = options(
        &root,
        &utf8(&std::env::temp_dir()).join("lim-serve-tests/exclude-out"),
    );
    options.exclude = vec!["*.json".to_owned()];
    let mut watcher = Watcher::new(&options).with_interval(Duration::from_millis(20));
    std::fs::write(root.join("data.json"), "{}").unwrap();
    assert!(!watcher.wait(Some(Duration::from_millis(100))));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Sends `request` to `port` and returns the whole response.
fn exchange(port: u16, request: &[u8]) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(request).unwrap();
    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response);
    String::from_utf8_lossy(&response).into_owned()
}

fn get(port: u16, path: &str) -> String {
    exchange(
        port,
        format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes(),
    )
}

#[test]
fn a_built_site_is_served_over_tcp() {
    let dir = scratch("tcp");
    let root = utf8(&dir.join("docs"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("a.md"), "# Hello\n\nSee [b](b.md).\n").unwrap();
    std::fs::write(root.join("b.md"), "# B\n").unwrap();
    std::fs::write(root.join("style.css"), "p { color: red }\n").unwrap();
    let out = utf8(&dir.join("site"));
    build_site(&options(&root, &out)).unwrap();

    let listener = bind("127.0.0.1", 0, false).unwrap();
    let port = listener.local_addr().unwrap().port();
    let version = Arc::new(AtomicU64::new(1));
    let site = Site {
        root: out.clone().into_std_path_buf(),
        version: Arc::clone(&version),
        live_reload: true,
    };
    std::thread::spawn(move || serve(&listener, &site));

    let page = get(port, "/a.html");
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
    assert!(page.contains("\r\nContent-Type: text/html; charset=utf-8\r\n"));
    assert!(page.contains("\r\nX-Content-Type-Options: nosniff\r\n"));
    assert!(page.contains("Hello"));
    assert!(
        page.contains("/__lim/version"),
        "live reload is added when served"
    );
    let on_disk = std::fs::read_to_string(out.join("a.html")).unwrap();
    assert!(!on_disk.contains("__lim"), "and never written to the site");
    let length: usize = page
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(length, page.split_once("\r\n\r\n").unwrap().1.len());

    let css = get(port, "/style.css");
    assert!(
        css.contains("\r\nContent-Type: text/css; charset=utf-8\r\n"),
        "{css}"
    );
    assert!(css.ends_with("p { color: red }\n"));
    assert!(!css.contains("__lim"));

    assert!(get(port, "/__lim/version").ends_with("\r\n\r\n1\n"));
    version.fetch_add(1, Ordering::SeqCst);
    assert!(get(port, "/__lim/version").ends_with("\r\n\r\n2\n"));

    let head = exchange(
        port,
        format!("HEAD /a.html HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes(),
    );
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.ends_with("\r\n\r\n"), "HEAD has no body");

    assert!(get(port, "/").starts_with("HTTP/1.1 200 OK"));
    assert!(get(port, "/../secret").starts_with("HTTP/1.1 400 "));
    assert!(get(port, "/%2e%2e/secret").starts_with("HTTP/1.1 400 "));
    // A missing page is answered with the site's page for one, its links
    // made from the root, and live reload.
    let missing = get(port, "/deep/missing.html");
    assert!(missing.starts_with("HTTP/1.1 404 "), "{missing}");
    assert!(missing.contains("\r\nContent-Type: text/html; charset=utf-8\r\n"));
    assert!(
        missing.contains("<head>\n<base href=\"/\">\n<meta charset"),
        "{missing}"
    );
    assert!(missing.contains("<h1>Page not found</h1>"), "{missing}");
    assert!(missing.contains("/__lim/version"));
    std::fs::remove_file(out.join("404.html")).unwrap();
    let missing = get(port, "/missing.html");
    assert!(missing.starts_with("HTTP/1.1 404 "), "{missing}");
    assert!(missing.ends_with("\r\n\r\nnot found\n"), "{missing}");
    assert!(
        exchange(port, b"POST /a.html HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .starts_with("HTTP/1.1 405 ")
    );
    assert!(
        exchange(port, b"GET /a.html HTTP/1.1\r\nHost: evil.example\r\n\r\n")
            .starts_with("HTTP/1.1 421 ")
    );
    assert!(
        exchange(port, b"GET /a.html HTTP/1.1\r\nHost: [::1]:80\r\n\r\n")
            .starts_with("HTTP/1.1 200 ")
    );
    // A large file is sent whole, from disk.
    let big: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(out.join("big.bin"), &big).unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(format!("GET /big.bin HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes())
        .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let at = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&response[..at]);
    assert!(head.contains("\r\nContent-Length: 5000000\r\n"), "{head}");
    assert!(response[at..] == big[..], "the body is the file");
    let huge = format!("GET / HTTP/1.1\r\nX-Big: {}\r\n\r\n", "a".repeat(16 * 1024));
    assert!(exchange(port, huge.as_bytes()).starts_with("HTTP/1.1 431 "));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_taken_port_falls_back_to_the_next() {
    let taken = bind("127.0.0.1", 0, false).unwrap();
    let port = taken.local_addr().unwrap().port();
    if port > u16::MAX - 20 {
        return;
    }
    let next = bind("127.0.0.1", port, true).unwrap();
    assert_ne!(next.local_addr().unwrap().port(), port);
    assert!(bind("127.0.0.1", port, false).is_err());
}

/// A directory without the marker of a build is not served: before the
/// first build finishes, `lim serve` answers 503 with a page that says
/// where the problems are.
#[test]
fn only_a_built_site_is_served() {
    let dir = scratch("unbuilt");
    std::fs::write(dir.join("index.html"), "not a site").unwrap();
    let listener = bind("127.0.0.1", 0, false).unwrap();
    let port = listener.local_addr().unwrap().port();
    let site = Site {
        root: dir.clone(),
        version: Arc::new(AtomicU64::new(0)),
        live_reload: false,
    };
    std::thread::spawn(move || serve(&listener, &site));
    let page = get(port, "/");
    assert!(page.starts_with("HTTP/1.1 503 "), "{page}");
    assert!(page.contains("Retry-After: 1\r\n"), "{page}");
    assert!(
        page.contains("<h1>The site is not built yet</h1>"),
        "{page}"
    );
    assert!(page.contains("<code>lim serve</code> says why"), "{page}");
    assert!(get(port, "/__lim/version").ends_with("\r\n\r\n0\n"));
    std::fs::write(dir.join(".liminal-site"), "marker").unwrap();
    assert!(get(port, "/").starts_with("HTTP/1.1 200 "));
}
