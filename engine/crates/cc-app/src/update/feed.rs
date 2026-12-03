//! Where new versions come from, and what is believed of it. Adapted from Repackshot
//! (`engine/crates/rt-app/src/update/feed.rs` and `src/core/updates.ts`, same owner and licence).
//!
//! The repository is named in one place, `packaging/update-feed.txt`, which this crate and the
//! Android app both read when they are built. From GitHub's answer only three things are used: the
//! version, the notes and which files the release has. No address in it is ever followed: the
//! addresses of the files are built here, from the repository, the version and the names
//! `packaging/package.sh` gives them, so nothing but that repository's `releases/download/` can be
//! asked for.

use super::sha256::is_sha256_hex;
use cc_core::json::Json;
use std::fmt;

const SOURCE: &str = include_str!("../../../../../packaging/update-feed.txt");

/// The file with the checksums of every release.
pub const SUMS: &str = "SHA256SUMS.txt";
/// The longest release notes handed to the page, in characters.
const MAX_NOTES: usize = 20_000;

/// `0.2.0`: what the version of a release can be. There are no pre-releases among the packages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    /// Reads `0.2.0` or `v0.2.0` and nothing else.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let mut numbers = text.split('.').map(|n| n.parse::<u32>().ok());
        let version = Version(numbers.next()??, numbers.next()??, numbers.next()??);
        // Writing it again refuses signs, leading zeros and a fourth number in one go.
        (numbers.next().is_none() && version.to_string() == text).then_some(version)
    }

    /// The version of this program.
    pub fn own() -> Version {
        Version::parse(cc_engine::VERSION).unwrap_or(Version(0, 0, 0))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The package that replaces a copy of the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Linux,
    Windows,
}

impl Kind {
    pub fn package(self, version: Version) -> String {
        match self {
            Kind::Linux => format!("Looma-{version}-linux-x64.tar.gz"),
            Kind::Windows => format!("Looma-{version}-windows-x64.zip"),
        }
    }

    /// The shell inside the package.
    pub fn shell(self) -> &'static str {
        match self {
            Kind::Linux => "looma",
            Kind::Windows => "looma.exe",
        }
    }

    /// The files that make a folder an unpacked package, beside the shell.
    pub fn company(self) -> [&'static str; 3] {
        match self {
            Kind::Linux => ["looma-cli", "LICENSE", "README.txt"],
            Kind::Windows => ["looma-cli.exe", "LICENSE.txt", "README.txt"],
        }
    }
}

/// The Debian package of a version: named to the person, never downloaded.
pub fn deb(version: Version) -> String {
    format!("looma_{version}_amd64.deb")
}

/// The repository whose releases are followed, and the two servers that know them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    /// `https://api.github.com`; a local server in the tests.
    pub api: String,
    /// `https://github.com`; a local server in the tests.
    pub web: String,
    /// `owner/name`.
    pub repository: String,
}

impl Feed {
    pub fn embedded() -> Feed {
        Feed {
            api: "https://api.github.com".to_string(),
            web: "https://github.com".to_string(),
            repository: SOURCE.trim().to_string(),
        }
    }

    /// Where the latest release is described. GitHub leaves drafts and pre-releases out of it, and
    /// answers 404 for a repository that is private or has no release.
    pub fn latest(&self) -> String {
        format!("{}/repos/{}/releases/latest", self.api, self.repository)
    }

    /// The page a person can read about releases on.
    pub fn page(&self) -> String {
        format!("{}/{}/releases", self.web, self.repository)
    }

    /// The only addresses files are downloaded from. `release.sh` tags version X as `vX`.
    pub fn download(&self, version: Version, file: &str) -> String {
        format!("{}/{}/releases/download/v{version}/{file}", self.web, self.repository)
    }
}

/// A published release, as far as it matters here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The day it was published, `2026-12-03`; empty when GitHub does not say.
    pub date: String,
    /// The notes as plain text (they are Markdown, and are shown as written).
    pub notes: String,
    /// The names of its files.
    pub files: Vec<String>,
    /// The size of each, for the progress only; 0 when not said.
    sizes: Vec<u64>,
}

