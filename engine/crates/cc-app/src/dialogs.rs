//! Native file dialogs, by running the system's own dialog program.
//!
//! The shell links to no toolkit (the workspace allows no `unsafe`, so no foreign calls): on
//! Linux it runs `zenity` or `kdialog`, on Windows a PowerShell script that shows the standard
//! dialogs of Windows Forms. What the page sends (a suggested name, extensions) is checked here
//! and then handed over as arguments or environment variables, never as text a shell or
//! PowerShell would read as code.

use crate::encode;
use cc_core::json::Json;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The dialog program found on this system.
#[derive(Clone, Debug, PartialEq)]
pub enum Backend {
    /// None: the page falls back to the browser's own file picker and download.
    None,
    /// `zenity` 4 or later: its save dialog always asks before replacing a file.
    Zenity(PathBuf),
    /// `zenity` 3 or earlier: it asks only when run with `--confirm-overwrite`, an option
    /// that version 4 ignores with a warning and promises to drop.
    Zenity3(PathBuf),
    Kdialog(PathBuf),
    PowerShell(PathBuf),
}

/// One dialog to show.
pub struct Request<'a> {
    pub save: bool,
    /// Already checked: each is `[a-z0-9]{1,8}`.
    pub extensions: &'a [String],
    /// Already cleaned: a bare file name.
    pub suggested: Option<&'a str>,
    /// The folder the dialog starts in.
    pub directory: Option<&'a Path>,
}

/// Looks for a dialog program.
pub fn detect() -> Backend {
    if cfg!(windows) {
        let powershell =
            crate::system::windows_system_program(&["WindowsPowerShell", "v1.0", "powershell.exe"]);
        return if powershell.is_file() { Backend::PowerShell(powershell) } else { Backend::None };
    }
    // With no display there is nowhere to show a dialog, whatever is installed.
    let display = ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|v| crate::system::variable(v).is_some());
    if !display {
        return Backend::None;
    }
    if let Some(zenity) = crate::system::find_on_path("zenity") {
        let version =
            Command::new(&zenity).arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output();
        let version =
            version.map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default();
        return if zenity_is_old(&version) { Backend::Zenity3(zenity) } else { Backend::Zenity(zenity) };
    }
    crate::system::find_on_path("kdialog").map_or(Backend::None, Backend::Kdialog)
}

/// Whether `zenity --version` names a version before 4. A text that names no version at all
/// counts as old: an option the program then refuses shows as an error, while a file replaced
/// without a question would show as nothing.
fn zenity_is_old(version: &str) -> bool {
    let major = version.trim().split('.').next().and_then(|n| n.parse::<u32>().ok());
    major.is_none_or(|major| major < 4)
}

/// The `extensions` of a dialog request: a list of at most 16 words of `[a-z0-9]{1,8}`.
/// They end up in filter patterns, so nothing else is let through.
pub fn extensions_of(body: &Json) -> Result<Vec<String>, String> {
    let Some(value) = body.get("extensions") else { return Ok(Vec::new()) };
    let items = value.as_array().ok_or("'extensions' must be a list")?;
    if items.len() > 16 {
        return Err("'extensions' takes at most 16 entries".into());
    }
    let mut extensions: Vec<String> = Vec::new();
    for item in items {
        let text = item.as_str().ok_or("an extension must be text")?;
        let plain = (1..=8).contains(&text.len())
            && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !plain {
            return Err("an extension is 1 to 8 lower-case letters or digits, without the dot".into());
        }
        if !extensions.iter().any(|e| e == text) {
            extensions.push(text.to_string());
        }
    }
    Ok(extensions)
}

/// Turns the name the page suggests into a bare file name: no folders, no control characters,
/// none of the characters Windows forbids in a name, no dots or spaces at either end (which
/// would make a hidden file, or `..`). `None` when nothing is left.
pub fn clean_name(suggested: &str) -> Option<String> {
    let kept: String = suggested
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .take(120)
        .collect();
    let trimmed = kept.trim_matches(|c: char| c == '.' || c.is_whitespace());
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// What a filter is called in the dialog.
fn filter_label(extensions: &[String]) -> &'static str {
    match extensions {
        [one] => match one.as_str() {
            "looma" => "Looma project",
            "png" => "PNG image",
            "obj" => "OBJ model",
            "csv" => "CSV table",
            "lpose" => "Looma pose",
            "lsize" => "Looma mannequin size",
            "lmotion" => "Looma movement",
            "repack" => "Repackshot project",
            "svg" => "SVG drawing",
            "zip" => "ZIP of pictures",
            "lview" => "Looma view settings",
            "ltape" => "Looma measures",
            "dxf" => "DXF drawing",
            "dwg" => "DWG drawing",
            "pdf" => "PDF document",
            "plt" => "HPGL plotter file",
            "glb" => "glTF model",
            "stl" => "STL model",
            "ply" => "PLY model",
            _ => "Files",
        },
        _ => "Files",
    }
}

