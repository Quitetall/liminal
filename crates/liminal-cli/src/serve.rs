//! The static file server of `lim serve`: HTTP/1.1 `GET` and `HEAD` for
//! the files of a built site, on the local machine.
//!
//! It serves files and nothing else. A request names a file under the
//! site by its path; `..`, `.` and dot-names, backslashes, colons, NUL and
//! their percent-encoded forms are refused, and so is a path whose real
//! location, with symbolic links resolved, is outside the site. A
//! directory is served as its `index.html`, never as a listing. A path
//! with nothing to serve is answered with the site's own `404.html`, if it
//! has one. Each connection answers one request and closes.
//!
//! A file is sent from disk as it is read, so a large one takes no more
//! memory than a small one; only an HTML page that gets the live reload
//! script, up to [`MAX_EDITED`] bytes, is read whole. A client has
//! [`HEAD_TIME`] in all to send its request's head.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::site::MARKER;

/// The path that answers with the build counter, for live reload.
pub const VERSION_PATH: &str = "/__lim/version";

/// The most bytes a request line and its headers may take.
pub const MAX_HEADER: usize = 8 * 1024;

/// How long a connection may be idle, reading or writing, before it is
/// closed.
pub const IDLE: Duration = Duration::from_secs(10);

/// How long a client may take to send the request line and headers, in
/// all: sending a byte now and then does not keep a connection open.
pub const HEAD_TIME: Duration = Duration::from_secs(30);

/// The largest HTML page read whole, to add the live reload script to it
/// or a base to the page for a missing one; a larger page is sent as it
/// is.
pub const MAX_EDITED: u64 = 16 << 20;

/// How many connections are answered at once; more are closed at once.
const MAX_CONNECTIONS: usize = 64;

/// How many ports after the one asked for [`bind`] tries when it is taken.
const PORT_TRIES: u16 = 20;

/// What a request path resolves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// The file to serve.
    File(PathBuf),
    /// A directory named without its trailing `/`: the path to redirect to,
    /// so that the relative links of its `index.html` work.
    Redirect(String),
    /// Nothing to serve.
    NotFound,
    /// A path the server refuses to look up.
    Refused,
}

/// Resolves a request target such as `/notes/a.html?x=1` to a file of
/// `site`. The query and fragment are ignored. See the module
/// documentation for what is refused.
#[must_use]
pub fn resolve(site: &Path, target: &str) -> Resolved {
    let path = target.split(['?', '#']).next().unwrap_or_default();
    let Some(rest) = path.strip_prefix('/') else {
        return Resolved::Refused;
    };
    let Some(decoded) = percent_decode(rest) else {
        return Resolved::Refused;
    };
    if decoded.contains(['\\', ':', '\0']) || decoded.starts_with('/') {
        return Resolved::Refused;
    }
    let mut segments: Vec<&str> = decoded.split('/').collect();
    let trailing = segments.last() == Some(&"");
    if trailing {
        segments.pop();
    }
    if segments.iter().any(|s| s.is_empty() || s.starts_with('.')) {
        return Resolved::Refused;
    }
    let Ok(real_site) = std::fs::canonicalize(site) else {
        return Resolved::NotFound;
    };
    let mut candidate = real_site.clone();
    candidate.extend(&segments);
    let Ok(real) = std::fs::canonicalize(&candidate) else {
        return Resolved::NotFound;
    };
    if !real.starts_with(&real_site) {
        return Resolved::NotFound;
    }
    if real.is_dir() {
        if !trailing && !segments.is_empty() {
            return Resolved::Redirect(location(&segments));
        }
        let Ok(index) = std::fs::canonicalize(real.join("index.html")) else {
            return Resolved::NotFound;
        };
        if !index.starts_with(&real_site) || !index.is_file() {
            return Resolved::NotFound;
        }
        return Resolved::File(index);
    }
    if trailing || !real.is_file() {
        return Resolved::NotFound;
    }
    Resolved::File(real)
}

