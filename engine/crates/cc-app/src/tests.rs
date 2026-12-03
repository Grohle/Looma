//! The server as a client sees it: each test starts the real server on a free port, in this
//! process, and talks to it over a socket, byte for byte.

use crate::dialogs::Backend;
use crate::http::SECURITY_HEADERS;
use crate::log::Log;
use crate::server::{self, Config, Shared};
use crate::testing::TempDir;
use crate::update::Updater;
use cc_core::json::Json;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn start_with(dialogs: Backend, startup: Option<PathBuf>) -> Arc<Shared> {
    let update = Updater::new(crate::update::Config::offline());
    server::start(Config { port: 0, dialogs, startup, log: Log::none(), update })
        .expect("a free port on 127.0.0.1")
}

fn start() -> Arc<Shared> {
    start_with(Backend::None, None)
}

/// One answer of the server.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// Names in lower case.
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("a text body")
    }

    fn json(&self) -> Json {
        assert_eq!(self.header("content-type"), Some("application/json; charset=utf-8"), "{self:?}");
        Json::parse(&self.text()).expect("a JSON body")
    }

    /// The `error` code of an error answer, which must also carry a sentence.
    fn error(&self) -> String {
        let json = self.json();
        let message = json.get("message").and_then(Json::as_str).expect("an error has a message");
        assert!(message.len() > 10 && message.ends_with('.'), "{message:?} is not a sentence");
        assert_eq!(json.as_object().map(<[_]>::len), Some(2), "error and message, nothing else");
        json.get("error").and_then(Json::as_str).expect("an error has a code").to_string()
    }
}

/// One connection to the server.
struct Client {
    stream: TcpStream,
    unread: Vec<u8>,
}

impl Client {
    fn connect(shared: &Shared) -> Client {
        let stream = TcpStream::connect(("127.0.0.1", shared.port)).expect("the server is listening");
        // A test that waits for an answer that never comes should fail, not hang.
        stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        Client { stream, unread: Vec::new() }
    }

    fn send(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).expect("the server reads what is sent");
    }

    fn fill(&mut self) -> usize {
        let mut chunk = [0u8; 16 * 1024];
        let n = self.stream.read(&mut chunk).expect("the server answers in time");
        self.unread.extend_from_slice(&chunk[..n]);
        n
    }

    /// Reads one answer: the head, then as many bytes as `Content-Length` says (none after a
    /// `HEAD` request).
    fn reply_with(&mut self, has_body: bool) -> Reply {
        let end = loop {
            if let Some(at) = self.unread.windows(4).position(|w| w == b"\r\n\r\n") {
                break at;
            }
            assert!(
                self.fill() > 0,
                "the connection closed before an answer: {:?}",
                String::from_utf8_lossy(&self.unread)
            );
        };
        let head = String::from_utf8(self.unread[..end].to_vec()).expect("an ASCII head");
        self.unread.drain(..end + 4);
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap();
        let status: u16 = status_line
            .strip_prefix("HTTP/1.1 ")
            .and_then(|rest| rest.get(..3))
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| panic!("not a status line: {status_line:?}"));
        let headers: Vec<(String, String)> = lines
            .map(|line| line.split_once(": ").unwrap_or_else(|| panic!("not a header: {line:?}")))
            .map(|(n, v)| (n.to_ascii_lowercase(), v.to_string()))
            .collect();
        let mut reply = Reply { status, headers, body: Vec::new() };
        if status == 100 {
            return reply;
        }
        let length: usize =
            reply.header("content-length").expect("every answer has a length").parse().unwrap();
        if has_body {
            while self.unread.len() < length {
                assert!(self.fill() > 0, "the connection closed in the middle of a body");
            }
            reply.body = self.unread.drain(..length).collect();
        }
        reply
    }

    fn reply(&mut self) -> Reply {
        self.reply_with(true)
    }

    /// True when the server has closed the connection and nothing is left to read.
    fn is_closed(&mut self) -> bool {
        self.unread.is_empty() && self.fill() == 0
    }
}

