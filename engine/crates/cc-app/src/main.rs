//! `looma`: the desktop shell for Linux and Windows.
//!
//! It is a local web server that serves the interface from memory, a browser window opened on
//! it, and the file dialogs a web page cannot show by itself. The contract between the two is
//! `docs/HOST.md`, section 1.
//!
//! The shell uses no library but `std`: the system does the rest through the programs it already
//! has (a browser, `zenity` or PowerShell), each started as a separate process.

// A release build for Windows is a window program: started from the menu, it must not open a
// console. Debug builds keep theirs, to show panics.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;
mod browser;
// Used by the build script to fill the table of embedded files; here only to be tested.
#[cfg(test)]
mod content_type;
mod dialogs;
mod encode;
mod grants;
mod http;
mod lifetime;
mod log;
mod secret;
mod server;
mod system;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod update;

use cc_engine::VERSION;
use lifetime::{Lifetime, Process};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const USAGE: &str = "\
looma - garment design

USAGE
  looma [project.looma] [--port N] [--data-dir DIR] [--serve-only]
  looma --version
  looma --help

Opens Looma in a window of its own, with the project if one is named.

OPTIONS
  --port N        Serve on this port of 127.0.0.1 (default: one the system picks).
  --data-dir DIR  Keep the log and the window's browser profile here
                  (default: $XDG_DATA_HOME/looma or ~/.local/share/looma;
                  on Windows %LOCALAPPDATA%\\Looma).
  --serve-only    Open no window: print the address to open and serve until killed,
                  or until a page that connected goes away.
  --after-update  What a version adds when it starts the next one: wait for the port
                  while the version before ends.

ENVIRONMENT
  LOOMA_BROWSER  The Chromium-family browser to show the window with.

EXIT STATUS
  0 the window was closed, 1 the shell could not start, 2 the command line was wrong.
";

/// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
struct Options {
    project: Option<PathBuf>,
    port: u16,
    data_dir: Option<PathBuf>,
    serve_only: bool,
    after_update: bool,
}

#[derive(Debug, PartialEq)]
enum Invocation {
    Run(Options),
    Version,
    Help,
}

/// Reads the command line. Options take their value as the next argument or after `=`; `--`
/// ends the options, for a project whose name starts with a dash.
fn parse_arguments(arguments: &[OsString]) -> Result<Invocation, String> {
    let mut options = Options::default();
    let mut only_files = false;
    let mut i = 0;
    while i < arguments.len() {
        let argument = &arguments[i];
        i += 1;
        // A file name need not be UTF-8; an option always is.
        let text = argument.to_str().unwrap_or("");
        if only_files || !text.starts_with('-') || text == "-" {
            if options.project.is_some() {
                return Err("only one project can be opened".to_string());
            }
            options.project = Some(PathBuf::from(argument));
            continue;
        }
        let (name, inline) = match text.split_once('=') {
            Some((name, value)) => (name, Some(OsString::from(value))),
            None => (text, None),
        };
        let value = |i: &mut usize| -> Result<OsString, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            let next = arguments.get(*i).cloned().ok_or_else(|| format!("{name} needs a value"))?;
            *i += 1;
            Ok(next)
        };
        match name {
            "--" if inline.is_none() => only_files = true,
            "--help" | "-h" if inline.is_none() => return Ok(Invocation::Help),
            "--version" | "-V" if inline.is_none() => return Ok(Invocation::Version),
            "--serve-only" if inline.is_none() => options.serve_only = true,
            "--after-update" if inline.is_none() => options.after_update = true,
            "--port" => {
                let text = value(&mut i)?;
                options.port = text.to_str().and_then(|t| t.parse().ok()).ok_or_else(|| {
                    format!("--port must be a number from 0 to 65535, not '{}'", text.to_string_lossy())
                })?;
            }
            "--data-dir" => {
                let dir = value(&mut i)?;
                if dir.is_empty() {
                    return Err("--data-dir needs a folder".to_string());
                }
                options.data_dir = Some(PathBuf::from(dir));
            }
            _ => return Err(format!("unknown option {text}")),
        }
    }
    Ok(Invocation::Run(options))
}

fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    // A closed pipe is not an error worth reporting.
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse_arguments(&arguments) {
        Ok(Invocation::Help) => {
            print(USAGE);
            ExitCode::SUCCESS
        }
        Ok(Invocation::Version) => {
            print(&format!("looma {VERSION}\n"));
            ExitCode::SUCCESS
        }
        Ok(Invocation::Run(options)) => run(options),
        Err(message) => {
            eprintln!("looma: {message}");
            eprintln!("Try 'looma --help'.");
            ExitCode::from(2)
        }
    }
}

fn run(options: Options) -> ExitCode {
    let data_dir = options.data_dir.clone().unwrap_or_else(system::data_dir);
    // The browser is given this folder on its command line, so it has to be a full path.
    let data_dir = std::path::absolute(&data_dir).unwrap_or(data_dir);
    let log = log::Log::open(&data_dir);
    log.line(&format!("looma {VERSION} starting ({})", std::env::consts::OS));
    if assets::PLACEHOLDER {
        log.line("this program was built without the interface: it shows a placeholder page");
    }

    // A project that cannot be found is said, and the application opens without it: from a
    // file manager there is nowhere to show an error but the application itself.
    let startup = options.project.as_ref().and_then(|project| {
        match grants::resolve(project).and_then(|path| std::fs::metadata(&path).map(|meta| (path, meta))) {
            Ok((path, meta)) if meta.is_file() => Some(path),
            Ok(_) => {
                log.error(&format!("{} is not a file", project.display()));
                None
            }
            Err(e) => {
                log.error(&format!("cannot open {}: {e}", project.display()));
                None
            }
        }
    });
    if let Some(path) = &startup {
        log.line(&format!("project: {}", path.display()));
    }

    let dialogs = dialogs::detect();
    log.line(&format!("dialogs: {}", dialogs.describe()));
    if options.after_update {
        wait_for_port(options.port, Duration::from_secs(10));
    }
    let update = update::Updater::new(update::Config::of_this_copy(&data_dir, !options.serve_only));
    update.tidy_in_background();
    let port = if options.port == 0 { usual_port(&data_dir) } else { options.port };
    let shared = match server::start(server::Config { port, dialogs, startup, log, update }) {
        Ok(shared) => shared,
        // The server has said why, in the log and on standard error.
        Err(_) => return ExitCode::FAILURE,
    };
    let log = &shared.log;
    // The token stays out of the log: it is the one secret of the run.
    log.line(&format!("serving on http://127.0.0.1:{}/", shared.port));
    if options.port == 0 && port == 0 {
        remember_port(&data_dir, shared.port);
    }

    let mut child = None;
    let mut could_not_open = false;
    if options.serve_only {
        print(&format!("{}\n", shared.url()));
    } else {
        match browser::open(&shared.url(), &data_dir, &mut |line| log.line(&line)) {
            Ok(browser::Window::App { child: process }) => child = Some(process),
            Ok(browser::Window::Tab { .. }) => {}
            Err(message) => {
                could_not_open = true;
                log.error(&message);
                // The address goes to the terminal only: with its token it is not for the log.
                eprintln!("looma: open this address in a browser within a minute: {}", shared.url());
            }
        }
    }

    let mut life = Lifetime::new(Instant::now(), options.serve_only, child.is_some());
    let mut handed_off = false;
    let mut connected = false;
    let end = loop {
        std::thread::sleep(Duration::from_millis(250));
        let mut left_cleanly = true;
        let process = match child.as_mut().map(|c| c.try_wait()) {
            None => Process::None,
            Some(Ok(None)) => Process::Running,
            Some(Ok(Some(status))) => {
                left_cleanly = status.success();
                Process::Ended
            }
            // A process that can no longer be asked about is as good as gone.
            Some(Err(_)) => Process::Ended,
        };
        let last_alive = shared.last_alive();
        if !connected && last_alive.is_some() {
            connected = true;
            log.line("the page is alive");
        }
        for line in shared.update.take_notes() {
            log.line(&line);
        }
        if let Some(asked) = shared.update.restart_asked() {
            match update::restart_step(asked.elapsed(), process) {
                update::RestartStep::Wait => continue,
                update::RestartStep::Go => break lifetime::End::Restarting,
                update::RestartStep::CloseWindow => {
                    if let Some(window) = child.as_mut() {
                        let _ = window.kill();
                        let _ = window.wait();
                    }
                    break lifetime::End::Restarting;
                }
            }
        }
        if let Some(end) = life.look(Instant::now(), process, last_alive) {
            break end;
        }
        if !handed_off && life.handed_off(child.is_some()) {
            handed_off = true;
            log.line(if left_cleanly {
                "the browser handed the page to one already running; watching the heartbeat instead"
            } else {
                "the browser ended at once with an error; watching the heartbeat in case a window opened"
            });
        }
    };

    log.line(&format!("ending: {}", end.describe()));
    // Dialogs still open belong to a window that is gone: tell them to close, and give them a
    // moment to do it before the process ends.
    shared.closing.store(true, Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(2);
    while shared.dialog_is_open() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    // Stops a download; a swap of files under way is let finish.
    let relaunch = shared.update.finish();
    for line in shared.update.take_notes() {
        log.line(&line);
    }
    if let Some(next) = relaunch {
        if let Err(e) = next.start(options.port, options.data_dir.as_deref()) {
            log.error(&format!("cannot start {}: {e}; start Looma again by hand", next.shell.display()));
            return ExitCode::FAILURE;
        }
    }
    if could_not_open && end == lifetime::End::NeverConnected {
        // No window, and nobody opened the address by hand: the shell did not start.
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// The port this copy served on the first time, if it is free now, else 0 (one the system picks).
/// A browser keeps what a page stores by its address, port included: with a new port at every start
/// the language, the panels' widths and the installed plugins would be forgotten each time.
fn usual_port(data_dir: &Path) -> u16 {
    let port = std::fs::read_to_string(data_dir.join(PORT_FILE)).ok().and_then(|t| t.trim().parse().ok());
    // Ports under 1024 are the system's: a file that names one was not written here.
    port.filter(|&p: &u16| p >= 1024)
        .filter(|&p| std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, p)).is_ok())
        .unwrap_or(0)
}

/// Keeps the port for the next start, unless one is kept already (then this is a second window, or
/// another program has the usual one for now). Not being able to is no reason to stop.
fn remember_port(data_dir: &Path, port: u16) {
    let file = data_dir.join(PORT_FILE);
    if !file.exists() {
        let _ = std::fs::write(file, format!("{port}\n"));
    }
}

const PORT_FILE: &str = "port.txt";

/// Waits for a port the version before may still hold. Port 0 is nobody's.
fn wait_for_port(port: u16, patience: Duration) {
    let deadline = Instant::now() + patience;
    while port != 0
        && Instant::now() < deadline
        && std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).is_err()
    {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod command_line_tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Invocation, String> {
        parse_arguments(&arguments.iter().map(OsString::from).collect::<Vec<_>>())
    }

    fn options(arguments: &[&str]) -> Options {
        match parse(arguments) {
            Ok(Invocation::Run(options)) => options,
            other => panic!("{arguments:?} gave {other:?}"),
        }
    }

    #[test]
    fn the_port_is_the_same_next_time_unless_somebody_has_it() {
        let dir = std::env::temp_dir().join(format!("looma-port-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(usual_port(&dir), 0);
        let taken = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        remember_port(&dir, port);
        assert_eq!(usual_port(&dir), 0, "somebody has it");
        remember_port(&dir, port.wrapping_add(1).max(1024));
        drop(taken);
        assert_eq!(usual_port(&dir), port, "the first one stays");
        std::fs::write(dir.join(PORT_FILE), "80").unwrap();
        assert_eq!(usual_port(&dir), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn no_arguments_run_with_the_defaults() {
        let expected =
            Options { project: None, port: 0, data_dir: None, serve_only: false, after_update: false };
        assert_eq!(options(&[]), expected);
    }

    #[test]
    fn every_option_is_read_in_any_order() {
        let expected = Options {
            project: Some(PathBuf::from("shirt.looma")),
            port: 8123,
            data_dir: Some(PathBuf::from("/tmp/data")),
            serve_only: true,
            after_update: false,
        };
        assert_eq!(
            options(&["shirt.looma", "--port", "8123", "--data-dir", "/tmp/data", "--serve-only"]),
            expected
        );
        assert_eq!(
            options(&["--serve-only", "--data-dir=/tmp/data", "--port=8123", "shirt.looma"]),
            expected
        );
    }

    #[test]
    fn the_next_version_is_started_with_options_this_one_understands() {
        let after =
            options(&["--after-update", "--port", "8123", "--data-dir", "/data", "--", "/a/-b.looma"]);
        assert!(after.after_update && !after.serve_only);
        assert_eq!((after.port, after.project), (8123, Some(PathBuf::from("/a/-b.looma"))));
    }

    #[test]
    fn a_port_that_is_still_taken_is_waited_for() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let began = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            drop(held);
        });
        wait_for_port(port, Duration::from_secs(10));
        assert!(began.elapsed() >= Duration::from_millis(200) && began.elapsed() < Duration::from_secs(5));
        // No port to wait for, or one that never comes free: it does not wait for ever.
        wait_for_port(0, Duration::from_secs(10));
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn version_and_help_win_over_the_rest() {
        assert_eq!(parse(&["--version"]), Ok(Invocation::Version));
        assert_eq!(parse(&["-V"]), Ok(Invocation::Version));
        assert_eq!(parse(&["--help"]), Ok(Invocation::Help));
        assert_eq!(parse(&["shirt.looma", "-h"]), Ok(Invocation::Help));
    }

    #[test]
    fn a_wrong_command_line_is_refused_with_a_reason() {
        for (arguments, reason) in [
            (&["--port"][..], "--port needs a value"),
            (&["--port", "many"], "--port must be a number"),
            (&["--port", "65536"], "--port must be a number"),
            (&["--port", "-1"], "--port must be a number"),
            (&["--port="], "--port must be a number"),
            (&["--data-dir"], "--data-dir needs a value"),
            (&["--data-dir="], "--data-dir needs a folder"),
            (&["--frobnicate"], "unknown option --frobnicate"),
            (&["--serve-only=yes"], "unknown option --serve-only=yes"),
            (&["--version=1"], "unknown option --version=1"),
            (&["-x"], "unknown option -x"),
            (&["a.looma", "b.looma"], "only one project"),
        ] {
            let message = parse(arguments).expect_err(&format!("{arguments:?}"));
            assert!(message.contains(reason), "{arguments:?}: {message}");
        }
    }

    #[test]
    fn two_dashes_end_the_options() {
        assert_eq!(options(&["--", "--odd-name.looma"]).project, Some(PathBuf::from("--odd-name.looma")));
        assert_eq!(options(&["--serve-only", "--", "-"]).project, Some(PathBuf::from("-")));
        assert!(parse(&["--", "--serve-only", "x"]).is_err(), "after '--' both are projects");
    }

    #[cfg(unix)]
    #[test]
    fn a_project_name_that_is_not_utf8_is_kept_as_it_is() {
        use std::os::unix::ffi::OsStringExt;
        let name = OsString::from_vec(b"caf\xe9.looma".to_vec());
        let parsed = parse_arguments(&[name.clone(), OsString::from("--serve-only")]).unwrap();
        assert_eq!(
            parsed,
            Invocation::Run(Options {
                project: Some(PathBuf::from(name)),
                serve_only: true,
                ..Options::default()
            })
        );
    }

    #[test]
    fn the_usage_names_every_option() {
        for option in
            ["--port", "--data-dir", "--serve-only", "--after-update", "--version", "--help", "LOOMA_BROWSER"]
        {
            assert!(USAGE.contains(option), "{option}");
        }
    }
}
