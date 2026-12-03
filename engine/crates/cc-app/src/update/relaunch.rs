//! Ending this shell and starting the new one. Adapted from Repackshot (`spawn_detached` of
//! `engine/crates/rt-app/src/process.rs`, same owner and licence).

use crate::lifetime::Process;
use std::ffi::OsString;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The page has this long to get its answer.
const ANSWER: Duration = Duration::from_secs(1);
/// The window has this long to close when its page asks it to; then it is closed for it.
const CLOSE: Duration = Duration::from_secs(6);

/// What the shell does about a restart that was asked for `waited` ago.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RestartStep {
    Wait,
    /// The window is gone, or was never this shell's to close.
    Go,
    /// The browser did not close the window by itself.
    CloseWindow,
}

pub fn restart_step(waited: Duration, window: Process) -> RestartStep {
    match window {
        Process::Running if waited > CLOSE => RestartStep::CloseWindow,
        Process::Running => RestartStep::Wait,
        Process::Ended | Process::None if waited > ANSWER => RestartStep::Go,
        Process::Ended | Process::None => RestartStep::Wait,
    }
}

/// The new version, to be started as the last thing this process does.
#[derive(Debug, PartialEq)]
pub struct Relaunch {
    pub shell: PathBuf,
    pub project: Option<PathBuf>,
}

impl Relaunch {
    /// The command line: the options this shell was given, and the project that was open.
    fn arguments(&self, port: u16, data_dir: Option<&Path>) -> Vec<OsString> {
        let mut arguments: Vec<OsString> = vec!["--after-update".into()];
        if port != 0 {
            arguments.extend(["--port".into(), port.to_string().into()]);
        }
        if let Some(dir) = data_dir {
            arguments.extend(["--data-dir".into(), dir.into()]);
        }
        if let Some(project) = &self.project {
            arguments.extend(["--".into(), project.into()]);
        }
        arguments
    }

    /// Starts it on its own: no console, no input, a process group of its own, so it stays when
    /// this process ends.
    pub fn start(&self, port: u16, data_dir: Option<&Path>) -> io::Result<()> {
        let mut command = Command::new(&self.shell);
        command.args(self.arguments(port, data_dir));
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
            command.creation_flags(0x0000_0008 | 0x0000_0200);
        }
        command.spawn().map(drop)
    }
}

/// What a shell answers to `--version`.
pub fn version_of(shell: &Path) -> Result<String, String> {
    let mut tries = 0;
    let mut child = loop {
        let mut command = Command::new(shell);
        command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        crate::dialogs::hide_console(&mut command);
        match command.spawn() {
            Ok(child) => break child,
            // The file was just written: a program started by another thread at that moment may
            // still hold it open, and Linux then refuses to run it.
            Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && tries < 40 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("the new program does not start: {e}")),
        }
    };
    let pipe = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(200).read_to_string(&mut text);
        }
        text
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("the new program does not run: {status}")),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the new program does not answer".to_string());
            }
        }
    }
    Ok(reader.join().unwrap_or_default().trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_waits_for_the_window_and_not_for_ever() {
        let step = |ms: u64, window| restart_step(Duration::from_millis(ms), window);
        assert_eq!(step(100, Process::Running), RestartStep::Wait);
        assert_eq!(step(5_900, Process::Running), RestartStep::Wait);
        assert_eq!(step(6_100, Process::Running), RestartStep::CloseWindow);
        for gone in [Process::Ended, Process::None] {
            assert_eq!(step(100, gone), RestartStep::Wait, "the page is still waiting for its answer");
            assert_eq!(step(1_100, gone), RestartStep::Go);
        }
    }

    #[test]
    fn the_new_shell_gets_the_options_of_the_old_and_the_open_project() {
        let text = |r: Relaunch, port, dir: Option<&str>| {
            r.arguments(port, dir.map(Path::new))
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let plain = Relaunch { shell: "looma".into(), project: None };
        assert_eq!(text(plain, 0, None), ["--after-update"]);
        let full = Relaunch { shell: "looma".into(), project: Some("/ropa/-falda azul.looma".into()) };
        assert_eq!(
            text(full, 8123, Some("/data")),
            ["--after-update", "--port", "8123", "--data-dir", "/data", "--", "/ropa/-falda azul.looma"]
        );
    }
}