/// The text of a request with the right `Host`.
fn request(shared: &Shared, method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut text = format!("{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n", shared.port);
    for (name, value) in headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() || method == "PUT" || method == "POST" {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("\r\n");
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

/// Sends one request on a connection of its own and returns the answer.
fn ask(shared: &Shared, method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
    let mut client = Client::connect(shared);
    client.send(&request(shared, method, target, headers, body));
    client.reply_with(method != "HEAD")
}

/// The same with the run's token, as the page does.
fn api(shared: &Shared, method: &str, target: &str, body: &[u8]) -> Reply {
    ask(shared, method, target, &[("X-Looma-Token", &shared.token)], body)
}

fn assert_secure(reply: &Reply) {
    for (name, value) in SECURITY_HEADERS {
        assert_eq!(reply.header(&name.to_ascii_lowercase()), Some(value), "{name} of {reply:?}");
    }
    assert!(
        !reply.headers.iter().any(|(n, _)| n.starts_with("access-control-")),
        "no CORS headers: {reply:?}"
    );
}

// ---------------------------------------------------------------------------------------------
// Who may ask
// ---------------------------------------------------------------------------------------------

#[test]
fn a_wrong_host_gets_421() {
    let shared = start();
    let port = shared.port;
    let token = &shared.token;
    let raw = |host_line: &str, path: &str| {
        let mut client = Client::connect(&shared);
        client.send(format!("GET {path} HTTP/1.1\r\n{host_line}X-Looma-Token: {token}\r\n\r\n").as_bytes());
        client.reply()
    };
    for path in ["/", "/index.html", "/api/info", "/nothing"] {
        for host_line in [
            String::new(),
            "Host: evil.example\r\n".to_string(),
            format!("Host: evil.example:{port}\r\n"),
            format!("Host: 127.0.0.1.evil.example:{port}\r\n"),
            format!("Host: 127.0.0.1:{}\r\n", port.wrapping_add(1).max(1)),
            "Host: 127.0.0.1\r\n".to_string(),
            "Host: localhost\r\n".to_string(),
            format!("Host: [::1]:{port}\r\n"),
            format!("Host: 0.0.0.0:{port}\r\n"),
            "Host: \r\n".to_string(),
        ] {
            let reply = raw(&host_line, path);
            assert_eq!(reply.status, 421, "{host_line:?} {path}");
            assert_eq!(reply.error(), "wrong-host");
            assert_secure(&reply);
        }
        // Both names of the loopback address are this server.
        for name in ["127.0.0.1", "localhost", "LocalHost"] {
            assert_ne!(raw(&format!("Host: {name}:{port}\r\n"), path).status, 421, "{name} {path}");
        }
    }
}

#[test]
fn the_api_without_the_token_gets_401() {
    let shared = start();
    let wrong = "0".repeat(32);
    let almost = format!("{}x", &shared.token[..31]);
    for (method, path) in [
        ("GET", "/api/info"),
        ("GET", "/api/startup"),
        ("POST", "/api/alive"),
        ("POST", "/api/dialog/open"),
        ("POST", "/api/dialog/save"),
        ("GET", "/api/file?grant=abc"),
        ("PUT", "/api/file?grant=abc"),
        ("GET", "/api/update"),
        ("POST", "/api/update/check"),
        ("POST", "/api/update/install"),
        ("POST", "/api/update/restart"),
        ("GET", "/api/nothing"),
        ("GET", "/api"),
        ("GET", "/api/"),
        ("DELETE", "/api/info"),
        ("OPTIONS", "/api/info"),
    ] {
        for headers in [
            vec![],
            vec![("X-Looma-Token", "")],
            vec![("X-Looma-Token", wrong.as_str())],
            vec![("X-Looma-Token", almost.as_str())],
            vec![("X-Looma-Token", &shared.token[..31])],
            vec![("Authorization", shared.token.as_str())],
            vec![("Cookie", shared.token.as_str())],
        ] {
            let reply = ask(&shared, method, path, &headers, b"");
            assert_eq!(reply.status, 401, "{method} {path} {headers:?}");
            assert_eq!(reply.error(), "unauthorized");
            assert_secure(&reply);
        }
    }
    // The token in the address is not the token in the header.
    let in_query = format!("/api/info?token={}", shared.token);
    assert_eq!(ask(&shared, "GET", &in_query, &[], b"").status, 401);
    // A silent heartbeat: nothing above counted as the page being alive.
    assert_eq!(shared.last_alive(), None);
    // And with it, in any case of the header's name, the door opens.
    assert_eq!(ask(&shared, "GET", "/api/info", &[("x-looma-TOKEN", &shared.token)], b"").status, 200);
}

#[test]
fn a_foreign_origin_gets_403_even_with_the_token() {
    let shared = start();
    let port = shared.port;
    let with_origin = |method: &str, path: &str, origin: &str| {
        ask(&shared, method, path, &[("Origin", origin), ("X-Looma-Token", &shared.token)], b"")
    };
    for origin in [
        "http://evil.example".to_string(),
        format!("http://evil.example:{port}"),
        format!("https://127.0.0.1:{port}"),
        format!("http://127.0.0.1:{}", port.wrapping_add(1).max(1)),
        format!("http://127.0.0.1:{port}.evil.example"),
        "null".to_string(),
        "file://".to_string(),
        String::new(),
    ] {
        for (method, path) in [
            ("GET", "/api/info"),
            ("POST", "/api/alive"),
            ("PUT", "/api/file?grant=x"),
            ("OPTIONS", "/api/file"),
        ] {
            let reply = with_origin(method, path, &origin);
            assert_eq!(reply.status, 403, "{origin:?} {method} {path}");
            assert_eq!(reply.error(), "foreign-origin");
            assert_secure(&reply);
        }
    }
    assert_eq!(shared.last_alive(), None, "a refused heartbeat is no heartbeat");
    // The page's own origin, under either name, is welcome.
    for name in ["127.0.0.1", "localhost"] {
        assert_eq!(with_origin("POST", "/api/alive", &format!("http://{name}:{port}")).status, 200);
    }
    // A foreign origin without the token is told about the origin, not the token.
    assert_eq!(ask(&shared, "GET", "/api/info", &[("Origin", "http://evil.example")], b"").status, 403);
    // Static files are not secret; what protects them from other sites is that no CORS header
    // lets a foreign page read them.
    let page = ask(&shared, "GET", "/", &[("Origin", "http://evil.example")], b"");
    assert_eq!(page.status, 200);
    assert_secure(&page);
}

// ---------------------------------------------------------------------------------------------
// The interface's files
// ---------------------------------------------------------------------------------------------

#[test]
fn the_page_is_served_with_the_security_headers() {
    let shared = start();
    let (content_type, bytes) = crate::assets::find("/index.html").unwrap();
    for path in ["/", "/index.html", "/?utm=1", "/index.html?x=%20"] {
        let reply = ask(&shared, "GET", path, &[], b"");
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(reply.body, bytes, "{path}");
        assert_eq!(reply.header("content-type"), Some(content_type));
        assert_eq!(reply.header("content-type"), Some("text/html; charset=utf-8"));
        assert_eq!(reply.header("cache-control"), Some("no-cache"));
        assert_eq!(reply.header("connection"), Some("keep-alive"));
        assert_secure(&reply);
    }
    let policy = ask(&shared, "GET", "/", &[], b"").header("content-security-policy").unwrap().to_string();
    assert!(
        policy.contains("default-src 'self'")
            && policy.contains("'wasm-unsafe-eval'")
            && policy.contains("frame-ancestors 'none'")
    );
}

#[test]
fn head_gives_the_headers_without_the_body() {
    let shared = start();
    let bytes = crate::assets::find("/index.html").unwrap().1;
    let mut client = Client::connect(&shared);
    client.send(&request(&shared, "HEAD", "/", &[], b""));
    let reply = client.reply_with(false);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("content-length"), Some(bytes.len().to_string().as_str()));
    assert_secure(&reply);
    // Nothing follows the head: the next answer starts right after it.
    client.send(&request(&shared, "GET", "/nothing", &[], b""));
    assert_eq!(client.reply().status, 404);
}

#[test]
fn every_embedded_file_is_served_with_its_type_and_cache_rule() {
    let shared = start();
    for (url, content_type, bytes) in crate::assets::FILES {
        let reply = ask(&shared, "GET", url, &[], b"");
        assert_eq!((reply.status, reply.header("content-type")), (200, Some(*content_type)), "{url}");
        assert_eq!(reply.body, *bytes, "{url}");
        let cache =
            if url.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
        assert_eq!(reply.header("cache-control"), Some(cache), "{url}");
        if url.ends_with(".wasm") {
            assert_eq!(*content_type, "application/wasm");
        }
        assert_secure(&reply);
    }
}

#[test]
fn unknown_paths_are_404_and_dangerous_ones_400() {
    let shared = start();
    for path in [
        "/nothing",
        "/index.htm",
        "/INDEX.HTML",
        "/index.html/",
        "/assets/",
        "/assets/none.js",
        "/favicon.ico.exe",
        "/apix",
    ] {
        let reply = ask(&shared, "GET", path, &[], b"");
        // A real build may carry files a placeholder build does not; only absent ones are checked.
        if crate::assets::find(path).is_none() {
            assert_eq!(reply.status, 404, "{path}");
            assert_eq!(reply.error(), "not-found");
            assert_secure(&reply);
        }
    }
    for path in [
        "/../index.html",
        "/assets/../../etc/passwd",
        "/%2e%2e/%2e%2e/etc/passwd",
        "/..%2Fsecret",
        "//etc/passwd",
        "/a\\b",
        "/%00",
    ] {
        let reply = ask(&shared, "GET", path, &[], b"");
        assert_eq!(reply.status, 400, "{path}");
        assert_eq!(reply.error(), "bad-request");
        assert_eq!(reply.header("connection"), Some("close"));
        assert_secure(&reply);
    }
}

#[test]
fn static_files_take_only_get_and_head() {
    let shared = start();
    for method in ["POST", "PUT", "DELETE", "OPTIONS", "PATCH"] {
        let reply = ask(&shared, method, "/index.html", &[], b"");
        assert_eq!(reply.status, 405, "{method}");
        assert_eq!(reply.header("allow"), Some("GET, HEAD"));
        assert_eq!(reply.error(), "method-not-allowed");
    }
}

// ---------------------------------------------------------------------------------------------
// The requests of the contract
// ---------------------------------------------------------------------------------------------

#[test]
fn info_has_the_shape_of_the_contract() {
    let shared = start();
    let reply = api(&shared, "GET", "/api/info", b"");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("cache-control"), Some("no-store"));
    assert_secure(&reply);
    let platform = if cfg!(windows) { "windows" } else { "linux" };
    // The exact text: these four fields, in this order, with no dialogs on this server.
    let expected = format!(
        r#"{{"app":"looma","version":"{}","platform":"{platform}","dialogs":false}}"#,
        env!("CARGO_PKG_VERSION")
    );
    if cfg!(any(target_os = "linux", windows)) {
        assert_eq!(reply.text(), expected);
    }
    let json = reply.json();
    assert_eq!(json.get("app").and_then(Json::as_str), Some("looma"));
    assert_eq!(json.get("version").and_then(Json::as_str), Some(cc_engine::VERSION));
    assert_eq!(json.get("dialogs").and_then(Json::as_bool), Some(false));

    let with_dialogs = start_with(Backend::Zenity(PathBuf::from("/usr/bin/zenity")), None);
    let json = api(&with_dialogs, "GET", "/api/info", b"").json();
    assert_eq!(json.get("dialogs").and_then(Json::as_bool), Some(true));
}

