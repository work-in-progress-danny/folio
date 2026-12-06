//! The Wi-Fi transfer web server: an accept thread plus one short-lived thread per
//! connection (at most `MAX_CONNS` alive), `std::net` only.
//!
//! The release build aborts on panic, so nothing here may panic on request-derived data:
//! no `unwrap`, no slice indexing, no arithmetic that can overflow. Every I/O error ends
//! that one request. There is no authentication; the session is short and on the user's
//! own network. See "Wi-Fi transfer" in docs/architecture.md.

use crate::library;
use std::io::{Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
const MAX_UPLOAD: u64 = 2 * 1024 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const POLL: Duration = Duration::from_millis(50);
const CHUNK: usize = 64 * 1024;
/// After an early error reply to an upload, at most this much of the body is read and
/// dropped so the browser sees the reply instead of a reset connection.
const DRAIN_MAX: u64 = 16 * 1024 * 1024;
const MAX_NAME: usize = 200;
/// Live connection threads at most; at the cap the accept loop waits.
const MAX_CONNS: u32 = 8;
/// How long `stop()` waits for connection threads after the accept thread has ended.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// State shared between the server thread and the Wi-Fi screen.
pub struct Shared {
    stop: AtomicBool,
    pub received: AtomicU32,
    pub removed: AtomicU32,
    epoch: Instant,
    /// Milliseconds since `epoch` of the last request activity.
    last_ms: AtomicU64,
    /// Connection threads currently alive.
    live: AtomicU32,
}

/// Counts one live connection; decrements when dropped, however the thread ends.
struct LiveGuard(Arc<Shared>);

impl Drop for LiveGuard {
    fn drop(&mut self) {
        self.0.live.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Shared {
    fn new() -> Shared {
        Shared { stop: AtomicBool::new(false), received: AtomicU32::new(0), removed: AtomicU32::new(0), epoch: Instant::now(), last_ms: AtomicU64::new(0), live: AtomicU32::new(0) }
    }

    fn touch(&self) {
        self.last_ms.store(self.epoch.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Seconds since the last request (or since the server started).
    pub fn idle_secs(&self) -> u64 {
        (self.epoch.elapsed().as_millis() as u64).saturating_sub(self.last_ms.load(Ordering::Relaxed)) / 1000
    }
}

pub struct Server {
    pub addr: SocketAddr,
    pub shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
}

impl Server {
    /// Listen on the first of `addrs` that binds and serve `root` from a new thread.
    pub fn start(root: PathBuf, state_dir: PathBuf, addrs: &[SocketAddr]) -> std::io::Result<Server> {
        let mut errs = Vec::new();
        let mut listener = None;
        for a in addrs {
            match TcpListener::bind(a) {
                Ok(l) => {
                    listener = Some(l);
                    break;
                }
                Err(e) => errs.push(format!("{a}: {e}")),
            }
        }
        let Some(listener) = listener else {
            let msg = if errs.is_empty() { "no address to listen on".to_string() } else { errs.join("; ") };
            return Err(std::io::Error::new(std::io::ErrorKind::AddrNotAvailable, msg));
        };
        clean_stale_parts(&root);
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared::new());
        let site = Arc::new(Site { root, state_dir, shared: shared.clone() });
        let handle = std::thread::Builder::new().name("wifi-server".into()).spawn(move || Site::serve(site, listener))?;
        log!("wifi server listening on {addr}");
        Ok(Server { addr, shared, handle: Some(handle) })
    }

    /// Stop accepting and wait for the thread (an upload in flight may delay it up to the
    /// read timeout). Safe to call twice.
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        let t = Instant::now();
        while self.shared.live.load(Ordering::Relaxed) > 0 && t.elapsed() < STOP_WAIT {
            std::thread::sleep(Duration::from_millis(20));
        }
        log!("wifi server stopped");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

type Fail = (u16, String);

fn fail<T>(code: u16, msg: &str) -> Result<T, Fail> {
    Err((code, msg.to_string()))
}

struct Head {
    method: String,
    target: String,
    host: Option<String>,
    content_length: Option<u64>,
    expect_continue: bool,
    chunked: bool,
}

struct Site {
    root: PathBuf,
    state_dir: PathBuf,
    shared: Arc<Shared>,
}

impl Site {
    fn serve(site: Arc<Site>, listener: TcpListener) {
        while !site.shared.stopping() {
            if site.shared.live.load(Ordering::Relaxed) >= MAX_CONNS {
                std::thread::sleep(POLL);
                continue;
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    site.shared.touch();
                    site.shared.live.fetch_add(1, Ordering::Relaxed);
                    let guard = LiveGuard(site.shared.clone());
                    let s = site.clone();
                    // If the spawn fails the closure, and with it the stream and guard, is dropped.
                    let _ = std::thread::Builder::new().name("wifi-conn".into()).spawn(move || {
                        let _guard = guard;
                        s.connection(stream);
                        s.shared.touch();
                    });
                }
                Err(_) => std::thread::sleep(POLL),
            }
        }
    }

    fn connection(&self, mut stream: TcpStream) {
        if stream.set_nonblocking(false).is_err()
            || stream.set_read_timeout(Some(IO_TIMEOUT)).is_err()
            || stream.set_write_timeout(Some(IO_TIMEOUT)).is_err()
        {
            return;
        }
        let (head, leftover) = match self.read_head(&mut stream) {
            Ok(Some(h)) => h,
            Ok(None) => return,
            Err((code, msg)) => {
                respond_text(&mut stream, code, &msg);
                return;
            }
        };
        let mut body = Body { leftover, remaining: head.content_length.unwrap_or(0) };
        let sent_err = match self.route(&mut stream, &head, &mut body) {
            Ok(()) => false,
            Err((code, msg)) => {
                respond_text(&mut stream, code, &msg);
                true
            }
        };
        if sent_err && head.method == "PUT" && body.remaining > 0 {
            let _ = stream.shutdown(Shutdown::Write);
            self.drain(&mut stream, &mut body);
        }
    }

    /// Read and drop what is left of a request body (bounded), so the peer can read our reply.
    fn drain(&self, stream: &mut TcpStream, body: &mut Body) {
        let mut budget = DRAIN_MAX;
        let mut buf = vec![0u8; CHUNK];
        while body.remaining > 0 && budget > 0 && !self.shared.stopping() {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    let n = n as u64;
                    body.remaining = body.remaining.saturating_sub(n);
                    budget = budget.saturating_sub(n);
                }
            }
        }
    }

    /// `Ok(None)`: the peer went away or stopped talking; nothing to answer.
    fn read_head(&self, stream: &mut TcpStream) -> Result<Option<(Head, Vec<u8>)>, Fail> {
        let started = Instant::now();
        let mut buf: Vec<u8> = Vec::new();
        let mut tmp = [0u8; 4096];
        let end = loop {
            if let Some(p) = find_head_end(&buf) {
                break p;
            }
            if buf.len() >= MAX_HEAD || self.shared.stopping() || started.elapsed() > IO_TIMEOUT {
                if buf.len() >= MAX_HEAD {
                    return fail(431, "Request headers too large");
                }
                return Ok(None);
            }
            match stream.read(&mut tmp) {
                Ok(0) | Err(_) => return Ok(None),
                Ok(n) => buf.extend_from_slice(tmp.get(..n).unwrap_or(&[])),
            }
        };
        if end > MAX_HEAD {
            return fail(431, "Request headers too large");
        }
        let head_bytes = buf.get(..end).unwrap_or(&[]);
        let leftover = buf.get(end.saturating_add(4)..).unwrap_or(&[]).to_vec();
        let head = parse_head(head_bytes)?;
        Ok(Some((head, leftover)))
    }

    fn route(&self, stream: &mut TcpStream, head: &Head, body: &mut Body) -> Result<(), Fail> {
        if !head.host.as_deref().is_some_and(host_ok) {
            return fail(403, "Unexpected Host header");
        }
        if head.method == "OPTIONS" {
            return fail(405, "Method not allowed");
        }
        let (path, query) = head.target.split_once('?').unwrap_or((head.target.as_str(), ""));
        let method = head.method.as_str();
        match path {
            "/" => match method {
                "GET" => {
                    respond(stream, 200, "text/html; charset=utf-8", &[("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'")], PAGE.as_bytes());
                    Ok(())
                }
                _ => fail(405, "Method not allowed"),
            },
            "/api/books" => match method {
                "GET" => {
                    let json = list_json(&self.root, &self.state_dir);
                    respond(stream, 200, "application/json", &[], json.as_bytes());
                    Ok(())
                }
                _ => fail(405, "Method not allowed"),
            },
            _ => match path.strip_prefix("/api/books/") {
                Some(rest) => match method {
                    "GET" => self.download(stream, rest),
                    "PUT" => self.upload(stream, head, body, rest, query.split('&').any(|q| q == "replace=1")),
                    "DELETE" => self.delete(stream, rest),
                    _ => fail(405, "Method not allowed"),
                },
                None => fail(404, "Not found"),
            },
        }
    }

    fn download(&self, stream: &mut TcpStream, rest: &str) -> Result<(), Fail> {
        let comps = book_components(rest, false).or_else(|m| fail(400, m))?;
        let file = resolve_existing(&self.root, &comps)?;
        let mut f = std::fs::File::open(&file).or_else(|_| fail(404, "No such book"))?;
        let len = f.metadata().map(|m| m.len()).or_else(|_| fail(404, "No such book"))?;
        let name = comps.last().map(String::as_str).unwrap_or("book.epub");
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/epub+zip\r\nContent-Length: {len}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
            percent_encode(name)
        );
        if stream.write_all(head.as_bytes()).is_err() {
            return Ok(());
        }
        let mut buf = vec![0u8; CHUNK];
        let mut left = len;
        while left > 0 && !self.shared.stopping() {
            let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let n = match f.read(buf.get_mut(..want).unwrap_or(&mut [])) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            if stream.write_all(buf.get(..n).unwrap_or(&[])).is_err() {
                break;
            }
            left = left.saturating_sub(n as u64);
            self.shared.touch();
        }
        Ok(())
    }

    fn delete(&self, stream: &mut TcpStream, rest: &str) -> Result<(), Fail> {
        let comps = book_components(rest, false).or_else(|m| fail(400, m))?;
        let file = resolve_existing(&self.root, &comps)?;
        std::fs::remove_file(&file).or_else(|e| fail(500, &format!("Could not remove the book: {e}")))?;
        self.shared.removed.fetch_add(1, Ordering::Relaxed);
        respond(stream, 204, "text/plain", &[], b"");
        Ok(())
    }

    fn upload(&self, stream: &mut TcpStream, head: &Head, body: &mut Body, rest: &str, replace: bool) -> Result<(), Fail> {
        let comps = book_components(rest, true).or_else(|m| fail(400, m))?;
        let name = comps.first().cloned().unwrap_or_default();
        if head.chunked {
            return fail(411, "Content-Length is required");
        }
        let Some(total) = head.content_length else { return fail(411, "Content-Length is required") };
        if total > MAX_UPLOAD {
            return fail(413, "File is larger than 2 GB");
        }
        let target = self.root.join(&name);
        match std::fs::symlink_metadata(&target) {
            Ok(_) if !replace => return fail(409, "Already on the device"),
            Ok(m) if !m.is_file() => return fail(409, "That name is taken"),
            _ => {}
        }
        let part = self.root.join(format!(".{name}.part"));
        let mut file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&part) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return fail(409, "That book is already being uploaded"),
            Err(e) => return fail(500, &format!("Could not write to the device: {e}")),
        };
        let result = self.receive(stream, head, body, &mut file, total);
        drop(file);
        let result = result.and_then(|()| std::fs::rename(&part, &target).or_else(|e| fail(500, &format!("Could not save the book: {e}"))));
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
            return result;
        }
        self.shared.received.fetch_add(1, Ordering::Relaxed);
        respond(stream, 201, "text/plain", &[], b"Added\n");
        Ok(())
    }

    /// Copy exactly `total` body bytes into `file`, then check it looks like an EPUB.
    fn receive(&self, stream: &mut TcpStream, head: &Head, body: &mut Body, file: &mut std::fs::File, total: u64) -> Result<(), Fail> {
        if head.expect_continue && stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").is_err() {
            return fail(500, "Connection lost");
        }
        let mut magic: Vec<u8> = Vec::with_capacity(2);
        let mut buf = vec![0u8; CHUNK];
        // Bytes that arrived together with the headers come first.
        let first = std::mem::take(&mut body.leftover);
        let first_len = (first.len() as u64).min(total);
        let first = first.get(..usize::try_from(first_len).unwrap_or(0)).unwrap_or(&[]);
        let mut write = |data: &[u8], file: &mut std::fs::File| -> Result<(), Fail> {
            if magic.len() < 2 {
                let need = 2usize.saturating_sub(magic.len());
                magic.extend_from_slice(data.get(..need.min(data.len())).unwrap_or(&[]));
            }
            file.write_all(data).or_else(|e| fail(500, &format!("Could not write to the device: {e}")))
        };
        write(first, file)?;
        body.remaining = total.saturating_sub(first_len);
        while body.remaining > 0 {
            if self.shared.stopping() {
                return fail(503, "Wi-Fi transfer is stopping");
            }
            let want = buf.len().min(usize::try_from(body.remaining).unwrap_or(usize::MAX));
            let n = match stream.read(buf.get_mut(..want).unwrap_or(&mut [])) {
                Ok(0) | Err(_) => return fail(400, "Upload was interrupted"),
                Ok(n) => n,
            };
            write(buf.get(..n).unwrap_or(&[]), file)?;
            body.remaining = body.remaining.saturating_sub(n as u64);
            self.shared.touch();
        }
        let _ = file.flush();
        let _ = file.sync_all();
        if magic.as_slice() != b"PK" {
            return fail(400, "Not an EPUB file");
        }
        Ok(())
    }
}

