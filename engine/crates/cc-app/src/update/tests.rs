//! Updating as it happens, over real sockets: a local server stands in for GitHub, the system's
//! `curl` does the downloading, and a folder of small scripts is the copy of Looma that updates
//! itself. Adapted from Repackshot (`engine/crates/rt-app/tests/update.rs`, same owner and licence).
//!
//! The "program" of a package is a shell script, so these tests run on Unix. Both kinds of package
//! are used there; what is particular to Windows (moving a program that runs) is not covered.

use super::*;
use crate::dialogs::Backend;
use crate::log::Log;
use crate::server::{self, Shared};
use crate::testing::TempDir;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64};

// ---------------------------------------------------------------------------------------------
// A stand-in for GitHub

#[derive(Default)]
struct Site {
    /// Path to (status, body).
    files: Mutex<HashMap<String, (u16, Vec<u8>)>>,
    /// Every request: its path and its Range header.
    asked: Mutex<Vec<(String, Option<String>)>>,
    /// The raw head of the last request.
    last_head: Mutex<String>,
    /// Milliseconds between two pieces of 32 KiB.
    slow: AtomicU64,
    /// Cut the next download of a package half way.
    cut: AtomicBool,
}

fn serve_site() -> (Arc<Site>, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let site = Arc::new(Site::default());
    let for_thread = site.clone();
    // The thread ends with the test process; each test has a site of its own.
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let site = for_thread.clone();
            std::thread::spawn(move || answer(&site, stream));
        }
    });
    (site, port)
}

fn answer(site: &Site, mut stream: TcpStream) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let head = String::from_utf8(head).unwrap();
    let path = head.split(' ').nth(1).unwrap().to_string();
    let range = head
        .lines()
        .find_map(|l| l.strip_prefix("Range: bytes="))
        .map(|r| r.trim_end_matches('-').to_string());
    site.asked.lock().unwrap().push((path.clone(), range.clone()));
    *site.last_head.lock().unwrap() = head;
    let Some((status, body)) = site.files.lock().unwrap().get(&path).cloned() else {
        let _ =
            stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        return;
    };
    let from: usize = range.map_or(0, |r| r.parse().unwrap());
    let status = if from > 0 { 206 } else { status };
    let range = format!("Content-Range: bytes {from}-{}/{}\r\n", body.len().max(1) - 1, body.len());
    let rest = &body[from..];
    let head =
        format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\n{range}Connection: close\r\n\r\n", rest.len());
    let _ = stream.write_all(head.as_bytes());
    let is_package = path.ends_with(".tar.gz") || path.ends_with(".zip");
    let end = if is_package && site.cut.swap(false, Ordering::SeqCst) { rest.len() / 2 } else { rest.len() };
    for piece in rest[..end].chunks(32 * 1024) {
        if stream.write_all(piece).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(site.slow.load(Ordering::SeqCst)));
    }
}

// ---------------------------------------------------------------------------------------------
// A copy of Looma 0.1.0 with that site as its GitHub

struct Copy {
    dir: TempDir,
    site: Arc<Site>,
    kind: Kind,
    update: Arc<Updater>,
    shared: Arc<Shared>,
}

/// A shell that answers `--version` and otherwise writes down how it was started.
fn shell_script(version: &str) -> String {
    format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'looma {version}'; exit 0; fi\n\
         echo \"$@\" > \"$(dirname \"$0\")/started.part\" && mv \"$(dirname \"$0\")/started.part\" \"$(dirname \"$0\")/started\"\n"
    )
}

/// The package of a version as `package.sh` lays it out; `claims` is what its shell says it is.
fn package(kind: Kind, version: &str, claims: &str, filler: usize) -> Vec<u8> {
    let script = shell_script(claims);
    // Bytes that look random, so that a size stands for a duration.
    let mut x = 1u32;
    let filler: Vec<u8> = std::iter::repeat_with(|| {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (x >> 16) as u8
    })
    .take(filler)
    .collect();
    let name = |file: &str| format!("Looma-{version}/{file}");
    let [cli, licence, readme] = kind.company();
    let names = [name(kind.shell()), name(cli), name(licence), name(readme), name("filler.bin")];
    let contents = [script.as_bytes(), b"new cli", b"new licence", b"new readme", filler.as_slice()];
    let modes = [0o100_755, 0o100_755, 0o100_644, 0o100_644, 0o100_644];
    let entries: Vec<archive::Entry> =
        names.iter().zip(contents).zip(modes).map(|((n, c), m)| (n.as_str(), c, m)).collect();
    archive::make(kind, &entries)
}

