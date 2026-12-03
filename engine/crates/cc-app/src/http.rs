//! The small part of HTTP/1.1 the shell speaks, written from scratch.
//!
//! One page talks to this server, over the loopback interface, through a browser that sends
//! well-formed requests. So the reader is strict: whatever it does not understand it refuses
//! with a status, rather than guessing what a stranger meant. Bodies come with `Content-Length`
//! only; connections are kept alive.

use std::io::{self, Read, Write};

/// The request line and the headers together may take this much.
pub const MAX_HEAD: usize = 32 * 1024;
/// The largest request body (the contract's limit: a project with its images).
pub const MAX_BODY: u64 = 256 * 1024 * 1024;
/// More headers than any browser sends.
const MAX_HEADERS: usize = 100;

/// Why a request was refused before it reached a handler.
#[derive(Clone, Debug, PartialEq)]
pub struct HttpError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

fn refuse(status: u16, code: &'static str, message: impl Into<String>) -> HttpError {
    HttpError { status, code, message: message.into() }
}

fn bad(message: impl Into<String>) -> HttpError {
    refuse(400, "bad-request", message)
}

/// The request line and headers of one request.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub method: String,
    /// The path with its `%XX` escapes undone, always starting with `/`.
    pub path: String,
    /// What followed `?`, as sent.
    pub query: String,
    /// Header names in lower case, in the order they came.
    headers: Vec<(String, String)>,
    pub content_length: u64,
    /// Whether the connection serves another request after this one.
    pub keep_alive: bool,
    /// The client waits for `100 Continue` before it sends the body.
    pub expects_continue: bool,
}

impl Head {
    /// The value of a header (the first, if it came more than once).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// The value of `name` in the query string, escapes undone.
    pub fn query_value(&self, name: &str) -> Option<String> {
        self.query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (key == name).then(|| crate::encode::percent_decode(value)).flatten()
        })
    }
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// Reads the head of a request: `bytes` is everything before the empty line that ends it.
pub fn parse_head(bytes: &[u8]) -> Result<Head, HttpError> {
    let text = std::str::from_utf8(bytes).map_err(|_| bad("The request head is not UTF-8."))?;
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    // A line break that is not CR LF hides a second line from one reader and shows it to another.
    if text.bytes().any(|b| b == 0) || text.split("\r\n").any(|line| line.contains(['\r', '\n'])) {
        return Err(bad("The request head has a stray control character."));
    }

    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad("The request line is not 'METHOD target HTTP/1.1'."));
    };
    if method.is_empty() || method.len() > 16 || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(bad("The method is not a word in capitals."));
    }
    let http_1_1 = match version {
        "HTTP/1.1" => true,
        "HTTP/1.0" => false,
        v if v.starts_with("HTTP/") => {
            return Err(refuse(505, "version", "Only HTTP/1.1 is spoken here."));
        }
        _ => return Err(bad("The request line does not end with an HTTP version.")),
    };
    let (path, query) = parse_target(target)?;

    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if headers.len() == MAX_HEADERS {
            return Err(refuse(431, "head-too-large", "The request has too many headers."));
        }
        // No folded lines, and no space before the colon: both have been used to smuggle headers.
        let (name, value) = line.split_once(':').ok_or_else(|| bad("A header line has no colon."))?;
        if name.is_empty() || !name.bytes().all(is_token_char) {
            return Err(bad("A header name is not a plain word."));
        }
        let value = value.trim_matches([' ', '\t']);
        if value.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f) {
            return Err(bad("A header value has a control character."));
        }
        headers.push((name.to_ascii_lowercase(), value.to_string()));
    }

    let count = |name: &str| headers.iter().filter(|(n, _)| n == name).count();
    if count("host") > 1 {
        return Err(bad("The request has more than one Host."));
    }
    if count("transfer-encoding") > 0 {
        return Err(refuse(
            501,
            "not-implemented",
            "Send bodies with Content-Length, not a transfer encoding.",
        ));
    }
    let mut content_length: Option<u64> = None;
    for (_, value) in headers.iter().filter(|(n, _)| n == "content-length") {
        // Digits only: `parse` alone would also take a sign.
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad("Content-Length is not a number."));
        }
        // A number too long to parse is, whatever it is, more than the limit.
        let length: u64 = value.parse().unwrap_or(u64::MAX);
        if content_length.is_some_and(|earlier| earlier != length) {
            return Err(bad("The request has two different Content-Length."));
        }
        content_length = Some(length);
    }
    let content_length = content_length.unwrap_or(0);
    if content_length > MAX_BODY {
        return Err(refuse(413, "too-large", "A request body is at most 256 MiB."));
    }

    let connection_has = |word: &str| {
        headers
            .iter()
            .filter(|(n, _)| n == "connection")
            .flat_map(|(_, v)| v.split(','))
            .any(|token| token.trim().eq_ignore_ascii_case(word))
    };
    let keep_alive = if http_1_1 { !connection_has("close") } else { connection_has("keep-alive") };
    let expects_continue =
        http_1_1 && headers.iter().any(|(n, v)| n == "expect" && v.eq_ignore_ascii_case("100-continue"));

    Ok(Head {
        method: method.to_string(),
        path,
        query,
        headers,
        content_length,
        keep_alive,
        expects_continue,
    })
}

