//! The application window: a Chromium-family browser run in its "app" mode, which shows one page
//! in a window of its own with no tabs and no address bar.
//!
//! The browser gets a profile folder of its own under the shell's data folder, so the window
//! belongs to a browser process the shell started and can watch: when that process ends, the
//! window was closed. With no such browser installed, the page opens in the person's default
//! browser instead, and only the page's heartbeat tells the shell when it is gone.

use crate::system;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Chromium-family browsers on Linux, by the names they install on `PATH`, in order of
/// preference.
#[cfg_attr(windows, allow(dead_code))]
const LINUX_BROWSERS: [&str; 7] = [
    "chromium",
    "chromium-browser",
    "google-chrome",
    "google-chrome-stable",
    "microsoft-edge",
    "microsoft-edge-stable",
    "brave-browser",
];

/// What the page was opened in.
pub enum Window {
    /// An application window; `child` is the browser process behind it.
    App { child: Child },
    /// A tab of the default browser, opened by `opener`. Nothing to watch.
    Tab { opener: String },
}

/// Where Edge and Chrome install on Windows: Edge first (every Windows has it), each under the
/// three roots a per-machine or per-user install can use.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_candidates(roots: &[Option<PathBuf>]) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for steps in [
        ["Microsoft", "Edge", "Application", "msedge.exe"],
        ["Google", "Chrome", "Application", "chrome.exe"],
    ] {
        for root in roots.iter().flatten() {
            candidates.push(steps.iter().fold(root.clone(), |path, step| path.join(step)));
        }
    }
    candidates
}

/// The browser to run as the application window, if there is one.
///
/// `wanted` is `$LOOMA_BROWSER` (a path, or a name on `PATH`) and comes first; a value
/// that names nothing is reported and the search goes on as if it were not set.
fn find_app_browser(
    wanted: Option<&OsStr>,
    path: Option<&OsStr>,
    note: &mut dyn FnMut(String),
) -> Option<PathBuf> {
    if let Some(wanted) = wanted.filter(|w| !w.is_empty()) {
        match system::find_program(wanted, path) {
            Some(found) => return Some(found),
            None => note(format!("LOOMA_BROWSER names no program: {}", wanted.to_string_lossy())),
        }
    }
    installed_browser(path)
}

#[cfg(windows)]
fn installed_browser(_path: Option<&OsStr>) -> Option<PathBuf> {
    let roots = ["ProgramFiles(x86)", "ProgramFiles", "LocalAppData"].map(system::variable);
    windows_candidates(&roots).into_iter().find(|candidate| candidate.is_file())
}

#[cfg(not(windows))]
fn installed_browser(path: Option<&OsStr>) -> Option<PathBuf> {
    LINUX_BROWSERS.iter().find_map(|name| system::find_program(OsStr::new(name), path))
}

/// The profile folder the browser is given.
///
/// It is `<data dir>/browser-profile`, except for a browser installed as a snap: a snap cannot
/// write to hidden folders of the home folder (where the data folder is), only to its own
/// `~/snap/<name>/common`, so its profile goes there.
fn profile_dir(program: &Path, data_dir: &Path, home: Option<&Path>) -> PathBuf {
    let in_snap_bin = program.parent().is_some_and(|dir| dir.ends_with("snap/bin"));
    if let (true, Some(home), Some(command)) =
        (in_snap_bin, home, program.file_name().and_then(|n| n.to_str()))
    {
        // A snap's commands are named `<snap>` or `<snap>.<application>`.
        let snap = command.split('.').next().unwrap_or(command);
        return home.join("snap").join(snap).join("common").join("looma").join("browser-profile");
    }
    data_dir.join("browser-profile")
}

/// The arguments that make a Chromium-family browser show `url` as an application window.
fn app_arguments(url: &str, profile: &Path) -> Vec<OsString> {
    let mut profile_option = OsString::from("--user-data-dir=");
    profile_option.push(profile);
    let mut arguments: Vec<OsString> = vec![
        format!("--app={url}").into(),
        profile_option,
        // A new profile would otherwise greet the person with a welcome page and a question.
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
    ];
    if !cfg!(windows) {
        // The window class is what a Linux desktop matches to the application's launcher and icon.
        arguments.push("--class=Looma".into());
    }
    arguments
}