impl Copy {
    fn new(label: &str, kind: Kind) -> Copy {
        Copy::with(label, kind, |_| {})
    }

    fn with(label: &str, kind: Kind, adjust: impl FnOnce(&mut Config)) -> Copy {
        let dir = TempDir::new(label);
        let program = dir.path().join("Looma-0.1.0");
        std::fs::create_dir(&program).unwrap();
        for (name, text) in [(kind.shell(), "old shell"), ("shirt.looma", "a garment")] {
            std::fs::write(program.join(name), text).unwrap();
        }
        for name in kind.company() {
            std::fs::write(program.join(name), "old").unwrap();
        }
        let (site, port) = serve_site();
        let origin = format!("http://127.0.0.1:{port}");
        let mut config = Config {
            feed: Feed { api: origin.clone(), web: origin, ..Feed::embedded() },
            curl: Curl { allow_http: true, ..Curl::system() },
            mode: Mode::Portable(kind),
            program,
            current: Version::parse("0.1.0").unwrap(),
            settings: dir.path().join("data/updates.json"),
            can_restart: true,
        };
        adjust(&mut config);
        let update = Updater::new(config);
        let shared = server::start(server::Config {
            port: 0,
            dialogs: Backend::None,
            startup: None,
            log: Log::none(),
            update: update.clone(),
        })
        .unwrap();
        Copy { dir, site, kind, update, shared }
    }

    fn put(&self, path: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.site.files.lock().unwrap().insert(path.to_string(), (status, body.into()));
    }

    fn file_path(version: &str, file: &str) -> String {
        format!("/Grohle/Looma/releases/download/v{version}/{file}")
    }

    const LATEST: &'static str = "/repos/Grohle/Looma/releases/latest";