/// Remove `.*.epub.part` regular files directly in `root` (left by a session that died
/// mid-upload). Symlinks are not followed.
fn clean_stale_parts(root: &Path) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && name.ends_with(".epub.part") && e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

struct Body {
    leftover: Vec<u8>,
    /// Declared body bytes not yet read.
    remaining: u64,
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_head(bytes: &[u8]) -> Result<Head, Fail> {
    let text = std::str::from_utf8(bytes).or_else(|_| fail(400, "Bad request"))?;
    let mut lines = text.split("\r\n");
    let line = lines.next().unwrap_or("");
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return fail(400, "Bad request");
    };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') || method.is_empty() {
        return fail(400, "Bad request");
    }
    let mut head = Head { method: method.to_string(), target: target.to_string(), host: None, content_length: None, expect_continue: false, chunked: false };
    for l in lines {
        let Some((name, value)) = l.split_once(':') else { return fail(400, "Bad request") };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "host" => head.host = Some(value.to_string()),
            "content-length" => {
                let n: u64 = value.parse().or_else(|_| fail(400, "Bad Content-Length"))?;
                if head.content_length.is_some_and(|old| old != n) {
                    return fail(400, "Bad Content-Length");
                }
                head.content_length = Some(n);
            }
            "expect" => head.expect_continue = value.eq_ignore_ascii_case("100-continue"),
            "transfer-encoding" => head.chunked = true,
            _ => {}
        }
    }
    Ok(head)
}

