//! Builds the slim catalogue index the engine embeds, from the catalogue files at the root of
//! the repository: one line of facts per function (key, area, kind, names, summary).

use cc_core::json::Json;
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../catalog");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut entries: Vec<(String, Json)> = Vec::new();
    for file in &files {
        println!("cargo:rerun-if-changed={}", file.display());
        let text =
            std::fs::read_to_string(file).unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
        let json = Json::parse(&text).unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", file.display()));
        for entry in json.get("entries").and_then(Json::as_array).unwrap_or(&[]) {
            let field = |name: &str| Json::str(entry.get(name).and_then(Json::as_str).unwrap_or(""));
            let Some(key) = entry.get("key").and_then(Json::as_str) else { continue };
            let slim = Json::obj()
                .with("key", Json::str(key))
                .with("area", field("area"))
                .with("kind", field("kind"))
                .with("name", field("name"))
                .with("name_es", field("name_es"))
                .with("ref", field("ref"))
                .with("summary", field("summary"))
                .with("summary_es", field("summary_es"))
                .with(
                    "closed",
                    entry.get("closed").and_then(|c| c.get("reason")).cloned().unwrap_or(Json::Null),
                )
                .with(
                    "closed_es",
                    entry.get("closed").and_then(|c| c.get("reason_es")).cloned().unwrap_or(Json::Null),
                );
            entries.push((key.to_string(), slim));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries.dedup_by(|a, b| a.0 == b.0);
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("catalog.json");
    let json = Json::Arr(entries.into_iter().map(|(_, e)| e).collect());
    std::fs::write(&out, json.to_compact()).unwrap_or_else(|e| panic!("cannot write {}: {e}", out.display()));
}
