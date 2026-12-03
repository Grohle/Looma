//! Updating Looma from inside it. Adapted from Repackshot (`engine/crates/rt-app/src/update/mod.rs`,
//! same owner and licence); the contract with the page is `docs/HOST.md`, "Updates".
//!
//! The page never names a file or an address: it asks for a check, and for the version the check
//! found to be installed. Everything else is decided here.
//!
//! 1. A check reads GitHub's latest release (`feed`, `fetch`).
//! 2. An install downloads `SHA256SUMS.txt` and the package, holds one to the other, unpacks the
//!    whole package (`archive`), asks the new shell for its version, and swaps the files (`swap`).
//!    The running shell goes on: it serves its interface from memory.
//! 3. The new version runs from the next start. "Restart now" is that start: the shell ends with its
//!    window and, as the last thing it does, starts the new one (`relaunch`).
//!
//! What can update itself is an unpacked `.tar.gz` or `.zip`. The copy of the Debian package belongs
//! to the system's package manager and is left to it.

mod archive;
mod feed;
mod fetch;
mod inflate;
mod relaunch;
mod sha256;
mod swap;
#[cfg(all(test, unix))]
mod tests;

pub use relaunch::{restart_step, Relaunch, RestartStep};

use cc_core::json::Json;
use feed::{Feed, Kind, Release, Version};
use fetch::{Curl, Transfer, Trouble};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use swap::{Refusal, Workshop};

/// The largest package (a real one is about 3 MB), list of sums and answer of GitHub accepted.
const MAX_PACKAGE: u64 = 256 * 1024 * 1024;
const MAX_SUMS: u64 = 64 * 1024;
const MAX_ANSWER: u64 = 2 * 1024 * 1024;
/// The quiet check at start happens at most this often.
const DAY: u64 = 24 * 60 * 60;

/// What kind of copy of the program this is, and so whether it can update itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// An unpacked package: its files are replaced in place.
    Portable(Kind),
    /// Installed by the system's package manager, which owns the files.
    Packaged,
    /// A build that did not come from a package, or a system with none.
    Other,
}

impl Mode {
    /// Looks at the program at `shell`. `owned` is the list of files dpkg keeps for the package.
    fn of(shell: &Path, os: &str, arch: &str, owned: &str) -> Mode {
        let kind = match os {
            "linux" => Kind::Linux,
            "windows" => Kind::Windows,
            _ => return Mode::Other,
        };
        let is_owned = shell.to_str().is_some_and(|path| owned.lines().any(|line| line == path));
        if kind == Kind::Linux && (shell.starts_with("/opt/looma") || is_owned) {
            return Mode::Packaged;
        }
        // What tells a package from a build folder is the company the shell is in.
        let complete = shell.file_name().is_some_and(|name| name == kind.shell())
            && shell.parent().is_some_and(|dir| kind.company().iter().all(|file| dir.join(file).is_file()));
        if complete && arch == "x86_64" {
            Mode::Portable(kind)
        } else {
            Mode::Other
        }
    }

    fn word(self) -> &'static str {
        match self {
            Mode::Portable(_) => "portable",
            Mode::Packaged => "packaged",
            Mode::Other => "other",
        }
    }
}

/// What the updater is made of. The program always takes `Config::of_this_copy`; tests put a local
/// server in the place of GitHub.
#[derive(Clone, Debug)]
pub struct Config {
    feed: Feed,
    curl: Curl,
    mode: Mode,
    /// The folder the program is in.
    program: PathBuf,
    /// The version that is running: only a later one is ever offered or installed.
    current: Version,
    /// Where the setting and the time of the last check are kept.
    settings: PathBuf,
    /// Whether the shell can restart itself (with `--serve-only` it cannot: nobody would see it).
    can_restart: bool,
}

impl Config {
    pub fn of_this_copy(data_dir: &Path, can_restart: bool) -> Config {
        // On Linux this is the program itself even when it was started through /usr/bin/looma.
        let shell = std::env::current_exe().unwrap_or_default();
        let owned = std::fs::read_to_string("/var/lib/dpkg/info/looma.list").unwrap_or_default();
        Config {
            feed: Feed::embedded(),
            curl: Curl::system(),
            mode: Mode::of(&shell, std::env::consts::OS, std::env::consts::ARCH, &owned),
            program: shell.parent().map(PathBuf::from).unwrap_or_default(),
            current: Version::own(),
            settings: data_dir.join("updates.json"),
            can_restart,
        }
    }

