//! The local server: the interface's files, and the few things a web page cannot do alone.
//!
//! It listens on the loopback interface only, and still trusts nobody by default. Other
//! programs of the machine can connect, and so can any web page open in any browser (by asking
//! for `http://127.0.0.1:<port>/`). Three checks keep them out, in this order:
//!
//! - `Host` must name this server. A page that reached the port through a DNS name of its own
//!   (DNS rebinding) sends that name, and gets 421.
//! - `Origin`, when a browser sends one for an `/api/` request, must be this server: 403.
//! - `/api/` needs the run's token, which only the page the shell opened has: 401.
//!
//! No CORS header is ever sent, so a foreign page cannot read an answer either.

use crate::dialogs::{self, Backend};
use crate::grants::{self, Grants, Refusal};
use crate::http::{self, Body, Head, Payload, Response, MAX_BODY};
use crate::log::Log;
use crate::update::Updater;
use cc_core::json::Json;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// One thread serves one connection; a browser opens six at most.
const MAX_CONNECTIONS: usize = 64;
/// A connection with nothing to say is closed after this long.
const IDLE: Duration = Duration::from_secs(60);
/// A client that stops reading its answer is given up on after this long.
const WRITE_PATIENCE: Duration = Duration::from_secs(30);
/// A JSON request (a dialog's options) has no reason to be large.
const MAX_JSON: u64 = 64 * 1024;
/// An unread body up to this size is read and dropped to keep the connection; a larger one
/// costs the connection instead.
const MAX_DISCARD: u64 = 64 * 1024;

/// What the server is started with.
pub struct Config {
    /// 0 lets the system choose.
    pub port: u16,
    pub dialogs: Backend,
    /// A project named on the command line, already resolved to a full path.
    pub startup: Option<PathBuf>,
    pub log: Log,
    pub update: Arc<Updater>,
}

/// What every connection shares.
pub struct Shared {
    pub port: u16,
    pub token: String,
    pub log: Log,
    pub update: Arc<Updater>,
    dialogs: Backend,
    grants: Grants,
    /// The grant of the command-line project, until the page asks for it.
    startup: Mutex<Option<String>>,
    /// The folder of the file chosen last, where the next dialog opens.
    folder: Mutex<Option<PathBuf>>,
    /// Held while a dialog is on screen: one at a time.
    dialog_open: Mutex<()>,
    last_alive: Mutex<Option<Instant>>,
    connections: AtomicUsize,
    /// Set when the shell is closing, so that open dialogs close with it.
    pub closing: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock only says that another thread panicked; what it guards is still whole.
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    /// The address the page is opened at. The token rides in the fragment, which a browser
    /// keeps to itself: it is in no request, no log and no `Referer`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/#token={}", self.port, self.token)
    }

    /// When the page last said it was alive.
    pub fn last_alive(&self) -> Option<Instant> {
        *lock(&self.last_alive)
    }

    /// True while a dialog is on screen.
    pub fn dialog_is_open(&self) -> bool {
        self.dialog_open.try_lock().is_err()
    }

    /// Grants a file as a dialog would, for tests that cannot click through one.
    #[cfg(test)]
    pub fn grant_for_test(&self, path: PathBuf, writable: bool) -> String {
        self.grants.add(path, writable)
    }
}

/// Binds the port and starts serving on a thread of its own.
pub fn start(config: Config) -> io::Result<Arc<Shared>> {
    // The loopback address by number: `localhost` could resolve to anything.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).inspect_err(|e| {
        config.log.error(&format!("cannot serve on 127.0.0.1:{}: {e}", config.port));
    })?;
    let port = listener.local_addr()?.port();
    let grants = Grants::default();
    let folder = config.startup.as_ref().and_then(|p| p.parent().map(PathBuf::from));
    // Like a file from an open dialog: readable, and writable for being a project.
    let startup = config.startup.map(|path| grants.add(path, false));
    let shared = Arc::new(Shared {
        port,
        token: crate::secret::random_hex(),
        log: config.log,
        update: config.update,
        dialogs: config.dialogs,
        grants,
        startup: Mutex::new(startup),
        folder: Mutex::new(folder),
        dialog_open: Mutex::new(()),
        last_alive: Mutex::new(None),
        connections: AtomicUsize::new(0),
        closing: AtomicBool::new(false),
    });
    let for_thread = shared.clone();
    std::thread::Builder::new().name("accept".into()).spawn(move || accept(listener, for_thread))?;
    Ok(shared)
}