#[test]
fn each_request_takes_only_its_method() {
    let shared = start();
    for (method, path, allow) in [
        ("POST", "/api/info", "GET"),
        ("HEAD", "/api/info", "GET"),
        ("POST", "/api/startup", "GET"),
        ("GET", "/api/alive", "POST"),
        ("GET", "/api/dialog/open", "POST"),
        ("PUT", "/api/dialog/save", "POST"),
        ("POST", "/api/file?grant=x", "GET, PUT"),
        ("DELETE", "/api/file?grant=x", "GET, PUT"),
        ("HEAD", "/api/file?grant=x", "GET, PUT"),
        ("POST", "/api/update", "GET"),
        ("GET", "/api/update/check", "POST"),
        ("GET", "/api/update/install", "POST"),
        ("PUT", "/api/update/restart", "POST"),
    ] {
        let mut client = Client::connect(&shared);
        client.send(&request(&shared, method, path, &[("X-Looma-Token", &shared.token)], b""));
        let reply = client.reply_with(method != "HEAD");
        assert_eq!(reply.status, 405, "{method} {path}");
        assert_eq!(reply.header("allow"), Some(allow), "{method} {path}");
    }
    for path in ["/api", "/api/", "/api/nothing", "/api/info/", "/api/file/x", "/api/dialog", "/api/INFO"] {
        let reply = api(&shared, "GET", path, b"");
        assert_eq!(reply.status, 404, "{path}");
        assert_eq!(reply.error(), "not-found");
    }
    assert_eq!(shared.last_alive(), None, "GET /api/alive is not a heartbeat");
}

#[test]
fn alive_is_the_heartbeat() {
    let shared = start();
    assert_eq!(shared.last_alive(), None);
    let before = std::time::Instant::now();
    let reply = api(&shared, "POST", "/api/alive", b"");
    assert_eq!((reply.status, reply.text().as_str()), (200, "{}"));
    let first = shared.last_alive().expect("the heartbeat was heard");
    assert!(first >= before && first <= std::time::Instant::now());
    std::thread::sleep(Duration::from_millis(5));
    // The page may send an empty object as its body; it changes nothing.
    assert_eq!(api(&shared, "POST", "/api/alive", b"{}").status, 200);
    assert!(shared.last_alive().unwrap() > first);
}