/// The path `/SEGMENTS/` for a `Location` header: each byte
/// percent-encoded but those a URL path holds as they are, so that a name
/// with a line break, a space or a character of several bytes can neither
/// end the header nor change what it says.
fn location(segments: &[&str]) -> String {
    let mut out = String::from("/");
    for segment in segments {
        for byte in segment.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=@".contains(&byte) {
                out.push(char::from(byte));
            } else {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0xF)]));
            }
        }
        out.push('/');
    }
    out
}

/// Decodes `%XX` escapes. `None` for a malformed escape or bytes that are
/// not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The `Content-Type` of a file, by its extension.
#[must_use]
pub fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("xml") => "application/xml",
        Some("atom") => "application/atom+xml",
        Some("txt" | "md" | "csv") => "text/plain; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("pdf") => "application/pdf",
        Some("wasm") => "application/wasm",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

/// Binds `host:port`. If the port is taken and `fallback` is set, tries
/// the next ports, up to 20 of them. Port 0 asks the system for any free
/// port.
pub fn bind(host: &str, port: u16, fallback: bool) -> io::Result<TcpListener> {
    let tries = if fallback && port != 0 { PORT_TRIES } else { 1 };
    let mut last = None;
    for offset in 0..tries {
        let Some(port) = port.checked_add(offset) else {
            break;
        };
        let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
        match TcpListener::bind(&addrs[..]) {
            Ok(listener) => return Ok(listener),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => last = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::from(io::ErrorKind::AddrInUse)))
}

/// A site being served.
#[derive(Debug, Clone)]
pub struct Site {
    /// The directory served.
    pub root: PathBuf,
    /// The build counter: raise it after each build, and pages served with
    /// live reload reload.
    pub version: Arc<AtomicU64>,
    /// Add a script to each HTML page served that reloads it when the
    /// counter changes. The files of the site are not changed.
    pub live_reload: bool,
}

/// Answers connections on `listener` until it fails, each on its own
/// thread.
pub fn serve(listener: &TcpListener, site: &Site) -> io::Result<()> {
    let local = listener.local_addr()?;
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            continue;
        };
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            active.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let site = site.clone();
        let held = Arc::clone(&active);
        let spawned = std::thread::Builder::new()
            .name("lim-serve".to_owned())
            .spawn(move || {
                let _ = answer(&stream, &site, local);
                held.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            // The closure, and the count it would have released, is gone.
            active.fetch_sub(1, Ordering::SeqCst);
        }
    }
    Ok(())
}

/// A response before it is written.
struct Response {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    /// A file sent after `body`, and how many of its bytes.
    file: Option<(std::fs::File, u64)>,
}

impl Response {
    fn text(status: &'static str, body: &str) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", "text/plain; charset=utf-8".to_owned())],
            body: body.as_bytes().to_vec(),
            file: None,
        }
    }
}

/// A connection's reader that gives up at `until`, however slowly the
/// client sends.
struct Timed<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left.min(IDLE)))?;
        let mut stream = self.stream;
        stream.read(buf)
    }
}

/// The file at `path`, opened, and its length.
fn opened(path: &Path) -> io::Result<(std::fs::File, u64)> {
    let file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    Ok((file, length))
}

/// The bytes of `file`, `length` long, if that is at most [`MAX_EDITED`].
fn whole(file: std::fs::File, length: u64) -> Option<Vec<u8>> {
    if length > MAX_EDITED {
        return None;
    }
    let mut body = Vec::with_capacity(usize::try_from(length).ok()?);
    file.take(MAX_EDITED).read_to_end(&mut body).ok()?;
    Some(body)
}

/// Answers one request on `stream`.
fn answer(stream: &TcpStream, site: &Site, local: SocketAddr) -> io::Result<()> {
    stream.set_read_timeout(Some(IDLE))?;
    stream.set_write_timeout(Some(IDLE))?;
    let timed = Timed {
        stream,
        until: Instant::now() + HEAD_TIME,
    };
    let mut reader = BufReader::new(timed.take(MAX_HEADER as u64));
    let (response, head) = match read_head(&mut reader) {
        Ok(lines) => respond(&lines, site, local),
        Err(Problem::TooLarge) => (
            Response::text(
                "431 Request Header Fields Too Large",
                "request header too large\n",
            ),
            false,
        ),
        Err(Problem::Bad) => (Response::text("400 Bad Request", "bad request\n"), false),
        Err(Problem::Io(error)) => return Err(error),
    };
    write_response(stream, response, head)
}