/// Splits a request target into its decoded path and its raw query.
///
/// Only the origin form (`/path?query`) is taken. A decoded path never holds what could mean
/// something to a file system (a backslash, a `.` or `..` step, an empty step, a control
/// character), although no path is ever looked up on disk: files are served from a table.
fn parse_target(target: &str) -> Result<(String, String), HttpError> {
    if !target.starts_with('/') {
        return Err(bad("The request target must start with '/'."));
    }
    if target.bytes().any(|b| b <= 0x20 || b >= 0x7f) {
        return Err(bad("The request target has a character that must be escaped."));
    }
    // A fragment is never sent by a browser; refusing it keeps one meaning per target.
    if target.contains('#') {
        return Err(bad("The request target has a fragment."));
    }
    let (raw_path, query) = target.split_once('?').unwrap_or((target, ""));
    let path =
        crate::encode::percent_decode(raw_path).ok_or_else(|| bad("The path has a broken % escape."))?;
    if path.chars().any(|c| c.is_control() || c == '\\') {
        return Err(bad("The path has a character that is not allowed."));
    }
    let mut steps = path.split('/').skip(1).peekable();
    while let Some(step) = steps.next() {
        // An empty last step is the trailing slash of a directory; anywhere else it is '//'.
        let last = steps.peek().is_none();
        if step == "." || step == ".." || (step.is_empty() && !last) {
            return Err(bad("The path has an empty, '.' or '..' step."));
        }
    }
    Ok((path, query.to_string()))
}

/// Reads the head of the next request from `reader`.
///
/// `pending` holds bytes already read from the connection and not yet used; whatever follows the
/// head (the start of the body, the next request) stays in it. `Ok(None)` means the client closed
/// the connection, or went quiet, between two requests: the ordinary end of a connection.
pub fn read_head<R: Read>(reader: &mut R, pending: &mut Vec<u8>) -> Result<Option<Head>, HttpError> {
    let mut searched = 0;
    loop {
        // Empty lines before a request line are to be ignored (RFC 9112, section 2.2).
        while pending.starts_with(b"\r\n") {
            pending.drain(..2);
        }
        // The end may straddle two reads, so the search backs up three bytes.
        let from = searched.min(pending.len()).saturating_sub(3);
        if let Some(at) = pending[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            let end = from + at;
            if end > MAX_HEAD {
                return Err(too_large_head());
            }
            let head = parse_head(&pending[..end]);
            pending.drain(..end + 4);
            return head.map(Some);
        }
        searched = pending.len();
        if pending.len() > MAX_HEAD {
            return Err(too_large_head());
        }
        let mut chunk = [0u8; 4096];
        match reader.read(&mut chunk) {
            Ok(0) if pending.is_empty() => return Ok(None),
            Ok(0) => return Err(bad("The connection closed in the middle of a request.")),
            Ok(n) => pending.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) if pending.is_empty() => return Ok(None),
            Err(_) => return Err(refuse(408, "timeout", "The request did not arrive in time.")),
        }
    }
}

