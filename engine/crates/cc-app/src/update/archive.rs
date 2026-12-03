//! Reading a package: the Linux `.tar.gz` and the Windows `.zip`, all of it in memory (a package is
//! a few megabytes) and all of it checked before a byte is written. The zip reader is adapted from
//! Repackshot (`engine/crates/rt-app/src/ai/zip.rs`, same owner and licence), where the tar is left
//! to the system's `tar`; here it is read too, so nothing has to be installed and both packages
//! pass the same checks.
//!
//! What is read is what `packaging/package.sh` writes and little more: files and folders. Links,
//! devices, encryption, several disks, names that are absolute or climb, or that Windows would read
//! in another way, are refused, and so is the whole archive with them.

use super::feed::Kind;
use cc_core::inflate::inflate_into;
use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::Path;

/// The most an archive may hold, unpacked: far above a real package, far below a trap.
const MAX_UNPACKED: usize = 512 * 1024 * 1024;
const MAX_FILES: usize = 1000;

/// A file of a package.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// Its path from the top of the archive, in checked steps.
    pub steps: Vec<String>,
    pub bytes: Vec<u8>,
    pub executable: bool,
}

/// The files of the package `bytes`, of the given kind.
pub fn read(kind: Kind, bytes: &[u8]) -> Result<Vec<File>, String> {
    let files = match kind {
        Kind::Linux => tar(&gunzip(bytes)?)?,
        Kind::Windows => zip(bytes)?,
    };
    if files.is_empty() {
        return Err("the archive is empty".to_string());
    }
    // Windows takes `README.txt` and `readme.TXT` for one file, so two such names are refused.
    let mut seen = BTreeSet::new();
    for file in &files {
        if !seen.insert(file.steps.join("/").to_ascii_lowercase()) {
            return Err(format!("the archive has {} twice", file.steps.join("/")));
        }
    }
    Ok(files)
}

/// Writes the files under `folder`, leaving out the first step of each, which must be `top`.
pub fn write(files: &[File], top: &str, folder: &Path) -> Result<(), io::Error> {
    for file in files {
        if file.steps.first().map(String::as_str) != Some(top) || file.steps.len() < 2 {
            let what = format!("{} is not inside {top}", file.steps.join("/"));
            return Err(io::Error::new(io::ErrorKind::InvalidData, what));
        }
    }
    for file in files {
        let path = file.steps[1..].iter().fold(folder.to_path_buf(), |path, step| path.join(step));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(if file.executable { 0o755 } else { 0o644 });
        }
        let mut out = options.open(&path)?;
        out.write_all(&file.bytes)?;
        // The old version is moved away only after the new one is really on the disk.
        out.sync_all()?;
    }
    Ok(())
}

/// The steps of a name that is safe on every system, or an error.
fn steps(name: &str) -> Result<Vec<String>, String> {
    let steps: Vec<String> = name.strip_suffix('/').unwrap_or(name).split('/').map(str::to_string).collect();
    let safe = |step: &String| {
        !step.is_empty()
            && step.len() <= 100
            && !step.starts_with('.')
            && !step.ends_with('.')
            && step.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
    };
    if steps.len() <= 8 && steps.iter().all(safe) {
        Ok(steps)
    } else {
        Err(format!("the archive has an unsafe name: {name:?}"))
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|i| {
        (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 })
    });
    !bytes.iter().fold(!0, |c, &b| table[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8))
}

// Little-endian numbers; `None` past the end.

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

// ---------------------------------------------------------------------------------------------
// .tar.gz

/// Undoes gzip (RFC 1952): one member, its CRC and its length checked.
fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let cut = || "the archive is cut short".to_string();
    if !bytes.starts_with(&[0x1f, 0x8b, 8]) {
        return Err("the download is not a gzip file".to_string());
    }
    let flags = *bytes.get(3).ok_or_else(cut)?;
    // `gzip -n` of package.sh writes no name, no comment and no extra field.
    if flags != 0 {
        return Err("the gzip file has fields no package has".to_string());
    }
    let body = bytes.get(10..).ok_or_else(cut)?;
    let mut out = Vec::new();
    let used =
        inflate_into(body, &mut out, MAX_UNPACKED).map_err(|e| format!("the archive is damaged: {e}"))?;
    let (crc, length) = (u32_at(body, used).ok_or_else(cut)?, u32_at(body, used + 4).ok_or_else(cut)?);
    if body.len() != used + 8 || crc != crc32(&out) || length != out.len() as u32 {
        return Err("the archive is damaged: its checksum does not match".to_string());
    }
    Ok(out)
}