fn title(save: bool) -> &'static str {
    if save {
        "Save - Looma"
    } else {
        "Open - Looma"
    }
}

/// `*.png *.PNG` for each extension: file names differ by case on Linux, and people's files do.
fn glob_patterns(extensions: &[String]) -> String {
    let mut patterns = Vec::new();
    for e in extensions {
        patterns.push(format!("*.{e}"));
        let upper = e.to_ascii_uppercase();
        if upper != *e {
            patterns.push(format!("*.{upper}"));
        }
    }
    patterns.join(" ")
}

/// Where a Linux dialog starts: the folder, with the suggested name in it for a save. The path
/// is absolute, so it can never be read as an option.
fn start_path(request: &Request) -> Option<OsString> {
    let directory = request.directory.filter(|d| d.is_absolute())?;
    let mut start = directory.as_os_str().to_os_string();
    // The closing separator is what tells "in this folder" from "this file".
    if !start.to_string_lossy().ends_with(std::path::MAIN_SEPARATOR) {
        start.push(std::path::MAIN_SEPARATOR_STR);
    }
    if let (true, Some(name)) = (request.save, request.suggested) {
        start.push(name);
    }
    Some(start)
}

fn zenity_arguments(request: &Request, old: bool) -> Vec<OsString> {
    let mut arguments: Vec<OsString> =
        vec!["--file-selection".into(), format!("--title={}", title(request.save)).into()];
    if request.save {
        arguments.push("--save".into());
        if old {
            arguments.push("--confirm-overwrite".into());
        }
    }
    match (start_path(request), request.save, request.suggested) {
        (Some(start), _, _) => {
            let mut option = OsString::from("--filename=");
            option.push(start);
            arguments.push(option);
        }
        (None, true, Some(name)) => arguments.push(format!("--filename={name}").into()),
        _ => {}
    }
    if !request.extensions.is_empty() {
        let patterns = glob_patterns(request.extensions);
        let shown: Vec<String> = request.extensions.iter().map(|e| format!("*.{e}")).collect();
        let label = filter_label(request.extensions);
        arguments.push(format!("--file-filter={label} ({}) | {patterns}", shown.join(", ")).into());
        arguments.push("--file-filter=All files | *".into());
    }
    arguments
}

fn kdialog_arguments(request: &Request) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = vec!["--title".into(), title(request.save).into()];
    arguments.push(if request.save { "--getsavefilename" } else { "--getopenfilename" }.into());
    // kdialog takes the start folder as a positional argument; ":" means "wherever it was last".
    arguments.push(start_path(request).unwrap_or_else(|| ":looma".into()));
    if !request.extensions.is_empty() {
        let label = filter_label(request.extensions);
        arguments.push(format!("{}|{label}\n*|All files", glob_patterns(request.extensions)).into());
    }
    arguments
}

/// The filter of a Windows dialog: `label|patterns|label|patterns`.
fn windows_filter(extensions: &[String]) -> String {
    if extensions.is_empty() {
        return String::new();
    }
    let patterns: Vec<String> = extensions.iter().map(|e| format!("*.{e}")).collect();
    let label = filter_label(extensions);
    format!("{label} ({})|{}|All files (*.*)|*.*", patterns.join(", "), patterns.join(";"))
}

