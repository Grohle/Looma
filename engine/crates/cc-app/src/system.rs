//! Where things are on this machine: programs on `PATH`, the home folder, the data folder.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Finds a program the way a shell would: a name is looked for in each folder of `path` (the
/// value of `PATH`), anything with a folder in it is taken as the file it names.
pub fn find_program(name: &OsStr, path: Option<&OsStr>) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.components().count() > 1 {
        return is_executable(direct).then(|| direct.to_path_buf());
    }
    std::env::split_paths(path?)
        // An empty entry of PATH means the current folder; a program is never run from there.
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

/// `find_program` with this process's `PATH`.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    find_program(OsStr::new(name), std::env::var_os("PATH").as_deref())
}

#[cfg(unix)]
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

#[cfg(not(unix))]
pub fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// An environment variable that is set to something.
pub fn variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The person's home folder, where a first dialog opens.
pub fn home() -> Option<PathBuf> {
    variable(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|p| p.is_absolute())
}

/// Where the shell keeps its log and the browser profile of its window:
/// `$XDG_DATA_HOME/looma` or `~/.local/share/looma` on Linux,
/// `%LOCALAPPDATA%\Looma` on Windows.
pub fn data_dir() -> PathBuf {
    let found = if cfg!(windows) {
        windows_data_dir(variable("LOCALAPPDATA"))
    } else {
        unix_data_dir(variable("XDG_DATA_HOME"), variable("HOME"))
    };
    // With no home at all (a bare service account) the shell still has to put its log somewhere.
    found.unwrap_or_else(|| std::env::temp_dir().join("looma"))
}

fn unix_data_dir(xdg_data_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    // The XDG specification says a relative value is to be ignored.
    if let Some(base) = xdg_data_home.filter(|p| p.is_absolute()) {
        return Some(base.join("looma"));
    }
    let home = home.filter(|p| p.is_absolute())?;
    Some(home.join(".local").join("share").join("looma"))
}

fn windows_data_dir(local_app_data: Option<PathBuf>) -> Option<PathBuf> {
    Some(local_app_data?.join("Looma"))
}

/// A program of Windows itself, by its place under `%SystemRoot%\System32`. It is never looked
/// for on `PATH`, where a folder the person can write to might hold another file of that name.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_system_program(steps: &[&str]) -> PathBuf {
    let mut path = variable("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join("System32");
    for step in steps {
        path.push(step);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_follows_xdg_then_home() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(unix_data_dir(p("/data"), p("/home/ana")), p("/data/looma"));
        assert_eq!(unix_data_dir(None, p("/home/ana")), p("/home/ana/.local/share/looma"));
        assert_eq!(unix_data_dir(p("relative"), p("/home/ana")), p("/home/ana/.local/share/looma"));
        assert_eq!(unix_data_dir(None, None), None);
        assert_eq!(unix_data_dir(None, p("relative")), None);
        assert_eq!(windows_data_dir(None), None);
        let windows = windows_data_dir(p("base")).unwrap();
        assert_eq!(windows, Path::new("base").join("Looma"));
    }

    #[cfg(unix)]
    #[test]
    fn programs_are_found_in_path_order_and_only_if_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testing::TempDir::new("system-path");
        let (first, second) = (dir.path().join("first"), dir.path().join("second"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let program = |folder: &Path, name: &str, mode: u32| {
            let file = folder.join(name);
            std::fs::write(&file, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            file
        };
        // In `first` the file is not executable, so the one in `second` is the program.
        program(&first, "zenity", 0o644);
        let real = program(&second, "zenity", 0o755);
        let both = program(&first, "both", 0o755);
        program(&second, "both", 0o755);
        std::fs::create_dir(first.join("folder")).unwrap();

        let path = std::env::join_paths([first.as_path(), Path::new(""), second.as_path()]).unwrap();
        let find = |name: &str| find_program(OsStr::new(name), Some(&path));
        assert_eq!(find("zenity"), Some(real.clone()));
        assert_eq!(find("both"), Some(both));
        assert_eq!(find("folder"), None, "a folder is not a program");
        assert_eq!(find("kdialog"), None);
        assert_eq!(find_program(OsStr::new("zenity"), None), None, "no PATH, no program");
        // A name with a folder in it is that file, wherever PATH points.
        assert_eq!(find_program(real.as_os_str(), None), Some(real));
        assert_eq!(find_program(first.join("zenity").as_os_str(), Some(&path)), None);
    }
}
