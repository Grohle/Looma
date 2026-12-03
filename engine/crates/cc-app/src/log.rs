//! The shell's log file: what was started, which browser, and what went wrong.
//!
//! A release build on Windows has no console, so this file is the only place a failure can be
//! read afterwards. It is appended to on every run and emptied at start once it passes 1 MiB.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_SIZE: u64 = 1024 * 1024;

pub struct Log {
    file: Mutex<Option<File>>,
    /// Whether failures are also said on standard error.
    echo: bool,
}

impl Log {
    /// Opens `<data dir>/logs/looma.log`. A log that cannot be opened is not a reason to
    /// refuse to start: the shell then runs without one.
    pub fn open(data_dir: &Path) -> Log {
        Log { file: Mutex::new(open_file(&log_path(data_dir)).ok()), echo: true }
    }

    /// A log that keeps nothing and says nothing, for tests.
    #[cfg(test)]
    pub fn none() -> Log {
        Log { file: Mutex::new(None), echo: false }
    }

    /// Appends one line with the time in front.
    pub fn line(&self, text: &str) {
        let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = guard.as_mut() {
            let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            // One write per line, so lines of two threads never interleave.
            let _ = file.write_all(format!("{} {}\n", timestamp(seconds), one_line(text)).as_bytes());
        }
    }

    /// Logs a failure and also says it on standard error, for whoever started the shell from a
    /// terminal. (A Windows release build has no standard error; writing to it does nothing.)
    pub fn error(&self, text: &str) {
        self.line(&format!("error: {text}"));
        if self.echo {
            let _ = writeln!(std::io::stderr(), "looma: {text}");
        }
    }
}

fn log_path(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("looma.log")
}

fn open_file(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let too_big = std::fs::metadata(path).map(|m| m.len() > MAX_SIZE).unwrap_or(false);
    let mut options = std::fs::OpenOptions::new();
    if too_big {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    options.create(true).open(path)
}

/// A message on one line: a path or an error text with a line break in it must not pass for a
/// second entry.
fn one_line(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Seconds since 1970 as `2026-12-03 10:16:05Z` (UTC: the shell cannot ask for the local zone
/// without system calls of its own).
fn timestamp(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    // Days to a date in the Gregorian calendar, after Howard Hinnant's `civil_from_days`: the
    // count is moved to start on 1 March of year 0, so the leap day falls at the end of a year.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_calendar_dates() {
        assert_eq!(timestamp(0), "1970-01-01 00:00:00Z");
        assert_eq!(timestamp(86_399), "1970-01-01 23:59:59Z");
        assert_eq!(timestamp(951_782_400), "2000-02-29 00:00:00Z");
        assert_eq!(timestamp(951_868_800), "2000-03-01 00:00:00Z");
        assert_eq!(timestamp(1_709_164_800), "2024-02-29 00:00:00Z");
        assert_eq!(timestamp(1_796_292_965), "2026-12-03 10:16:05Z");
        assert_eq!(timestamp(4_102_444_799), "2099-12-31 23:59:59Z");
        assert_eq!(timestamp(4_107_542_400), "2100-03-01 00:00:00Z");
    }

    #[test]
    fn lines_are_appended_with_the_time_and_stay_on_one_line() {
        let dir = crate::testing::TempDir::new("log-lines");
        let log = Log::open(dir.path());
        log.line("started");
        log.line("a path with a\nline break");
        drop(log);
        let log = Log::open(dir.path());
        log.line("second run");
        drop(log);
        let text = std::fs::read_to_string(dir.path().join("logs").join("looma.log")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[0].ends_with("Z started"), "{text}");
        assert!(lines[1].ends_with("Z a path with a line break"), "{text}");
        assert!(lines[2].ends_with("Z second run"), "{text}");
    }

    #[test]
    fn a_log_over_the_limit_starts_again() {
        let dir = crate::testing::TempDir::new("log-big");
        let path = log_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![b'x'; MAX_SIZE as usize]).unwrap();
        Log::open(dir.path()).line("kept: exactly at the limit");
        assert!(std::fs::metadata(&path).unwrap().len() > MAX_SIZE);
        Log::open(dir.path()).line("fresh");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with("Z fresh\n") && text.len() < 100, "{} bytes", text.len());
    }

    #[test]
    fn a_log_that_cannot_be_opened_is_silent() {
        let dir = crate::testing::TempDir::new("log-blocked");
        // A file where the folder should be.
        std::fs::write(dir.path().join("logs"), b"").unwrap();
        let log = Log::open(dir.path());
        assert!(log.file.lock().unwrap().is_none());
        log.line("nowhere to go");
    }
}