/// Counts a connection for as long as its thread lives.
struct Counted(Arc<Shared>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::SeqCst);
    }
}

fn accept(listener: TcpListener, shared: Arc<Shared>) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Out of file descriptors, most likely: wait for some to come back.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if shared.connections.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            shared.connections.fetch_sub(1, Ordering::SeqCst);
            refuse_busy(&stream);
            continue;
        }
        let counted = Counted(shared.clone());
        let spawned = std::thread::Builder::new().name("connection".into()).spawn(move || {
            // The whole guard moves in, so the count drops when this thread ends and not before.
            let counted = counted;
            serve(&counted.0, &stream);
        });
        if let Err(e) = spawned {
            // The closure was dropped with its count and its stream; the client sees a close.
            shared.log.line(&format!("cannot start a thread for a connection: {e}"));
        }
    }
}

/// Answers a connection over the limit without giving it a thread.
fn refuse_busy(stream: &TcpStream) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let response = Response::error(503, "busy", "Too many connections are open.").closing();
    let _ = http::write_response(&mut &*stream, response, false, false);
}

/// Serves the requests of one connection, one after another, until it closes.
fn serve(shared: &Shared, stream: &TcpStream) {
    let _ = stream.set_read_timeout(Some(IDLE));
    let _ = stream.set_write_timeout(Some(WRITE_PATIENCE));
    // Answers are small and complete; waiting to batch them only adds delay.
    let _ = stream.set_nodelay(true);
    let mut reader = stream;
    let mut pending = Vec::new();
    loop {
        let head = match http::read_head(&mut reader, &mut pending) {
            Ok(Some(head)) => head,
            Ok(None) => return,
            Err(e) => {
                let _ = http::write_response(&mut &*stream, e.into(), false, false);
                linger(stream);
                return;
            }
        };
        let mut body = Body::new(&mut reader, &mut pending, head.content_length);
        let response = respond(shared, &head, &mut body, stream);

        let mut keep_alive = head.keep_alive && !response.close;
        if keep_alive && body.remaining() > 0 {
            // The handler did not want the body (the request was refused). A small one is read
            // away so the next request starts clean; a client still waiting for "100 Continue"
            // has not sent it and never will.
            let small = body.remaining() <= MAX_DISCARD && !head.expects_continue;
            keep_alive = small && io::copy(&mut body, &mut io::sink()).is_ok();
        }
        let unread = body.remaining() > 0;
        let head_only = head.method == "HEAD";
        if http::write_response(&mut &*stream, response, head_only, keep_alive).is_err() {
            return;
        }
        if !keep_alive {
            if unread {
                linger(stream);
            }
            return;
        }
    }
}

/// Closes a connection whose client may still be sending: says the answer is over, then reads
/// for a moment what keeps coming. Closing at once with unread bytes would reset the connection
/// and could take the answer with it before the client has read it.
fn linger(stream: &TcpStream) {
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let mut reader = stream;
    let mut buffer = [0u8; 8192];
    let mut total = 0usize;
    while total < 4 * 1024 * 1024 {
        match reader.read(&mut buffer) {
            Ok(n) if n > 0 => total += n,
            _ => break,
        }
    }
}

/// `host` names this server: `127.0.0.1:<port>` or `localhost:<port>`.
fn is_this_server(host: &str, port: u16) -> bool {
    ["127.0.0.1", "localhost"].iter().any(|name| {
        host.eq_ignore_ascii_case(&format!("{name}:{port}"))
            // A browser leaves the port out when it is the default one.
            || (port == 80 && host.eq_ignore_ascii_case(name))
    })
}

/// `origin` is this server. Browsers send `null` for pages without an origin (a local file, a
/// sandboxed frame), and that is as foreign as any other site.
fn is_this_origin(origin: &str, port: u16) -> bool {
    origin.strip_prefix("http://").is_some_and(|host| is_this_server(host, port))
}

fn respond(shared: &Shared, head: &Head, body: &mut Body<&TcpStream>, stream: &TcpStream) -> Response {
    if !head.header("host").is_some_and(|host| is_this_server(host, shared.port)) {
        return Response::error(421, "wrong-host", "This server answers only as 127.0.0.1 or localhost.");
    }
    if head.path == "/api" || head.path.starts_with("/api/") {
        api(shared, head, body, stream)
    } else {
        static_file(head)
    }
}