/// The command line that makes `cmd.exe` open `url` in the default browser, or `None` for a URL
/// that cannot be handed to it safely.
///
/// `cmd` does not read its command line the way programs do: `&` separates commands, `%NAME%`
/// is replaced, `^` escapes. Inside double quotes `&` is plain text, so the URL goes in quotes
/// (and `/S` tells `cmd` to take what is between the outer pair as it is); what quotes do not
/// tame (`%`, `"`, `^`, `!`, control characters) is simply not accepted. The shell's own URL is
/// digits, letters and `:/#=.`, so this refuses nothing it ever builds. The empty `""` is the
/// window title `start` would otherwise take the URL for.
#[cfg_attr(not(windows), allow(dead_code))]
fn cmd_start_line(url: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || ":/#=.&?-_~+,;@[]".contains(c);
    if url.is_empty()
        || !url.chars().all(plain)
        || !(url.starts_with("http://") || url.starts_with("https://"))
    {
        return None;
    }
    Some(format!("/D /S /C \"start \"\" \"{url}\"\""))
}

/// Opens `url` in the default browser.
fn open_tab(url: &str) -> Result<Window, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let line = cmd_start_line(url).ok_or("the address cannot be passed to cmd")?;
        let cmd = system::windows_system_program(&["cmd.exe"]);
        let mut command = Command::new(&cmd);
        // `raw_arg` writes the line as it is; the usual quoting of arguments is not `cmd`'s.
        command.raw_arg(line);
        crate::dialogs::hide_console(&mut command);
        quiet(&mut command).spawn().map_err(|e| format!("cannot start {}: {e}", cmd.display()))?;
        Ok(Window::Tab { opener: cmd.display().to_string() })
    }
    #[cfg(not(windows))]
    {
        let opener =
            system::find_on_path("xdg-open").ok_or("no browser was found, and no xdg-open to ask for one")?;
        // One argument, no shell: the '#' of the address needs no care here.
        let mut child = quiet(Command::new(&opener).arg(url))
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", opener.display()))?;
        // `xdg-open` ends as soon as it has passed the address on; collect it so it leaves no zombie.
        std::thread::spawn(move || child.wait());
        Ok(Window::Tab { opener: opener.display().to_string() })
    }
}

