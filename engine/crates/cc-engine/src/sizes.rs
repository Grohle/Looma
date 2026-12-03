//! Mannequins by sizing standard: the body measurements published for the sizes of real sizing
//! systems (EN 13402, ASTM D5585, JIS L 4005...), so a mannequin can be asked for as
//! "Europe, bust 88" instead of as numbers.
//!
//! The tables are data (`data/size-standards.json`), each with the sources it was read from and
//! how far those can be trusted. Nothing in them is interpolated: a measurement a standard does
//! not give for a size is simply absent, and the mannequin keeps the one it had.

use cc_core::json::Json;
use std::sync::OnceLock;

static DATA: &str = include_str!("../data/size-standards.json");

fn data() -> &'static Json {
    static PARSED: OnceLock<Json> = OnceLock::new();
    PARSED.get_or_init(|| Json::parse(DATA).unwrap_or(Json::obj()))
}

fn standards() -> &'static [Json] {
    data().get("standards").and_then(Json::as_array).unwrap_or(&[])
}

/// The measurements one size of one standard gives, in millimetres.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Size {
    /// `female` or `male`.
    pub body: String,
    pub height: Option<f32>,
    pub bust: Option<f32>,
    pub waist: Option<f32>,
    pub hip: Option<f32>,
    pub inseam: Option<f32>,
}

/// Every standard, with its sizes' labels: what a list to choose from needs.
pub fn list() -> Json {
    let items = standards()
        .iter()
        .map(|s| {
            let labels = s
                .get("sizes")
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|z| z.get("label").cloned())
                .collect();
            let copy = |key: &str| s.get(key).cloned().unwrap_or(Json::Null);
            Json::obj()
                .with("key", copy("key"))
                .with("name", copy("name"))
                .with("region", copy("region"))
                .with("body", copy("body"))
                .with(
                    "basis",
                    Json::obj()
                        .with("en", copy("basis"))
                        .with("es", s.get("basis_es").cloned().unwrap_or(copy("basis"))),
                )
                .with("confidence", copy("confidence"))
                .with("notes", copy("notes"))
                .with("sources", copy("sources"))
                .with("sizes", Json::Arr(labels))
        })
        .collect();
    Json::obj().with("standards", Json::Arr(items))
}

/// The labels of a standard's sizes, in its order.
pub fn labels(standard: &str) -> Vec<String> {
    let found = standards().iter().find(|s| s.get("key").and_then(Json::as_str) == Some(standard));
    let sizes = found.and_then(|s| s.get("sizes")).and_then(Json::as_array).unwrap_or(&[]);
    sizes.iter().filter_map(|z| z.get("label").and_then(Json::as_str)).map(str::to_string).collect()
}

/// The measurements of a size, or a sentence saying what is known instead.
pub fn find(standard: &str, size: &str) -> Result<Size, String> {
    let Some(s) = standards().iter().find(|s| s.get("key").and_then(Json::as_str) == Some(standard)) else {
        let known: Vec<&str> =
            standards().iter().filter_map(|s| s.get("key").and_then(Json::as_str)).collect();
        return Err(format!(
            "there is no size standard '{standard}'. The standards are: {}",
            known.join(", ")
        ));
    };
    let sizes = s.get("sizes").and_then(Json::as_array).unwrap_or(&[]);
    let label = |z: &Json| z.get("label").and_then(Json::as_str).unwrap_or("").to_string();
    let Some(z) = sizes.iter().find(|z| label(z).eq_ignore_ascii_case(size.trim())) else {
        let known: Vec<String> = sizes.iter().map(label).collect();
        return Err(format!("{standard} has no size '{size}'. Its sizes are: {}", known.join(", ")));
    };
    let mm = |key: &str| z.get(key).and_then(Json::as_f32).filter(|v| v.is_finite() && *v > 0.0);
    Ok(Size {
        body: s.get("body").and_then(Json::as_str).unwrap_or("female").to_string(),
        height: mm("height"),
        bust: mm("bust"),
        waist: mm("waist"),
        hip: mm("hip"),
        inseam: mm("inseam"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_load_and_hold_together() {
        let all = standards();
        assert!(all.len() >= 10, "only {} standards", all.len());
        let mut keys = Vec::new();
        for s in all {
            let key = s.get("key").and_then(Json::as_str).expect("a key");
            assert!(key.ends_with("-women") || key.ends_with("-men"), "{key}");
            assert!(!keys.contains(&key), "{key} appears twice");
            keys.push(key);
            let body = s.get("body").and_then(Json::as_str).expect("a body");
            assert!(body == "female" || body == "male", "{key}: {body}");
            assert!(
                s.get("sources").and_then(Json::as_array).is_some_and(|a| !a.is_empty()),
                "{key} cites no source"
            );
            for lang in ["en", "es"] {
                assert!(
                    s.get("name")
                        .and_then(|n| n.get(lang))
                        .and_then(Json::as_str)
                        .is_some_and(|n| !n.is_empty()),
                    "{key} has no {lang} name"
                );
            }
            let sizes = s.get("sizes").and_then(Json::as_array).expect("sizes");
            assert!(!sizes.is_empty(), "{key} has no sizes");
            for z in sizes {
                let label = z.get("label").and_then(Json::as_str).expect("a label");
                let size = find(key, label).unwrap();
                // Whatever a size gives must be a human's measurement.
                for (name, value, lo, hi) in [
                    ("height", size.height, 1300.0, 2100.0),
                    ("bust", size.bust, 600.0, 1700.0),
                    ("waist", size.waist, 450.0, 1700.0),
                    ("hip", size.hip, 600.0, 1800.0),
                    ("inseam", size.inseam, 500.0, 1000.0),
                ] {
                    if let Some(v) = value {
                        assert!((lo..=hi).contains(&v), "{key} {label}: {name} of {v} mm");
                    }
                }
                assert!(size.bust.is_some(), "{key} {label} gives no bust or chest");
            }
        }
    }

    #[test]
    fn a_size_is_found_by_its_label_and_a_wrong_one_is_explained() {
        let size = find("en-13402-women", "88").unwrap();
        assert_eq!(
            (size.body.as_str(), size.bust, size.waist, size.hip),
            ("female", Some(880.0), Some(720.0), Some(960.0))
        );
        let e = find("en-13402-women", "37").unwrap_err();
        assert!(e.contains("88") && e.contains("has no size"), "{e}");
        let e = find("nowhere-women", "38").unwrap_err();
        assert!(e.contains("en-13402-women"), "{e}");
        assert_eq!(
            list().get("standards").and_then(Json::as_array).map(<[Json]>::len),
            Some(standards().len())
        );
    }
}
