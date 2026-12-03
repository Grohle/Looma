//! Asking and downloading, with the system's `curl`. Adapted from Repackshot
//! (`engine/crates/rt-app/src/ai/download.rs`, same owner and licence).
//!
//! The shell has no TLS of its own (`std` only), so it runs `curl`, which Windows has in `System32`
//! since 2018 and nearly every Linux has: only `https`, also after redirects (GitHub hands a
//! release's files over from another host), and giving up when nothing moves. `--disable` makes
//! `curl` ignore the person's `.curlrc`, which might add headers or credentials: what is sent is
//! the same from every computer, and says nothing about who asks. The bytes come through its
//! output and are written here, so no path is ever on a command line; a download that was cut goes
//! on from the last byte.

use crate::system;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// How many times a download is tried before it is called failed.
const ATTEMPTS: usize = 3;
/// `curl`'s code for a server that cannot go on from the middle.
const CANNOT_RESUME: i32 = 33;

#[derive(Clone, Debug)]
pub struct Curl {
    pub program: Option<PathBuf>,
    /// Plain `http` too: only the local server of the tests.
    pub allow_http: bool,
}

/// How far a download is, and the way to stop it.
#[derive(Debug, Default)]
pub struct Transfer {
    pub received: AtomicU64,
    pub stop: AtomicBool,
}

impl Transfer {
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// `Transfer::stop` was set.
    Stopped,
    /// There is no `curl` on this computer.
    NoCurl,
    /// The server could not be reached.
    Offline(String),
    /// The disk is full.
    DiskFull,
    Failed(String),
}

impl Trouble {
    pub fn disk(e: &io::Error, what: &str) -> Trouble {
        match e.kind() {
            io::ErrorKind::StorageFull => Trouble::DiskFull,
            _ => Trouble::Failed(format!("{what}: {e}")),
        }
    }
}

fn why(code: Option<i32>, said: &str) -> Trouble {
    let detail = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let code_text = code.map_or("killed".to_string(), |c| c.to_string());
    let text = format!("curl {code_text}: {detail}");
    match code {
        // No such host, no connection, too slow, an empty or a cut answer.
        Some(5 | 6 | 7 | 18 | 28 | 52 | 55 | 56 | 92) => Trouble::Offline(text),
        _ => Trouble::Failed(text),
    }
}

impl Curl {
    pub fn system() -> Curl {
        let program = if cfg!(windows) {
            // Never one found on PATH, where a folder the person can write to might come first.
            Some(system::windows_system_program(&["curl.exe"])).filter(|p| p.is_file())
        } else {
            system::find_on_path("curl")
        };
        Curl { program, allow_http: false }
    }

    fn arguments(&self, url: &str, more: &[&str]) -> Vec<String> {
        let schemes = if self.allow_http { "=http,https" } else { "=https" };
        // `--disable` is only heeded as the very first argument.
        let mut arguments: Vec<&str> =
            vec!["--disable", "--silent", "--show-error", "--location", "--max-redirs", "5"];
        arguments.extend(["--proto", schemes, "--proto-redir", schemes, "--connect-timeout", "20"]);
        arguments.extend(more);
        arguments.extend(["--url", url]);
        arguments.into_iter().map(str::to_string).collect()
    }

    fn start(&self, arguments: Vec<String>) -> Result<Child, Trouble> {
        let program = self.program.as_ref().ok_or(Trouble::NoCurl)?;
        let mut command = Command::new(program);
        command.args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        crate::dialogs::hide_console(&mut command);
        command.spawn().map_err(|e| Trouble::Failed(format!("curl did not start: {e}")))
    }

    /// The status and the text of an answer of at most `limit` bytes.
    pub fn text(&self, url: &str, limit: u64) -> Result<(u16, String), Trouble> {
        let more = [
            "--header",
            "Accept: application/vnd.github+json",
            "--max-time",
            "20",
            // The status goes on a line of its own after the body.
            "--write-out",
            "\n%{http_code}",
        ];
        let mut child = self.start(self.arguments(url, &more))?;
        let said = read_aside(child.stderr.take());
        let mut bytes = Vec::new();
        let read = child.stdout.take().map(|out| out.take(limit + 4).read_to_end(&mut bytes));
        // With more than the limit read, `curl` is still writing: the closed pipe ends it.
        let status = child.wait().map_err(|e| Trouble::Failed(format!("curl was lost: {e}")))?;
        let said = said.join().unwrap_or_default();
        if bytes.len() as u64 >= limit + 4 {
            return Err(Trouble::Failed("the answer is too long".to_string()));
        }
        if !status.success() {
            return Err(why(status.code(), &said));
        }
        if !matches!(read, Some(Ok(_))) {
            return Err(Trouble::Failed("the answer could not be read".to_string()));
        }
        let text =
            String::from_utf8(bytes).map_err(|_| Trouble::Failed("the answer is not text".to_string()))?;
        let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
        let code = code.parse().map_err(|_| Trouble::Failed("curl gave no status".to_string()))?;
        Ok((code, body.to_string()))
    }