enum Problem {
    TooLarge,
    Bad,
    Io(io::Error),
}

/// Reads the request line and headers, up to the empty line.
fn read_head(reader: &mut impl BufRead) -> Result<Vec<String>, Problem> {
    let mut lines = Vec::new();
    loop {
        let mut line = Vec::new();
        let read = reader.read_until(b'\n', &mut line).map_err(Problem::Io)?;
        if read == 0 || !line.ends_with(b"\n") {
            // The connection closed, or the header limit cut it off.
            return Err(if lines.is_empty() && read == 0 {
                Problem::Bad
            } else {
                Problem::TooLarge
            });
        }
        let line = String::from_utf8(line).map_err(|_| Problem::Bad)?;
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            if lines.is_empty() {
                continue;
            }
            return Ok(lines);
        }
        lines.push(line.to_owned());
    }
}

/// The response to a request, and whether only its head is to be sent.
fn respond(lines: &[String], site: &Site, local: SocketAddr) -> (Response, bool) {
    let mut parts = lines[0].split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return (Response::text("400 Bad Request", "bad request\n"), false);
    };
    if !version.starts_with("HTTP/1.") {
        return (
            Response::text("505 HTTP Version Not Supported", "HTTP/1.x only\n"),
            false,
        );
    }
    let head = match method {
        "GET" => false,
        "HEAD" => true,
        _ => {
            let mut response = Response::text("405 Method Not Allowed", "GET and HEAD only\n");
            response.headers.push(("Allow", "GET, HEAD".to_owned()));
            return (response, false);
        }
    };
    if !host_allowed(lines, local) {
        return (
            Response::text("421 Misdirected Request", "unexpected Host header\n"),
            head,
        );
    }
    let version = site.version.load(Ordering::SeqCst);
    if target.split('?').next() == Some(VERSION_PATH) {
        return (Response::text("200 OK", &format!("{version}\n")), head);
    }
    // Only a directory a build wrote is served: before the first build
    // finishes, or if the directory is not one, nothing in it is.
    if !site.root.join(MARKER).is_file() {
        return (not_built(site, version), head);
    }
    let response = match resolve(&site.root, target) {
        Resolved::File(path) => match opened(&path) {
            Ok((file, length)) => {
                let kind = content_type(&path);
                let mut response = Response {
                    status: "200 OK",
                    headers: vec![("Content-Type", kind.to_owned())],
                    body: Vec::new(),
                    file: None,
                };
                if site.live_reload && kind.starts_with("text/html") && length <= MAX_EDITED {
                    match whole(file, length) {
                        Some(body) => response.body = with_reload(body, version),
                        None => response = not_found(site, version),
                    }
                } else {
                    response.file = Some((file, length));
                }
                response
            }
            Err(_) => not_found(site, version),
        },
        Resolved::Redirect(location) => {
            let mut response = Response::text("301 Moved Permanently", "moved\n");
            response.headers.push(("Location", location));
            response
        }
        Resolved::NotFound => not_found(site, version),
        Resolved::Refused => Response::text("400 Bad Request", "refused path\n"),
    };
    (response, head)
}

/// The answer while no build has finished: a short page that says where
/// the problems are, and, with live reload, shows the site once a build
/// succeeds.
fn not_built(site: &Site, version: u64) -> Response {
    let mut body = b"<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
<title>Not built yet</title></head>\n<body><h1>The site is not built yet</h1>\n\
<p>The terminal running <code>lim serve</code> says why. Save a change to build it \
again; this page shows the site once a build succeeds.</p>\n</body></html>\n"
        .to_vec();
    if site.live_reload {
        body = with_reload(body, version);
    }
    let mut response = Response {
        status: "503 Service Unavailable",
        headers: vec![("Content-Type", "text/html; charset=utf-8".to_owned())],
        body,
        file: None,
    };
    response.headers.push(("Retry-After", "1".to_owned()));
    response
}