/// The Host header, minus any port, must be an IP address or `localhost`: a page on
/// another name (DNS rebinding) is refused.
fn host_ok(host: &str) -> bool {
    let h = host.trim();
    let name = if let Some(rest) = h.strip_prefix('[') {
        match rest.split_once(']') {
            Some((a, tail)) if tail.is_empty() || tail.starts_with(':') => a,
            _ => return false,
        }
    } else if h.matches(':').count() == 1 {
        h.split_once(':').map_or(h, |(a, _)| a)
    } else {
        h
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok()
}

fn reason(code: u16) -> &'static str {
    match code {
        100 => "Continue",
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

fn respond(stream: &mut TcpStream, code: u16, ctype: &str, extra: &[(&str, &str)], body: &[u8]) {
    let mut head = format!("HTTP/1.1 {code} {}\r\n", reason(code));
    if code != 204 {
        head.push_str(&format!("Content-Type: {ctype}\r\nContent-Length: {}\r\n", body.len()));
    }
    head.push_str("Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n");
    for (k, v) in extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    if stream.write_all(head.as_bytes()).is_ok() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn respond_text(stream: &mut TcpStream, code: u16, msg: &str) {
    let allow: &[(&str, &str)] = if code == 405 { &[("Allow", "GET, PUT, DELETE")] } else { &[] };
    respond(stream, code, "text/plain; charset=utf-8", allow, format!("{msg}\n").as_bytes());
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// `%XX` decoding; invalid escapes or a non-UTF-8 result give `None`. `+` stays `+`.
fn percent_decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut it = s.bytes();
    while let Some(c) = it.next() {
        if c == b'%' {
            let hi = hex_val(it.next()?)?;
            let lo = hex_val(it.next()?)?;
            out.push(hi << 4 | lo);
        } else {
            out.push(c);
        }
    }
    String::from_utf8(out).ok()
}

/// Encode everything but unreserved characters (for `filename*=UTF-8''...`).
fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The path components of a book URL (the part after `/api/books/`, still percent-encoded).
/// `single`: an upload, exactly one component. Errors are messages for the user (400).
pub fn book_components(raw: &str, single: bool) -> Result<Vec<String>, &'static str> {
    const BAD: &str = "Bad file name";
    let decoded = percent_decode(raw).ok_or(BAD)?;
    if decoded.is_empty() || decoded.chars().any(|c| c == '\\' || c == '\0' || c.is_control()) {
        return Err(BAD);
    }
    let comps: Vec<&str> = decoded.split('/').collect();
    if comps.iter().any(|c| c.is_empty() || *c == "." || *c == ".." || c.starts_with('.')) {
        return Err(BAD);
    }
    if single && comps.len() != 1 {
        return Err("Upload a file name, not a path");
    }
    let last = comps.last().copied().unwrap_or("").to_ascii_lowercase();
    if !last.ends_with(".epub") || last.ends_with(".kepub.epub") {
        return Err("Only .epub files are supported");
    }
    if single && comps.iter().any(|c| c.len() > MAX_NAME) {
        return Err("File name is too long");
    }
    Ok(comps.into_iter().map(str::to_string).collect())
}

/// The path of an existing regular file under `root`; every directory on the way must be a
/// real directory and the file itself must not be a symlink.
fn resolve_existing(root: &Path, comps: &[String]) -> Result<PathBuf, Fail> {
    let mut p = root.to_path_buf();
    for (i, c) in comps.iter().enumerate() {
        p.push(c);
        let Ok(md) = std::fs::symlink_metadata(&p) else { return fail(404, "No such book") };
        let ok = if i + 1 == comps.len() { md.is_file() } else { md.is_dir() };
        if !ok {
            return fail(404, "No such book");
        }
    }
    Ok(p)
}

/// JSON string literal for `s` appended to `out`.
fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `[{"path","title","author","size"}]` sorted by path. Metadata comes from the library
/// cache only; EPUBs are not opened here.
fn list_json(root: &Path, state_dir: &Path) -> String {
    let cache = library::load_cache(state_dir);
    let mut items: Vec<(String, String, String, u64)> = Vec::new();
    for f in library::walk(root) {
        let Ok(rel) = f.path.strip_prefix(root) else { continue };
        // The transfer page only handles plain EPUBs (see `book_path`).
        if rel.to_string_lossy().to_ascii_lowercase().ends_with(".kepub.epub") {
            continue;
        }
        let rel_s = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        let (title, author) = library::cached(&cache, &f).map(|e| (e.title.clone(), e.author.clone())).unwrap_or_default();
        items.push((rel_s, title, author, f.size));
    }
    items.sort();
    let mut out = String::from("[");
    for (i, (path, title, author, size)) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"path\":");
        json_str(path, &mut out);
        out.push_str(",\"title\":");
        json_str(title, &mut out);
        out.push_str(",\"author\":");
        json_str(author, &mut out);
        out.push_str(&format!(",\"size\":{size}}}"));
    }
    out.push(']');
    out
}