fn too_large_head() -> HttpError {
    refuse(431, "head-too-large", "The request line and headers are at most 32 KiB.")
}

/// The body of one request: exactly `Content-Length` bytes, first from what was read along with
/// the head, then from the connection.
pub struct Body<'a, R: Read> {
    reader: &'a mut R,
    pending: &'a mut Vec<u8>,
    remaining: u64,
}

impl<'a, R: Read> Body<'a, R> {
    pub fn new(reader: &'a mut R, pending: &'a mut Vec<u8>, length: u64) -> Self {
        Body { reader, pending, remaining: length }
    }

    /// Bytes of the body not read yet.
    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Reads the rest of the body into memory. The caller checks `remaining` against what it is
    /// willing to hold first.
    pub fn read_all(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

impl<R: Read> Read for Body<'_, R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let want = out.len().min(usize::try_from(self.remaining).unwrap_or(usize::MAX));
        if want == 0 {
            return Ok(0);
        }
        let n = if self.pending.is_empty() {
            let n = self.reader.read(&mut out[..want])?;
            if n == 0 {
                // The client promised more: a short body must never pass for a whole one.
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the body ended early"));
            }
            n
        } else {
            let n = want.min(self.pending.len());
            out[..n].copy_from_slice(&self.pending[..n]);
            self.pending.drain(..n);
            n
        };
        self.remaining -= n as u64;
        Ok(n)
    }
}

