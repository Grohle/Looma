//! Putting the new version in the place of the old one, or leaving everything as it was. Adapted
//! from Repackshot (`engine/crates/rt-app/src/update/portable.rs`, same owner and licence).
//!
//! All the work happens in one folder beside the program, `.looma-update/`: the same disk, so a
//! file moves in or out of it in one step. The download goes there, the package is unpacked into
//! `new/`, and only when all of it is there does anything of the running copy move: each file of
//! the package takes its place, and the file that was there moves to `old/` under the same name. A
//! running program can be moved on Windows as on Linux, though not overwritten. The shell goes
//! last, so as long as it is the old one the swap was not finished.
//!
//! Only files the package has are touched. A garment saved next to the program stays where it is.
//!
//! - A step that fails undoes the ones before it, in reverse.
//! - A swap that was interrupted (the power went) is undone by the next start.
//! - A swap that finished leaves `old/`, which the next start deletes.
//!
//! A lock on a file in the folder keeps two windows of the same copy from doing this at once.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

const FOLDER: &str = ".looma-update";
const LOCK: &str = "lock";
const NEW: &str = "new";
const OLD: &str = "old";

/// Why the folder cannot be used.
#[derive(Debug)]
pub enum Refusal {
    /// Another window of this copy is updating it.
    Busy,
    Io(io::Error),
}

/// The folder of an update, held by this process for as long as the value lives.
#[derive(Debug)]
pub struct Workshop {
    program: PathBuf,
    folder: PathBuf,
    /// Locked.
    lock: File,
}

impl Drop for Workshop {
    /// Lets go outright. Closing the file would do it too, but not at once when another thread is
    /// starting a program at that moment: until the new process is running, it shares the file.
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

impl Workshop {
    /// Takes the folder beside the program in `program` (the folder that holds the shell).
    pub fn open(program: &Path) -> Result<Workshop, Refusal> {
        let folder = program.join(FOLDER);
        fs::create_dir_all(&folder).map_err(Refusal::Io)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join(LOCK))
            .map_err(Refusal::Io)?;
        match lock.try_lock() {
            Ok(()) => Ok(Workshop { program: program.to_path_buf(), folder, lock }),
            Err(TryLockError::WouldBlock) => Err(Refusal::Busy),
            Err(TryLockError::Error(e)) => Err(Refusal::Io(e)),
        }
    }

    /// A file in the folder, for the download.
    pub fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// Where the package is unpacked.
    pub fn new_version(&self) -> PathBuf {
        self.folder.join(NEW)
    }