/// The answer for a path with nothing to serve: the site's `404.html`, with
/// its links made from the root of the site served (see [`with_root_base`]),
/// so that they work at any path; or else a line of text.
fn not_found(site: &Site, version: u64) -> Response {
    let page = match resolve(&site.root, "/404.html") {
        Resolved::File(path) => opened(&path)
            .ok()
            .and_then(|(file, length)| whole(file, length)),
        _ => None,
    };
    let Some(body) = page else {
        return Response::text("404 Not Found", "not found\n");
    };
    let mut body = with_root_base(body);
    if site.live_reload {
        body = with_reload(body, version);
    }
    Response {
        status: "404 Not Found",
        headers: vec![("Content-Type", "text/html; charset=utf-8".to_owned())],
        body,
        file: None,
    }
}

/// `page`, an HTML page, with one `<base href="/">`: the page's own `<base>`
/// in its head, such as the one a site with a base URL writes into
/// `404.html`, made to point at the root of the site served, or else one
/// put first in its head. A page has one base URL, so it is never given a
/// second `<base>`.
fn with_root_base(mut page: Vec<u8>) -> Vec<u8> {
    const BASE: &[u8] = b"<base href=\"/\">";
    let head_end = find_tag(&page, b"</head").unwrap_or(page.len());
    let own = find_tag(&page[..head_end], b"<base");
    if let Some(start) = own {
        let end = page[start..]
            .iter()
            .position(|&b| b == b'>')
            .map_or(page.len(), |at| start + at + 1);
        page.splice(start..end, BASE.iter().copied());
        return page;
    }
    let at = find_tag(&page[..head_end], b"<head").map_or(0, |at| {
        page[at..]
            .iter()
            .position(|&b| b == b'>')
            .map_or(page.len(), |end| at + end + 1)
    });
    let mut inserted = b"\n".to_vec();
    inserted.extend_from_slice(BASE);
    page.splice(at..at, inserted);
    page
}

/// Where the first tag named by `open` (`<base`, without its `>`) starts in
/// `html`, its name matched in any case and ended by `>`, `/` or white space.
fn find_tag(html: &[u8], open: &[u8]) -> Option<usize> {
    html.windows(open.len() + 1).position(|w| {
        w[..open.len()].eq_ignore_ascii_case(open)
            && matches!(
                w[open.len()],
                b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r' | b'\x0c'
            )
    })
}

/// Opens `url` in the user's web browser, with the program the system
/// opens links with: `open` on macOS, `start` on Windows, else
/// `xdg-open`. Returns once the program has started; it is waited for on a
/// thread of its own.
///
/// # Errors
///
/// If the program cannot be started.
pub fn open_browser(url: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    } else {
        Command::new("xdg-open")
    };
    let mut child = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::Builder::new()
        .name("lim-open".to_owned())
        .spawn(move || child.wait())
        .map(drop)
}

/// Whether the `Host` header names this machine, when the server listens
/// on a loopback address: a page on another site cannot then reach it
/// through a name that resolves to 127.0.0.1 (DNS rebinding). A request
/// without `Host` is let through, as HTTP/1.0 sends none.
fn host_allowed(lines: &[String], local: SocketAddr) -> bool {
    if !local.ip().is_loopback() {
        return true;
    }
    let Some(host) = lines[1..].iter().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("host")
            .then(|| value.trim())
    }) else {
        return true;
    };
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        host.rsplit_once(':').map_or(host, |(name, _)| name)
    };
    name.eq_ignore_ascii_case("localhost")
        || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// `body`, an HTML page, with a script that polls [`VERSION_PATH`] and
/// reloads the page when the build counter is no longer `version`.
fn with_reload(mut body: Vec<u8>, version: u64) -> Vec<u8> {
    let script = format!(
        "<script>(function(){{var v=\"{version}\";setInterval(function(){{\
         fetch(\"{VERSION_PATH}\",{{cache:\"no-store\"}}).then(function(r){{return r.text()}})\
         .then(function(t){{if(t.trim()!==v)location.reload()}}).catch(function(){{}})}},1000)}})();\
         </script>\n"
    );
    let at = body
        .windows(7)
        .rposition(|w| w.eq_ignore_ascii_case(b"</body>"))
        .unwrap_or(body.len());
    body.splice(at..at, script.into_bytes());
    body
}