/// What a response carries after its headers.
pub enum Payload {
    Bytes(Vec<u8>),
    /// An embedded interface file.
    Static(&'static [u8]),
    /// The first `u64` bytes of an open file.
    File(std::fs::File, u64),
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    /// Headers beyond the ones every response gets.
    pub headers: Vec<(&'static str, String)>,
    pub payload: Payload,
    /// Close the connection after this response, whatever the request asked.
    pub close: bool,
}

pub const JSON: &str = "application/json; charset=utf-8";

impl Response {
    pub fn new(status: u16, content_type: &'static str, payload: Payload) -> Response {
        Response { status, content_type, headers: Vec::new(), payload, close: false }
    }

    pub fn json(status: u16, value: &cc_core::json::Json) -> Response {
        Response::new(status, JSON, Payload::Bytes(value.to_compact().into_bytes()))
            .with("Cache-Control", "no-store")
    }

    /// An error the way the contract writes them: `{"error":"<code>","message":"<sentence>"}`.
    pub fn error(status: u16, code: &str, message: &str) -> Response {
        use cc_core::json::Json;
        Response::json(
            status,
            &Json::obj().with("error", Json::str(code)).with("message", Json::str(message)),
        )
    }

    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Response {
        self.headers.push((name, value.into()));
        self
    }

    pub fn closing(mut self) -> Response {
        self.close = true;
        self
    }

    fn length(&self) -> u64 {
        match &self.payload {
            Payload::Bytes(b) => b.len() as u64,
            Payload::Static(b) => b.len() as u64,
            Payload::File(_, length) => *length,
        }
    }
}

impl From<HttpError> for Response {
    /// A request that could not be read leaves the connection in an unknown place: answer and
    /// close.
    fn from(e: HttpError) -> Response {
        Response::error(e.status, e.code, &e.message).closing()
    }
}

/// Sent with every response, static or not. The policy lets the page run its own scripts, its
/// WebAssembly engine and its workers, and talk to this server; nothing else.
pub const SECURITY_HEADERS: [(&str, &str); 5] = [
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("X-Frame-Options", "DENY"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    (
        "Content-Security-Policy",
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; connect-src 'self'; worker-src 'self' blob:; frame-ancestors 'none'",
    ),
];

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        421 => "Misdirected Request",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Unknown",
    }
}

/// Writes a response. `head_only` answers a `HEAD`: the same headers, no body. `keep_alive` is
/// what the connection will really do, the response's own wish to close already counted in.
pub fn write_response<W: Write>(
    out: &mut W,
    response: Response,
    head_only: bool,
    keep_alive: bool,
) -> io::Result<()> {
    use std::fmt::Write as _;
    let mut head = String::with_capacity(512);
    let _ = write!(head, "HTTP/1.1 {} {}\r\n", response.status, reason(response.status));
    let _ = write!(head, "Content-Type: {}\r\n", response.content_type);
    let _ = write!(head, "Content-Length: {}\r\n", response.length());
    let _ = write!(head, "Connection: {}\r\n", if keep_alive { "keep-alive" } else { "close" });
    for (name, value) in SECURITY_HEADERS {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    for (name, value) in &response.headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    head.push_str("\r\n");
    out.write_all(head.as_bytes())?;
    if !head_only {
        match response.payload {
            Payload::Bytes(bytes) => out.write_all(&bytes)?,
            Payload::Static(bytes) => out.write_all(bytes)?,
            Payload::File(file, length) => {
                let sent = io::copy(&mut file.take(length), out)?;
                if sent != length {
                    // The file shrank after its length was announced; the client must not take
                    // the next response for the rest of this one.
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the file shrank while it was sent",
                    ));
                }
            }
        }
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(text: &str) -> Result<Head, HttpError> {
        parse_head(text.as_bytes())
    }

    fn status(text: &str) -> u16 {
        head(text).expect_err(text).status
    }

    #[test]
    fn a_plain_request_is_read() {
        let h = head("GET /assets/app.js?v=1 HTTP/1.1\r\nHost: 127.0.0.1:8000\r\nAccept: */*").unwrap();
        assert_eq!(h.method, "GET");
        assert_eq!(h.path, "/assets/app.js");
        assert_eq!(h.query, "v=1");
        assert_eq!(h.header("host"), Some("127.0.0.1:8000"));
        assert_eq!(h.header("accept"), Some("*/*"));
        assert_eq!(h.header("origin"), None);
        assert_eq!(h.content_length, 0);
        assert!(h.keep_alive);
        assert!(!h.expects_continue);
    }

    #[test]
    fn header_names_are_case_blind_and_values_are_trimmed() {
        let h =
            head("PUT /api/file HTTP/1.1\r\nHOST:x\r\nX-Looma-Token: \t abc \r\ncontent-LENGTH: 12").unwrap();
        assert_eq!(h.header("host"), Some("x"));
        assert_eq!(h.header("x-looma-token"), Some("abc"));
        assert_eq!(h.content_length, 12);
    }

    #[test]
    fn malformed_request_lines_are_refused() {
        for bad in [
            "",
            "GET",
            "GET /",
            "GET / HTTP/1.1 extra",
            "GET  / HTTP/1.1",
            " GET / HTTP/1.1",
            "get / HTTP/1.1",
            "G=T / HTTP/1.1",
            "GET / HTTP",
            "GET / FTP/1.1",
            "GET index.html HTTP/1.1",
            "GET http://127.0.0.1/ HTTP/1.1",
            "GET * HTTP/1.1",
            "GET /a\tb HTTP/1.1",
            "GET /caf\u{e9} HTTP/1.1",
            "GET /a#b HTTP/1.1",
        ] {
            assert_eq!(status(bad), 400, "{bad:?}");
        }
        assert_eq!(status("GET / HTTP/2.0"), 505);
        assert_eq!(status("GET / HTTP/0.9"), 505);
    }

    #[test]
    fn malformed_headers_are_refused() {
        for bad in [
            "GET / HTTP/1.1\r\nno colon here",
            "GET / HTTP/1.1\r\n: empty name",
            "GET / HTTP/1.1\r\nHost : space before the colon",
            "GET / HTTP/1.1\r\nHost: a\r\n folded: line",
            "GET / HTTP/1.1\r\nBad Name: x",
            "GET / HTTP/1.1\r\nHost: a\x01b",
            "GET / HTTP/1.1\r\nHost: a\0b",
            "GET / HTTP/1.1\r\nHost: a\r\nHost: b",
            "GET / HTTP/1.1\nHost: a",
            "GET / HTTP/1.1\r\nHost: a\nX: b",
            "GET / HTTP/1.1\r\nHost: a\rX: b",
            "GET / HTTP/1.1\r\n",
        ] {
            assert_eq!(status(bad), 400, "{bad:?}");
        }
        assert_eq!(parse_head(b"GET / HTTP/1.1\r\nHost: \xff").unwrap_err().status, 400);
    }

    #[test]
    fn too_many_headers_are_refused() {
        let mut text = String::from("GET / HTTP/1.1");
        for i in 0..MAX_HEADERS {
            text.push_str(&format!("\r\nX-{i}: 1"));
        }
        assert!(head(&text).is_ok());
        text.push_str("\r\nX-Last: 1");
        assert_eq!(status(&text), 431);
    }

    #[test]
    fn content_length_must_be_one_plain_number_within_the_limit() {
        let with = |value: &str| format!("PUT /api/file HTTP/1.1\r\nContent-Length: {value}");
        assert_eq!(head(&with("0")).unwrap().content_length, 0);
        assert_eq!(head(&with("268435456")).unwrap().content_length, MAX_BODY);
        for bad in ["", "-1", "+5", "1.5", "0x10", "12 34", "1,2", "ten"] {
            assert_eq!(status(&with(bad)), 400, "{bad:?}");
        }
        assert_eq!(status(&with("268435457")), 413);
        // Too long for any integer type: still "too large", not "malformed", and no overflow.
        assert_eq!(status(&with("99999999999999999999999999999999")), 413);
        // Said twice: fine if it agrees, refused if it does not.
        let twice = |a: &str, b: &str| {
            format!("PUT /api/file HTTP/1.1\r\nContent-Length: {a}\r\nContent-Length: {b}")
        };
        assert_eq!(head(&twice("7", "7")).unwrap().content_length, 7);
        assert_eq!(status(&twice("7", "8")), 400);
    }

    #[test]
    fn chunked_bodies_are_refused() {
        assert_eq!(status("PUT /api/file HTTP/1.1\r\nTransfer-Encoding: chunked"), 501);
        assert_eq!(status("PUT /api/file HTTP/1.1\r\ntransfer-encoding: gzip, chunked"), 501);
        // With a length beside it, which is how request smuggling starts.
        let e =
            head("PUT /api/file HTTP/1.1\r\nContent-Length: 4\r\nTransfer-Encoding: chunked").unwrap_err();
        assert_eq!((e.status, e.code), (501, "not-implemented"));
    }

    #[test]
    fn keep_alive_follows_the_version_and_the_connection_header() {
        assert!(head("GET / HTTP/1.1").unwrap().keep_alive);
        assert!(!head("GET / HTTP/1.1\r\nConnection: close").unwrap().keep_alive);
        assert!(!head("GET / HTTP/1.1\r\nConnection: keep-alive, Close").unwrap().keep_alive);
        assert!(!head("GET / HTTP/1.0").unwrap().keep_alive);
        assert!(head("GET / HTTP/1.0\r\nConnection: Keep-Alive").unwrap().keep_alive);
    }

    #[test]
    fn expect_continue_is_noticed() {
        assert!(head("PUT /api/file HTTP/1.1\r\nExpect: 100-continue").unwrap().expects_continue);
        assert!(!head("PUT /api/file HTTP/1.0\r\nExpect: 100-continue").unwrap().expects_continue);
    }

    #[test]
    fn paths_are_decoded_and_dangerous_ones_refused() {
        let path = |target: &str| head(&format!("GET {target} HTTP/1.1")).map(|h| h.path);
        assert_eq!(path("/").unwrap(), "/");
        assert_eq!(path("/assets/").unwrap(), "/assets/");
        assert_eq!(path("/a%20b/c%2Ejs").unwrap(), "/a b/c.js");
        assert_eq!(path("/%C3%B1.svg").unwrap(), "/ñ.svg");
        assert_eq!(path("/..x/.y/z..").unwrap(), "/..x/.y/z..");
        for bad in [
            "/..",
            "/../etc/passwd",
            "/assets/../../secret",
            "/assets/..",
            "/./index.html",
            "/assets/.",
            "//index.html",
            "/assets//app.js",
            "/%2e%2e/secret",
            "/%2E%2E",
            "/a/%2e/b",
            "/a%5Cb",
            "/a\\b",
            "/a%00b",
            "/a%0Ab",
            "/a%7Fb",
            "/%",
            "/%zz",
            "/%ff",
        ] {
            assert_eq!(path(bad).unwrap_err().status, 400, "{bad:?}");
        }
        // An escaped slash decodes to a real one: the result is still a plain path.
        assert_eq!(path("/a%2Fb").unwrap(), "/a/b");
        assert_eq!(path("/a%2F%2Fb").unwrap_err().status, 400);
        assert_eq!(path("/a%2F..%2Fb").unwrap_err().status, 400);
    }

    #[test]
    fn the_query_is_kept_raw_and_read_by_name() {
        let h = head("GET /api/file?grant=abc123&x=%20y&flag HTTP/1.1").unwrap();
        assert_eq!(h.path, "/api/file");
        assert_eq!(h.query_value("grant").as_deref(), Some("abc123"));
        assert_eq!(h.query_value("x").as_deref(), Some(" y"));
        assert_eq!(h.query_value("flag").as_deref(), Some(""));
        assert_eq!(h.query_value("missing"), None);
        // A '..' in the query is nobody's path.
        assert_eq!(head("GET /?next=../.. HTTP/1.1").unwrap().query, "next=../..");
        // A broken escape in a value reads as no value.
        assert_eq!(head("GET /?grant=%zz HTTP/1.1").unwrap().query_value("grant"), None);
        // The first of two wins.
        assert_eq!(
            head("GET /?grant=a&grant=b HTTP/1.1").unwrap().query_value("grant").as_deref(),
            Some("a")
        );
    }

    /// A reader that hands out its input a few bytes at a time, as a slow network would.
    struct Trickle<'a>(&'a [u8], usize);