const PAGE: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Folio library</title>
<style>
:root { color-scheme: light dark; --bg: #fff; --fg: #111; --muted: #666; --line: #d6d6d6; --bad: #b00020; --soft: #f1f1f1; }
@media (prefers-color-scheme: dark) { :root { --bg: #151515; --fg: #eee; --muted: #9a9a9a; --line: #333; --bad: #ff7b7b; --soft: #232323; } }
* { box-sizing: border-box; }
body { margin: 0; background: var(--bg); color: var(--fg); font: 16px/1.45 system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; }
main { max-width: 40rem; margin: 0 auto; padding: 1.5rem 1rem 3rem; }
h1 { font-size: 1.6rem; margin: 0 0 1.25rem; }
h2 { font-size: 1.1rem; margin: 2rem 0 .5rem; }
.drop { border: 2px dashed var(--line); border-radius: 10px; padding: 1.25rem 1rem; text-align: center; }
body.over .drop { border-color: var(--fg); background: var(--soft); }
.drop p { margin: .5rem 0 0; color: var(--muted); font-size: .9rem; }
button, .file { font: inherit; color: var(--fg); background: var(--bg); border: 1px solid var(--fg); border-radius: 8px; padding: .5rem .9rem; cursor: pointer; }
#pick { display: none; }
ul { list-style: none; margin: 0; padding: 0; }
.books li { display: flex; gap: .75rem; align-items: center; justify-content: space-between; padding: .8rem 0; border-top: 1px solid var(--line); }
.books li:last-child { border-bottom: 1px solid var(--line); }
.info { min-width: 0; }
.title { font-weight: 700; overflow-wrap: anywhere; }
.meta { color: var(--muted); font-size: .9rem; overflow-wrap: anywhere; }
.acts { display: flex; gap: .5rem; align-items: center; flex-shrink: 0; }
.acts a { color: var(--fg); }
.log li { padding: .15rem 0; font-size: .9rem; overflow-wrap: anywhere; }
.log .bad { color: var(--bad); }
.note, #empty { color: var(--muted); font-size: .9rem; }
#msg.bad { color: var(--bad); }
</style>
</head>
<body>
<main>
<h1>Folio library</h1>
<div class="drop">
<label class="file" for="pick">Add books</label>
<input id="pick" type="file" multiple accept=".epub,application/epub+zip">
<p>Choose files, or drop them anywhere on this page.</p>
</div>
<ul class="log" id="log"></ul>
<h2>Books</h2>
<p id="msg"></p>
<ul class="books" id="books"></ul>
<p id="empty" hidden>No books yet.</p>
<p class="note">New books get their title and author after you tap Done on the device.</p>
</main>
<script>
"use strict";
const $ = (id) => document.getElementById(id);
const enc = (p) => p.split("/").map(encodeURIComponent).join("/");
const mb = (n) => Math.max(0.1, n / 1048576).toFixed(1) + " MB";

function say(text, bad) {
  $("msg").textContent = text;
  $("msg").className = bad ? "bad" : "";
}

function row(book) {
  const li = document.createElement("li");
  const info = document.createElement("div");
  info.className = "info";
  const title = document.createElement("div");
  title.className = "title";
  title.textContent = book.title || book.path;
  const meta = document.createElement("div");
  meta.className = "meta";
  meta.textContent = (book.author ? book.author + " · " : "") + mb(book.size);
  info.append(title, meta);
  const acts = document.createElement("div");
  acts.className = "acts";
  const dl = document.createElement("a");
  dl.href = "/api/books/" + enc(book.path);
  dl.setAttribute("download", "");
  dl.textContent = "Download";
  const rm = document.createElement("button");
  rm.type = "button";
  rm.textContent = "Remove";
  rm.onclick = () => remove(book);
  acts.append(dl, rm);
  li.append(info, acts);
  return li;
}

async function load() {
  try {
    const r = await fetch("/api/books", { cache: "no-store" });
    if (!r.ok) throw new Error((await r.text()).trim());
    const books = await r.json();
    const ul = $("books");
    ul.textContent = "";
    for (const b of books) ul.append(row(b));
    $("empty").hidden = books.length > 0;
    say("", false);
  } catch (e) {
    say("Could not load the list. " + e.message, true);
  }
}

async function remove(book) {
  if (!confirm("Remove " + (book.title || book.path) + " from the device?")) return;
  try {
    const r = await fetch("/api/books/" + enc(book.path), { method: "DELETE" });
    if (!r.ok) throw new Error((await r.text()).trim());
  } catch (e) {
    say("Could not remove the book. " + e.message, true);
    return;
  }
  load();
}

function put(file, replace, show) {
  return new Promise((resolve) => {
    const x = new XMLHttpRequest();
    x.open("PUT", "/api/books/" + encodeURIComponent(file.name) + (replace ? "?replace=1" : ""));
    x.upload.onprogress = (e) => {
      if (e.lengthComputable) show(file.name + ": " + Math.floor((100 * e.loaded) / e.total) + "%", false);
    };
    x.onload = () => resolve({ status: x.status, text: x.responseText.trim() });
    x.onerror = () => resolve({ status: 0, text: "Connection lost." });
    x.send(file);
  });
}

let busy = false;
async function uploadAll(files) {
  if (busy) return;
  busy = true;
  const log = $("log");
  log.textContent = "";
  for (const file of Array.from(files)) {
    const li = document.createElement("li");
    log.append(li);
    const show = (t, bad) => {
      li.textContent = t;
      li.className = bad ? "bad" : "";
    };
    show(file.name + ": waiting", false);
    let r = await put(file, false, show);
    if (r.status === 409 && r.text.startsWith("Already")) {
      if (confirm(file.name + " is already on the device. Replace it?")) {
        r = await put(file, true, show);
      } else {
        show(file.name + ": skipped", false);
        continue;
      }
    }
    if (r.status === 201) show(file.name + ": added", false);
    else show(file.name + ": " + (r.text || "failed"), true);
    await load();
  }
  busy = false;
}

$("pick").onchange = (e) => {
  uploadAll(e.target.files).then(() => { e.target.value = ""; });
};
window.addEventListener("dragover", (e) => { e.preventDefault(); document.body.classList.add("over"); });
window.addEventListener("dragleave", (e) => { if (!e.relatedTarget) document.body.classList.remove("over"); });
window.addEventListener("drop", (e) => {
  e.preventDefault();
  document.body.classList.remove("over");
  if (e.dataTransfer && e.dataTransfer.files.length) uploadAll(e.dataTransfer.files);
});
load();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("folio-wifi-server-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("root")).unwrap();
        std::fs::create_dir_all(d.join("state")).unwrap();
        d
    }

    fn start(d: &Path) -> Server {
        Server::start(d.join("root"), d.join("state"), &[SocketAddr::from(([127, 0, 0, 1], 0))]).unwrap()
    }

    struct Reply {
        code: u16,
        head: String,
        body: Vec<u8>,
    }

    impl Reply {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.body).into_owned()
        }
    }

    /// Send raw bytes, read the reply to the end of the connection.
    fn raw(addr: SocketAddr, data: &[u8]) -> Reply {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let _ = s.write_all(data);
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let end = find_head_end(&out).unwrap_or(out.len());
        let head = String::from_utf8_lossy(&out[..end]).into_owned();
        let code = head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let body = out.get(end + 4..).unwrap_or(&[]).to_vec();
        Reply { code, head, body }
    }

    fn call(addr: SocketAddr, method: &str, target: &str, body: Option<&[u8]>) -> Reply {
        let mut req = format!("{method} {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n").into_bytes();
        if let Some(b) = body {
            req.extend_from_slice(format!("Content-Length: {}\r\n", b.len()).as_bytes());
        }
        req.extend_from_slice(b"\r\n");
        if let Some(b) = body {
            req.extend_from_slice(b);
        }
        raw(addr, &req)
    }

    fn epub_bytes(n: usize) -> Vec<u8> {
        let mut v = b"PK\x03\x04".to_vec();
        v.extend((0..n).map(|i| (i % 251) as u8));
        v
    }

    fn tree(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        fn go(d: &Path, base: &Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                out.push(p.strip_prefix(base).unwrap().to_string_lossy().into_owned());
                if p.is_dir() {
                    go(&p, base, out);
                }
            }
        }
        go(dir, dir, &mut out);
        out.sort();
        out
    }

    #[test]
    fn components_accept_plain_epub_paths() {
        assert_eq!(book_components("a.epub", true).unwrap(), ["a.epub"]);
        assert_eq!(book_components("My%20Book.EPUB", true).unwrap(), ["My Book.EPUB"]);
        assert_eq!(book_components("caf%C3%A9.epub", true).unwrap(), ["caf\u{e9}.epub"]);
        assert_eq!(book_components("Author/Title.epub", false).unwrap(), ["Author", "Title.epub"]);
        assert_eq!(book_components("a+b.epub", true).unwrap(), ["a+b.epub"]);
    }

    #[test]
    fn components_reject_bad_paths() {
        for bad in [
            "", "/", "//a.epub", "/a.epub", "a.epub/", "a//b.epub", "..", "../a.epub", "..%2fa.epub", "%2e%2e/a.epub", "%2e%2e%2fa.epub",
            "a/../b.epub", "a/./b.epub", "./a.epub", ".a.epub", "a/.hidden.epub", ".hidden/a.epub", "%2fetc%2fpasswd.epub", "a%5cb.epub",
            "a\\b.epub", "a%00.epub", "a%0a.epub", "a%7f.epub", "%zz.epub", "%e9.epub", "%c3.epub", "a%2", "a%", ".epub",
        ] {
            assert!(book_components(bad, false).is_err(), "{bad:?} should be rejected");
        }
        for bad in ["a.txt", "a", "a.epub.txt", "a.kepub.epub", "A.KEPUB.EPUB", "dir/a.pdf"] {
            assert!(book_components(bad, false).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn upload_takes_exactly_one_component() {
        assert!(book_components("a/b.epub", true).is_err());
        assert!(book_components("a%2fb.epub", true).is_err());
        assert!(book_components(&format!("{}.epub", "x".repeat(300)), true).is_err());
        assert!(book_components(&format!("{}.epub", "x".repeat(300)), false).is_ok());
    }

    #[test]
    fn host_rules() {
        for ok in ["192.168.1.23", "192.168.1.23:8080", "localhost", "LOCALHOST:80", "127.0.0.1:0", "[::1]:8080", "[::1]", "::1"] {
            assert!(host_ok(ok), "{ok}");
        }
        for bad in ["", "evil.example", "evil.example:80", "192.168.1.23.evil.example", "[::1", "[::1]x", "localhost.evil.example", "a:b:c"] {
            assert!(!host_ok(bad), "{bad}");
        }
    }

    #[test]
    fn json_escaping() {
        let mut s = String::new();
        json_str("a\"b\\c\nd\te\u{1}f\u{7f}g \u{e9}\u{1f600}", &mut s);
        assert_eq!(s, "\"a\\\"b\\\\c\\nd\\te\\u0001f\\u007fg \u{e9}\u{1f600}\"");
        let mut s = String::new();
        json_str("", &mut s);
        assert_eq!(s, "\"\"");
    }

    #[test]
    fn percent_round_trip() {
        assert_eq!(percent_decode("a%20b%2Fc").as_deref(), Some("a b/c"));
        assert_eq!(percent_decode("%"), None);
        assert_eq!(percent_decode("%4"), None);
        assert_eq!(percent_decode("%ff"), None);
        assert_eq!(percent_encode("a b\u{e9}.epub"), "a%20b%C3%A9.epub");
    }

    #[test]
    fn page_and_list() {
        let d = scratch("list");
        let mut srv = start(&d);
        let r = call(srv.addr, "GET", "/", None);
        assert_eq!(r.code, 200);
        assert!(r.head.contains("text/html"));
        assert!(r.head.contains("Cache-Control: no-store"));
        assert!(r.text().contains("Folio library"));
        assert!(!r.head.to_ascii_lowercase().contains("access-control"));
        assert_eq!(call(srv.addr, "GET", "/api/books", None).text(), "[]");
        std::fs::create_dir_all(d.join("root/Sub")).unwrap();
        std::fs::write(d.join("root/b.epub"), epub_bytes(10)).unwrap();
        std::fs::write(d.join("root/Sub/a \"q\".epub"), epub_bytes(5)).unwrap();
        std::fs::write(d.join("root/.hidden.epub"), b"x").unwrap();
        std::fs::write(d.join("root/x.kepub.epub"), b"x").unwrap();
        std::fs::write(d.join("root/notes.txt"), b"x").unwrap();
        let r = call(srv.addr, "GET", "/api/books", None);
        assert_eq!(r.code, 200);
        assert!(r.head.contains("application/json"));
        assert_eq!(r.text(), "[{\"path\":\"Sub/a \\\"q\\\".epub\",\"title\":\"\",\"author\":\"\",\"size\":9},{\"path\":\"b.epub\",\"title\":\"\",\"author\":\"\",\"size\":14}]");
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn list_uses_cached_metadata() {
        let d = scratch("cache");
        let book = d.join("root/b.epub");
        std::fs::write(&book, epub_bytes(10)).unwrap();
        let f = library::walk(&d.join("root")).pop().unwrap();
        let e = library::Entry { path: f.path.to_string_lossy().into_owned(), size: f.size, mtime: f.mtime, title: "T\u{e9}".into(), author: "A".into() };
        library::save_cache(&d.join("state"), &[e]);
        let mut srv = start(&d);
        assert_eq!(call(srv.addr, "GET", "/api/books", None).text(), "[{\"path\":\"b.epub\",\"title\":\"T\u{e9}\",\"author\":\"A\",\"size\":14}]");
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn upload_then_list_then_conflict_then_replace() {
        let d = scratch("upload");
        let mut srv = start(&d);
        let a = srv.addr;
        let data = epub_bytes(200_000);
        let r = call(a, "PUT", "/api/books/My%20Book.epub", Some(&data));
        assert_eq!(r.code, 201, "{}", r.text());
        assert_eq!(std::fs::read(d.join("root/My Book.epub")).unwrap(), data);
        assert_eq!(srv.shared.received.load(Ordering::Relaxed), 1);
        assert!(call(a, "GET", "/api/books", None).text().contains("\"path\":\"My Book.epub\""));
        let again = epub_bytes(50);
        let r = call(a, "PUT", "/api/books/My%20Book.epub", Some(&again));
        assert_eq!(r.code, 409);
        assert_eq!(std::fs::read(d.join("root/My Book.epub")).unwrap(), data);
        assert_eq!(srv.shared.received.load(Ordering::Relaxed), 1);
        let r = call(a, "PUT", "/api/books/My%20Book.epub?replace=1", Some(&again));
        assert_eq!(r.code, 201);
        assert_eq!(std::fs::read(d.join("root/My Book.epub")).unwrap(), again);
        assert_eq!(srv.shared.received.load(Ordering::Relaxed), 2);
        assert_eq!(tree(&d.join("root")), ["My Book.epub"]);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn large_conflict_reply_is_readable() {
        let d = scratch("conflict");
        let mut srv = start(&d);
        std::fs::write(d.join("root/a.epub"), epub_bytes(3)).unwrap();
        let r = call(srv.addr, "PUT", "/api/books/a.epub", Some(&epub_bytes(3_000_000)));
        assert_eq!(r.code, 409);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn upload_not_zip_leaves_nothing() {
        let d = scratch("notzip");
        let mut srv = start(&d);
        for body in [&b"hello world"[..], b"", b"P"] {
            let r = call(srv.addr, "PUT", "/api/books/x.epub", Some(body));
            assert_eq!(r.code, 400);
            assert_eq!(r.text().trim(), "Not an EPUB file");
        }
        assert!(tree(&d.join("root")).is_empty());
        assert_eq!(srv.shared.received.load(Ordering::Relaxed), 0);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn interrupted_upload_leaves_nothing() {
        let d = scratch("cut");
        let mut srv = start(&d);
        let mut s = TcpStream::connect(srv.addr).unwrap();
        let _ = s.write_all(format!("PUT /api/books/x.epub HTTP/1.1\r\nHost: {}\r\nContent-Length: 1000\r\n\r\nPK123", srv.addr).as_bytes());
        drop(s);
        srv.stop();
        assert!(tree(&d.join("root")).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn traversal_is_rejected_and_nothing_is_written_outside_root() {
        let d = scratch("trav");
        std::fs::write(d.join("outside.epub"), epub_bytes(4)).unwrap();
        let mut srv = start(&d);
        let a = srv.addr;
        let data = epub_bytes(10);
        for target in [
            "/api/books/..%2foutside.epub",
            "/api/books/%2e%2e%2foutside.epub",
            "/api/books/%2e%2e/outside.epub",
            "/api/books/../outside.epub",
            "/api/books/%2fetc%2fevil.epub",
            "/api/books//etc/evil.epub",
            "/api/books/.hidden.epub",
            "/api/books/evil.txt",
            "/api/books/x.kepub.epub",
            "/api/books/sub%2fx.epub",
            "/api/books/sub/x.epub",
            "/api/books/a%5c..%5cb.epub",
            "/api/books/",
        ] {
            let r = call(a, "PUT", target, Some(&data));
            assert_eq!(r.code, 400, "PUT {target}: {} {}", r.code, r.text());
            let r = call(a, "DELETE", target, None);
            assert!(matches!(r.code, 400 | 404), "DELETE {target}: {}", r.code);
            let r = call(a, "GET", target, None);
            assert!(matches!(r.code, 400 | 404), "GET {target}: {}", r.code);
        }
        assert!(d.join("outside.epub").exists());
        assert!(tree(&d.join("root")).is_empty());
        assert_eq!(tree(&d), ["outside.epub", "root", "state"]);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let d = scratch("symlink");
        std::fs::create_dir_all(d.join("elsewhere")).unwrap();
        std::fs::write(d.join("elsewhere/secret.epub"), epub_bytes(4)).unwrap();
        std::os::unix::fs::symlink(d.join("elsewhere"), d.join("root/link")).unwrap();
        std::os::unix::fs::symlink(d.join("elsewhere/secret.epub"), d.join("root/s.epub")).unwrap();
        let mut srv = start(&d);
        for t in ["/api/books/link/secret.epub", "/api/books/s.epub"] {
            assert_eq!(call(srv.addr, "GET", t, None).code, 404);
            assert_eq!(call(srv.addr, "DELETE", t, None).code, 404);
        }
        assert!(d.join("elsewhere/secret.epub").exists());
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn download_round_trip_and_delete() {
        let d = scratch("dl");
        let mut srv = start(&d);
        let a = srv.addr;
        std::fs::create_dir_all(d.join("root/Auth")).unwrap();
        let data = epub_bytes(300_000);
        std::fs::write(d.join("root/Auth/T t.epub"), &data).unwrap();
        let r = call(a, "GET", "/api/books/Auth/T%20t.epub", None);
        assert_eq!(r.code, 200);
        assert!(r.head.contains("application/epub+zip"));
        assert!(r.head.contains("attachment"));
        assert_eq!(r.body, data);
        assert_eq!(call(a, "GET", "/api/books/nope.epub", None).code, 404);
        assert_eq!(call(a, "DELETE", "/api/books/nope.epub", None).code, 404);
        assert_eq!(call(a, "DELETE", "/api/books/Auth", None).code, 400);
        let r = call(a, "DELETE", "/api/books/Auth/T%20t.epub", None);
        assert_eq!(r.code, 204);
        assert!(!d.join("root/Auth/T t.epub").exists());
        assert_eq!(srv.shared.removed.load(Ordering::Relaxed), 1);
        assert_eq!(call(a, "GET", "/api/books/Auth/T%20t.epub", None).code, 404);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn method_and_route_errors() {
        let d = scratch("routes");
        let mut srv = start(&d);
        let a = srv.addr;
        assert_eq!(call(a, "OPTIONS", "/api/books/a.epub", None).code, 405);
        assert_eq!(call(a, "OPTIONS", "/", None).code, 405);
        assert_eq!(call(a, "POST", "/", None).code, 405);
        assert_eq!(call(a, "PUT", "/api/books", Some(b"PK")).code, 405);
        assert_eq!(call(a, "POST", "/api/books/a.epub", None).code, 405);
        assert_eq!(call(a, "GET", "/nope", None).code, 404);
        assert_eq!(call(a, "GET", "/api", None).code, 404);
        assert_eq!(raw(a, b"garbage\r\n\r\n").code, 400);
        assert_eq!(raw(a, format!("GET http://{a}/ HTTP/1.1\r\nHost: {a}\r\n\r\n").as_bytes()).code, 400);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bad_host_is_refused() {
        let d = scratch("host");
        let mut srv = start(&d);
        for host in ["evil.example", "evil.example:8080", "192.168.1.1.evil.example"] {
            let r = raw(srv.addr, format!("GET /api/books HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes());
            assert_eq!(r.code, 403, "{host}");
        }
        assert_eq!(raw(srv.addr, b"GET / HTTP/1.1\r\n\r\n").code, 403);
        let r = raw(srv.addr, format!("PUT /api/books/a.epub HTTP/1.1\r\nHost: evil.example\r\nContent-Length: 2\r\n\r\nPK").as_bytes());
        assert_eq!(r.code, 403);
        assert!(tree(&d.join("root")).is_empty());
        assert_eq!(raw(srv.addr, b"GET / HTTP/1.1\r\nHost: localhost:8080\r\n\r\n").code, 200);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn oversized_headers_are_refused() {
        let d = scratch("hdr");
        let mut srv = start(&d);
        let mut req = format!("GET / HTTP/1.1\r\nHost: {}\r\nX-Pad: ", srv.addr).into_bytes();
        req.extend(std::iter::repeat(b'a').take(20_000));
        req.extend_from_slice(b"\r\n\r\n");
        assert_eq!(raw(srv.addr, &req).code, 431);
        // Still serving afterwards.
        assert_eq!(call(srv.addr, "GET", "/", None).code, 200);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn upload_needs_content_length() {
        let d = scratch("len");
        let mut srv = start(&d);
        let a = srv.addr;
        let r = raw(a, format!("PUT /api/books/a.epub HTTP/1.1\r\nHost: {a}\r\n\r\n").as_bytes());
        assert_eq!(r.code, 411);
        let r = raw(a, format!("PUT /api/books/a.epub HTTP/1.1\r\nHost: {a}\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nPK\r\n0\r\n\r\n").as_bytes());
        assert_eq!(r.code, 411);
        let r = raw(a, format!("PUT /api/books/a.epub HTTP/1.1\r\nHost: {a}\r\nContent-Length: 3000000000\r\n\r\n").as_bytes());
        assert_eq!(r.code, 413);
        let r = raw(a, format!("PUT /api/books/a.epub HTTP/1.1\r\nHost: {a}\r\nContent-Length: abc\r\n\r\n").as_bytes());
        assert_eq!(r.code, 400);
        assert!(tree(&d.join("root")).is_empty());
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn expect_continue_gets_100() {
        let d = scratch("expect");
        let mut srv = start(&d);
        let a = srv.addr;
        let r = raw(a, format!("PUT /api/books/a.epub HTTP/1.1\r\nHost: {a}\r\nExpect: 100-continue\r\nContent-Length: 4\r\n\r\nPK\x03\x04").as_bytes());
        assert!(r.head.starts_with("HTTP/1.1 100 Continue"), "{}", r.head);
        assert!(std::fs::read(d.join("root/a.epub")).is_ok());
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stop_is_prompt_and_closes_the_port() {
        let d = scratch("stop");
        let mut srv = start(&d);
        let addr = srv.addr;
        assert_eq!(call(addr, "GET", "/", None).code, 200);
        let t = Instant::now();
        srv.stop();
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err());
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn drop_stops_the_server() {
        let d = scratch("drop");
        let srv = start(&d);
        let addr = srv.addr;
        drop(srv);
        assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn start_falls_back_to_the_next_address() {
        let d = scratch("fallback");
        let first = start(&d);
        let busy = first.addr;
        let mut second = Server::start(d.join("root"), d.join("state"), &[busy, SocketAddr::from(([127, 0, 0, 1], 0))]).unwrap();
        assert_ne!(second.addr, busy);
        assert!(Server::start(d.join("root"), d.join("state"), &[busy]).is_err());
        assert!(Server::start(d.join("root"), d.join("state"), &[]).is_err());
        second.stop();
        drop(first);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn silent_connection_does_not_block_others() {
        let d = scratch("silent");
        let mut srv = start(&d);
        let _idle = TcpStream::connect(srv.addr).unwrap();
        let t = Instant::now();
        assert_eq!(call(srv.addr, "GET", "/api/books", None).code, 200);
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stale_part_files_are_cleaned_at_start() {
        let d = scratch("stale");
        let root = d.join("root");
        std::fs::write(root.join(".x.epub.part"), b"PK").unwrap();
        std::fs::write(root.join(".other"), b"1").unwrap();
        std::fs::write(root.join("x.epub"), b"PK").unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/.y.epub.part"), b"PK").unwrap();
        let mut srv = start(&d);
        assert_eq!(tree(&root), [".other", "sub", "sub/.y.epub.part", "x.epub"]);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn concurrent_upload_of_the_same_name_is_refused() {
        let d = scratch("twice");
        let mut srv = start(&d);
        let a = srv.addr;
        let data = epub_bytes(1000);
        // First upload: headers and a few bytes, then pause.
        let mut s1 = TcpStream::connect(a).unwrap();
        s1.write_all(format!("PUT /api/books/z.epub HTTP/1.1\r\nHost: {a}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len()).as_bytes()).unwrap();
        s1.write_all(data.get(..100).unwrap()).unwrap();
        // Wait until the part file exists.
        let t = Instant::now();
        while !d.join("root/.z.epub.part").exists() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let r = call(a, "PUT", "/api/books/z.epub?replace=1", Some(&epub_bytes(10)));
        assert_eq!(r.code, 409);
        assert!(r.text().contains("already being uploaded"));
        s1.write_all(data.get(100..).unwrap()).unwrap();
        let mut reply = String::new();
        s1.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 201"), "{reply}");
        assert_eq!(std::fs::read(d.join("root/z.epub")).unwrap(), data);
        assert_eq!(tree(&d.join("root")), ["z.epub"]);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stop_with_a_silent_connection_open_returns() {
        let d = scratch("stopsilent");
        let mut srv = start(&d);
        let _idle = TcpStream::connect(srv.addr).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let t = Instant::now();
        srv.stop();
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn counters_and_idle() {
        let d = scratch("idle");
        let mut srv = start(&d);
        assert_eq!(srv.shared.idle_secs(), 0);
        assert_eq!(srv.shared.received.load(Ordering::Relaxed), 0);
        assert_eq!(srv.shared.removed.load(Ordering::Relaxed), 0);
        // Pretend the last request was long ago, then make one.
        srv.shared.last_ms.store(0, Ordering::Relaxed);
        let shared = Shared { stop: AtomicBool::new(false), received: AtomicU32::new(0), removed: AtomicU32::new(0), epoch: Instant::now() - Duration::from_secs(700), last_ms: AtomicU64::new(0), live: AtomicU32::new(0) };
        assert!(shared.idle_secs() >= 700);
        shared.touch();
        assert_eq!(shared.idle_secs(), 0);
        std::thread::sleep(Duration::from_millis(1100));
        assert!(srv.shared.idle_secs() >= 1);
        assert_eq!(call(srv.addr, "GET", "/api/books", None).code, 200);
        assert_eq!(srv.shared.idle_secs(), 0);
        srv.stop();
        let _ = std::fs::remove_dir_all(&d);
    }
}