    /// Publishes a release with `package`, whose sum is said to be `sum` (its own by default).
    fn publish(&self, version: &str, package: Vec<u8>, sum: Option<&str>) {
        let name = self.kind.package(Version::parse(version).unwrap());
        let own = crate::encode::hex(&sha256::Sha256::digest(&package));
        let sums = format!("{}  {name}\n{}  another.deb\n", sum.unwrap_or(&own), "e".repeat(64));
        let latest = format!(
            r#"{{"tag_name":"v{version}","published_at":"2026-12-24T09:00:00Z","body":"Darts.","assets":[
               {{"name":"{name}","size":{}}},{{"name":"SHA256SUMS.txt","size":200}}]}}"#,
            package.len()
        );
        self.put(Copy::LATEST, 200, latest);
        self.put(&Copy::file_path(version, &name), 200, package);
        self.put(&Copy::file_path(version, "SHA256SUMS.txt"), 200, sums);
    }

    /// A request of the page: status code and JSON.
    fn api(&self, method: &str, path: &str, body: &str) -> (u16, Json) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.shared.port)).unwrap();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Looma-Token: {}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            self.shared.port,
            self.shared.token,
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head[9..12].parse().unwrap(), Json::parse(body).unwrap())
    }

    fn check(&self) -> Json {
        self.api("POST", "/api/update/check", "").1
    }

    fn install(&self, version: &str) -> Json {
        self.api("POST", "/api/update/install", &format!(r#"{{"version":"{version}"}}"#)).1
    }

    /// Follows the status until the update ended one way or another.
    fn wait(&self) -> Json {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let status = self.api("GET", "/api/update", "").1;
            if ["idle", "ready", "failed"].contains(&word(&status, "state")) {
                return status;
            }
            assert!(Instant::now() < deadline, "still {}", status.to_compact());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn program(&self) -> PathBuf {
        self.dir.path().join("Looma-0.1.0")
    }

    /// The files beside the program and what is in them, as one text.
    fn contents(&self) -> String {
        let mut lines: Vec<String> = std::fs::read_dir(self.program())
            .unwrap()
            .map(|e| e.unwrap().path())
            .map(|p| {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                let text = if p.is_dir() { "/".into() } else { std::fs::read(&p).unwrap() };
                format!("{name}: {}", String::from_utf8_lossy(&text[..text.len().min(40)]))
            })
            .collect();
        lines.sort();
        lines.join("\n")
    }

    fn packages_asked(&self) -> Vec<Option<String>> {
        let asked = self.site.asked.lock().unwrap();
        asked
            .iter()
            .filter(|(p, _)| p.ends_with(".tar.gz") || p.ends_with(".zip"))
            .map(|(_, r)| r.clone())
            .collect()
    }
}

fn word<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or("")
}

/// The application needs `curl` to update; so do these tests.
fn no_curl() -> bool {
    let missing = Curl::system().program.is_none();
    if missing {
        eprintln!("there is no curl here: the test was skipped");
    }
    missing
}

// ---------------------------------------------------------------------------------------------
// Checking

#[test]
fn a_repository_without_public_releases_is_an_ordinary_answer() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-none", Kind::Linux);
    // What GitHub answers for a private repository and for one without a release.
    copy.put(Copy::LATEST, 404, r#"{"message":"Not Found"}"#);
    assert_eq!(copy.api("POST", "/api/update/check", "{}"), (200, outcome("none")));
    // Nobody identified themselves in asking.
    let head = copy.site.last_head.lock().unwrap().to_ascii_lowercase();
    assert!(!head.contains("authorization") && !head.contains("cookie"), "{head}");
    // And there is nothing to install.
    assert_eq!(word(&copy.install("0.2.0"), "error"), "no-update");
}

#[test]
fn each_answer_of_the_feed_has_its_outcome() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-outcomes", Kind::Linux);
    for (status, body, expected) in [
        (200, r#"{"tag_name":"v0.1.0"}"#, "current"),
        (200, r#"{"tag_name":"v0.0.9"}"#, "current"),
        (200, r#"{"tag_name":"v0.2.0"}"#, "newer"),
        (200, "<html>a captive portal</html>", "error"),
        (200, r#"{"tag_name":"latest"}"#, "error"),
        (403, r#"{"message":"API rate limit exceeded for 1.2.3.4."}"#, "rate-limited"),
        (429, "{}", "rate-limited"),
        (403, r#"{"message":"blocked"}"#, "error"),
        (500, "", "error"),
    ] {
        copy.put(Copy::LATEST, status, body);
        assert_eq!(word(&copy.check(), "outcome"), expected, "{status} {body}");
    }
    let gone = Copy::with("update-gone", Kind::Linux, |c| c.feed.api = "http://127.0.0.1:1".into());
    assert_eq!(word(&gone.check(), "outcome"), "offline");
    let bare = Copy::with("update-bare", Kind::Linux, |c| c.curl.program = None);
    assert_eq!(word(&bare.check(), "outcome"), "no-curl");
}

#[test]
fn the_answer_says_what_the_person_can_do_about_a_newer_version() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-newer", Kind::Linux);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    let found = copy.check();
    assert_eq!((word(&found, "version"), word(&found, "date")), ("0.2.0", "2026-12-24"));
    assert_eq!((word(&found, "notes"), word(&found, "how")), ("Darts.", "install"));
    assert!(word(&found, "page").ends_with("/Grohle/Looma/releases"));
    // A release that lacks the package for this system, or the sums.
    copy.put(
        Copy::LATEST,
        200,
        r#"{"tag_name":"v0.2.0","assets":[{"name":"Looma-0.2.0-linux-x64.tar.gz"}]}"#,
    );
    assert_eq!(word(&copy.check(), "how"), "incomplete");
    copy.put(Copy::LATEST, 200, r#"{"tag_name":"v0.2.0","assets":[{"name":"SHA256SUMS.txt"}]}"#);
    assert_eq!(word(&copy.check(), "how"), "incomplete");
}

#[test]
fn the_quiet_check_is_once_a_day_and_can_be_switched_off() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-quiet", Kind::Linux);
    let quiet = || word(&copy.api("POST", "/api/update/check", r#"{"quiet":true}"#).1, "outcome").to_string();
    let asked = || copy.site.asked.lock().unwrap().len();
    assert_eq!((quiet().as_str(), asked()), ("none", 1));
    assert_eq!((quiet().as_str(), asked()), ("skipped", 1), "a second start on the same day asks nobody");
    assert_eq!((word(&copy.check(), "outcome"), asked()), ("none", 2), "asked for, it always happens");
    // Yesterday's check makes the next one due; switched off, none is.
    let settings = copy.dir.path().join("data/updates.json");
    std::fs::write(&settings, r#"{"auto":true,"checked":1000}"#).unwrap();
    assert_eq!(
        copy.api("POST", "/api/update/settings", r#"{"auto":false}"#).1.get("auto"),
        Some(&Json::Bool(false))
    );
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), r#"{"auto":false,"checked":1000}"#);
    assert_eq!((quiet().as_str(), asked()), ("skipped", 2));
    copy.api("POST", "/api/update/settings", r#"{"auto":true}"#);
    assert_eq!((quiet().as_str(), asked()), ("none", 3));
    assert_eq!(copy.api("POST", "/api/update/settings", r#"{"auto":"no"}"#).0, 400);
    // A file that cannot be understood is as good as none.
    std::fs::write(&settings, "not json").unwrap();
    assert_eq!(copy.update.settings(), (true, 0));
    assert!(is_due(0, DAY) && !is_due(DAY, 2 * DAY - 1) && is_due(DAY, 2 * DAY));
    assert!(is_due(5 * DAY, DAY), "a clock that was ahead does not silence the check for days");
}

// ---------------------------------------------------------------------------------------------
// Installing

#[test]
fn both_packages_are_installed_and_run_from_the_next_start() {
    if no_curl() {
        return;
    }
    for kind in [Kind::Linux, Kind::Windows] {
        let copy = Copy::new("update-whole", kind);
        let made = package(kind, "0.2.0", "0.2.0", 100_000);
        let size = made.len() as f64;
        copy.publish("0.2.0", made, None);
        copy.check();
        assert_eq!(word(&copy.install("0.2.0"), "state"), "downloading");
        let status = copy.wait();
        assert_eq!(word(&status, "state"), "ready", "{}", status.to_compact());
        assert_eq!(word(&status, "version"), "0.2.0");
        assert_eq!(status.get("received").and_then(Json::as_f64), Some(size));
        assert_eq!(status.get("total").and_then(Json::as_f64), Some(size));
        assert_eq!(status.get("restart"), Some(&Json::Bool(true)));
        // The new files are in place, and the garment beside them was not touched.
        let after = copy.contents();
        for line in
            [&format!("{}: #!/bin/sh", kind.shell()), "README.txt: new readme", "shirt.looma: a garment"]
        {
            assert!(after.contains(line), "{after}");
        }
        // Nothing starts by itself, and asking again changes nothing.
        assert_eq!(word(&copy.install("0.2.0"), "state"), "ready");
        assert_eq!(copy.update.restart_asked(), None);
        assert!(!copy.program().join("started").exists());

        // Restart: the open project is named by its grant.
        let garment = copy.program().join("shirt.looma");
        let grant = copy.shared.grant_for_test(garment.clone(), true);
        assert_eq!(copy.api("POST", "/api/update/restart", &format!(r#"{{"grant":"{grant}"}}"#)).0, 200);
        assert!(copy.update.restart_asked().is_some());
        let next = copy.update.finish().unwrap();
        next.start(8123, None).unwrap();
        let started = copy.program().join("started");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !started.exists() {
            assert!(Instant::now() < deadline, "the new version was not started");
            std::thread::sleep(Duration::from_millis(20));
        }
        let expected = format!("--after-update --port 8123 -- {}\n", garment.display());
        assert_eq!(std::fs::read_to_string(&started).unwrap(), expected);
        assert_eq!(copy.update.finish(), None, "and only once");
        // The next start empties the folder of the update.
        assert!(swap::tidy(&copy.program(), kind.shell()));
        assert!(!copy.contents().contains(".looma-update"));
    }
}

/// Installs 0.2.0 and expects it to fail with `code` and to have changed nothing.
fn fails(copy: &Copy, code: &str) {
    let before = copy.contents();
    assert_eq!(word(&copy.check(), "outcome"), "newer");
    copy.install("0.2.0");
    let status = copy.wait();
    assert_eq!(
        (word(&status, "state"), word(&status, "error")),
        ("failed", code),
        "{:?}",
        copy.update.take_notes()
    );
    assert_eq!(copy.contents(), before, "{code}");
    assert_eq!(copy.api("POST", "/api/update/restart", "{}").0, 409, "there is nothing to restart into");
    assert_eq!(
        word(&copy.api("POST", "/api/update/cancel", "").1, "state"),
        "idle",
        "a failure can be cleared"
    );
}

#[test]
fn a_package_that_was_tampered_with_installs_nothing() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-tampered", Kind::Linux);
    let honest = package(Kind::Linux, "0.2.0", "0.2.0", 0);
    let sum = crate::encode::hex(&sha256::Sha256::digest(&honest));
    // One byte of the licence's text is another: the archive still opens, the sum is not the same.
    let mut altered = honest.clone();
    let at = altered.windows(11).position(|w| w == b"new licence").unwrap();
    altered[at] ^= 1;
    copy.publish("0.2.0", altered, Some(&sum));
    fails(&copy, "checksum");
    // The honest one goes in afterwards: a failure is not the end of it.
    copy.publish("0.2.0", honest, None);
    copy.check();
    copy.install("0.2.0");
    assert_eq!(word(&copy.wait(), "state"), "ready");
}

#[test]
fn files_under_wrong_names_install_nothing() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-names", Kind::Linux);
    // The sums list another file only; the package is not even asked for.
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    copy.put(
        &Copy::file_path("0.2.0", "SHA256SUMS.txt"),
        200,
        format!("{}  Looma-0.2.0-linux-x64.tar\n", "a".repeat(64)),
    );
    fails(&copy, "sums");
    assert!(copy.packages_asked().is_empty());
    // The package holds the folder of another version.
    copy.publish("0.2.0", package(Kind::Linux, "0.3.0", "0.2.0", 0), None);
    fails(&copy, "package");
    // It is the package of the other system.
    copy.publish("0.2.0", package(Kind::Windows, "0.2.0", "0.2.0", 0), None);
    fails(&copy, "package");
    // It has no program in it.
    let hollow = archive::make(Kind::Linux, &[("Looma-0.2.0/README.txt", b"hello", 0o100_644)]);
    copy.publish("0.2.0", hollow, None);
    fails(&copy, "package");
    // The release names files it does not have.
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    copy.site.files.lock().unwrap().retain(|path, _| !path.ends_with(".tar.gz"));
    fails(&copy, "download");
}

#[test]
fn an_older_version_is_never_installed() {
    if no_curl() {
        return;
    }
    let copy = Copy::with("update-downgrade", Kind::Linux, |c| c.current = Version::parse("0.3.0").unwrap());
    let before = copy.contents();
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    assert_eq!(word(&copy.check(), "outcome"), "current");
    assert_eq!(word(&copy.install("0.2.0"), "error"), "no-update");
    copy.api("POST", "/api/update/cancel", "");
    // Nor one the check did not find, nor something that is no version.
    copy.publish("0.4.0", package(Kind::Linux, "0.4.0", "0.4.0", 0), None);
    assert_eq!(word(&copy.check(), "version"), "0.4.0");
    for version in ["0.2.0", "0.5.0", "", "../0.4.0"] {
        assert_eq!(word(&copy.install(version), "error"), "no-update", "{version:?}");
    }
    assert_eq!(copy.contents(), before);
    assert!(copy.packages_asked().is_empty());
    // An old program under a new name: its own sum matches, and it is still found out.
    let copy = Copy::new("update-disguised", Kind::Linux);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.0.9", 0), None);
    fails(&copy, "package");
}

#[test]
fn a_swap_that_fails_is_rolled_back() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-rollback", Kind::Linux);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    // A folder of the person's stands where a file of the package has to go, and comes after
    // others in the order: what was already moved has to come back.
    std::fs::create_dir(copy.program().join("filler.bin")).unwrap();
    fails(&copy, "install");
}

#[test]
fn a_folder_that_cannot_be_written_is_said_before_anything_is_downloaded() {
    use std::os::unix::fs::PermissionsExt;
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-read-only", Kind::Linux);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    let mode = |m| std::fs::set_permissions(copy.program(), std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    if std::fs::write(copy.program().join("probe"), "").is_ok() {
        // Root writes anywhere.
        mode(0o755);
        return;
    }
    fails(&copy, "not-writable");
    mode(0o755);
    assert!(copy.packages_asked().is_empty());
}

#[test]
fn a_download_shows_its_progress_and_can_be_stopped() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-stop", Kind::Linux);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 3_000_000), None);
    let before = copy.contents();
    copy.site.slow.store(30, Ordering::SeqCst);
    copy.check();
    copy.install("0.2.0");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let status = copy.api("GET", "/api/update", "").1;
        let number = |key: &str| status.get(key).and_then(Json::as_f64).unwrap();
        // The sums are small; more than that is the package on its way.
        if number("received") > 10_000.0 {
            assert_eq!(word(&status, "state"), "downloading");
            assert!(number("received") < number("total") && number("total") > 3_000_000.0);
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    // A second window of the same copy keeps out of it.
    assert!(matches!(Workshop::open(&copy.program()), Err(Refusal::Busy)));
    let status = copy.api("POST", "/api/update/cancel", "").1;
    assert_eq!((word(&status, "state"), word(&status, "error")), ("idle", ""));
    assert_eq!(copy.contents(), before, "nothing is left of it");

    // Closing the shell in the middle is the same: nothing is installed behind the person's back.
    copy.install("0.2.0");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(copy.update.finish(), None);
    assert_eq!(copy.contents(), before);
}

#[test]
fn a_download_that_was_cut_goes_on_from_there() {
    if no_curl() {
        return;
    }
    let copy = Copy::new("update-cut", Kind::Linux);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 400_000), None);
    copy.site.cut.store(true, Ordering::SeqCst);
    copy.check();
    copy.install("0.2.0");
    assert_eq!(word(&copy.wait(), "state"), "ready");
    let asked = copy.packages_asked();
    assert_eq!((asked.len(), &asked[0]), (2, &None));
    assert!(asked[1].as_ref().is_some_and(|from| from.parse::<u64>().unwrap() > 100_000), "{asked:?}");
}

// ---------------------------------------------------------------------------------------------
// Which copies

#[test]
fn the_copy_of_the_package_manager_is_left_to_it() {
    if no_curl() {
        return;
    }
    let copy = Copy::with("update-deb", Kind::Linux, |c| c.mode = Mode::Packaged);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    let found = copy.check();
    assert_eq!((word(&found, "how"), word(&found, "file")), ("packaged", "looma_0.2.0_amd64.deb"));
    let before = copy.contents();
    let status = copy.install("0.2.0");
    assert_eq!((word(&status, "state"), word(&status, "error")), ("failed", "packaged"));
    assert_eq!(copy.contents(), before);
    assert!(copy.packages_asked().is_empty());
    // A build that came from no package refuses too.
    let copy = Copy::with("update-dev", Kind::Linux, |c| c.mode = Mode::Other);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    assert_eq!(word(&copy.check(), "how"), "other");
    assert_eq!(word(&copy.install("0.2.0"), "error"), "other");
}

#[test]
fn a_copy_is_known_by_where_it_is_and_what_is_beside_it() {
    let copy = Copy::new("update-mode", Kind::Linux);
    let shell = copy.program().join("looma");
    let of = |shell: &Path, os: &str, arch: &str, owned: &str| Mode::of(shell, os, arch, owned);
    assert_eq!(of(&shell, "linux", "x86_64", ""), Mode::Portable(Kind::Linux));
    assert_eq!(of(&shell, "linux", "aarch64", ""), Mode::Other, "there is no package for it");
    assert_eq!(of(&shell, "macos", "x86_64", ""), Mode::Other);
    assert_eq!(of(&shell, "windows", "x86_64", ""), Mode::Other, "not the files of the zip");
    // Owned by dpkg: in its folder, or on its list.
    assert_eq!(of(Path::new("/opt/looma/looma"), "linux", "x86_64", ""), Mode::Packaged);
    let list = format!("/.\n/opt\n{}\n", shell.display());
    assert_eq!(of(&shell, "linux", "x86_64", &list), Mode::Packaged);
    assert_eq!(of(&shell, "linux", "x86_64", "/opt/looma/looma\n"), Mode::Portable(Kind::Linux));
    // A build folder has the two programs and not the rest.
    std::fs::remove_file(copy.program().join("README.txt")).unwrap();
    assert_eq!(of(&shell, "linux", "x86_64", ""), Mode::Other);
    let copy = Copy::new("update-mode-windows", Kind::Windows);
    assert_eq!(of(&copy.program().join("looma.exe"), "windows", "x86_64", ""), Mode::Portable(Kind::Windows));
}

#[test]
fn without_a_window_of_its_own_the_shell_does_not_restart_itself() {
    if no_curl() {
        return;
    }
    let copy = Copy::with("update-serve-only", Kind::Linux, |c| c.can_restart = false);
    copy.publish("0.2.0", package(Kind::Linux, "0.2.0", "0.2.0", 0), None);
    copy.check();
    copy.install("0.2.0");
    let status = copy.wait();
    assert_eq!((word(&status, "state"), status.get("restart")), ("ready", Some(&Json::Bool(false))));
    assert_eq!(copy.api("POST", "/api/update/restart", "{}").0, 409);
    assert_eq!(copy.update.finish(), None);
}