/// The files of a ustar archive (POSIX.1-1988), as `tar --format=ustar` writes it.
fn tar(bytes: &[u8]) -> Result<Vec<File>, String> {
    let text = |field: &[u8]| -> Result<String, String> {
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        String::from_utf8(field[..end].to_vec()).map_err(|_| "the archive has an unsafe name".to_string())
    };
    let octal = |field: &[u8]| -> Result<usize, String> {
        let digits = text(field)?;
        usize::from_str_radix(digits.trim(), 8).map_err(|_| "the archive has a broken header".to_string())
    };
    let mut files = Vec::new();
    let mut at = 0;
    loop {
        let header = bytes.get(at..at + 512).ok_or("the archive is cut short")?;
        if header.iter().all(|&b| b == 0) {
            return Ok(files);
        }
        // The sum of the header's bytes, its own field counted as spaces.
        let sum: usize = header
            .iter()
            .enumerate()
            .map(|(i, &b)| if (148..156).contains(&i) { 32 } else { usize::from(b) })
            .sum();
        if &header[257..262] != b"ustar" || octal(&header[148..156])? != sum {
            return Err("the archive has a broken header".to_string());
        }
        let (name, prefix) = (text(&header[..100])?, text(&header[345..500])?);
        let name = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let steps = steps(&name)?;
        let size = octal(&header[124..136])?;
        at += 512;
        match header[156] {
            b'5' if size == 0 => continue,
            b'0' | 0 if !name.ends_with('/') => {}
            _ => return Err(format!("the archive has something that is not a file: {name:?}")),
        }
        let body =
            at.checked_add(size).and_then(|end| bytes.get(at..end)).ok_or("the archive is cut short")?;
        if files.len() == MAX_FILES {
            return Err("the archive has too many files".to_string());
        }
        files.push(File { steps, bytes: body.to_vec(), executable: octal(&header[100..108])? & 0o111 != 0 });
        at += size.next_multiple_of(512);
    }
}

// ---------------------------------------------------------------------------------------------
// .zip

/// The files of a zip archive (PKWARE's APPNOTE, without Zip64: a package is far below 4 GB). The
/// central directory is the truth; a local header only says where the data starts.
fn zip(bytes: &[u8]) -> Result<Vec<File>, String> {
    let broken = || "the zip archive is cut short or damaged".to_string();
    // The end record is 22 bytes and a comment of at most 65535.
    let first = bytes.len().saturating_sub(22 + 65_535);
    let end = (first..bytes.len().saturating_sub(21))
        .rev()
        .find(|&at| bytes[at..].starts_with(b"PK\x05\x06"))
        .ok_or("the download is not a zip file")?;
    let count = u16_at(bytes, end + 10).ok_or_else(broken)?;
    if u32_at(bytes, end + 4) != Some(0) || u16_at(bytes, end + 8) != Some(count) || count > MAX_FILES {
        return Err("the zip archive is split or has too many files".to_string());
    }
    let mut at = u32_at(bytes, end + 16).ok_or_else(broken)? as usize;
    let mut files = Vec::new();
    let mut total = 0usize;
    for _ in 0..count {
        let entry = bytes.get(at..).filter(|b| b.starts_with(b"PK\x01\x02")).ok_or_else(broken)?;
        let half = |offset: usize| u16_at(entry, offset).ok_or_else(broken);
        let word = |offset: usize| u32_at(entry, offset).ok_or_else(broken);
        let name_length = half(28)?;
        let name = entry.get(46..46 + name_length).ok_or_else(broken)?;
        let name = std::str::from_utf8(name).map_err(|_| "the archive has an unsafe name")?;
        at += 46 + name_length + half(30)? + half(32)?;
        let steps = steps(name)?;
        // The upper half of the external attributes is the Unix mode, when Unix made the entry.
        let mode = if half(4)? >> 8 == 3 { word(38)? >> 16 } else { 0 };
        let is_folder = name.ends_with('/');
        if !matches!(mode & 0o170_000, 0 | 0o100_000 | 0o040_000) || half(8)? & 1 != 0 {
            return Err(format!("the archive has something that is not a file: {name:?}"));
        }
        if is_folder {
            continue;
        }
        let (packed, size) = (word(20)? as usize, word(24)? as usize);
        total = total.saturating_add(size);
        if total > MAX_UNPACKED {
            return Err("the zip archive unpacks to too much".to_string());
        }
        let local = word(42)? as usize;
        let header = bytes.get(local..).filter(|b| b.starts_with(b"PK\x03\x04")).ok_or_else(broken)?;
        let data = 30 + u16_at(header, 26).ok_or_else(broken)? + u16_at(header, 28).ok_or_else(broken)?;
        let data = header.get(data..).and_then(|b| b.get(..packed)).ok_or_else(broken)?;
        let mut out = Vec::new();
        match half(10)? {
            0 => out.extend_from_slice(data),
            8 => {
                inflate_into(data, &mut out, size).map_err(|e| format!("{name} is damaged: {e}"))?;
            }
            method => {
                return Err(format!("{name} is compressed with method {method}, which no package uses"))
            }
        }
        if out.len() != size || crc32(&out) != word(16)? {
            return Err(format!("{name} is damaged: its checksum does not match"));
        }
        files.push(File { steps, bytes: out, executable: mode & 0o111 != 0 });
    }
    Ok(files)
}

