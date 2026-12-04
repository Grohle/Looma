//! The function catalogue, as the engine carries it: one line of facts per function of the
//! reference product, and whether this release builds it.
//!
//! "Built" is never typed by hand: a function is built when a command of the registry names its
//! catalogue key. The full entries (options, behaviour, sources) live in `catalog/*.json`.

use crate::registry::COMMANDS;
use cc_core::json::Json;
use std::sync::OnceLock;

pub struct Entry {
    pub key: String,
    pub area: String,
    pub kind: String,
    pub name: String,
    pub name_es: String,
    pub reference: String,
    pub summary: String,
    /// The summary in Spanish, or empty when it has not been translated.
    pub summary_es: String,
    /// Commands that implement it.
    pub commands: Vec<&'static str>,
    /// Why it is not to be built, when it describes the reference product itself rather than a
    /// function (its accounts, installers, online services); empty for every other entry.
    pub closed: String,
    pub closed_es: String,
}

static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();

pub fn entries() -> &'static [Entry] {
    ENTRIES.get_or_init(|| {
        let json = Json::parse(include_str!(concat!(env!("OUT_DIR"), "/catalog.json")))
            .unwrap_or(Json::Arr(Vec::new()));
        let text = |e: &Json, k: &str| e.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        json.as_array()
            .unwrap_or(&[])
            .iter()
            .map(|e| {
                let key = text(e, "key");
                let commands =
                    COMMANDS.iter().filter(|c| c.catalog.contains(&key.as_str())).map(|c| c.id).collect();
                Entry {
                    area: text(e, "area"),
                    kind: text(e, "kind"),
                    name: text(e, "name"),
                    name_es: text(e, "name_es"),
                    reference: text(e, "ref"),
                    summary: text(e, "summary"),
                    summary_es: text(e, "summary_es"),
                    closed: text(e, "closed"),
                    closed_es: text(e, "closed_es"),
                    commands,
                    key,
                }
            })
            .collect()
    })
}

/// Lower case without accents, so "patrón" finds "patron" and the reverse.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

fn entry_json(e: &Entry) -> Json {
    Json::obj()
        .with("key", Json::str(&e.key))
        .with("area", Json::str(&e.area))
        .with("kind", Json::str(&e.kind))
        .with("name", Json::obj().with("en", Json::str(&e.name)).with("es", Json::str(&e.name_es)))
        .with("ref", Json::str(&e.reference))
        .with("summary", Json::str(&e.summary))
        .with("summary_es", Json::str(if e.summary_es.is_empty() { &e.summary } else { &e.summary_es }))
        .with("built", (!e.commands.is_empty()).into())
        .with(
            "closed",
            if e.closed.is_empty() {
                Json::Null
            } else {
                Json::obj().with("en", Json::str(&e.closed)).with("es", Json::str(&e.closed_es))
            },
        )
        .with("commands", Json::Arr(e.commands.iter().map(|c| Json::str(*c)).collect()))
}

/// Entries matching every word of `query` (in a name, the reference label, the key or the
/// summary), best matches first.
pub fn search(query: &str, area: Option<&str>, limit: usize) -> Json {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    let mut hits: Vec<(i32, &Entry)> = Vec::new();
    for e in entries() {
        if area.is_some_and(|a| a != e.area) {
            continue;
        }
        let names = fold(&format!("{} {} {}", e.name, e.name_es, e.reference));
        let rest = fold(&format!("{} {} {}", e.key, e.summary, e.summary_es));
        let mut score = if e.commands.is_empty() { 0 } else { 2 };
        let mut all = true;
        for w in &words {
            if names.contains(w.as_str()) {
                score += 10;
            } else if rest.contains(w.as_str()) {
                score += 3;
            } else {
                all = false;
                break;
            }
        }
        if all {
            hits.push((score, e));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.key.cmp(&b.1.key)));
    let total = hits.len();
    Json::obj()
        .with("total", total.into())
        .with("entries", Json::Arr(hits.into_iter().take(limit).map(|(_, e)| entry_json(e)).collect()))
}

/// Entries, built entries and entries closed as not applicable, per area and overall.
pub fn stats() -> Json {
    let mut areas: Vec<(String, usize, usize, usize)> = Vec::new();
    for e in entries() {
        let built = usize::from(!e.commands.is_empty());
        let closed = usize::from(!e.closed.is_empty());
        match areas.iter_mut().find(|a| a.0 == e.area) {
            Some(a) => {
                a.1 += 1;
                a.2 += built;
                a.3 += closed;
            }
            None => areas.push((e.area.clone(), 1, built, closed)),
        }
    }
    areas.sort();
    let total: usize = areas.iter().map(|a| a.1).sum();
    let built: usize = areas.iter().map(|a| a.2).sum();
    let closed: usize = areas.iter().map(|a| a.3).sum();
    Json::obj().with("entries", total.into()).with("built", built.into()).with("closed", closed.into()).with(
        "areas",
        Json::Arr(
            areas
                .into_iter()
                .map(|(a, n, b, c)| {
                    Json::obj()
                        .with("area", Json::str(a))
                        .with("entries", n.into())
                        .with("built", b.into())
                        .with("closed", c.into())
                })
                .collect(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_embedded_and_searchable() {
        assert!(entries().len() > 1500, "only {} entries embedded", entries().len());
        let hits = search("particle distance", None, 5);
        assert!(hits.get("total").and_then(Json::as_i64).unwrap_or(0) > 0);
        let es = search("patron", None, 5);
        assert!(
            es.get("total").and_then(Json::as_i64).unwrap_or(0) > 0,
            "Spanish names are searched without accents"
        );
    }

    #[test]
    fn what_is_closed_is_built_by_no_command_and_says_why() {
        let closed: Vec<&Entry> = entries().iter().filter(|e| !e.closed.is_empty()).collect();
        assert!(!closed.is_empty());
        for e in closed {
            assert!(
                e.commands.is_empty(),
                "{} is closed as not applicable but {:?} build it",
                e.key,
                e.commands
            );
            assert!(!e.closed_es.trim().is_empty(), "{} says why in English only", e.key);
        }
        let s = stats();
        let n = |k: &str| s.get(k).and_then(Json::as_i64).unwrap_or(0);
        assert!(n("built") + n("closed") <= n("entries"));
    }

    #[test]
    fn every_key_a_command_claims_exists() {
        for c in COMMANDS {
            for key in c.catalog {
                assert!(
                    entries().iter().any(|e| e.key == *key),
                    "{} claims the catalogue key '{key}', which does not exist",
                    c.id
                );
            }
        }
    }
}