fn static_file(head: &Head) -> Response {
    if head.method != "GET" && head.method != "HEAD" {
        return method_not_allowed("GET, HEAD");
    }
    let path = if head.path == "/" { "/index.html" } else { head.path.as_str() };
    match crate::assets::find(path) {
        Some((content_type, bytes)) => Response::new(200, content_type, Payload::Static(bytes))
            .with("Cache-Control", crate::assets::cache_control(path)),
        None => Response::error(404, "not-found", "There is no such file."),
    }
}

fn method_not_allowed(allowed: &'static str) -> Response {
    Response::error(405, "method-not-allowed", "This address does not take that method.")
        .with("Allow", allowed)
}

fn api(shared: &Shared, head: &Head, body: &mut Body<&TcpStream>, stream: &TcpStream) -> Response {
    if !head.header("origin").is_none_or(|origin| is_this_origin(origin, shared.port)) {
        return Response::error(403, "foreign-origin", "Requests from other sites are refused.");
    }
    // Before the route is even looked at: without the token, nothing here answers.
    let token = head.header("x-looma-token").unwrap_or("");
    if !crate::secret::same(token, &shared.token) {
        return Response::error(401, "unauthorized", "The X-Looma-Token header is missing or wrong.");
    }
    let allowed = match head.path.as_str() {
        "/api/info" | "/api/startup" | "/api/update" => "GET",
        "/api/update/check"
        | "/api/update/install"
        | "/api/update/cancel"
        | "/api/update/restart"
        | "/api/update/settings" => "POST",
        "/api/alive" | "/api/dialog/open" | "/api/dialog/save" => "POST",
        "/api/file" => "GET, PUT",
        _ => return Response::error(404, "not-found", "There is no such request."),
    };
    match (head.method.as_str(), head.path.as_str()) {
        ("GET", "/api/info") => Response::json(
            200,
            &Json::obj()
                .with("app", Json::str("looma"))
                .with("version", Json::str(cc_engine::VERSION))
                .with("platform", Json::str(std::env::consts::OS))
                .with("dialogs", Json::Bool(shared.dialogs.available())),
        ),
        ("GET", "/api/startup") => {
            // `take`: the project named on the command line is opened once, not again on reload.
            let grant = lock(&shared.startup).take();
            Response::json(200, &grant.map_or(Json::obj(), |id| granted(shared, &id)))
        }
        ("POST", "/api/alive") => {
            *lock(&shared.last_alive) = Some(Instant::now());
            Response::json(200, &Json::obj())
        }
        ("POST", "/api/dialog/open") => dialog(shared, head, body, stream, false),
        ("POST", "/api/dialog/save") => dialog(shared, head, body, stream, true),
        ("GET", "/api/file") => read_file(shared, head),
        ("PUT", "/api/file") => write_file(shared, head, body, stream),
        ("GET", "/api/update") => Response::json(200, &shared.update.status()),
        ("POST", path) if path.starts_with("/api/update/") => update(shared, head, body, stream),
        _ => method_not_allowed(allowed),
    }
}

/// The requests about updates (`docs/HOST.md`, "Updates"). All but a check answer with the status.
fn update(shared: &Shared, head: &Head, body: &mut Body<&TcpStream>, stream: &TcpStream) -> Response {
    let options = match json_body(head, body, stream) {
        Ok(options) => options,
        Err(response) => return response,
    };
    let text = |key: &str| options.get(key).and_then(Json::as_str);
    match head.path.as_str() {
        "/api/update/check" => {
            let quiet = options.get("quiet").and_then(Json::as_bool).unwrap_or(false);
            return Response::json(200, &shared.update.check(quiet));
        }
        "/api/update/install" => shared.update.install(text("version").unwrap_or("")),
        "/api/update/cancel" => shared.update.cancel(),
        "/api/update/restart" => {
            // The project is named by its grant, like every file: only one the person chose.
            let grant = text("grant").and_then(|id| shared.grants.get(id));
            let is_project = |path: &PathBuf| grants::extension(path).as_deref() == Some("looma");
            if !shared.update.restart(grant.map(|g| g.path).filter(is_project)) {
                return Response::error(409, "not-restartable", "There is no new version to restart into.");
            }
        }
        _ => {
            let Some(auto) = options.get("auto").and_then(Json::as_bool) else {
                return Response::error(400, "bad-request", "'auto' must be true or false.");
            };
            shared.update.set_auto(auto);
        }
    }
    Response::json(200, &shared.update.status())
}