impl Release {
    /// Reads GitHub's answer. `None` when it does not describe a release with a version this
    /// program understands.
    pub fn read(text: &str) -> Option<Release> {
        let json = Json::parse(text).ok()?;
        if json.get("draft").and_then(Json::as_bool) == Some(true)
            || json.get("prerelease").and_then(Json::as_bool) == Some(true)
        {
            return None;
        }
        let version = Version::parse(json.get("tag_name")?.as_str()?)?;
        let date = json.get("published_at").and_then(Json::as_str).and_then(|d| d.get(..10)).unwrap_or("");
        let plain_date = date.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        let notes = json.get("body").and_then(Json::as_str).unwrap_or("").replace("\r\n", "\n");
        let mut release = Release {
            version,
            date: if plain_date { date.to_string() } else { String::new() },
            notes: notes.trim().chars().take(MAX_NOTES).collect(),
            files: Vec::new(),
            sizes: Vec::new(),
        };
        for asset in json.get("assets").and_then(Json::as_array).unwrap_or(&[]).iter().take(100) {
            if let Some(name) = asset.get("name").and_then(Json::as_str) {
                release.files.push(name.to_string());
                let size = asset.get("size").and_then(Json::as_i64).unwrap_or(0);
                release.sizes.push(u64::try_from(size).unwrap_or(0));
            }
        }
        Some(release)
    }

    pub fn has(&self, file: &str) -> bool {
        self.files.iter().any(|f| f == file)
    }

    pub fn size(&self, file: &str) -> u64 {
        self.files.iter().position(|f| f == file).map_or(0, |at| self.sizes[at])
    }
}

