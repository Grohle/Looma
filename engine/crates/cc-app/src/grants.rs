//! Grants: the files the person chose during this run, and what the page may do with each.
//!
//! The page never sends a path. It gets a random id for a file picked in a dialog (or named on
//! the command line) and can only read and write through that id, so it reaches nothing the
//! person did not choose.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// What the shell writes at all: projects and the export formats. Anything else is refused,
/// whatever the grant, so a page gone wrong cannot plant a script or a program.
pub const WRITABLE_EXTENSIONS: [&str; 19] = [
    "looma", "png", "obj", "svg", "dxf", "dwg", "repack", "csv", "pdf", "plt", "glb", "stl", "ply", "zip",
    "lview", "ltape", "lpose", "lsize", "lmotion",
];

/// A project may be saved over itself even when it came from an open dialog.
const PROJECT_EXTENSION: &str = "looma";

#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    pub path: PathBuf,
    /// True for a file picked in a save dialog.
    pub writable: bool,
}

/// Why a write through a grant is refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// The file's extension is not one the shell writes.
    Extension,
    /// The file was opened, not saved, and is not a project.
    ReadOnly,
}

impl Grant {
    /// The file's name, for the page to show.
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// The contract's rule: only the writable extensions, and then a save grant always, an open
    /// grant only for a project.
    pub fn may_write(&self) -> Result<(), Refusal> {
        let extension = extension(&self.path);
        if !extension.as_deref().is_some_and(is_writable_extension) {
            return Err(Refusal::Extension);
        }
        if self.writable || extension.as_deref() == Some(PROJECT_EXTENSION) {
            Ok(())
        } else {
            Err(Refusal::ReadOnly)
        }
    }
}

/// The extension of a file name in lower case, as the rules compare it. A name that is only an
/// extension (`.looma`) has none.
pub fn extension(path: &Path) -> Option<String> {
    path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
}

pub fn is_writable_extension(extension: &str) -> bool {
    WRITABLE_EXTENSIONS.contains(&extension)
}

/// The grants of this run. They are never stored: a new run starts with none.
#[derive(Default)]
pub struct Grants {
    table: Mutex<HashMap<String, Grant>>,
}

impl Grants {
    /// Records a file the person chose and returns the id the page will name it by.
    pub fn add(&self, path: PathBuf, writable: bool) -> String {
        let id = crate::secret::random_hex();
        self.lock().insert(id.clone(), Grant { path, writable });
        id
    }