    /// For tests that have nothing to do with updates: nothing is reached, nothing is written.
    #[cfg(test)]
    pub fn offline() -> Config {
        Config {
            feed: Feed {
                api: "http://127.0.0.1:1".into(),
                web: "http://127.0.0.1:1".into(),
                ..Feed::embedded()
            },
            curl: Curl { program: None, allow_http: true },
            mode: Mode::Other,
            program: PathBuf::new(),
            current: Version::own(),
            settings: PathBuf::from("/nonexistent/updates.json"),
            can_restart: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    Downloading,
    Verifying,
    Installing,
    /// The new version is in place and runs from the next start.
    Ready,
    Failed,
}

impl Phase {
    fn word(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Downloading => "downloading",
            Phase::Verifying => "verifying",
            Phase::Installing => "installing",
            Phase::Ready => "ready",
            Phase::Failed => "failed",
        }
    }

    fn is_busy(self) -> bool {
        matches!(self, Phase::Downloading | Phase::Verifying | Phase::Installing)
    }
}

/// Why an install ended without installing: a code the page has words for, and the detail in
/// English for the log.
#[derive(Debug, PartialEq)]
struct Failure(&'static str, String);

impl From<Trouble> for Failure {
    fn from(trouble: Trouble) -> Failure {
        match trouble {
            Trouble::Stopped => Failure("stopped", "stopped by the person".to_string()),
            Trouble::NoCurl => Failure("no-curl", "there is no curl on this computer".to_string()),
            Trouble::Offline(detail) => Failure("offline", detail),
            Trouble::DiskFull => Failure("disk-full", "the disk is full".to_string()),
            Trouble::Failed(detail) => Failure("download", detail),
        }
    }
}

struct State {
    phase: Phase,
    /// The release the last check found, when it is newer than this program.
    release: Option<Release>,
    /// The version being installed, or installed.
    version: Option<Version>,
    total: u64,
    failure: Option<Failure>,
    transfer: Arc<Transfer>,
    worker: Option<JoinHandle<()>>,
    /// Kept after a swap: the folder still holds the version that is running.
    workshop: Option<Workshop>,
    /// When a restart was asked for, and the project to open again.
    restart: Option<(Instant, Option<PathBuf>)>,
    notes: Vec<String>,
}

pub struct Updater {
    config: Config,
    state: Mutex<State>,
}

impl Updater {
    pub fn new(config: Config) -> Arc<Updater> {
        let state = State {
            phase: Phase::Idle,
            release: None,
            version: None,
            total: 0,
            failure: None,
            transfer: Arc::default(),
            worker: None,
            workshop: None,
            restart: None,
            notes: Vec::new(),
        };
        Arc::new(Updater { config, state: Mutex::new(state) })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing panics while it holds the lock; what it guards is whole either way.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lines for the log, gathered since the last call. (The log belongs to the server.)
    pub fn take_notes(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().notes)
    }

    /// Deletes what an earlier update left, on a thread of its own: on Windows the version before
    /// may still be ending when this one starts.
    pub fn tidy_in_background(self: &Arc<Updater>) {
        let Mode::Portable(kind) = self.config.mode else { return };
        let me = self.clone();
        std::thread::spawn(move || {
            for _ in 0..30 {
                if swap::tidy(&me.config.program, kind.shell()) {
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            me.lock().notes.push("the files of the version before could not be deleted yet".to_string());
        });
    }

    // -----------------------------------------------------------------------------------------
    // What the page asks

    /// `GET /api/update`, and the answer to most of the others.
    pub fn status(&self) -> Json {
        let auto = self.settings().0;
        let state = self.lock();
        let received = state.transfer.received.load(Ordering::Relaxed);
        let text = |text: Option<String>| text.map_or(Json::Null, Json::Str);
        Json::obj()
            .with("state", Json::str(state.phase.word()))
            .with("version", text(state.version.map(|v| v.to_string())))
            .with("received", Json::Num(received as f64))
            .with("total", Json::Num(state.total.max(received) as f64))
            .with("error", text(state.failure.as_ref().map(|f| f.0.to_string())))
            .with("mode", Json::str(self.config.mode.word()))
            .with("auto", Json::Bool(auto))
            .with("restart", Json::Bool(state.phase == Phase::Ready && self.config.can_restart))
    }

    /// `POST /api/update/check`. A quiet check is the one at start: it happens at most once a day,
    /// and not at all when the person switched it off.
    pub fn check(&self, quiet: bool) -> Json {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let (auto, last) = self.settings();
        if quiet && !(auto && is_due(last, now)) {
            return outcome("skipped");
        }
        self.keep_settings(auto, now);
        let found = self.config.curl.text(&self.config.feed.latest(), MAX_ANSWER);
        let (answer, release) = self.judge(found);
        let mut state = self.lock();
        let word = answer.get("outcome").and_then(Json::as_str).unwrap_or("").to_string();
        state.notes.push(format!("update check: {word}"));
        // The version a running install is about is not pulled from under it.
        if !state.phase.is_busy() && matches!(word.as_str(), "newer" | "current" | "none") {
            state.release = release;
        }
        answer
    }

    /// What an answer of GitHub means.
    fn judge(&self, found: Result<(u16, String), Trouble>) -> (Json, Option<Release>) {
        let (status, text) = match found {
            Ok(found) => found,
            Err(Trouble::NoCurl) => return (outcome("no-curl"), None),
            Err(Trouble::Offline(_)) => return (outcome("offline"), None),
            Err(_) => return (outcome("error"), None),
        };
        match status {
            200 => {}
            // A repository that is private answers as one that has no release: there is nothing to
            // check yet, and that is all there is to say.
            404 => return (outcome("none"), None),
            429 => return (outcome("rate-limited"), None),
            403 if text.contains("rate limit") => return (outcome("rate-limited"), None),
            _ => return (outcome("error"), None),
        }
        let Some(release) = Release::read(&text) else { return (outcome("error"), None) };
        if release.version <= self.config.current {
            return (outcome("current"), None);
        }
        let deb = feed::deb(release.version);
        let how = match self.config.mode {
            Mode::Portable(kind)
                if release.has(&kind.package(release.version)) && release.has(feed::SUMS) =>
            {
                "install"
            }
            Mode::Portable(_) => "incomplete",
            Mode::Packaged => "packaged",
            Mode::Other => "other",
        };
        let answer = outcome("newer")
            .with("version", Json::Str(release.version.to_string()))
            .with("date", Json::str(&release.date))
            .with("notes", Json::str(&release.notes))
            .with("page", Json::Str(self.config.feed.page()))
            .with("how", Json::str(how))
            .with("file", Json::Str(if how == "packaged" { deb } else { String::new() }));
        (answer, Some(release))
    }

    /// `POST /api/update/install`: starts installing the release the last check found, if `version`
    /// is its version. An install under way, or done, is left as it is.
    pub fn install(self: &Arc<Updater>, version: &str) {
        let mut state = self.lock();
        if state.phase.is_busy() || state.phase == Phase::Ready {
            return;
        }
        let asked = Version::parse(version);
        let release =
            state.release.clone().filter(|r| Some(r.version) == asked && r.version > self.config.current);
        let job = match (self.config.mode, release) {
            (Mode::Packaged, _) => Err(Failure("packaged", "the package manager owns this copy".to_string())),
            (Mode::Other, _) => Err(Failure("other", "this copy did not come from a package".to_string())),
            (_, None) => Err(Failure("no-update", format!("no check found a newer version {version:?}"))),
            (Mode::Portable(kind), Some(release)) => Ok((kind, release)),
        };
        let (kind, release) = match job {
            Ok(job) => job,
            Err(failure) => {
                state.notes.push(format!("update refused ({}): {}", failure.0, failure.1));
                state.phase = Phase::Failed;
                state.failure = Some(failure);
                return;
            }
        };
        state.phase = Phase::Downloading;
        state.version = Some(release.version);
        state.total = release.size(&kind.package(release.version));
        state.failure = None;
        state.transfer = Arc::default();
        state.notes.push(format!("updating to {}", release.version));
        let (me, transfer) = (self.clone(), state.transfer.clone());
        state.worker = Some(std::thread::spawn(move || me.work(kind, release.version, &transfer)));
    }

    /// `POST /api/update/cancel`: stops a download, or clears a failure. Once files are being
    /// moved it does nothing: that takes a moment and ends one way or the other.
    pub fn cancel(&self) {
        let worker = {
            let mut state = self.lock();
            match state.phase {
                Phase::Failed => {
                    state.phase = Phase::Idle;
                    state.failure = None;
                    state.version = None;
                    None
                }
                Phase::Downloading | Phase::Verifying => {
                    state.transfer.stop.store(true, Ordering::Relaxed);
                    state.worker.take()
                }
                _ => None,
            }
        };
        if let Some(worker) = worker {
            let _ = worker.join();
        }
    }

    /// `POST /api/update/restart`: true when the shell will end and start the new version, with
    /// `project` open.
    pub fn restart(&self, project: Option<PathBuf>) -> bool {
        let mut state = self.lock();
        let can = state.phase == Phase::Ready && self.config.can_restart;
        if can && state.restart.is_none() {
            state.restart = Some((Instant::now(), project));
        }
        can
    }

    /// `POST /api/update/settings`.
    pub fn set_auto(&self, auto: bool) {
        self.keep_settings(auto, self.settings().1);
    }

    // -----------------------------------------------------------------------------------------
    // What the shell asks

    /// When a restart was asked for.
    pub fn restart_asked(&self) -> Option<Instant> {
        self.lock().restart.as_ref().map(|r| r.0)
    }

    /// Called when the shell ends: a download stops, a swap under way finishes. Returns what to
    /// start, when a restart was asked for.
    pub fn finish(&self) -> Option<Relaunch> {
        let worker = {
            let mut state = self.lock();
            state.transfer.stop.store(true, Ordering::Relaxed);
            state.worker.take()
        };
        if let Some(worker) = worker {
            let _ = worker.join();
        }
        let mut state = self.lock();
        // Let go of the folder, so that the new version can empty it.
        state.workshop = None;
        let (_, project) = state.restart.take()?;
        let Mode::Portable(kind) = self.config.mode else { return None };
        Some(Relaunch { shell: self.config.program.join(kind.shell()), project })
    }

    // -----------------------------------------------------------------------------------------
    // The work

    fn work(&self, kind: Kind, version: Version, transfer: &Transfer) {
        let result = self.replace(kind, version, transfer);
        let mut state = self.lock();
        match result {
            Ok(workshop) => {
                state.notes.push(format!("{version} is in place and runs from the next start"));
                state.workshop = Some(workshop);
                state.phase = Phase::Ready;
            }
            Err(Failure("stopped", _)) => {
                state.notes.push("the update was stopped".to_string());
                state.phase = Phase::Idle;
                state.version = None;
                state.total = 0;
                state.transfer = Arc::default();
            }
            Err(failure) => {
                state.notes.push(format!("the update failed ({}): {}", failure.0, failure.1));
                state.phase = Phase::Failed;
                state.failure = Some(failure);
            }
        }
    }

    /// Takes the folder of the update, does it, and leaves no trace of one that did not work.
    fn replace(&self, kind: Kind, version: Version, transfer: &Transfer) -> Result<Workshop, Failure> {
        let program = &self.config.program;
        let workshop = Workshop::open(program).map_err(|refusal| match refusal {
            Refusal::Busy => Failure("busy", "another window is updating this copy".to_string()),
            Refusal::Io(e) => Failure("not-writable", format!("{}: {e}", program.display())),
        })?;
        let begun = workshop
            .settle(kind.shell())
            .map_err(|e| Failure("busy", format!("what the last update left cannot be deleted yet: {e}")));
        match begun.and_then(|()| self.replace_in(&workshop, kind, version, transfer)) {
            Ok(()) => Ok(workshop),
            Err(failure) => {
                workshop.clear_away(kind.shell());
                Err(failure)
            }
        }
    }

    fn replace_in(
        &self,
        workshop: &Workshop,
        kind: Kind,
        version: Version,
        transfer: &Transfer,
    ) -> Result<(), Failure> {
        let package = kind.package(version);
        let disk = |code: &'static str, e: std::io::Error| match Trouble::disk(&e, "the update folder") {
            Trouble::DiskFull => Failure::from(Trouble::DiskFull),
            _ => Failure(code, e.to_string()),
        };
        let go_on = || if transfer.stopped() { Err(Failure::from(Trouble::Stopped)) } else { Ok(()) };

        // The sums first: without one for the package there is nothing to download.
        let (feed, curl) = (&self.config.feed, &self.config.curl);
        let sums = workshop.file(feed::SUMS);
        curl.download(&feed.download(version, feed::SUMS), &sums, MAX_SUMS, transfer)?;
        let sums =
            String::from_utf8(std::fs::read(&sums).map_err(|e| disk("download", e))?).unwrap_or_default();
        let expected = feed::sum_for(&sums, &package)
            .ok_or_else(|| Failure("sums", format!("{} has no sum for {package}", feed::SUMS)))?;
        let file = workshop.file("package");
        curl.download(&feed.download(version, &package), &file, MAX_PACKAGE, transfer)?;

        self.lock().phase = Phase::Verifying;
        let bytes = std::fs::read(&file).map_err(|e| disk("download", e))?;
        let sum = crate::encode::hex(&sha256::Sha256::digest(&bytes));
        if sum != expected {
            return Err(Failure("checksum", format!("{package} has the sum {sum}, not {expected}")));
        }
        go_on()?;
        let files = archive::read(kind, &bytes).map_err(|e| Failure("package", e))?;
        let new = workshop.new_version();
        archive::write(&files, &format!("Looma-{version}"), &new).map_err(|e| disk("package", e))?;
        for name in kind.company().iter().chain(&[kind.shell()]) {
            if !std::fs::metadata(new.join(name)).is_ok_and(|m| m.is_file() && m.len() > 0) {
                return Err(Failure("package", format!("the package has no {name}")));
            }
        }
        // The new shell has to run here and be the version its name says, before it replaces one
        // that does: an older program under a newer name is caught by this.
        let says = relaunch::version_of(&new.join(kind.shell())).map_err(|e| Failure("package", e))?;
        if says != format!("looma {version}") {
            return Err(Failure("package", format!("the new program says it is {says:?}, not {version}")));
        }

        {
            // From here on there is no stopping.
            let mut state = self.lock();
            go_on()?;
            state.phase = Phase::Installing;
        }
        workshop.swap(kind.shell()).map_err(|e| Failure("install", e))
    }

    // -----------------------------------------------------------------------------------------
    // What is remembered between runs

    /// Whether to check at start, and when the last check was (seconds since 1970). They are kept
    /// here and not by the page because the page's own storage belongs to its address, and the
    /// port in it is another one on every run.
    fn settings(&self) -> (bool, u64) {
        let json = std::fs::read_to_string(&self.config.settings).ok().and_then(|t| Json::parse(&t).ok());
        let get = |key: &str| json.as_ref().and_then(|j| j.get(key));
        let checked = get("checked").and_then(Json::as_i64).and_then(|n| u64::try_from(n).ok());
        (get("auto").and_then(Json::as_bool).unwrap_or(true), checked.unwrap_or(0))
    }

    fn keep_settings(&self, auto: bool, checked: u64) {
        let json = Json::obj().with("auto", Json::Bool(auto)).with("checked", Json::Num(checked as f64));
        let path = &self.config.settings;
        let kept = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
            let text = json.to_compact().into_bytes();
            crate::grants::write_through_neighbour(path, &mut text.as_slice(), text.len() as u64)
        });
        if let Err(e) = kept {
            self.lock().notes.push(format!("cannot write {}: {e}", path.display()));
        }
    }
}

fn outcome(word: &str) -> Json {
    Json::obj().with("outcome", Json::str(word))
}

/// A day has passed since the last check. A last check in the future is a clock that was wrong.
fn is_due(last: u64, now: u64) -> bool {
    last > now || now - last >= DAY
}