fn write_response(mut stream: &TcpStream, response: Response, head: bool) -> io::Result<()> {
    let sent = response.file.as_ref().map_or(0, |(_, length)| *length);
    let mut out = Vec::new();
    write!(out, "HTTP/1.1 {}\r\n", response.status)?;
    for (name, value) in &response.headers {
        write!(out, "{name}: {value}\r\n")?;
    }
    write!(
        out,
        "Content-Length: {}\r\nX-Content-Type-Options: nosniff\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        response.body.len() as u64 + sent
    )?;
    stream.write_all(&out)?;
    if !head {
        stream.write_all(&response.body)?;
        if let Some((file, length)) = response.file {
            // A file cut short meanwhile ends the response early; the
            // connection closes, and the client sees it was short.
            io::copy(&mut file.take(length), &mut stream)?;
        }
    }
    stream.flush()
}

/// A directory for a site that is removed when this is dropped, made in
/// the system's temporary directory with a name no other process has, and,
/// on Unix, readable only by its owner.
#[derive(Debug)]
pub struct TempSite {
    path: PathBuf,
}

impl TempSite {
    /// Creates the directory.
    pub fn new() -> io::Result<Self> {
        // A random name, made exclusively and private: another user cannot
        // have made it first (see `liminal_scratch::private_dir`).
        let path = liminal_scratch::private_dir(&std::env::temp_dir(), "lim-serve-")?;
        Ok(Self { path })
    }

    /// The directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempSite {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_head_is_cut_off() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let mut client = TcpStream::connect(listener.local_addr().expect("addr")).expect("connect");
        let (server, _) = listener.accept().expect("accept");
        client.write_all(b"GET / HTTP/1.1\r\n").expect("write");
        let started = Instant::now();
        let mut timed = Timed {
            stream: &server,
            until: started + Duration::from_millis(300),
        };
        let mut buf = [0; 64];
        assert_eq!(timed.read(&mut buf).expect("the first line"), 16);
        // Nothing more comes: the reader gives up at its deadline, not
        // after IDLE.
        assert!(timed.read(&mut buf).is_err());
        assert!(started.elapsed() < IDLE);
        assert!(timed.read(&mut buf).is_err());
    }

    #[test]
    fn a_temp_site_is_new_private_and_removed() {
        let a = TempSite::new().expect("a");
        let b = TempSite::new().expect("b");
        assert_ne!(a.path(), b.path());
        assert!(a.path().is_dir());
        let name = a
            .path()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        assert!(name.starts_with("lim-serve-"), "{name}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(a.path())
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let path = a.path().to_owned();
        drop(a);
        assert!(!path.exists());
    }

    #[test]
    fn a_missing_page_gets_one_base_pointing_at_the_root() {
        let base =
            |page: &str| String::from_utf8(with_root_base(page.as_bytes().to_vec())).unwrap();
        // A page without a base gets one first in its head.
        assert_eq!(
            base("<html><head>\n<title>x</title></head><body><base href=x></body>"),
            "<html><head>\n<base href=\"/\">\n<title>x</title></head><body><base href=x></body>"
        );
        assert_eq!(
            base("<HTML><HEAD lang=en><meta></HEAD>"),
            "<HTML><HEAD lang=en>\n<base href=\"/\"><meta></HEAD>"
        );
        // A page with its own base, such as a site with a base URL writes,
        // has it pointed at the root: a page has one base URL.
        let page = "<head>\n<meta charset=\"utf-8\">\n<BASE HREF=\"https://e.com/docs/\">\n\
                    <title>x</title>\n</head>";
        let served = base(page);
        assert_eq!(
            served,
            "<head>\n<meta charset=\"utf-8\">\n<base href=\"/\">\n<title>x</title>\n</head>"
        );
        assert_eq!(served.to_ascii_lowercase().matches("<base").count(), 1);
        // `<basefont>` is not a base, and no head is no trouble.
        assert_eq!(
            base("<head><basefont></head>"),
            "<head>\n<base href=\"/\"><basefont></head>"
        );
        assert_eq!(base("<p>x"), "\n<base href=\"/\"><p>x");
    }
}