// ---------------------------------------------------------------------------------------------
// Writing archives, for the tests

/// An entry for the writers below: name, content, Unix mode with its type bits.
#[cfg(test)]
pub type Entry<'a> = (&'a str, &'a [u8], u32);

#[cfg(test)]
pub fn make(kind: Kind, entries: &[Entry]) -> Vec<u8> {
    match kind {
        Kind::Linux => make_gzip(&make_tar(entries)),
        Kind::Windows => make_zip(entries),
    }
}

#[cfg(test)]
fn make_gzip(content: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    let mut blocks = content.chunks(65_535).peekable();
    while let Some(block) = blocks.next() {
        out.push(u8::from(blocks.peek().is_none()));
        out.extend((block.len() as u16).to_le_bytes());
        out.extend((!(block.len() as u16)).to_le_bytes());
        out.extend(block);
    }
    out.extend(crc32(content).to_le_bytes());
    out.extend((content.len() as u32).to_le_bytes());
    out
}

#[cfg(test)]
fn make_tar(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, content, mode) in entries {
        let kind = match mode & 0o170_000 {
            0o040_000 => b'5',
            0o120_000 => b'2',
            _ => b'0',
        };
        let mut header = vec![0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..107].copy_from_slice(format!("{:07o}", mode & 0o777).as_bytes());
        header[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        header[148..156].fill(b' ');
        header[156] = kind;
        header[257..265].copy_from_slice(b"ustar\x0000");
        let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        out.extend(header);
        out.extend(*content);
        out.resize(out.len().next_multiple_of(512), 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

#[cfg(test)]
fn make_zip(entries: &[Entry]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, content, mode) in entries {
        let start = out.len() as u32;
        let mut middle = vec![0u8; 8];
        middle.extend(crc32(content).to_le_bytes());
        middle.extend((content.len() as u32).to_le_bytes());
        middle.extend((content.len() as u32).to_le_bytes());
        middle.extend((name.len() as u16).to_le_bytes());
        out.extend(b"PK\x03\x04\x14\0");
        out.extend(&middle);
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(*content);
        directory.extend(b"PK\x01\x02\x14\x03\x14\0");
        directory.extend(&middle);
        directory.extend([0u8; 8]);
        directory.extend((mode << 16).to_le_bytes());
        directory.extend(start.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    const FILE: u32 = 0o100_644;
    const PROGRAM: u32 = 0o100_755;
    const FOLDER: u32 = 0o040_755;
    const LINK: u32 = 0o120_777;
    const BOTH: [Kind; 2] = [Kind::Linux, Kind::Windows];

    #[test]
    fn crc32_is_the_one_everybody_uses() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn both_kinds_give_back_files_modes_and_bytes() {
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
        for kind in BOTH {
            let made = make(
                kind,
                &[("L-1/", b"", FOLDER), ("L-1/looma", &big, PROGRAM), ("L-1/sub/a.txt", b"alpha", FILE)],
            );
            let files = read(kind, &made).unwrap();
            assert_eq!(files.len(), 2, "{kind:?}");
            assert_eq!((files[0].steps.join("/").as_str(), files[0].executable), ("L-1/looma", true));
            assert!(files[0].bytes == big);
            assert_eq!((files[1].bytes.as_slice(), files[1].executable), (&b"alpha"[..], false));

            let dir = TempDir::new("archive-write");
            write(&files, "L-1", dir.path()).unwrap();
            assert_eq!(std::fs::read(dir.path().join("sub").join("a.txt")).unwrap(), b"alpha");
            assert!(crate::system::is_executable(&dir.path().join("looma")));
            #[cfg(unix)]
            assert!(!crate::system::is_executable(&dir.path().join("sub/a.txt")));
        }
    }

    #[test]
    fn a_folder_of_another_name_is_not_written_at_all() {
        let files =
            read(Kind::Windows, &make(Kind::Windows, &[("L-1/a", b"1", FILE), ("L-2/b", b"2", FILE)]))
                .unwrap();
        let dir = TempDir::new("archive-top");
        assert!(write(&files, "L-1", dir.path()).unwrap_err().to_string().contains("L-2/b"));
        let loose = read(Kind::Linux, &make(Kind::Linux, &[("L-1", b"1", FILE)])).unwrap();
        assert!(write(&loose, "L-1", dir.path()).is_err());
        assert!(dir.names().is_empty(), "{:?}", dir.names());
    }

    #[test]
    fn hostile_names_links_and_doubles_are_refused() {
        for kind in BOTH {
            for name in [
                "../evil",
                "/etc/passwd",
                "a/../../b",
                "C:/x",
                "a\\b",
                ".hidden",
                "a//b",
                "a b",
                "é",
                "a/.",
                "nul.",
                "a:b",
            ] {
                let made = make(kind, &[("ok", b"1", FILE), (name, b"2", FILE)]);
                assert!(read(kind, &made).unwrap_err().contains("unsafe name"), "{kind:?} {name}");
            }
            assert!(read(kind, &make(kind, &[("l", b"/etc/passwd", LINK)]))
                .unwrap_err()
                .contains("not a file"));
            let twice = make(kind, &[("a/Read.txt", b"1", FILE), ("a/READ.txt", b"2", FILE)]);
            assert!(read(kind, &twice).unwrap_err().contains("twice"));
            assert!(read(kind, &make(kind, &[])).is_err(), "nothing inside");
            for not_one in [&b""[..], b"not an archive", b"PK\x05\x06", b"\x1f\x8b\x08"] {
                assert!(read(kind, not_one).is_err());
            }
        }
    }

    #[test]
    fn a_cut_or_altered_archive_is_an_error_and_never_a_panic() {
        for kind in BOTH {
            let made =
                make(kind, &[("L/looma", b"the program of the new version", PROGRAM), ("L/b", b"bbb", FILE)]);
            for cut in 0..made.len() {
                // A tar keeps its meaning without its last zeros, but gzip's own sum is gone.
                assert!(read(kind, &made[..cut]).is_err(), "{kind:?} cut at {cut}");
            }
            let whole = read(kind, &made).unwrap();
            for at in 0..made.len() {
                let mut bad = made.clone();
                bad[at] ^= 0x41;
                // A changed byte that still reads (a date, say) must leave the contents alone.
                if let Ok(files) = read(kind, &bad) {
                    assert_eq!(files.len(), whole.len());
                    assert!(files.iter().zip(&whole).all(|(a, b)| a.bytes == b.bytes), "{kind:?} at {at}");
                }
            }
        }
    }

    /// The archives as `packaging/package.sh` writes them, with the system's own programs.
    #[cfg(unix)]
    #[test]
    fn archives_made_by_tar_gzip_and_zip_are_read() {
        let dir = TempDir::new("archive-real");
        let text = "Looma drapes cloth. ".repeat(5000);
        let program = crate::testing::script(&dir, "looma", "echo hi");
        std::fs::create_dir(dir.path().join("Looma-9.9.9")).unwrap();
        std::fs::rename(&program, dir.path().join("Looma-9.9.9/looma")).unwrap();
        std::fs::write(dir.path().join("Looma-9.9.9/README.txt"), &text).unwrap();
        for (kind, tools, line) in [
            (Kind::Linux, &["tar", "gzip"][..], "LC_ALL=C tar --create --file=- --format=ustar --sort=name --owner=0 --group=0 --numeric-owner Looma-9.9.9 | gzip -n -9"),
            (Kind::Windows, &["zip"], "find Looma-9.9.9 -type f | LC_ALL=C sort | zip -X -9 -q -@ p.zip && cat p.zip"),
        ] {
            if tools.iter().any(|tool| crate::system::find_on_path(tool).is_none()) {
                eprintln!("no {tools:?} here: not tried");
                continue;
            }
            let ran = std::process::Command::new("/bin/sh").arg("-c").arg(line).current_dir(dir.path()).output().unwrap();
            let files = read(kind, &ran.stdout).unwrap();
            let names: Vec<String> = files.iter().map(|f| f.steps.join("/")).collect();
            assert_eq!(names, ["Looma-9.9.9/README.txt", "Looma-9.9.9/looma"], "{kind:?}");
            assert_eq!(files[0].bytes, text.as_bytes());
            assert!(files[1].executable && !files[0].executable);
        }
    }
}