/// The one script PowerShell ever runs for the shell. It is a constant: everything that varies
/// reaches it through environment variables, which PowerShell reads as plain text.
///
/// The answer goes out as `OK:` and the chosen path as base64 of UTF-8 (so any name survives the
/// console's code page), `CANCEL`, or `ERROR:` and a message in base64.
const POWERSHELL_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
function Send([string]$word, [string]$text) {
    [Console]::Out.Write($word + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($text)))
}
try {
    Add-Type -AssemblyName System.Windows.Forms
    [System.Windows.Forms.Application]::EnableVisualStyles()
    # An owner that stays on top: without one the dialog can open behind the application window.
    $owner = New-Object System.Windows.Forms.Form
    $owner.TopMost = $true
    if ($env:LOOMA_DIALOG -eq 'confirm') {
        $answer = [System.Windows.Forms.MessageBox]::Show($owner, $env:LOOMA_DIALOG_TEXT,
            $env:LOOMA_DIALOG_TITLE, [System.Windows.Forms.MessageBoxButtons]::YesNo,
            [System.Windows.Forms.MessageBoxIcon]::Warning,
            [System.Windows.Forms.MessageBoxDefaultButton]::Button2)
        if ($answer -eq [System.Windows.Forms.DialogResult]::Yes) { Send 'OK:' '' } else { [Console]::Out.Write('CANCEL') }
        exit 0
    }
    if ($env:LOOMA_DIALOG -eq 'save') {
        $dialog = New-Object System.Windows.Forms.SaveFileDialog
        $dialog.OverwritePrompt = $true
        $dialog.AddExtension = $true
    } else {
        $dialog = New-Object System.Windows.Forms.OpenFileDialog
        $dialog.CheckFileExists = $true
        $dialog.Multiselect = $false
    }
    $dialog.Title = $env:LOOMA_DIALOG_TITLE
    if ($env:LOOMA_DIALOG_FILTER) { $dialog.Filter = $env:LOOMA_DIALOG_FILTER }
    if ($env:LOOMA_DIALOG_EXTENSION) { $dialog.DefaultExt = $env:LOOMA_DIALOG_EXTENSION }
    if ($env:LOOMA_DIALOG_NAME) { $dialog.FileName = $env:LOOMA_DIALOG_NAME }
    if ($env:LOOMA_DIALOG_FOLDER) { $dialog.InitialDirectory = $env:LOOMA_DIALOG_FOLDER }
    if ($dialog.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) {
        Send 'OK:' $dialog.FileName
    } else {
        [Console]::Out.Write('CANCEL')
    }
} catch {
    Send 'ERROR:' $_.Exception.Message
    exit 1
}
"#;

/// The arguments PowerShell is run with: no profile, no prompt, and the script as base64 of
/// UTF-16, which is the one way to hand PowerShell a script that no quoting rule can break.
fn powershell_arguments() -> Vec<String> {
    ["-NoLogo", "-NoProfile", "-NonInteractive", "-STA", "-EncodedCommand"]
        .iter()
        .map(|s| s.to_string())
        .chain([encode::base64_encode(&encode::utf16le(POWERSHELL_SCRIPT))])
        .collect()
}

/// The environment variables that carry a request to the script.
fn powershell_environment(request: &Request) -> Vec<(&'static str, OsString)> {
    let mut variables: Vec<(&'static str, OsString)> = vec![
        ("LOOMA_DIALOG", if request.save { "save" } else { "open" }.into()),
        ("LOOMA_DIALOG_TITLE", title(request.save).into()),
        ("LOOMA_DIALOG_FILTER", windows_filter(request.extensions).into()),
        ("LOOMA_DIALOG_EXTENSION", request.extensions.first().cloned().unwrap_or_default().into()),
        ("LOOMA_DIALOG_NAME", request.suggested.filter(|_| request.save).unwrap_or("").into()),
    ];
    let folder = request.directory.map(|d| d.as_os_str().to_os_string()).unwrap_or_default();
    variables.push(("LOOMA_DIALOG_FOLDER", folder));
    variables
}

/// Reads what the script printed: `Ok(Some(text))` for `OK:`, `Ok(None)` for `CANCEL`.
fn parse_powershell_output(stdout: &[u8]) -> Result<Option<String>, String> {
    let text = String::from_utf8_lossy(stdout);
    let text = text.trim().trim_start_matches('\u{feff}');
    let decode = |coded: &str| {
        encode::base64_decode(coded)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| "the dialog script printed something that is not base64 of UTF-8".to_string())
    };
    if text == "CANCEL" {
        Ok(None)
    } else if let Some(coded) = text.strip_prefix("OK:") {
        decode(coded).map(Some)
    } else if let Some(coded) = text.strip_prefix("ERROR:") {
        Err(format!("the dialog script failed: {}", decode(coded)?))
    } else {
        Err("the dialog script printed no answer".to_string())
    }
}

/// Reads what `zenity` or `kdialog` printed: the path and one line break.
fn parse_unix_output(code: Option<i32>, stdout: &[u8]) -> Result<Option<PathBuf>, String> {
    match code {
        Some(0) => {
            let bytes = stdout.strip_suffix(b"\n").unwrap_or(stdout);
            Ok((!bytes.is_empty()).then(|| path_from_bytes(bytes)))
        }
        // Both programs leave with 1 when the person cancels or closes the dialog.
        Some(1) => Ok(None),
        Some(other) => Err(format!("the dialog program ended with status {other}")),
        None => Err("the dialog program was killed".to_string()),
    }
}

/// A file name on Unix is bytes, not necessarily UTF-8, and must come through as it is.
#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(OsString::from_vec(bytes.to_vec()))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// Gives a saved file one of the extensions the page asked for when the person typed a name
/// without one (`shirt` becomes `shirt.looma`). Returns the path and whether it changed.
fn with_extension(path: PathBuf, extensions: &[String]) -> (PathBuf, bool) {
    let Some(first) = extensions.first() else { return (path, false) };
    let has_one = crate::grants::extension(&path).is_some_and(|e| extensions.contains(&e));
    if has_one {
        return (path, false);
    }
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    // A name already ending in a dot gets no second one.
    if !name.to_string_lossy().ends_with('.') {
        name.push(".");
    }
    name.push(first);
    (path.with_file_name(name), true)
}

