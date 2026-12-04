//! The catalogue files hold together: they follow the schema, their keys are unique, and between
//! them they cover every article of the public manual index.

use cc_engine::Json;
use std::collections::BTreeSet;
use std::path::PathBuf;

const KINDS: [&str; 9] =
    ["tool", "action", "property", "panel", "mode", "format", "setting", "asset", "concept"];

fn catalog_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../catalog")
}

#[test]
fn the_catalogue_follows_its_schema_and_covers_the_manual() {
    let index = std::fs::read_to_string(catalog_dir().join("source-index.tsv")).expect("source-index.tsv");
    let articles: BTreeSet<u64> =
        index.lines().skip(1).filter_map(|l| l.split('\t').next()?.parse().ok()).collect();
    assert!(articles.len() >= 1000, "the source index lists {} articles", articles.len());

    let mut keys = BTreeSet::new();
    let mut cited = BTreeSet::new();
    let mut entries = 0;
    let mut files: Vec<PathBuf> = std::fs::read_dir(catalog_dir())
        .expect("the catalogue folder")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for path in &files {
        let area = path.file_stem().and_then(|s| s.to_str()).expect("a file name");
        let text = std::fs::read_to_string(path).expect("a readable file");
        let json = Json::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            json.get("file").and_then(Json::as_str),
            Some(area),
            "{}: 'file' must be the area",
            path.display()
        );
        for entry in json.get("entries").and_then(Json::as_array).expect("entries") {
            entries += 1;
            let text = |k: &str| {
                entry.get(k).and_then(Json::as_str).unwrap_or_else(|| panic!("{area}: an entry lacks '{k}'"))
            };
            let key = text("key");
            assert!(keys.insert(key.to_string()), "the key {key} is used twice");
            let segments: Vec<&str> = key.split('.').collect();
            assert!((2..=4).contains(&segments.len()), "{key}: a key has two to four segments");
            let clean = |s: &&str| {
                !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            };
            assert!(segments.iter().all(clean), "{key}: bad characters");
            assert_eq!(segments[0], area, "{key} is filed under {area}");
            assert_eq!(text("area"), area, "{key}");
            assert!(KINDS.contains(&text("kind")), "{key}: unknown kind {}", text("kind"));
            for field in ["name", "name_es", "ref", "summary"] {
                assert!(!text(field).trim().is_empty(), "{key}: empty {field}");
            }
            assert!(text("name").chars().count() <= 48, "{key}: name longer than 48 characters");
            assert!(entry.get("where").and_then(Json::as_str).is_some(), "{key}: 'where' must be text");
            if let Some(closed) = entry.get("closed") {
                // Not applicable: it says why, in both languages.
                for field in ["reason", "reason_es"] {
                    let why = closed.get(field).and_then(Json::as_str).unwrap_or("");
                    assert!(why.trim().len() >= 20, "{key}: a closed entry needs its {field}");
                }
            }
            let sources = entry.get("sources").and_then(Json::as_array).unwrap_or(&[]);
            assert!(!sources.is_empty(), "{key}: no sources");
            for s in sources {
                let id = s.as_f64().unwrap_or(0.0) as u64;
                assert!(articles.contains(&id), "{key} cites article {id}, which is not in the source index");
                cited.insert(id);
            }
        }
    }
    let uncovered: Vec<&u64> = articles.difference(&cited).collect();
    assert!(
        uncovered.is_empty(),
        "{} articles of the manual are in no entry: {:?}",
        uncovered.len(),
        &uncovered[..uncovered.len().min(10)]
    );
    assert!(entries >= 3000, "only {entries} entries");
}