#[test]
fn a_file_goes_out_and_comes_back_through_a_grant() {
    let shared = start();
    let dir = TempDir::new("round-trip");
    let path = dir.path().join("shirt.looma");
    let grant = shared.grant_for_test(path.clone(), true);
    let target = format!("/api/file?grant={grant}");

    // Nothing there yet: a grant from a save dialog names a file that may not exist.
    let missing = api(&shared, "GET", &target, b"");
    assert_eq!((missing.status, missing.error().as_str()), (404, "not-found"));

    // Every byte value, and enough of them to cross many reads of the socket.
    let content: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8 ^ (i >> 16) as u8).collect();
    let written = api(&shared, "PUT", &target, &content);
    assert_eq!(written.status, 200, "{written:?}");
    assert_eq!(written.text(), r#"{"bytes":3000000}"#);
    assert_eq!(std::fs::read(&path).unwrap(), content);
    assert_eq!(dir.names(), ["shirt.looma"], "the temporary neighbour is gone");

    let read = api(&shared, "GET", &target, b"");
    assert_eq!(read.status, 200);
    assert_eq!(read.header("content-type"), Some("application/octet-stream"));
    assert_eq!(read.header("cache-control"), Some("no-store"));
    assert_secure(&read);
    assert!(read.body == content, "the bytes read back are the bytes written");

    // Writing again replaces the whole file, shorter content included; and an empty file is a file.
    assert_eq!(api(&shared, "PUT", &target, b"{\"small\":true}").text(), r#"{"bytes":14}"#);
    assert_eq!(api(&shared, "GET", &target, b"").body, b"{\"small\":true}");
    assert_eq!(api(&shared, "PUT", &target, b"").text(), r#"{"bytes":0}"#);
    let empty = api(&shared, "GET", &target, b"");
    assert_eq!((empty.status, empty.header("content-length"), empty.body.len()), (200, Some("0"), 0));
}

#[test]
fn writing_through_a_grant_that_is_not_writable_is_refused() {
    let shared = start();
    let dir = TempDir::new("refusals");
    let file = |name: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, b"original").unwrap();
        path
    };
    // (the file, whether it came from a save dialog, the status of a write, the error code)
    for (name, saved, status, code) in [
        ("texture.png", false, 403, "not-writable"),
        ("pattern.dxf", false, 403, "not-writable"),
        ("body.obj", false, 403, "not-writable"),
        ("notes.txt", false, 403, "extension-refused"),
        ("notes.txt", true, 403, "extension-refused"),
        ("run.sh", true, 403, "extension-refused"),
        ("shirt.looma.bak", true, 403, "extension-refused"),
        ("noextension", true, 403, "extension-refused"),
    ] {
        let path = file(name);
        let grant = shared.grant_for_test(path.clone(), saved);
        let target = format!("/api/file?grant={grant}");
        let reply = api(&shared, "PUT", &target, b"overwritten");
        assert_eq!((reply.status, reply.error().as_str()), (status, code), "{name} saved={saved}");
        assert_eq!(std::fs::read(&path).unwrap(), b"original", "{name} was not touched");
        // Reading is what an open grant is for, whatever the extension.
        assert_eq!(api(&shared, "GET", &target, b"").body, b"original", "{name}");
    }
    assert_eq!(dir.names().len(), 7, "no temporary file was left: {:?}", dir.names());
}