    impl Read for Trickle<'_> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let n = self.1.min(self.0.len()).min(out.len());
            out[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn heads_are_found_however_the_bytes_arrive() {
        let wire =
            b"\r\nPOST /api/alive HTTP/1.1\r\nHost: h\r\nContent-Length: 2\r\n\r\n{}GET / HTTP/1.1\r\n\r\n";
        for step in [1, 2, 3, 5, 7, 4096] {
            let mut reader = Trickle(wire, step);
            let mut pending = Vec::new();
            let first = read_head(&mut reader, &mut pending).unwrap().unwrap();
            assert_eq!((first.method.as_str(), first.path.as_str()), ("POST", "/api/alive"));
            let mut body = Body::new(&mut reader, &mut pending, first.content_length);
            assert_eq!(body.read_all().unwrap(), b"{}");
            assert_eq!(body.remaining(), 0);
            let second = read_head(&mut reader, &mut pending).unwrap().unwrap();
            assert_eq!((second.method.as_str(), second.path.as_str()), ("GET", "/"));
            assert_eq!(read_head(&mut reader, &mut pending), Ok(None), "step {step}");
        }
    }

    #[test]
    fn a_connection_that_closes_mid_head_is_an_error_and_an_idle_one_is_not() {
        let mut pending = Vec::new();
        assert_eq!(read_head(&mut &b""[..], &mut pending), Ok(None));
        let e = read_head(&mut &b"GET / HTTP/1.1\r\nHost: h\r\n"[..], &mut pending).unwrap_err();
        assert_eq!(e.status, 400);
    }

    #[test]
    fn an_oversized_head_is_refused_without_reading_it_all() {
        // One endless header: the reader must stop near the limit, not wait for the end.
        let mut wire = b"GET / HTTP/1.1\r\nX-Filler: ".to_vec();
        wire.resize(wire.len() + 10 * MAX_HEAD, b'a');
        let mut reader = &wire[..];
        let mut pending = Vec::new();
        assert_eq!(read_head(&mut reader, &mut pending).unwrap_err().status, 431);
        assert!(pending.len() <= MAX_HEAD + 4096, "read {} bytes", pending.len());

        // A complete head just over the limit is refused too, even when it arrives in one piece.
        let mut wire = b"GET / HTTP/1.1\r\nX-Filler: ".to_vec();
        wire.resize(MAX_HEAD + 1, b'a');
        wire.extend_from_slice(b"\r\n\r\n");
        let mut pending = wire.clone();
        assert_eq!(read_head(&mut &b""[..], &mut pending).unwrap_err().status, 431);

        // And one exactly at the limit passes.
        let mut wire = b"GET / HTTP/1.1\r\nX-Filler: ".to_vec();
        wire.resize(MAX_HEAD, b'a');
        wire.extend_from_slice(b"\r\n\r\n");
        assert!(read_head(&mut &wire[..], &mut Vec::new()).unwrap().is_some());
    }

    #[test]
    fn a_body_stops_at_its_length_and_a_short_one_is_an_error() {
        let mut pending = b"abc".to_vec();
        let mut rest = &b"defGET"[..];
        let mut body = Body::new(&mut rest, &mut pending, 6);
        assert_eq!(body.read_all().unwrap(), b"abcdef");
        assert_eq!(rest, b"GET");

        let mut pending = b"abcdefGET".to_vec();
        let mut rest = &b""[..];
        assert_eq!(Body::new(&mut rest, &mut pending, 6).read_all().unwrap(), b"abcdef");
        assert_eq!(pending, b"GET");

        let mut pending = b"ab".to_vec();
        let mut rest = &b"c"[..];
        let e = Body::new(&mut rest, &mut pending, 6).read_all().unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
    }

    fn written(response: Response, head_only: bool, keep_alive: bool) -> String {
        let mut out = Vec::new();
        write_response(&mut out, response, head_only, keep_alive).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn responses_carry_length_connection_and_the_security_headers() {
        let text = written(Response::error(404, "not-found", "No such file."), false, true);
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("HTTP/1.1 404 Not Found\r\n"), "{head}");
        assert_eq!(body, r#"{"error":"not-found","message":"No such file."}"#);
        assert!(head.contains(&format!("\r\nContent-Length: {}\r\n", body.len())));
        assert!(head.contains("\r\nContent-Type: application/json; charset=utf-8\r\n"));
        assert!(head.contains("\r\nConnection: keep-alive\r\n"));
        assert!(head.contains("\r\nCache-Control: no-store"));
        for (name, value) in SECURITY_HEADERS {
            assert!(head.contains(&format!("\r\n{name}: {value}")), "{name}");
        }
        assert!(!head.to_ascii_lowercase().contains("access-control-"), "no CORS headers, ever");
    }

    #[test]
    fn a_head_response_has_the_length_but_no_body() {
        let response = Response::new(200, "text/plain; charset=utf-8", Payload::Static(b"hello"));
        let text = written(response, true, false);
        assert!(text.contains("\r\nContent-Length: 5\r\n"));
        assert!(text.contains("\r\nConnection: close\r\n"));
        assert!(text.ends_with("\r\n\r\n"));
    }
}