    /// Downloads `url` into the new file `to`, at most `limit` bytes, going on after a cut.
    pub fn download(&self, url: &str, to: &Path, limit: u64, transfer: &Transfer) -> Result<(), Trouble> {
        let mut attempt = 1;
        loop {
            let (code, trouble) = match self.attempt(url, to, limit, transfer) {
                Ok(()) => return Ok(()),
                Err(failed) => failed,
            };
            if code == Some(CANNOT_RESUME) {
                let _ = std::fs::remove_file(to);
            }
            let again = code == Some(CANNOT_RESUME) || matches!(trouble, Trouble::Offline(_));
            if !again || attempt == ATTEMPTS {
                return Err(trouble);
            }
            attempt += 1;
            // A pause that can be cut short.
            for _ in 0..10 {
                if transfer.stopped() {
                    return Err(Trouble::Stopped);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn attempt(
        &self,
        url: &str,
        to: &Path,
        limit: u64,
        transfer: &Transfer,
    ) -> Result<(), (Option<i32>, Trouble)> {
        let disk = |e: io::Error| (None, Trouble::disk(&e, "the download could not be written"));
        let mut file = OpenOptions::new().create(true).append(true).open(to).map_err(disk)?;
        let mut done = file.metadata().map_err(disk)?.len();
        transfer.received.store(done, Ordering::Relaxed);
        let from = done.to_string();
        let mut more = vec!["--fail", "--speed-limit", "1024", "--speed-time", "60"];
        if done > 0 {
            more.extend(["--continue-at", from.as_str()]);
        }
        let mut child = self.start(self.arguments(url, &more)).map_err(|t| (None, t))?;
        let said = read_aside(child.stderr.take());
        // `curl` itself writes nothing to a pipe for as long as nothing arrives, so the bytes are
        // read on another thread and this one stays free to watch `stop`.
        let (sender, pieces) = std::sync::mpsc::sync_channel::<Vec<u8>>(8);
        if let Some(mut out) = child.stdout.take() {
            std::thread::spawn(move || {
                let mut buffer = vec![0u8; 128 * 1024];
                while let Ok(n) = out.read(&mut buffer) {
                    if n == 0 || sender.send(buffer[..n].to_vec()).is_err() {
                        break;
                    }
                }
            });
        }
        let outcome = loop {
            if transfer.stopped() {
                break Err((None, Trouble::Stopped));
            }
            match pieces.recv_timeout(Duration::from_millis(50)) {
                Ok(piece) => {
                    done += piece.len() as u64;
                    if done > limit {
                        break Err((
                            None,
                            Trouble::Failed("the file is larger than a package is".to_string()),
                        ));
                    }
                    if let Err(e) = file.write_all(&piece) {
                        break Err(disk(e));
                    }
                    transfer.received.store(done, Ordering::Relaxed);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
            }
        };
        if outcome.is_err() {
            let _ = child.kill();
        }
        let status = child.wait();
        outcome?;
        match status {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err((status.code(), why(status.code(), &said.join().unwrap_or_default()))),
            Err(e) => Err((None, Trouble::Failed(format!("curl was lost: {e}")))),
        }
    }
}

/// Reads a program's standard error on a thread of its own, so that it never blocks on it.
fn read_aside(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.by_ref().take(16 * 1024).read_to_end(&mut bytes);
            let _ = io::copy(&mut pipe, &mut io::sink());
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_is_told_https_only_and_to_ignore_the_persons_settings() {
        let curl = Curl { program: Some("curl".into()), allow_http: false };
        let arguments = curl.arguments("https://example.org/x", &["--fail"]);
        assert_eq!(arguments[0], "--disable", "it counts only as the first argument");
        let line = arguments.join(" ");
        assert!(line.contains("--proto =https --proto-redir =https"), "{line}");
        assert!(line.ends_with("--fail --url https://example.org/x"), "{line}");
        for word in ["--netrc", "--user", "Authorization", "--cookie", "--insecure"] {
            assert!(!line.contains(word), "{word}");
        }
    }

    #[test]
    fn failures_are_told_apart() {
        assert!(
            matches!(why(Some(6), "curl: (6) Could not resolve host"), Trouble::Offline(t) if t.contains("resolve"))
        );
        assert!(
            matches!(why(Some(22), "\nThe requested URL returned error: 404\n\n"), Trouble::Failed(t) if t.ends_with("404"))
        );
        assert!(matches!(why(Some(60), "certificate"), Trouble::Failed(_)));
        assert!(matches!(why(None, ""), Trouble::Failed(t) if t.contains("killed")));
        let none = Curl { program: None, allow_http: false };
        assert_eq!(none.text("https://x", 10), Err(Trouble::NoCurl));
        let dir = crate::testing::TempDir::new("fetch-no-curl");
        let transfer = Transfer::default();
        assert_eq!(none.download("https://x", &dir.path().join("x"), 10, &transfer), Err(Trouble::NoCurl));
        assert_eq!(Trouble::disk(&io::ErrorKind::StorageFull.into(), "x"), Trouble::DiskFull);
    }
}