/// `{"grant":"<id>","name":"shirt.looma"}`.
fn granted(shared: &Shared, id: &str) -> Json {
    let name = shared.grants.get(id).map(|g| g.name()).unwrap_or_default();
    Json::obj().with("grant", Json::str(id)).with("name", Json::str(name))
}

/// Tells a client that asked first (`Expect: 100-continue`) to go ahead and send the body.
fn invite_body(head: &Head, stream: &TcpStream) {
    if head.expects_continue {
        let mut out = stream;
        let _ = out.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }
}

/// Reads a small JSON object from the body. No body at all reads as `{}`.
fn json_body(head: &Head, body: &mut Body<&TcpStream>, stream: &TcpStream) -> Result<Json, Response> {
    if head.content_length > MAX_JSON {
        return Err(Response::error(413, "too-large", "The options of a request are at most 64 KiB."));
    }
    invite_body(head, stream);
    let bytes = body
        .read_all()
        .map_err(|_| Response::error(400, "bad-request", "The body did not arrive.").closing())?;
    if bytes.is_empty() {
        return Ok(Json::obj());
    }
    let bad = |message: &str| Response::error(400, "bad-request", message);
    let text = std::str::from_utf8(&bytes).map_err(|_| bad("The body is not UTF-8."))?;
    let json = Json::parse(text).map_err(|e| bad(&format!("The body is not JSON: {e}.")))?;
    if json.as_object().is_none() {
        return Err(bad("The body must be a JSON object."));
    }
    Ok(json)
}

fn dialog(
    shared: &Shared,
    head: &Head,
    body: &mut Body<&TcpStream>,
    stream: &TcpStream,
    save: bool,
) -> Response {
    if !shared.dialogs.available() {
        return Response::error(
            501,
            "no-dialog",
            "This system has no dialog program; use the browser's own file picker.",
        );
    }
    let options = match json_body(head, body, stream) {
        Ok(options) => options,
        Err(response) => return response,
    };
    let extensions = match dialogs::extensions_of(&options) {
        Ok(extensions) => extensions,
        Err(message) => return Response::error(400, "bad-request", &format!("{message}.")),
    };
    // Asking where to save something that will then be refused would only waste the person's time.
    if save && !extensions.iter().all(|e| grants::is_writable_extension(e)) {
        return extension_refused();
    }
    let suggested = match options.get("suggested") {
        None | Some(Json::Null) => None,
        Some(Json::Str(name)) => dialogs::clean_name(name),
        Some(_) => return Response::error(400, "bad-request", "'suggested' must be text."),
    };
    // One dialog at a time: a second request does not queue up behind the first.
    let Ok(_open) = shared.dialog_open.try_lock() else {
        return Response::error(409, "dialog-busy", "A dialog is already open.");
    };
    let folder = lock(&shared.folder).clone().or_else(crate::system::home);
    let request = dialogs::Request {
        save,
        extensions: &extensions,
        suggested: suggested.as_deref().filter(|_| save),
        directory: folder.as_deref(),
    };
    let chosen = match shared.dialogs.show(&request, &shared.closing) {
        Ok(Some(path)) => path,
        Ok(None) => return Response::json(200, &Json::obj().with("cancelled", Json::Bool(true))),
        Err(message) => {
            shared.log.line(&format!("dialog failed: {message}"));
            return Response::error(500, "dialog-failed", "The file dialog could not be shown.");
        }
    };
    let path = match grants::resolve(&chosen) {
        Ok(path) => path,
        Err(e) => {
            shared.log.line(&format!("cannot resolve {}: {e}", chosen.display()));
            return Response::error(500, "dialog-failed", "The chosen file could not be found.");
        }
    };
    // With no extensions asked for, the person may have typed any name.
    if save && !grants::extension(&path).is_some_and(|e| grants::is_writable_extension(&e)) {
        return extension_refused();
    }
    *lock(&shared.folder) = path.parent().map(PathBuf::from);
    let id = shared.grants.add(path, save);
    Response::json(200, &granted(shared, &id))
}

fn extension_refused() -> Response {
    let list = grants::WRITABLE_EXTENSIONS.join(", ");
    Response::error(403, "extension-refused", &format!("Only these kinds of file are written: {list}."))
}