/// A browser writes a great deal to its standard streams; none of it belongs in a terminal.
fn quiet(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

/// Opens the page: as an application window if a suitable browser is installed, else in the
/// default browser. `note` receives lines for the log.
pub fn open(url: &str, data_dir: &Path, note: &mut dyn FnMut(String)) -> Result<Window, String> {
    let wanted = std::env::var_os("LOOMA_BROWSER");
    let path = std::env::var_os("PATH");
    if let Some(program) = find_app_browser(wanted.as_deref(), path.as_deref(), note) {
        let profile = profile_dir(&program, data_dir, system::home().as_deref());
        if let Err(e) = std::fs::create_dir_all(&profile) {
            note(format!("cannot create the browser profile {}: {e}", profile.display()));
        }
        match quiet(Command::new(&program).args(app_arguments(url, &profile))).spawn() {
            Ok(child) => {
                note(format!("window: {} (profile {})", program.display(), profile.display()));
                return Ok(Window::App { child });
            }
            Err(e) => note(format!("cannot start {}: {e}; trying the default browser", program.display())),
        }
    } else {
        note("no Chromium-family browser found; opening the default browser instead".to_string());
    }
    let window = open_tab(url)?;
    if let Window::Tab { opener } = &window {
        note(format!("default browser, through {opener}"));
    }
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "http://127.0.0.1:49152/#token=0123456789abcdef0123456789abcdef";

    #[test]
    fn the_browser_is_run_as_an_application_window_with_its_own_profile() {
        let arguments: Vec<String> = app_arguments(URL, Path::new("/data/browser-profile"))
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            arguments[..4],
            [
                format!("--app={URL}").as_str(),
                "--user-data-dir=/data/browser-profile",
                "--no-first-run",
                "--no-default-browser-check"
            ]
        );
        if cfg!(windows) {
            assert_eq!(arguments.len(), 4);
        } else {
            assert_eq!(arguments[4..], ["--class=Looma"]);
        }
    }

    #[test]
    fn the_profile_lives_in_the_data_folder_except_for_a_snap() {
        let data = Path::new("/home/ana/.local/share/looma");
        let home = Some(Path::new("/home/ana"));
        let profile = |program: &str| profile_dir(Path::new(program), data, home);
        assert_eq!(profile("/usr/bin/google-chrome"), data.join("browser-profile"));
        assert_eq!(profile("/opt/chromium/chromium"), data.join("browser-profile"));
        assert_eq!(profile("/usr/bin/snap"), data.join("browser-profile"));
        assert_eq!(
            profile("/snap/bin/chromium"),
            Path::new("/home/ana/snap/chromium/common/looma/browser-profile")
        );
        assert_eq!(
            profile("/var/lib/snapd/snap/bin/chromium.launcher"),
            Path::new("/home/ana/snap/chromium/common/looma/browser-profile")
        );
        // Without a home folder there is no snap folder to use.
        assert_eq!(profile_dir(Path::new("/snap/bin/chromium"), data, None), data.join("browser-profile"));
    }

    #[test]
    fn windows_browsers_are_edge_everywhere_then_chrome_everywhere() {
        let roots = [Some(PathBuf::from("x86")), None, Some(PathBuf::from("local"))];
        let candidates = windows_candidates(&roots);
        let edge = |root: &str| {
            Path::new(root).join("Microsoft").join("Edge").join("Application").join("msedge.exe")
        };
        let chrome =
            |root: &str| Path::new(root).join("Google").join("Chrome").join("Application").join("chrome.exe");
        assert_eq!(candidates, [edge("x86"), edge("local"), chrome("x86"), chrome("local")]);
        assert!(windows_candidates(&[None, None, None]).is_empty());
    }

    #[test]
    fn the_address_reaches_cmd_inside_quotes() {
        assert_eq!(cmd_start_line(URL).unwrap(), format!("/D /S /C \"start \"\" \"{URL}\"\""));
        // '&' and '#' are plain text between the quotes.
        let with_query = "http://127.0.0.1:8000/?a=1&b=2#token=ff";
        assert_eq!(cmd_start_line(with_query).unwrap(), format!("/D /S /C \"start \"\" \"{with_query}\"\""));
    }

    #[test]
    fn an_address_cmd_could_misread_is_refused() {
        for bad in [
            "",
            "http://127.0.0.1/\"&calc&\"",
            "http://127.0.0.1/%USERNAME%",
            "http://127.0.0.1/%20",
            "http://127.0.0.1/a^b",
            "http://127.0.0.1/a!b",
            "http://127.0.0.1/a b",
            "http://127.0.0.1/a\nb",
            "http://127.0.0.1/a|b",
            "http://127.0.0.1/a<b",
            "http://127.0.0.1/a>b",
            "http://127.0.0.1/(a)",
            "http://127.0.0.1/a'b",
            "http://127.0.0.1/a`b",
            "http://127.0.0.1/a$b",
            "http://127.0.0.1/ñ",
            "calc.exe",
            "file:///C:/Windows/System32/calc.exe",
            "/D /C calc",
        ] {
            assert_eq!(cmd_start_line(bad), None, "{bad:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn browsers_are_tried_in_order_and_the_override_comes_first() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testing::TempDir::new("browser-find");
        let install = |name: &str| {
            let file = dir.path().join(name);
            std::fs::write(&file, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            file
        };
        let path = dir.path().as_os_str();
        let mut notes: Vec<String> = Vec::new();
        let mut find = |wanted: Option<&str>| {
            find_app_browser(wanted.map(OsStr::new), Some(path), &mut |line| notes.push(line))
        };

        assert_eq!(find(None), None);
        let brave = install("brave-browser");
        let chrome = install("google-chrome");
        install("firefox");
        assert_eq!(find(None), Some(chrome.clone()), "the earlier name of the list wins");
        let chromium = install("chromium");
        assert_eq!(find(None), Some(chromium.clone()));

        // The override: a name on PATH, a full path, and a program that is not in the list.
        assert_eq!(find(Some("brave-browser")), Some(brave));
        assert_eq!(find(Some(chrome.to_str().unwrap())), Some(chrome));
        assert_eq!(find(Some("firefox")), Some(dir.path().join("firefox")));
        assert_eq!(find(Some("")), Some(chromium.clone()), "set to nothing is not set");
        // One that names nothing is said, and the search goes on.
        assert_eq!(find(Some("/no/such/browser")), Some(chromium));
        assert_eq!(notes, ["LOOMA_BROWSER names no program: /no/such/browser"]);
    }
}