/// The output and exit status of a dialog program.
struct Finished {
    code: Option<i32>,
    stdout: Vec<u8>,
}

/// A console program started by a program without a console would open a console window of its
/// own on Windows; this flag (`CREATE_NO_WINDOW`) keeps it out of sight.
#[cfg(windows)]
pub fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
pub fn hide_console(_command: &mut Command) {}

/// Runs a dialog program to its end. The dialog blocks only the thread that asked for it; when
/// the shell is closing (`stop`), the program is killed so that no dialog outlives the window.
fn run(mut command: Command, stop: &AtomicBool) -> Result<Finished, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    hide_console(&mut command);
    let mut child = command.spawn().map_err(|e| format!("cannot start {program}: {e}"))?;

    // The output is read on a thread of its own, so this one stays free to watch `stop`.
    let (sender, receiver) = std::sync::mpsc::channel();
    if let Some(mut pipe) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            // A path is short; whatever comes after 64 KiB is read and dropped, so the program
            // never stalls on a full pipe.
            let _ = pipe.by_ref().take(64 * 1024).read_to_end(&mut bytes);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            let _ = sender.send(bytes);
        });
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                return Err(format!("cannot wait for {program}: {e}"));
            }
        }
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the shell is closing".to_string());
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    // The pipe closes when the program ends; the wait only guards against a helper process that
    // inherited it and lives on.
    let stdout = receiver
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| format!("{program} ended but its output did not"))?;
    Ok(Finished { code: status.code(), stdout })
}

impl Backend {
    pub fn available(&self) -> bool {
        *self != Backend::None
    }

    /// For the log.
    pub fn describe(&self) -> String {
        match self {
            Backend::None => "none".to_string(),
            Backend::Zenity(p) | Backend::Zenity3(p) | Backend::Kdialog(p) | Backend::PowerShell(p) => {
                p.display().to_string()
            }
        }
    }

    /// Shows the dialog and waits for the person. `Ok(None)` when they cancel.
    pub fn show(&self, request: &Request, stop: &AtomicBool) -> Result<Option<PathBuf>, String> {
        let chosen = match self {
            Backend::None => return Err("this system has no dialog program".to_string()),
            Backend::Zenity(program) | Backend::Zenity3(program) => {
                let mut command = Command::new(program);
                command.args(zenity_arguments(request, matches!(self, Backend::Zenity3(_))));
                let done = run(command, stop)?;
                parse_unix_output(done.code, &done.stdout)?
            }
            Backend::Kdialog(program) => {
                let mut command = Command::new(program);
                command.args(kdialog_arguments(request));
                let done = run(command, stop)?;
                parse_unix_output(done.code, &done.stdout)?
            }
            Backend::PowerShell(program) => {
                let mut command = Command::new(program);
                command.args(powershell_arguments()).envs(powershell_environment(request));
                let done = run(command, stop)?;
                parse_powershell_output(&done.stdout)?.filter(|p| !p.is_empty()).map(PathBuf::from)
            }
        };
        let Some(path) = chosen else { return Ok(None) };
        if !request.save {
            return Ok(Some(path));
        }
        let (path, renamed) = with_extension(path, request.extensions);
        // The dialog asked about the name as typed; the name with its extension may be another
        // file, which must not be replaced without a word.
        if renamed && path.exists() && !self.confirm_replace(&path, stop)? {
            return Ok(None);
        }
        Ok(Some(path))
    }