/// The grant a `/api/file` request names, or the answer that says what is wrong with it.
fn grant_of(shared: &Shared, head: &Head) -> Result<grants::Grant, Response> {
    let id = head
        .query_value("grant")
        .ok_or_else(|| Response::error(400, "bad-request", "Which file? The address needs '?grant=<id>'."))?;
    shared.grants.get(&id).ok_or_else(|| {
        Response::error(404, "unknown-grant", "No file was granted under that id in this run.")
    })
}

fn read_file(shared: &Shared, head: &Head) -> Response {
    let grant = match grant_of(shared, head) {
        Ok(grant) => grant,
        Err(response) => return response,
    };
    let opened = std::fs::File::open(&grant.path).and_then(|file| file.metadata().map(|meta| (file, meta)));
    match opened {
        Ok((file, meta)) if meta.is_file() => {
            if meta.len() > MAX_BODY {
                return Response::error(413, "too-large", "The file is larger than 256 MiB.");
            }
            Response::new(200, "application/octet-stream", Payload::File(file, meta.len()))
                .with("Cache-Control", "no-store")
        }
        Ok(_) => Response::error(404, "not-found", "That is not a file."),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Response::error(404, "not-found", "The file does not exist.")
        }
        Err(e) => {
            shared.log.line(&format!("cannot read {}: {e}", grant.path.display()));
            Response::error(500, "read-failed", &format!("The file could not be read: {e}."))
        }
    }
}

fn write_file(shared: &Shared, head: &Head, body: &mut Body<&TcpStream>, stream: &TcpStream) -> Response {
    let grant = match grant_of(shared, head) {
        Ok(grant) => grant,
        Err(response) => return response,
    };
    match grant.may_write() {
        Ok(()) => {}
        Err(Refusal::Extension) => return extension_refused(),
        Err(Refusal::ReadOnly) => {
            return Response::error(
                403,
                "not-writable",
                "That file was opened, not saved: it can be read only.",
            );
        }
    }
    // A request without a length has a length of zero, and would empty the file: a client
    // that means to write must say how much.
    if head.header("content-length").is_none() {
        return Response::error(411, "length-required", "A write needs a Content-Length.");
    }
    invite_body(head, stream);
    match grants::write_through_neighbour(&grant.path, body, head.content_length) {
        Ok(bytes) => Response::json(200, &Json::obj().with("bytes", Json::Num(bytes as f64))),
        Err(e) => {
            shared.log.line(&format!("cannot write {}: {e}", grant.path.display()));
            // If the body stopped half way the connection is of no more use.
            Response::error(500, "write-failed", &format!("The file could not be written: {e}.")).closing()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_loopback_names_with_this_port_are_this_server() {
        assert!(is_this_server("127.0.0.1:8123", 8123));
        assert!(is_this_server("localhost:8123", 8123));
        assert!(is_this_server("LOCALHOST:8123", 8123));
        for foreign in [
            "",
            "127.0.0.1",
            "localhost",
            "127.0.0.1:8124",
            "127.0.0.1:08123",
            "127.0.0.1:8123 ",
            "127.0.0.1:8123:8123",
            "127.0.0.2:8123",
            "127.1:8123",
            "[::1]:8123",
            "0.0.0.0:8123",
            "evil.example:8123",
            "localhost.evil.example:8123",
            "127.0.0.1.evil.example:8123",
            "evil.example",
            "localhost:8123.evil.example",
            "user@127.0.0.1:8123",
            "127.0.0.1:8123/",
        ] {
            assert!(!is_this_server(foreign, 8123), "{foreign:?}");
        }
        // The default port may be left out, and only that one.
        assert!(is_this_server("127.0.0.1", 80));
        assert!(is_this_server("localhost:80", 80));
        assert!(!is_this_server("localhost", 8080));
    }

    #[test]
    fn only_this_server_is_its_own_origin() {
        assert!(is_this_origin("http://127.0.0.1:8123", 8123));
        assert!(is_this_origin("http://localhost:8123", 8123));
        for foreign in [
            "",
            "null",
            "https://127.0.0.1:8123",
            "http://127.0.0.1:9999",
            "http://127.0.0.1",
            "http://evil.example",
            "http://evil.example:8123",
            "http://127.0.0.1:8123.evil.example",
            "http://127.0.0.1:8123/",
            "127.0.0.1:8123",
            "file://",
            "chrome-extension://abcdefgh",
        ] {
            assert!(!is_this_origin(foreign, 8123), "{foreign:?}");
        }
    }
}