/// The SHA-256 that `SHA256SUMS.txt` gives for `name`, in lower case: lines of `<64 hex>  <name>`,
/// as `sha256sum` writes them. A name listed twice with two different sums is not trusted.
pub fn sum_for(text: &str, name: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for line in text.lines() {
        let Some((sum, rest)) = line.trim_end().split_once(' ') else { continue };
        let file = rest.strip_prefix([' ', '*']).unwrap_or(rest);
        if file != name || !is_sha256_hex(sum) {
            continue;
        }
        let sum = sum.to_ascii_lowercase();
        if found.as_ref().is_some_and(|other| *other != sum) {
            return None;
        }
        found = Some(sum);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_three_plain_numbers_and_compare_as_numbers() {
        assert_eq!(v("v0.2.0"), v("0.2.0"));
        assert_eq!(v("1.20.3").to_string(), "1.20.3");
        assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.99") && v("0.1.1") > v("0.1.0"));
        for bad in [
            "",
            "v",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.-3",
            "1.2.+3",
            "01.2.3",
            "1.2.3-beta",
            "V1.2.3",
            "vv1.2.3",
            "1..3",
            " 1.2.3",
            "1.2.3/..",
            "1.2.99999999999",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Version::own().to_string(), cc_engine::VERSION);
    }

    #[test]
    fn the_repository_is_the_one_of_the_file_and_addresses_stay_inside_it() {
        let feed = Feed::embedded();
        assert_eq!(feed.repository, "Grohle/Looma");
        assert_eq!(feed.latest(), "https://api.github.com/repos/Grohle/Looma/releases/latest");
        assert_eq!(
            feed.download(v("0.2.0"), &Kind::Linux.package(v("0.2.0"))),
            "https://github.com/Grohle/Looma/releases/download/v0.2.0/Looma-0.2.0-linux-x64.tar.gz"
        );
        assert_eq!(feed.page(), "https://github.com/Grohle/Looma/releases");
    }

    #[test]
    fn package_names_are_the_ones_package_sh_writes() {
        let script = include_str!("../../../../../packaging/package.sh");
        let version = v("7.8.9");
        for name in [Kind::Linux.package(version), Kind::Windows.package(version)] {
            let written = name.replace("7.8.9", "$VERSION");
            assert!(script.contains(&format!("\"{written}\"")), "{written}");
        }
        assert!(script.contains(&deb(version).replace("7.8.9", "${VERSION}")));
        assert!(script.contains(SUMS));
        // And the files that tell an unpacked package from any other folder are in it.
        for kind in [Kind::Linux, Kind::Windows] {
            for file in kind.company().iter().chain(&[kind.shell()]) {
                assert!(script.contains(&format!("\"$dir/{file}\"")), "{file}");
            }
        }
    }

    const ANSWER: &str = r#"{"tag_name":"v0.2.0","draft":false,"prerelease":false,
        "published_at":"2026-12-24T10:00:00Z","body":"Darts.\r\nPleats.\r\n",
        "html_url":"https://evil.example/","assets":[
        {"name":"Looma-0.2.0-linux-x64.tar.gz","size":3300000,"browser_download_url":"https://evil.example/x"},
        {"name":"SHA256SUMS.txt","size":367}]}"#;

    #[test]
    fn a_release_is_its_version_its_notes_and_the_names_of_its_files() {
        let release = Release::read(ANSWER).unwrap();
        assert_eq!(release.version, v("0.2.0"));
        assert_eq!((release.date.as_str(), release.notes.as_str()), ("2026-12-24", "Darts.\nPleats."));
        assert!(release.has("SHA256SUMS.txt") && !release.has("Looma-0.2.0-windows-x64.zip"));
        assert_eq!(release.size("Looma-0.2.0-linux-x64.tar.gz"), 3_300_000);
        assert_eq!(release.size("nothing"), 0);
        // Nothing of the addresses in the answer is kept.
        assert!(!format!("{release:?}").contains("evil"));
    }

    #[test]
    fn an_answer_that_is_not_a_release_is_none() {
        for bad in [
            "",
            "<html>",
            "[]",
            "{}",
            r#"{"tag_name":7}"#,
            r#"{"tag_name":"nightly"}"#,
            r#"{"tag_name":"v0.2.0-beta.1"}"#,
            r#"{"tag_name":"../../x"}"#,
            r#"{"tag_name":"v0.2.0","draft":true}"#,
            r#"{"tag_name":"v0.2.0","prerelease":true}"#,
        ] {
            assert_eq!(Release::read(bad), None, "{bad:?}");
        }
        // Missing or odd details cost the detail, not the release.
        let bare =
            Release::read(r#"{"tag_name":"0.2.0","published_at":"soon, maybe","assets":[{"name":1},7]}"#)
                .unwrap();
        assert_eq!((bare.date.as_str(), bare.notes.as_str(), bare.files.len()), ("", "", 0));
        let long = format!(r#"{{"tag_name":"0.2.0","body":"{}"}}"#, "ñ".repeat(50_000));
        assert_eq!(Release::read(&long).unwrap().notes.chars().count(), MAX_NOTES);
    }

    #[test]
    fn a_sum_is_taken_for_the_exact_name_only() {
        let (a, b) = ("a".repeat(64), "B".repeat(64));
        let text = format!(
            "{a}  Looma-0.2.0-linux-x64.tar.gz\r\n{b} *Looma-0.2.0-windows-x64.zip\nnot a line\n{a}\n"
        );
        assert_eq!(sum_for(&text, "Looma-0.2.0-linux-x64.tar.gz"), Some(a.clone()));
        assert_eq!(sum_for(&text, "Looma-0.2.0-windows-x64.zip"), Some(b.to_ascii_lowercase()));
        for other in ["Looma-0.2.0-linux-x64.tar", "x/Looma-0.2.0-linux-x64.tar.gz", "line", ""] {
            assert_eq!(sum_for(&text, other), None, "{other:?}");
        }
        assert_eq!(sum_for("abc  x.zip", "x.zip"), None);
        assert_eq!(sum_for(&format!("{a}  x\n{}  x\n", "c".repeat(64)), "x"), None, "two sums are no sum");
        assert_eq!(sum_for(&format!("{a}  x\n{a}  x\n"), "x"), Some(a));
    }
}