    /// Asks whether an existing file may be replaced.
    fn confirm_replace(&self, path: &Path, stop: &AtomicBool) -> Result<bool, String> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = format!("\"{name}\" already exists. Replace it?");
        match self {
            Backend::None => Ok(false),
            Backend::Zenity(program) | Backend::Zenity3(program) => {
                let mut command = Command::new(program);
                // Without `--no-markup` a name with '<' or '&' in it would be read as markup.
                command.args(["--question", "--no-markup", "--title=Save - Looma"]);
                command.arg(format!("--text={text}"));
                Ok(run(command, stop)?.code == Some(0))
            }
            Backend::Kdialog(program) => {
                let mut command = Command::new(program);
                command.args(["--title", "Save - Looma", "--warningyesno"]).arg(text);
                Ok(run(command, stop)?.code == Some(0))
            }
            Backend::PowerShell(program) => {
                let mut command = Command::new(program);
                command.args(powershell_arguments()).envs([
                    ("LOOMA_DIALOG", "confirm"),
                    ("LOOMA_DIALOG_TITLE", "Save - Looma"),
                    ("LOOMA_DIALOG_TEXT", text.as_str()),
                ]);
                Ok(parse_powershell_output(&run(command, stop)?.stdout)?.is_some())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(arguments: &[OsString]) -> Vec<String> {
        arguments.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn body(text: &str) -> Json {
        Json::parse(text).unwrap()
    }

    #[test]
    fn extensions_from_the_page_are_plain_words_or_refused() {
        assert_eq!(extensions_of(&body("{}")), Ok(vec![]));
        assert_eq!(extensions_of(&body(r#"{"extensions":[]}"#)), Ok(vec![]));
        assert_eq!(extensions_of(&body(r#"{"extensions":["looma"]}"#)), Ok(words(&["looma"])));
        assert_eq!(
            extensions_of(&body(r#"{"extensions":["png","obj","png","3mf","abcdefgh"]}"#)),
            Ok(words(&["png", "obj", "3mf", "abcdefgh"]))
        );
        for bad in [
            r#"{"extensions":"looma"}"#,
            r#"{"extensions":[1]}"#,
            r#"{"extensions":[""]}"#,
            r#"{"extensions":[".png"]}"#,
            r#"{"extensions":["PNG"]}"#,
            r#"{"extensions":["abcdefghi"]}"#,
            r#"{"extensions":["a b"]}"#,
            r#"{"extensions":["*"]}"#,
            r#"{"extensions":["a|b"]}"#,
            r#"{"extensions":["a;b"]}"#,
            r#"{"extensions":["a/b"]}"#,
            r#"{"extensions":["ñ"]}"#,
            r#"{"extensions":["png\n"]}"#,
            r#"{"extensions":["$(id)"]}"#,
            r#"{"extensions":[["png"]]}"#,
        ] {
            assert!(extensions_of(&body(bad)).is_err(), "{bad}");
        }
        let many: Vec<String> = (0..17).map(|i| format!("\"e{i}\"")).collect();
        assert!(extensions_of(&body(&format!("{{\"extensions\":[{}]}}", many.join(",")))).is_err());
    }

    #[test]
    fn a_suggested_name_is_reduced_to_a_bare_file_name() {
        assert_eq!(clean_name("shirt.looma").as_deref(), Some("shirt.looma"));
        assert_eq!(clean_name("camisa azul (2).looma").as_deref(), Some("camisa azul (2).looma"));
        assert_eq!(clean_name("../../etc/passwd").as_deref(), Some("etcpasswd"));
        assert_eq!(clean_name("..\\..\\boot.ini").as_deref(), Some("boot.ini"));
        assert_eq!(clean_name("/abs/shirt.looma").as_deref(), Some("absshirt.looma"));
        assert_eq!(clean_name("C:\\Users\\ana\\x.png").as_deref(), Some("CUsersanax.png"));
        assert_eq!(clean_name("a\nb\tc\0d\u{7f}.svg").as_deref(), Some("abcd.svg"));
        assert_eq!(clean_name("  .hidden. ").as_deref(), Some("hidden"));
        assert_eq!(clean_name("a<b>c:d\"e|f?g*h").as_deref(), Some("abcdefgh"));
        assert_eq!(clean_name("--version").as_deref(), Some("--version"));
        for nothing in ["", "..", ".", "/", "\\", " . ", "\n", "///..\\\\"] {
            assert_eq!(clean_name(nothing), None, "{nothing:?}");
        }
        assert_eq!(clean_name(&"x".repeat(500)).unwrap().len(), 120);
    }

    #[test]
    fn zenity_is_asked_for_one_file_with_filters_and_a_start() {
        let extensions = words(&["looma"]);
        let open = Request { save: false, extensions: &extensions, suggested: None, directory: None };
        assert_eq!(
            strings(&zenity_arguments(&open, false)),
            [
                "--file-selection",
                "--title=Open - Looma",
                "--file-filter=Looma project (*.looma) | *.looma *.LOOMA",
                "--file-filter=All files | *"
            ]
        );
        assert_eq!(zenity_arguments(&open, true), zenity_arguments(&open, false), "only a save differs");
        let save =
            Request { save: true, extensions: &extensions, suggested: Some("shirt.looma"), directory: None };
        assert_eq!(
            strings(&zenity_arguments(&save, true))[..5],
            [
                "--file-selection",
                "--title=Save - Looma",
                "--save",
                "--confirm-overwrite",
                "--filename=shirt.looma"
            ]
        );
        // Zenity 4 asks before replacing by itself, and is not given the option it means to drop.
        assert_eq!(
            strings(&zenity_arguments(&save, false))[..4],
            ["--file-selection", "--title=Save - Looma", "--save", "--filename=shirt.looma"]
        );
        // No extensions asked for: no filter at all.
        let any = Request { save: false, extensions: &[], suggested: Some("ignored"), directory: None };
        assert_eq!(strings(&zenity_arguments(&any, false)), ["--file-selection", "--title=Open - Looma"]);
    }

    #[cfg(unix)]
    #[test]
    fn dialogs_start_in_the_last_folder_and_a_save_names_the_file_there() {
        let extensions = words(&["png", "3mf"]);
        let folder = Path::new("/home/ana/Diseños");
        let open = Request {
            save: false,
            extensions: &extensions,
            suggested: Some("x.png"),
            directory: Some(folder),
        };
        let save = Request {
            save: true,
            extensions: &extensions,
            suggested: Some("x.png"),
            directory: Some(folder),
        };
        assert!(
            strings(&zenity_arguments(&open, false)).contains(&"--filename=/home/ana/Diseños/".to_string())
        );
        assert!(strings(&zenity_arguments(&save, true))
            .contains(&"--filename=/home/ana/Diseños/x.png".to_string()));
        assert!(strings(&zenity_arguments(&save, true))
            .contains(&"--file-filter=Files (*.png, *.3mf) | *.png *.PNG *.3mf *.3MF".to_string()));
        assert_eq!(
            strings(&kdialog_arguments(&save)),
            [
                "--title",
                "Save - Looma",
                "--getsavefilename",
                "/home/ana/Diseños/x.png",
                "*.png *.PNG *.3mf *.3MF|Files\n*|All files"
            ]
        );
        assert_eq!(strings(&kdialog_arguments(&open))[2..4], ["--getopenfilename", "/home/ana/Diseños/"]);
        // A relative folder could start with a dash and pass for an option: it is not used.
        let odd = Request {
            save: false,
            extensions: &extensions,
            suggested: None,
            directory: Some(Path::new("-relative")),
        };
        assert_eq!(start_path(&odd), None);
        assert_eq!(strings(&kdialog_arguments(&odd))[3], ":looma");
    }

    #[test]
    fn zenity_before_4_is_told_to_ask_before_replacing() {
        for old in ["3.44.0\n", "3.8", "2.32.1", "0.1", "", "zenity", "four", "-4.0"] {
            assert!(zenity_is_old(old), "{old:?}");
        }
        for new in ["4.0.0\n", "4.2.1\n", " 4.2.1 ", "5.0", "10.1.2", "4"] {
            assert!(!zenity_is_old(new), "{new:?}");
        }
    }

    #[test]
    fn the_windows_filter_pairs_labels_with_patterns() {
        assert_eq!(windows_filter(&[]), "");
        assert_eq!(windows_filter(&words(&["looma"])), "Looma project (*.looma)|*.looma|All files (*.*)|*.*");
        assert_eq!(
            windows_filter(&words(&["svg", "dxf"])),
            "Files (*.svg, *.dxf)|*.svg;*.dxf|All files (*.*)|*.*"
        );
    }

    #[test]
    fn powershell_gets_a_constant_script_and_the_request_in_the_environment() {
        let arguments = powershell_arguments();
        assert_eq!(arguments[..5], ["-NoLogo", "-NoProfile", "-NonInteractive", "-STA", "-EncodedCommand"]);
        // The script survives its own encoding: base64 of UTF-16, little end first.
        let bytes = encode::base64_decode(&arguments[5]).unwrap();
        let units: Vec<u16> = bytes.chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), POWERSHELL_SCRIPT);

        // Whatever the page sends appears in the environment only, never in the arguments.
        let extensions = words(&["looma"]);
        let hostile = "x'; Remove-Item C:\\ -Recurse; '.looma";
        let request = Request {
            save: true,
            extensions: &extensions,
            suggested: Some(hostile),
            directory: Some(Path::new("C:\\Users\\ana")),
        };
        assert_eq!(powershell_arguments(), arguments, "the arguments do not depend on the request");
        let environment = powershell_environment(&request);
        let value = |name: &str| {
            environment
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string_lossy().into_owned())
                .unwrap()
        };
        assert_eq!(value("LOOMA_DIALOG"), "save");
        assert_eq!(value("LOOMA_DIALOG_NAME"), hostile);
        assert_eq!(value("LOOMA_DIALOG_EXTENSION"), "looma");
        assert_eq!(value("LOOMA_DIALOG_FOLDER"), "C:\\Users\\ana");
        assert_eq!(value("LOOMA_DIALOG_FILTER"), windows_filter(&extensions));
        // An open dialog suggests no name.
        let open = Request { save: false, ..request };
        let environment = powershell_environment(&open);
        assert!(environment.iter().any(|(n, v)| *n == "LOOMA_DIALOG" && v.to_str() == Some("open")));
        assert!(environment.iter().any(|(n, v)| *n == "LOOMA_DIALOG_NAME" && v.is_empty()));
    }

    #[test]
    fn the_script_reads_every_variable_it_is_sent_and_no_other() {
        let extensions = words(&["looma"]);
        let request = Request { save: true, extensions: &extensions, suggested: None, directory: None };
        for (name, _) in powershell_environment(&request) {
            assert!(POWERSHELL_SCRIPT.contains(&format!("$env:{name}")), "{name} is never read");
        }
        assert!(POWERSHELL_SCRIPT.contains("$env:LOOMA_DIALOG_TEXT"));
        // Nothing in the script builds code from data.
        for word in ["Invoke-Expression", "iex ", "ScriptBlock", "-Command"] {
            assert!(!POWERSHELL_SCRIPT.contains(word), "{word}");
        }
    }

    #[test]
    fn the_scripts_answer_is_read_back_whatever_the_file_name() {
        let coded = |text: &str| encode::base64_encode(text.as_bytes());
        let path = "C:\\Users\\ana\\Diseños\\camisa 🧵 'azul' & $(x).looma";
        let out = format!("OK:{}", coded(path));
        assert_eq!(parse_powershell_output(out.as_bytes()), Ok(Some(path.to_string())));
        assert_eq!(parse_powershell_output(format!("\r\n{out}\r\n").as_bytes()), Ok(Some(path.to_string())));
        assert_eq!(parse_powershell_output(b"CANCEL"), Ok(None));
        assert_eq!(parse_powershell_output(b"OK:"), Ok(Some(String::new())));
        let failed =
            parse_powershell_output(format!("ERROR:{}", coded("no desktop")).as_bytes()).unwrap_err();
        assert!(failed.contains("no desktop"), "{failed}");
        for bad in [&b""[..], b"OK", b"OK:not base64!", b"OK:/w==", b"C:\\plain\\path.looma", b"CANCELLED"] {
            assert!(parse_powershell_output(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn the_answer_of_a_linux_dialog_is_the_path_minus_one_line_break() {
        let path = |text: &str| Ok(Some(PathBuf::from(text)));
        assert_eq!(parse_unix_output(Some(0), b"/home/ana/shirt.looma\n"), path("/home/ana/shirt.looma"));
        assert_eq!(parse_unix_output(Some(0), b"/home/ana/shirt.looma"), path("/home/ana/shirt.looma"));
        // A name may itself end in a line break or a space: only the program's own is removed.
        assert_eq!(parse_unix_output(Some(0), b"/home/ana/odd \n\n"), path("/home/ana/odd \n"));
        assert_eq!(parse_unix_output(Some(0), b""), Ok(None));
        assert_eq!(parse_unix_output(Some(0), b"\n"), Ok(None));
        assert_eq!(parse_unix_output(Some(1), b""), Ok(None));
        assert_eq!(parse_unix_output(Some(1), b"/ignored\n"), Ok(None));
        assert!(parse_unix_output(Some(5), b"").is_err());
        assert!(parse_unix_output(Some(255), b"").is_err());
        assert!(parse_unix_output(None, b"").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_comes_through_untouched() {
        use std::os::unix::ffi::OsStrExt;
        let chosen = parse_unix_output(Some(0), b"/home/ana/caf\xe9.looma\n").unwrap().unwrap();
        assert_eq!(chosen.as_os_str().as_bytes(), b"/home/ana/caf\xe9.looma");
    }

    #[test]
    fn a_saved_name_gets_an_extension_only_when_it_has_none_of_those_asked_for() {
        let asked = words(&["png", "svg"]);
        let check = |name: &str, expected: &str| {
            let (path, changed) = with_extension(Path::new("/home/ana").join(name), &asked);
            assert_eq!(path, Path::new("/home/ana").join(expected), "{name}");
            assert_eq!(changed, name != expected, "{name}");
        };
        check("drawing.png", "drawing.png");
        check("drawing.svg", "drawing.svg");
        check("drawing.SVG", "drawing.SVG");
        check("drawing", "drawing.png");
        check("drawing.", "drawing.png");
        check("drawing.txt", "drawing.txt.png");
        check("v1.2", "v1.2.png");
        check(".png", ".png.png");
        // Nothing asked for: the name is the person's business.
        assert_eq!(with_extension(PathBuf::from("/home/ana/x"), &[]), (PathBuf::from("/home/ana/x"), false));
    }

    #[test]
    fn no_backend_means_no_dialog() {
        let request = Request { save: false, extensions: &[], suggested: None, directory: None };
        assert!(!Backend::None.available());
        assert!(Backend::None.show(&request, &AtomicBool::new(false)).is_err());
        assert!(Backend::Zenity(PathBuf::from("/usr/bin/zenity")).available());
    }

    /// A stand-in for `zenity`: a shell script that records its arguments and answers as told.
    #[cfg(unix)]
    fn fake_program(dir: &crate::testing::TempDir, name: &str, script: &str) -> PathBuf {
        crate::testing::script(dir, name, script)
    }

    #[cfg(unix)]
    #[test]
    fn a_dialog_program_is_run_and_its_answer_returned() {
        let dir = crate::testing::TempDir::new("dialogs-run");
        let record = dir.path().join("arguments");
        let chosen = dir.path().join("camisa azul.looma");
        let script =
            format!("printf '%s\\n' \"$@\" > '{}'\nprintf '%s\\n' '{}'", record.display(), chosen.display());
        let zenity = Backend::Zenity(fake_program(&dir, "zenity", &script));
        let extensions = words(&["looma"]);
        let request =
            Request { save: false, extensions: &extensions, suggested: None, directory: Some(dir.path()) };
        assert_eq!(zenity.show(&request, &AtomicBool::new(false)), Ok(Some(chosen)));
        let recorded = std::fs::read_to_string(&record).unwrap();
        assert!(recorded.starts_with("--file-selection\n--title=Open - Looma\n--filename=/"), "{recorded}");

        let cancel = Backend::Zenity(fake_program(&dir, "cancel", "exit 1"));
        assert_eq!(cancel.show(&request, &AtomicBool::new(false)), Ok(None));
        let broken = Backend::Kdialog(fake_program(&dir, "broken", "exit 3"));
        assert!(broken.show(&request, &AtomicBool::new(false)).is_err());
        let missing = Backend::Zenity(dir.path().join("not-installed"));
        assert!(missing.show(&request, &AtomicBool::new(false)).unwrap_err().contains("cannot start"));
    }

    #[cfg(unix)]
    #[test]
    fn saving_under_a_bare_name_adds_the_extension_and_asks_before_replacing() {
        let dir = crate::testing::TempDir::new("dialogs-save");
        let typed = dir.path().join("shirt");
        let full = dir.path().join("shirt.looma");
        let asked = dir.path().join("asked");
        // The first run is the file dialog; the second (`--question`) is the confirmation.
        let script = |answer: u8| {
            format!(
                "case \"$1\" in --question) echo \"$@\" > '{}'; exit {answer};; esac\nprintf '%s\\n' '{}'",
                asked.display(),
                typed.display()
            )
        };
        let extensions = words(&["looma"]);
        let request = Request { save: true, extensions: &extensions, suggested: None, directory: None };
        let stop = AtomicBool::new(false);

        // An old zenity is run with the option that makes it ask, a new one without.
        let arguments = dir.path().join("arguments");
        let recorder =
            fake_program(&dir, "recorder", &format!("echo \"$@\" > '{}'\nexit 1", arguments.display()));
        assert_eq!(Backend::Zenity3(recorder.clone()).show(&request, &stop), Ok(None));
        assert!(std::fs::read_to_string(&arguments).unwrap().contains("--save --confirm-overwrite"));
        assert_eq!(Backend::Zenity(recorder).show(&request, &stop), Ok(None));
        assert!(!std::fs::read_to_string(&arguments).unwrap().contains("--confirm-overwrite"));

        // No such file yet: the extension is added and nobody is asked.
        let yes = Backend::Zenity(fake_program(&dir, "yes", &script(0)));
        assert_eq!(yes.show(&request, &stop), Ok(Some(full.clone())));
        assert!(!asked.exists());

        // The file exists: the person is asked, and "no" cancels the save.
        std::fs::write(&full, b"precious").unwrap();
        let no = Backend::Zenity(fake_program(&dir, "no", &script(1)));
        assert_eq!(no.show(&request, &stop), Ok(None));
        let question = std::fs::read_to_string(&asked).unwrap();
        assert!(
            question.contains("--no-markup") && question.contains("\"shirt.looma\" already exists"),
            "{question}"
        );
        assert_eq!(yes.show(&request, &stop), Ok(Some(full)));
    }

    #[cfg(unix)]
    #[test]
    fn a_dialog_is_killed_when_the_shell_closes() {
        let dir = crate::testing::TempDir::new("dialogs-stop");
        let forever = Backend::Zenity(fake_program(&dir, "forever", "exec sleep 600"));
        let request = Request { save: false, extensions: &[], suggested: None, directory: None };
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let setter = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            setter.store(true, Ordering::Relaxed);
        });
        let started = std::time::Instant::now();
        assert_eq!(forever.show(&request, &stop), Err("the shell is closing".to_string()));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