    /// Undoes an unfinished swap, if there is one, and empties the folder. An error means that
    /// something could not be put back or deleted (on Windows, the old shell still running).
    pub fn settle(&self, shell: &str) -> io::Result<()> {
        let old = self.folder.join(OLD);
        let finished = old.join(shell).is_file() && self.program.join(shell).is_file();
        if !finished {
            for path in files_under(&old)? {
                fs::rename(old.join(&path), self.program.join(&path))?;
            }
        }
        for entry in fs::read_dir(&self.folder)?.flatten() {
            if entry.file_name() == LOCK {
                continue;
            }
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Puts the unpacked package in place. On an error everything is back where it was.
    pub fn swap(&self, shell: &str) -> Result<(), String> {
        self.swap_with(shell, &|from, to| fs::rename(from, to))
    }

    fn swap_with(&self, shell: &str, rename: &dyn Fn(&Path, &Path) -> io::Result<()>) -> Result<(), String> {
        let (new, old) = (self.folder.join(NEW), self.folder.join(OLD));
        let mut files = files_under(&new).map_err(|e| format!("the new version cannot be listed: {e}"))?;
        let at = files.iter().position(|f| f == Path::new(shell)).ok_or("the new version has no shell")?;
        let last = files.remove(at);
        files.push(last);

        // What was moved, as (from, to), to undo it in reverse.
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut step = |from: PathBuf, to: PathBuf| -> io::Result<()> {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            rename(&from, &to)?;
            moved.push((from, to));
            Ok(())
        };
        let result = files.iter().try_for_each(|file| {
            let place = self.program.join(file);
            let taken = match fs::symlink_metadata(&place) {
                // A folder of the person's under the name of a file of the package: hands off.
                Ok(meta) if meta.is_dir() => Err(io::Error::other("there is a folder of that name")),
                Ok(_) => step(place.clone(), old.join(file)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
            };
            taken.and_then(|()| step(new.join(file), place)).map_err(|e| format!("{}: {e}", file.display()))
        });
        let Err(failure) = result else { return Ok(()) };
        for (from, to) in moved.iter().rev() {
            if let Err(e) = fs::rename(to, from) {
                // The next start tries again (`settle`); whoever reads this can do it by hand.
                return Err(format!(
                    "{failure}; and {} could not be put back ({e}): the previous version is in {}",
                    from.display(),
                    old.display()
                ));
            }
        }
        let _ = fs::remove_dir_all(&old);
        Err(failure)
    }

    /// Undoes or clears what there is, lets go of the folder and deletes it. False when something
    /// could not be put back or deleted yet.
    pub fn clear_away(self, shell: &str) -> bool {
        if self.settle(shell).is_err() {
            return false;
        }
        let folder = self.folder.clone();
        drop(self);
        let _ = fs::remove_file(folder.join(LOCK));
        let _ = fs::remove_dir(folder);
        true
    }
}

/// The files under `folder`, relative to it and sorted; none when there is no such folder.
fn files_under(folder: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(top: &Path, inside: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in fs::read_dir(top.join(inside))? {
            let entry = entry?;
            let path = inside.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                walk(top, &path, out)?;
            } else {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if folder.is_dir() {
        walk(folder, Path::new(""), &mut out)?;
    }
    out.sort();
    Ok(out)
}

/// Finishes what an earlier update left beside the program. True when there is nothing more to
/// do: no leftovers, or another window is at work in them.
pub fn tidy(program: &Path, shell: &str) -> bool {
    if !program.join(FOLDER).is_dir() {
        return true;
    }
    match Workshop::open(program) {
        Ok(workshop) => workshop.clear_away(shell),
        Err(Refusal::Busy) => true,
        Err(Refusal::Io(_)) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::cell::Cell;

    fn put(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Every file of a folder with its content, the update's own folder left out.
    fn contents(folder: &Path) -> Vec<(String, String)> {
        files_under(folder)
            .unwrap()
            .into_iter()
            .filter(|p| !p.starts_with(FOLDER))
            .map(|p| (p.display().to_string(), fs::read_to_string(folder.join(&p)).unwrap()))
            .collect()
    }

    /// A copy of the program with a garment of the person's beside it, and an unpacked package.
    fn ready(label: &str) -> (TempDir, Workshop) {
        let dir = TempDir::new(label);
        for (name, text) in [
            ("looma", "old shell"),
            ("looma-cli", "old cli"),
            ("README.txt", "old readme"),
            ("shirt.looma", "a garment"),
            ("looma.old", "mine"),
        ] {
            put(dir.path().join(name), text);
        }
        let workshop = Workshop::open(dir.path()).unwrap();
        let new = workshop.new_version();
        for (name, text) in [
            ("looma", "new shell"),
            ("looma-cli", "new cli"),
            ("README.txt", "new readme"),
            ("extra/NOTES.txt", "notes"),
        ] {
            put(new.join(name), text);
        }
        (dir, workshop)
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    fn updated() -> Vec<(String, String)> {
        pairs(&[
            ("README.txt", "new readme"),
            ("extra/NOTES.txt", "notes"),
            ("looma", "new shell"),
            ("looma-cli", "new cli"),
            ("looma.old", "mine"),
            ("shirt.looma", "a garment"),
        ])
    }

    #[test]
    fn the_package_goes_in_and_everything_else_stays() {
        let (dir, workshop) = ready("swap");
        workshop.swap("looma").unwrap();
        assert_eq!(contents(dir.path()), updated());
        assert_eq!(fs::read_to_string(workshop.folder.join("old/looma")).unwrap(), "old shell");
        // The next start deletes the old version and keeps the new one.
        drop(workshop);
        assert!(tidy(dir.path(), "looma"));
        assert_eq!(contents(dir.path()), updated());
        assert!(!dir.path().join(FOLDER).exists());
        assert!(tidy(dir.path(), "looma"), "and then there is nothing to do");
    }

    #[test]
    fn a_failure_at_any_step_puts_everything_back() {
        // Three files are replaced (two moves each) and one is new: seven moves.
        for failing in 1..=7 {
            let (dir, workshop) = ready("swap-back");
            let before = contents(dir.path());
            let count = Cell::new(0);
            let flaky = |from: &Path, to: &Path| {
                count.set(count.get() + 1);
                if count.get() == failing {
                    Err(io::Error::other("injected"))
                } else {
                    fs::rename(from, to)
                }
            };
            assert!(workshop.swap_with("looma", &flaky).unwrap_err().contains("injected"), "move {failing}");
            assert_eq!(contents(dir.path()), before, "move {failing}");
            // Nothing stands in the way of trying again.
            workshop.swap("looma").unwrap();
            assert_eq!(contents(dir.path()), updated(), "move {failing}");
        }
    }

    #[test]
    fn a_swap_that_was_interrupted_is_undone_by_the_next_start() {
        for done in 0..7 {
            let (dir, workshop) = ready("swap-cut");
            let before = contents(dir.path());
            let count = Cell::new(0);
            // The machine stops after `done` moves: nothing is undone, the process is just gone.
            let moves = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                workshop.swap_with("looma", &|from, to| {
                    if count.get() == done {
                        std::panic::resume_unwind(Box::new("power cut"));
                    }
                    count.set(count.get() + 1);
                    fs::rename(from, to)
                })
            }));
            assert!(moves.is_err());
            drop(workshop);
            assert!(tidy(dir.path(), "looma"), "after {done} moves");
            let mut after = contents(dir.path());
            // A file the old version did not have may stay: it does no harm.
            after.retain(|(name, _)| name != "extra/NOTES.txt");
            assert_eq!(after, before, "after {done} moves");
        }
    }

    #[test]
    fn a_folder_of_the_persons_is_never_replaced() {
        let (dir, workshop) = ready("swap-folder");
        fs::remove_file(dir.path().join("README.txt")).unwrap();
        put(dir.path().join("README.txt/mine"), "x");
        let before = contents(dir.path());
        assert!(workshop.swap("looma").unwrap_err().contains("README.txt"));
        assert_eq!(contents(dir.path()), before);
    }

    #[test]
    fn two_windows_do_not_update_at_once() {
        let (dir, workshop) = ready("swap-lock");
        assert!(matches!(Workshop::open(dir.path()), Err(Refusal::Busy)));
        // A window that starts meanwhile leaves the other's work alone.
        assert!(tidy(dir.path(), "looma"));
        assert!(workshop.new_version().join("looma").is_file());
        drop(workshop);
        assert!(Workshop::open(dir.path()).is_ok());
    }

    #[test]
    fn a_package_without_the_shell_changes_nothing() {
        let (dir, workshop) = ready("swap-no-shell");
        let before = contents(dir.path());
        fs::remove_file(workshop.new_version().join("looma")).unwrap();
        assert!(workshop.swap("looma").unwrap_err().contains("no shell"));
        assert_eq!(contents(dir.path()), before);
    }
}