#[test]
fn an_opened_project_can_be_saved_over_itself_and_exports_need_a_save_grant() {
    let shared = start();
    let dir = TempDir::new("writable");
    for (name, saved) in [
        ("opened.looma", false),
        ("OPENED.LOOMA", false),
        ("saved.looma", true),
        ("x.png", true),
        ("x.obj", true),
        ("x.svg", true),
        ("x.dxf", true),
        ("x.dwg", true),
        ("x.pdf", true),
        ("x.glb", true),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, b"old").unwrap();
        let grant = shared.grant_for_test(path.clone(), saved);
        let reply = api(&shared, "PUT", &format!("/api/file?grant={grant}"), b"new content");
        assert_eq!((reply.status, reply.text().as_str()), (200, r#"{"bytes":11}"#), "{name}");
        assert_eq!(std::fs::read(&path).unwrap(), b"new content", "{name}");
    }
}

#[test]
fn only_granted_files_can_be_reached() {
    let shared = start();
    let dir = TempDir::new("unknown-grant");
    let secret = dir.path().join("secret.looma");
    std::fs::write(&secret, b"secret").unwrap();
    let known = shared.grant_for_test(secret.clone(), true);
    let path_text = secret.to_str().unwrap().to_string();
    for id in [
        "0".repeat(32),
        known[..31].to_string(),
        format!("{known}0"),
        path_text.clone(),
        path_text.replace('/', "%2F"),
        "..%2F..%2Fetc%2Fpasswd".to_string(),
        "%00".to_string(),
    ] {
        for method in ["GET", "PUT"] {
            let reply = api(&shared, method, &format!("/api/file?grant={id}"), b"x");
            assert_eq!((reply.status, reply.error().as_str()), (404, "unknown-grant"), "{method} {id:?}");
        }
    }
    for target in
        ["/api/file", "/api/file?", "/api/file?path=/etc/passwd", "/api/file?grant", "/api/file?grant=%zz"]
    {
        for method in ["GET", "PUT"] {
            let reply = api(&shared, method, target, b"x");
            let expected =
                if target.ends_with("?grant") { (404, "unknown-grant") } else { (400, "bad-request") };
            assert_eq!((reply.status, reply.error().as_str()), expected, "{method} {target}");
        }
    }
    // A grant of one run of the server means nothing to another.
    let other = start();
    assert_eq!(api(&other, "GET", &format!("/api/file?grant={known}"), b"").status, 404);
    assert_eq!(std::fs::read(&secret).unwrap(), b"secret");
}

#[test]
fn a_grant_for_a_folder_or_a_vanished_file_reads_as_not_found() {
    let shared = start();
    let dir = TempDir::new("not-a-file");
    let folder = dir.path().join("folder.looma");
    std::fs::create_dir(&folder).unwrap();
    let grant = shared.grant_for_test(folder.clone(), true);
    let read = api(&shared, "GET", &format!("/api/file?grant={grant}"), b"");
    assert_eq!((read.status, read.error().as_str()), (404, "not-found"));
    // Writing over a folder fails, and says so without leaving anything behind.
    let write = api(&shared, "PUT", &format!("/api/file?grant={grant}"), b"x");
    assert_eq!((write.status, write.error().as_str()), (500, "write-failed"));
    assert!(folder.is_dir());
    assert_eq!(dir.names(), ["folder.looma"]);
}

#[test]
fn the_startup_grant_is_handed_out_exactly_once() {
    let dir = TempDir::new("startup");
    let project = dir.path().join("camisa azul.looma");
    std::fs::write(&project, b"{\"project\":1}").unwrap();
    let shared = start_with(Backend::None, Some(project.clone()));

    let first = api(&shared, "GET", "/api/startup", b"");
    assert_eq!(first.status, 200);
    let json = first.json();
    assert_eq!(json.get("name").and_then(Json::as_str), Some("camisa azul.looma"));
    let grant = json.get("grant").and_then(Json::as_str).expect("a grant id").to_string();
    assert_eq!(grant.len(), 32);
    assert_eq!(first.text(), format!(r#"{{"grant":"{grant}","name":"camisa azul.looma"}}"#));

    // Asked again (a reload, or anyone else): nothing.
    for _ in 0..3 {
        let again = api(&shared, "GET", "/api/startup", b"");
        assert_eq!((again.status, again.text().as_str()), (200, "{}"));
    }
    // The grant itself stays good for the run: it reads, and being a project it writes.
    let target = format!("/api/file?grant={grant}");
    assert_eq!(api(&shared, "GET", &target, b"").body, b"{\"project\":1}");
    assert_eq!(api(&shared, "PUT", &target, b"{\"project\":2}").status, 200);
    assert_eq!(std::fs::read(&project).unwrap(), b"{\"project\":2}");
}

#[test]
fn the_startup_grant_goes_to_one_asker_when_many_ask_at_once() {
    let dir = TempDir::new("startup-race");
    let project = dir.path().join("shirt.looma");
    std::fs::write(&project, b"x").unwrap();
    let shared = start_with(Backend::None, Some(project));
    let askers: Vec<_> = (0..16)
        .map(|_| {
            let shared = shared.clone();
            std::thread::spawn(move || api(&shared, "GET", "/api/startup", b"").text())
        })
        .collect();
    let answers: Vec<String> = askers.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(answers.iter().filter(|a| a.contains("\"grant\"")).count(), 1, "{answers:?}");
    assert_eq!(answers.iter().filter(|a| *a == "{}").count(), 15, "{answers:?}");
}

#[test]
fn without_a_project_on_the_command_line_startup_is_empty() {
    let shared = start();
    let reply = api(&shared, "GET", "/api/startup", b"");
    assert_eq!((reply.status, reply.text().as_str()), (200, "{}"));
}

#[test]
fn a_project_on_the_command_line_that_is_not_a_project_is_read_only() {
    let dir = TempDir::new("startup-other");
    let image = dir.path().join("photo.png");
    std::fs::write(&image, b"png").unwrap();
    let shared = start_with(Backend::None, Some(image.clone()));
    let json = api(&shared, "GET", "/api/startup", b"").json();
    let target = format!("/api/file?grant={}", json.get("grant").and_then(Json::as_str).unwrap());
    assert_eq!(api(&shared, "GET", &target, b"").body, b"png");
    assert_eq!(api(&shared, "PUT", &target, b"new").error(), "not-writable");
    assert_eq!(std::fs::read(&image).unwrap(), b"png");
}

// ---------------------------------------------------------------------------------------------
// The wire
// ---------------------------------------------------------------------------------------------

#[test]
fn a_connection_serves_many_requests_also_when_they_arrive_together() {
    let shared = start();
    let dir = TempDir::new("keep-alive");
    let grant = shared.grant_for_test(dir.path().join("a.looma"), true);
    let token = [("X-Looma-Token", shared.token.as_str())];
    let mut client = Client::connect(&shared);
    // One after another.
    for _ in 0..3 {
        client.send(&request(&shared, "GET", "/api/info", &token, b""));
        let reply = client.reply();
        assert_eq!((reply.status, reply.header("connection")), (200, Some("keep-alive")));
    }
    // Five in one write: a body, then requests that must not be taken for more body.
    let mut burst =
        request(&shared, "PUT", &format!("/api/file?grant={grant}"), &token, b"GET / HTTP/1.1\r\n\r\n");
    burst.extend(request(&shared, "GET", &format!("/api/file?grant={grant}"), &token, b""));
    burst.extend(request(&shared, "POST", "/api/alive", &token, b"{}"));
    burst.extend(request(&shared, "GET", "/nothing", &[], b""));
    burst.extend(request(&shared, "GET", "/", &[("Connection", "close")], b""));
    client.send(&burst);
    assert_eq!(client.reply().text(), r#"{"bytes":18}"#);
    assert_eq!(client.reply().body, b"GET / HTTP/1.1\r\n\r\n");
    assert_eq!(client.reply().text(), "{}");
    assert_eq!(client.reply().status, 404);
    let last = client.reply();
    assert_eq!((last.status, last.header("connection")), (200, Some("close")));
    assert!(client.is_closed(), "the server closes when asked to");
}

#[test]
fn a_refused_request_with_a_body_does_not_poison_the_connection() {
    // The body of a request the server refuses must not be read as the next request.
    let shared = start();
    let dir = TempDir::new("refused-body");
    let path = dir.path().join("texture.png");
    std::fs::write(&path, b"original").unwrap();
    let grant = shared.grant_for_test(path.clone(), false);
    let token = [("X-Looma-Token", shared.token.as_str())];
    let hostile = b"GET /api/startup HTTP/1.1\r\nHost: x\r\n\r\n";
    let mut client = Client::connect(&shared);
    for (target, headers, status) in [
        (format!("/api/file?grant={grant}"), &token[..], 403),
        ("/api/file?grant=unknown".to_string(), &token[..], 404),
        ("/api/file?grant=unknown".to_string(), &[][..], 401),
        ("/index.html".to_string(), &[][..], 405),
    ] {
        client.send(&request(&shared, "PUT", &target, headers, hostile));
        let refused = client.reply();
        assert_eq!((refused.status, refused.header("connection")), (status, Some("keep-alive")), "{target}");
        // The next answer on the connection is the answer to the next request, and only that.
        client.send(&request(&shared, "GET", "/api/info", &token, b""));
        let next = client.reply();
        assert_eq!(next.status, 200, "{target}: {next:?}");
        assert!(next.text().starts_with(r#"{"app":"looma""#));
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
}

#[test]
fn a_refused_request_with_a_large_body_is_answered_at_once_and_closed() {
    // Nobody without the token can make the server read 256 MiB: it answers on the head alone.
    let shared = start();
    let mut client = Client::connect(&shared);
    let head = format!(
        "PUT /api/file?grant=x HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 268435456\r\n\r\n",
        shared.port
    );
    client.send(head.as_bytes());
    let reply = client.reply();
    assert_eq!((reply.status, reply.header("connection")), (401, Some("close")));
    assert!(client.is_closed());
}

#[test]
fn a_body_over_the_limit_is_refused_before_it_is_sent() {
    let shared = start();
    let dir = TempDir::new("too-large");
    let path = dir.path().join("big.looma");
    let grant = shared.grant_for_test(path.clone(), true);
    let mut client = Client::connect(&shared);
    let head = format!(
        "PUT /api/file?grant={grant} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Looma-Token: {}\r\nContent-Length: 268435457\r\n\r\n",
        shared.port, shared.token
    );
    client.send(head.as_bytes());
    let reply = client.reply();
    assert_eq!((reply.status, reply.error().as_str()), (413, "too-large"));
    assert_eq!(reply.header("connection"), Some("close"));
    assert_secure(&reply);
    assert!(client.is_closed());
    assert!(!path.exists());
}

#[test]
fn an_oversized_head_gets_431() {
    let shared = start();
    let mut client = Client::connect(&shared);
    let mut head = format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Filler: ", shared.port).into_bytes();
    head.resize(40 * 1024, b'a');
    client.send(&head);
    let reply = client.reply();
    assert_eq!((reply.status, reply.error().as_str()), (431, "head-too-large"));
    assert_eq!(reply.header("connection"), Some("close"));
    assert!(client.is_closed());
}

#[test]
fn chunked_bodies_get_501_and_malformed_requests_400() {
    let shared = start();
    let host = format!("Host: 127.0.0.1:{}\r\n", shared.port);
    let token = format!("X-Looma-Token: {}\r\n", shared.token);
    let raw = |text: String| {
        let mut client = Client::connect(&shared);
        client.send(text.as_bytes());
        let reply = client.reply();
        assert_eq!(reply.header("connection"), Some("close"), "{text:?}");
        assert_secure(&reply);
        assert!(client.is_closed(), "{text:?}");
        reply
    };
    let chunked = raw(format!("PUT /api/file?grant=x HTTP/1.1\r\n{host}{token}Transfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n"));
    assert_eq!((chunked.status, chunked.error().as_str()), (501, "not-implemented"));
    for text in [
        "GARBAGE\r\n\r\n".to_string(),
        format!("GET /\r\n{host}\r\n"),
        format!("GET / HTTP/1.1\r\n{host}Broken header\r\n\r\n"),
        format!("GET / HTTP/1.1\r\n{host}{host}\r\n"),
        format!("POST /api/alive HTTP/1.1\r\n{host}{token}Content-Length: two\r\n\r\n"),
        format!("POST /api/alive HTTP/1.1\r\n{host}{token}Content-Length: 1\r\nContent-Length: 2\r\n\r\n"),
        format!("GET http://127.0.0.1:{}/ HTTP/1.1\r\n{host}\r\n", shared.port),
    ] {
        assert_eq!(raw(text.clone()).status, 400, "{text:?}");
    }
    assert_eq!(raw(format!("GET / HTTP/2.0\r\n{host}\r\n")).status, 505);
}

#[test]
fn a_write_needs_a_length_and_a_whole_body() {
    let shared = start();
    let dir = TempDir::new("partial");
    let path = dir.path().join("shirt.looma");
    std::fs::write(&path, b"the old project").unwrap();
    let grant = shared.grant_for_test(path.clone(), true);
    let head = |length: Option<u32>| {
        let length = length.map(|n| format!("Content-Length: {n}\r\n")).unwrap_or_default();
        format!(
            "PUT /api/file?grant={grant} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Looma-Token: {}\r\n{length}\r\n",
            shared.port, shared.token
        )
    };

    // No length: that is not "write nothing", it is a client that did not say.
    let mut client = Client::connect(&shared);
    client.send(head(None).as_bytes());
    let reply = client.reply();
    assert_eq!((reply.status, reply.error().as_str()), (411, "length-required"));
    assert_eq!(std::fs::read(&path).unwrap(), b"the old project");

    // A body that stops half way (the page was closed during a save): the old file stays whole.
    let mut client = Client::connect(&shared);
    client.send(head(Some(1000)).as_bytes());
    client.send(b"only this much");
    client.stream.shutdown(std::net::Shutdown::Write).unwrap();
    let reply = client.reply();
    assert_eq!((reply.status, reply.error().as_str()), (500, "write-failed"));
    assert_eq!(std::fs::read(&path).unwrap(), b"the old project");
    assert_eq!(dir.names(), ["shirt.looma"], "no half-written neighbour is left");
}

#[test]
fn a_client_that_asks_first_is_told_to_continue() {
    let shared = start();
    let dir = TempDir::new("continue");
    let path = dir.path().join("shirt.looma");
    let grant = shared.grant_for_test(path.clone(), true);
    let head = |grant: &str| {
        format!(
            "PUT /api/file?grant={grant} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Looma-Token: {}\r\n\
             Expect: 100-continue\r\nContent-Length: 5\r\n\r\n",
            shared.port, shared.token
        )
    };
    let mut client = Client::connect(&shared);
    // Only the head; the body waits for the go-ahead.
    client.send(head(&grant).as_bytes());
    assert_eq!(client.reply().status, 100);
    client.send(b"hello");
    assert_eq!(client.reply().text(), r#"{"bytes":5}"#);
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");

    // Refused: the final answer comes instead of the go-ahead, and the body is never sent.
    let mut client = Client::connect(&shared);
    client.send(head("unknown").as_bytes());
    let refused = client.reply();
    assert_eq!((refused.status, refused.header("connection")), (404, Some("close")));
}

#[test]
fn connections_over_the_limit_are_turned_away_and_room_comes_back() {
    let shared = start();
    // 64 connections that each proved they are being served (so each has its thread).
    let mut held: Vec<Client> = (0..64)
        .map(|_| {
            let mut client = Client::connect(&shared);
            client.send(&request(&shared, "GET", "/nothing", &[], b""));
            assert_eq!(client.reply().status, 404);
            client
        })
        .collect();
    let mut extra = Client::connect(&shared);
    let reply = extra.reply();
    assert_eq!((reply.status, reply.error().as_str()), (503, "busy"));
    assert_eq!(reply.header("connection"), Some("close"));
    // The held ones still work.
    held[0].send(&request(&shared, "GET", "/nothing", &[], b""));
    assert_eq!(held[0].reply().status, 404);
    // Close them, and the server takes new ones again.
    drop(held);
    let served = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        let mut client = Client::connect(&shared);
        client.send(&request(&shared, "GET", "/nothing", &[], b""));
        client.reply().status == 404
    });
    assert!(served, "the server never recovered from being full");
}

// ---------------------------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------------------------

#[test]
fn without_a_dialog_program_the_dialog_requests_say_so() {
    let shared = start();
    for path in ["/api/dialog/open", "/api/dialog/save"] {
        let reply = api(&shared, "POST", path, br#"{"extensions":["looma"]}"#);
        assert_eq!((reply.status, reply.error().as_str()), (501, "no-dialog"), "{path}");
        // The connection survives: the page goes on to its fallback.
        assert_eq!(reply.header("connection"), Some("keep-alive"));
    }
}

/// A stand-in for `zenity`: a shell script that answers as told.
#[cfg(unix)]
fn fake_zenity(dir: &TempDir, name: &str, script: &str) -> Backend {
    Backend::Zenity(crate::testing::script(dir, name, script))
}

#[cfg(unix)]
#[test]
fn an_open_dialog_grants_the_chosen_file_for_reading() {
    let dir = TempDir::new("dialog-open");
    let project = dir.path().join("camisa.looma");
    let image = dir.path().join("foto.png");
    std::fs::write(&project, b"project").unwrap();
    std::fs::write(&image, b"image").unwrap();

    let shared = start_with(fake_zenity(&dir, "zenity", &format!("echo '{}'", image.display())), None);
    let reply = api(&shared, "POST", "/api/dialog/open", br#"{"extensions":["png"]}"#);
    assert_eq!(reply.status, 200, "{reply:?}");
    let json = reply.json();
    assert_eq!(json.get("name").and_then(Json::as_str), Some("foto.png"));
    let target = format!("/api/file?grant={}", json.get("grant").and_then(Json::as_str).unwrap());
    assert_eq!(api(&shared, "GET", &target, b"").body, b"image");
    assert_eq!(api(&shared, "PUT", &target, b"new").error(), "not-writable");
    assert_eq!(std::fs::read(&image).unwrap(), b"image");

    // An opened project is the one thing an open dialog lets the page write.
    let shared = start_with(fake_zenity(&dir, "zenity2", &format!("echo '{}'", project.display())), None);
    let json = api(&shared, "POST", "/api/dialog/open", b"").json();
    let target = format!("/api/file?grant={}", json.get("grant").and_then(Json::as_str).unwrap());
    assert_eq!(api(&shared, "PUT", &target, b"saved").status, 200);
    assert_eq!(std::fs::read(&project).unwrap(), b"saved");
}

#[cfg(unix)]
#[test]
fn a_save_dialog_grants_the_chosen_file_for_writing() {
    let dir = TempDir::new("dialog-save");
    let record = dir.path().join("arguments");
    let script =
        format!("printf '%s\\n' \"$@\" > '{}'\necho '{}/dibujo'", record.display(), dir.path().display());
    let shared = start_with(fake_zenity(&dir, "zenity", &script), None);
    let body = br#"{"suggested":"../../etc/dibujo.svg","extensions":["svg"]}"#;
    let reply = api(&shared, "POST", "/api/dialog/save", body);
    assert_eq!(reply.status, 200, "{reply:?}");
    let json = reply.json();
    // Typed without an extension: it gets the one asked for.
    assert_eq!(json.get("name").and_then(Json::as_str), Some("dibujo.svg"));
    let target = format!("/api/file?grant={}", json.get("grant").and_then(Json::as_str).unwrap());
    assert_eq!(api(&shared, "PUT", &target, b"<svg/>").text(), r#"{"bytes":6}"#);
    assert_eq!(std::fs::read(dir.path().join("dibujo.svg")).unwrap(), b"<svg/>");
    assert_eq!(api(&shared, "GET", &target, b"").body, b"<svg/>");

    // The suggested name reached the dialog as a bare name in a folder, not as a path.
    let arguments = std::fs::read_to_string(&record).unwrap();
    let filename = arguments.lines().find(|l| l.starts_with("--filename=")).expect("a suggested name");
    assert!(filename.ends_with("etcdibujo.svg") && !filename.contains(".."), "{filename}");
    assert!(arguments.contains("--save\n") && arguments.contains("| *.svg *.SVG\n"), "{arguments}");
}

#[cfg(unix)]
#[test]
fn a_cancelled_dialog_says_cancelled_and_grants_nothing() {
    let dir = TempDir::new("dialog-cancel");
    let shared = start_with(fake_zenity(&dir, "zenity", "exit 1"), None);
    for path in ["/api/dialog/open", "/api/dialog/save"] {
        let reply = api(&shared, "POST", path, br#"{"extensions":["looma"]}"#);
        assert_eq!((reply.status, reply.text().as_str()), (200, r#"{"cancelled":true}"#), "{path}");
    }
    // A dialog program that breaks is an error, not a cancellation.
    let broken = start_with(fake_zenity(&dir, "broken", "exit 7"), None);
    let reply = api(&broken, "POST", "/api/dialog/open", b"{}");
    assert_eq!((reply.status, reply.error().as_str()), (500, "dialog-failed"));
}

#[cfg(unix)]
#[test]
fn dialog_options_are_checked_before_any_dialog_shows() {
    let dir = TempDir::new("dialog-options");
    let shown = dir.path().join("shown");
    let script = format!("touch '{}'\necho '{}/x.looma'", shown.display(), dir.path().display());
    let shared = start_with(fake_zenity(&dir, "zenity", &script), None);
    for (path, body, status, code) in [
        ("/api/dialog/open", &br#"{"extensions":["../x"]}"#[..], 400, "bad-request"),
        ("/api/dialog/open", br#"{"extensions":["PNG"]}"#, 400, "bad-request"),
        ("/api/dialog/open", br#"{"extensions":"png"}"#, 400, "bad-request"),
        ("/api/dialog/open", br#"["png"]"#, 400, "bad-request"),
        ("/api/dialog/open", b"not json", 400, "bad-request"),
        ("/api/dialog/open", b"\xff\xfe", 400, "bad-request"),
        ("/api/dialog/save", br#"{"suggested":7}"#, 400, "bad-request"),
        // The shell writes five kinds of file; it does not ask where to save any other.
        ("/api/dialog/save", br#"{"extensions":["exe"]}"#, 403, "extension-refused"),
        ("/api/dialog/save", br#"{"extensions":["png","sh"]}"#, 403, "extension-refused"),
    ] {
        let reply = api(&shared, "POST", path, body);
        assert_eq!(
            (reply.status, reply.error().as_str()),
            (status, code),
            "{}",
            String::from_utf8_lossy(body)
        );
    }
    let large = format!(r#"{{"suggested":"{}"}}"#, "x".repeat(70_000));
    assert_eq!(api(&shared, "POST", "/api/dialog/save", large.as_bytes()).status, 413);
    assert!(!shown.exists(), "no dialog was shown for a refused request");

    // With no extensions asked for, a name the shell does not write is refused after the fact.
    let odd =
        start_with(fake_zenity(&dir, "odd", &format!("echo '{}/notes.txt'", dir.path().display())), None);
    let reply = api(&odd, "POST", "/api/dialog/save", b"{}");
    assert_eq!((reply.status, reply.error().as_str()), (403, "extension-refused"));
    // While opening any file is the person's choice.
    std::fs::write(dir.path().join("notes.txt"), b"notes").unwrap();
    assert_eq!(api(&odd, "POST", "/api/dialog/open", b"{}").status, 200);
}

#[cfg(unix)]
#[test]
fn a_dialog_blocks_its_own_request_and_nothing_else() {
    let dir = TempDir::new("dialog-blocking");
    let gate = dir.path().join("gate");
    let chosen = dir.path().join("x.looma");
    std::fs::write(&chosen, b"x").unwrap();
    // The "dialog" stays open until the test creates the gate file.
    let script =
        format!("while [ ! -e '{}' ]; do sleep 0.02; done\necho '{}'", gate.display(), chosen.display());
    let shared = start_with(fake_zenity(&dir, "zenity", &script), None);

    let for_dialog = shared.clone();
    let waiting = std::thread::spawn(move || api(&for_dialog, "POST", "/api/dialog/open", b"{}"));
    let opened = (0..500).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        shared.dialog_is_open()
    });
    assert!(opened, "the dialog never opened");

    // Meanwhile the server answers everything else, the heartbeat first of all.
    assert_eq!(api(&shared, "POST", "/api/alive", b"").status, 200);
    assert_eq!(ask(&shared, "GET", "/", &[], b"").status, 200);
    // A second dialog does not pile up behind the first.
    let second = api(&shared, "POST", "/api/dialog/save", b"{}");
    assert_eq!((second.status, second.error().as_str()), (409, "dialog-busy"));

    std::fs::write(&gate, b"").unwrap();
    let reply = waiting.join().unwrap();
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.json().get("name").and_then(Json::as_str), Some("x.looma"));
    assert!(!shared.dialog_is_open());
}

#[cfg(unix)]
#[test]
fn the_next_dialog_opens_where_the_last_file_was() {
    let dir = TempDir::new("dialog-folder");
    let folder = dir.path().join("Diseños");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.looma"), b"a").unwrap();
    let record = dir.path().join("arguments");
    let script =
        format!("printf '%s\\n' \"$@\" > '{}'\necho '{}/a.looma'", record.display(), folder.display());
    let shared = start_with(fake_zenity(&dir, "zenity", &script), None);
    assert_eq!(api(&shared, "POST", "/api/dialog/open", b"{}").status, 200);
    assert_eq!(api(&shared, "POST", "/api/dialog/open", b"{}").status, 200);
    let arguments = std::fs::read_to_string(&record).unwrap();
    assert!(arguments.contains(&format!("--filename={}/\n", folder.display())), "{arguments}");

    // A project named on the command line sets the first folder.
    let started = start_with(fake_zenity(&dir, "zenity2", &script), Some(folder.join("a.looma")));
    assert_eq!(api(&started, "POST", "/api/dialog/save", br#"{"suggested":"b.looma"}"#).status, 200);
    let arguments = std::fs::read_to_string(&record).unwrap();
    assert!(arguments.contains(&format!("--filename={}/b.looma\n", folder.display())), "{arguments}");
}

// ---------------------------------------------------------------------------------------------
// The address
// ---------------------------------------------------------------------------------------------

#[test]
fn the_address_carries_the_token_in_its_fragment() {
    let shared = start();
    assert_eq!(shared.url(), format!("http://127.0.0.1:{}/#token={}", shared.port, shared.token));
    assert_eq!(shared.token.len(), 32);
    assert!(shared.token.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    // Each run has a token of its own.
    assert_ne!(start().token, shared.token);
}

#[test]
fn a_port_that_is_taken_is_an_error_not_a_surprise() {
    let shared = start();
    let update = shared.update.clone();
    let config =
        Config { port: shared.port, dialogs: Backend::None, startup: None, log: Log::none(), update };
    let taken = server::start(config);
    assert!(taken.is_err());
}