    pub fn get(&self, id: &str) -> Option<Grant> {
        self.lock().get(id).cloned()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Grant>> {
        // A poisoned lock only means another thread panicked; the table itself is whole.
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Makes a path chosen by the person absolute and free of links, so that the grant keeps naming
/// the same file whatever happens to the working directory, and a write replaces the file a link
/// points at rather than the link. The file itself need not exist yet (a save).
#[cfg(not(windows))]
pub fn resolve(path: &Path) -> io::Result<PathBuf> {
    if let Ok(real) = path.canonicalize() {
        return Ok(real);
    }
    let name =
        path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a file name"))?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Ok(parent.canonicalize()?.join(name))
}

/// Makes a path chosen by the person absolute. On Windows links are left alone: resolving them
/// turns `C:\Users\ana` into the `\\?\C:\Users\ana` form, which the file dialogs do not take
/// as a folder to start in.
#[cfg(windows)]
pub fn resolve(path: &Path) -> io::Result<PathBuf> {
    if path.file_name().is_none() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file name"));
    }
    let absolute = std::path::absolute(path)?;
    match absolute.parent() {
        Some(parent) if parent.is_dir() => Ok(absolute),
        _ => Err(io::Error::new(io::ErrorKind::NotFound, "the folder does not exist")),
    }
}

/// Temporary neighbours of one process must not collide when two writes overlap.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Writes `length` bytes from `body` to `path` through a temporary neighbour that is renamed
/// over the target, so a failure half way (a full disk, a closed connection) leaves the old file
/// whole. Returns the number of bytes written.
pub fn write_through_neighbour<R: Read>(path: &Path, body: &mut R, length: u64) -> io::Result<u64> {
    let name =
        path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a file name"))?;
    let mut temporary_name = name.to_os_string();
    temporary_name.push(format!(".tmp-{}-{}", std::process::id(), TEMPORARY.fetch_add(1, Ordering::Relaxed)));
    let temporary = path.with_file_name(temporary_name);

    let result = (|| {
        // `create_new` never follows a link someone left under the temporary name.
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        let written = io::copy(&mut body.take(length), &mut file)?;
        if written != length {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the body ended early"));
        }
        file.flush()?;
        // A replaced file keeps the permissions it had (a private project stays private).
        if let Ok(existing) = std::fs::metadata(path) {
            let _ = file.set_permissions(existing.permissions());
        }
        // On disk before the rename, or a power cut could leave the new name with no content.
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)?;
        Ok(written)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(path: &str, writable: bool) -> Grant {
        Grant { path: PathBuf::from(path), writable }
    }

    #[test]
    fn a_save_grant_writes_every_writable_extension() {
        for extension in WRITABLE_EXTENSIONS {
            assert_eq!(grant(&format!("/home/ana/shirt.{extension}"), true).may_write(), Ok(()));
        }
    }

    #[test]
    fn an_open_grant_writes_only_a_project() {
        assert_eq!(grant("/home/ana/shirt.looma", false).may_write(), Ok(()));
        for extension in WRITABLE_EXTENSIONS.into_iter().filter(|e| *e != "looma") {
            let g = grant(&format!("/home/ana/texture.{extension}"), false);
            assert_eq!(g.may_write(), Err(Refusal::ReadOnly), "{extension}");
        }
    }

    #[test]
    fn other_extensions_are_refused_whatever_the_grant() {
        for name in [
            "run.sh",
            "program.exe",
            "notes.txt",
            "page.html",
            "shirt.looma.bak",
            "shirt.looma~",
            "shirt",
            ".looma",
            ".bashrc",
            "shirt.",
            "shirt.looma ",
            "shirt.loomax",
            "shirt.pngx",
            "archive.tar.gz",
        ] {
            for writable in [true, false] {
                let g = grant(&format!("/home/ana/{name}"), writable);
                assert_eq!(g.may_write(), Err(Refusal::Extension), "{name:?} writable={writable}");
            }
        }
    }

    #[test]
    fn extensions_compare_without_case_and_only_the_last_counts() {
        assert_eq!(grant("/home/ana/SHIRT.LOOMA", false).may_write(), Ok(()));
        assert_eq!(grant("/home/ana/Photo.PNG", true).may_write(), Ok(()));
        assert_eq!(grant("/home/ana/photo.exe.png", true).may_write(), Ok(()));
        assert_eq!(grant("/home/ana/photo.png.exe", true).may_write(), Err(Refusal::Extension));
        assert_eq!(extension(Path::new("a/b.d/shirt")), None);
        assert_eq!(extension(Path::new("a/b.d/shirt.Svg")).as_deref(), Some("svg"));
    }

    #[test]
    fn the_name_is_the_last_step_of_the_path() {
        assert_eq!(grant("/home/ana/Diseños/camisa azul.looma", true).name(), "camisa azul.looma");
        assert_eq!(grant("/", true).name(), "");
    }

    #[test]
    fn ids_are_random_and_only_known_ones_resolve() {
        let grants = Grants::default();
        let a = grants.add(PathBuf::from("/tmp/a.looma"), false);
        let b = grants.add(PathBuf::from("/tmp/a.looma"), true);
        assert_ne!(a, b, "the same file chosen twice is two grants");
        assert_eq!(a.len(), 32);
        assert_eq!(grants.get(&a), Some(grant("/tmp/a.looma", false)));
        assert_eq!(grants.get(&b), Some(grant("/tmp/a.looma", true)));
        for unknown in ["", "0", "/tmp/a.looma", "../a", &a[..31], &format!("{a}0"), &a.to_uppercase()] {
            // An id of hex digits only has no upper case to differ by.
            if unknown != a {
                assert_eq!(grants.get(unknown), None, "{unknown:?}");
            }
        }
    }

    #[test]
    fn writing_replaces_the_file_and_leaves_no_neighbour() {
        let dir = crate::testing::TempDir::new("grants-write");
        let path = dir.path().join("shirt.looma");
        assert_eq!(write_through_neighbour(&path, &mut &b"first"[..], 5).unwrap(), 5);
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert_eq!(write_through_neighbour(&path, &mut &b"second, longer"[..], 14).unwrap(), 14);
        assert_eq!(std::fs::read(&path).unwrap(), b"second, longer");
        // Only as many bytes as announced are taken from the stream.
        let mut stream = &b"third and the next request"[..];
        assert_eq!(write_through_neighbour(&path, &mut stream, 5).unwrap(), 5);
        assert_eq!(std::fs::read(&path).unwrap(), b"third");
        assert_eq!(stream, b" and the next request");
        assert_eq!(dir.names(), ["shirt.looma"]);
    }

    #[test]
    fn a_body_that_ends_early_leaves_the_old_file_whole() {
        let dir = crate::testing::TempDir::new("grants-short");
        let path = dir.path().join("shirt.looma");
        std::fs::write(&path, b"the old project").unwrap();
        let e = write_through_neighbour(&path, &mut &b"half"[..], 100).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(std::fs::read(&path).unwrap(), b"the old project");
        assert_eq!(dir.names(), ["shirt.looma"]);
    }

    #[test]
    fn writing_into_a_missing_folder_fails_cleanly() {
        let dir = crate::testing::TempDir::new("grants-missing");
        let path = dir.path().join("gone").join("shirt.looma");
        assert!(write_through_neighbour(&path, &mut &b"x"[..], 1).is_err());
        assert!(dir.names().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_file_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testing::TempDir::new("grants-mode");
        let path = dir.path().join("private.looma");
        std::fs::write(&path, b"old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_through_neighbour(&path, &mut &b"new"[..], 3).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn resolving_makes_paths_absolute_whether_or_not_the_file_exists() {
        let dir = crate::testing::TempDir::new("grants-resolve");
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("here.looma"), b"x").unwrap();
        assert_eq!(resolve(&dir.path().join("here.looma")).unwrap(), root.join("here.looma"));
        assert_eq!(resolve(&dir.path().join("new.looma")).unwrap(), root.join("new.looma"));
        assert!(resolve(&dir.path().join("gone").join("new.looma")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_grant_for_a_link_writes_the_file_it_points_at() {
        let dir = crate::testing::TempDir::new("grants-link");
        let target = dir.path().join("real.looma");
        let link = dir.path().join("link.looma");
        std::fs::write(&target, b"old").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let resolved = resolve(&link).unwrap();
        write_through_neighbour(&resolved, &mut &b"new"[..], 3).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "the link survives");
    }
}
