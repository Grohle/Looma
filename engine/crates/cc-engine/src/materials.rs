//! The fabrics a garment can be cut from.
//!
//! Looma's own twelve, two elastics, and the soft materials of Repackshot's catalogue (textiles,
//! leather, rubber, silicone) with the fabric each moves like. Those come from
//! `data/repackshot-materials.json`, written by `tools/repackshot-materials.mjs` from Repackshot
//! itself: nothing in it is typed here.

use cc_core::doc::{limits, Fabric, Look, Measured, Weave};
use cc_core::json::Json;
use cc_core::material::Kind;
use cc_sim::repackshot::resistances;
use std::sync::OnceLock;

static DATA: &str = include_str!("../data/repackshot-materials.json");

/// What the keys of Repackshot's materials start with here.
pub const REPACKSHOT: &str = "repackshot.";

/// Every key, in the order a list shows them. A test holds it to the data.
pub const KEYS: &[&str] = &[
    "cotton",
    "jersey",
    "denim",
    "silk",
    "linen",
    "wool",
    "leather",
    "chiffon",
    "canvas",
    "satin",
    "fleece",
    "lycra",
    "elastic",
    "latex",
    "repackshot.silicone",
    "repackshot.cotton",
    "repackshot.linen",
    "repackshot.twill",
    "repackshot.denim",
    "repackshot.satin",
    "repackshot.canvas",
    "repackshot.velvet",
    "repackshot.felt",
    "repackshot.knit",
    "repackshot.mesh",
    "repackshot.microfib",
    "repackshot.rubber",
    "repackshot.leather",
    "repackshot.paper",
    "repackshot.cardboard",
    "repackshot.silk",
    "repackshot.cotton_fine",
    "repackshot.poplin",
    "repackshot.wool",
    "repackshot.leather_thin",
    "repackshot.leather_thick",
    "repackshot.neoprene",
];

/// A fabric to start from: everything but its id. `names` are English and Spanish.
#[derive(Clone, Debug)]
pub struct Material {
    pub names: (String, String),
    /// What it is made of, for grouping: `textile`, `leather`, `rubber` or `paper`.
    pub group: &'static str,
    pub fabric: Fabric,
}

/// Looma's own: weight, thickness, stretch weft and warp, shear, bend weft and warp, friction; the
/// colour; the weave, threads per cm, depth, fuzz and roughness. Original values, chosen by how
/// each cloth behaves in the hand.
type Own = ([f32; 8], &'static str, (Weave, f32, f32, f32, f32), (&'static str, &'static str));

fn own(key: &str) -> Option<Own> {
    use Weave::{Canvas, Felt, Knit, Plain, Satin, Smooth, Twill31};
    Some(match key {
        "cotton" => (
            [150.0, 0.4, 70.0, 75.0, 50.0, 20.0, 20.0, 0.4],
            "#d1d1cc",
            (Plain, 40.0, 0.35, 0.35, 0.75),
            ("Cotton", "Algodón"),
        ),
        "jersey" => (
            [180.0, 0.6, 30.0, 40.0, 22.0, 8.0, 8.0, 0.45],
            "#c9c2bd",
            (Knit, 14.0, 0.35, 0.4, 0.8),
            ("Jersey", "Punto"),
        ),
        "denim" => (
            [400.0, 0.9, 88.0, 90.0, 72.0, 55.0, 55.0, 0.5],
            "#34496b",
            (Twill31, 24.0, 0.6, 0.3, 0.8),
            ("Denim", "Vaquero"),
        ),
        "silk" => (
            [70.0, 0.15, 68.0, 72.0, 30.0, 3.0, 3.0, 0.2],
            "#e8ddc8",
            (Satin, 90.0, 0.06, 0.3, 0.3),
            ("Silk", "Seda"),
        ),
        "linen" => (
            [190.0, 0.45, 82.0, 85.0, 60.0, 38.0, 38.0, 0.45],
            "#d8ccb4",
            (Plain, 18.0, 0.55, 0.3, 0.8),
            ("Linen", "Lino"),
        ),
        "wool" => (
            [280.0, 1.0, 62.0, 66.0, 45.0, 30.0, 30.0, 0.55],
            "#6f6a66",
            (Felt, 20.0, 0.3, 0.7, 0.9),
            ("Wool", "Lana"),
        ),
        "leather" => (
            [700.0, 1.4, 92.0, 92.0, 85.0, 78.0, 78.0, 0.6],
            "#4a3528",
            (Smooth, 1.0, 0.0, 0.05, 0.5),
            ("Leather", "Cuero"),
        ),
        "chiffon" => (
            [40.0, 0.1, 55.0, 60.0, 20.0, 1.0, 1.0, 0.25],
            "#f0e6ea",
            (Plain, 50.0, 0.1, 0.4, 0.6),
            ("Chiffon", "Gasa"),
        ),
        "canvas" => (
            [350.0, 0.8, 92.0, 94.0, 80.0, 65.0, 65.0, 0.55],
            "#b9ab8e",
            (Canvas, 14.0, 0.7, 0.2, 0.85),
            ("Canvas", "Loneta"),
        ),
        "satin" => (
            [120.0, 0.25, 72.0, 76.0, 34.0, 6.0, 6.0, 0.15],
            "#b8a9c9",
            (Satin, 100.0, 0.07, 0.4, 0.28),
            ("Satin", "Satén"),
        ),
        "fleece" => (
            [260.0, 2.0, 42.0, 48.0, 30.0, 18.0, 18.0, 0.6],
            "#8a9aa6",
            (Felt, 12.0, 0.35, 0.9, 0.95),
            ("Fleece", "Forro polar"),
        ),
        "lycra" => (
            [200.0, 0.5, 8.0, 10.0, 6.0, 5.0, 5.0, 0.5],
            "#2b2b2f",
            (Knit, 30.0, 0.1, 0.15, 0.45),
            ("Lycra", "Licra"),
        ),
        // A woven elastic tape: stretches along its length, hardly across it.
        "elastic" => (
            [420.0, 1.2, 70.0, 6.0, 25.0, 40.0, 22.0, 0.7],
            "#e4e2de",
            (Canvas, 12.0, 0.5, 0.1, 0.7),
            ("Elastic tape", "Cinta elástica"),
        ),
        "latex" => (
            [480.0, 0.5, 4.0, 4.0, 3.0, 10.0, 10.0, 0.9],
            "#1c1b1d",
            (Smooth, 1.0, 0.0, 0.0, 0.18),
            ("Latex", "Látex"),
        ),
        _ => return None,
    })
}

fn data() -> &'static Json {
    static PARSED: OnceLock<Json> = OnceLock::new();
    PARSED.get_or_init(|| Json::parse(DATA).unwrap_or(Json::obj()))
}

fn entries(list: &str) -> &'static [Json] {
    data().get(list).and_then(Json::as_array).unwrap_or(&[])
}

fn entry(list: &str, key: &str) -> Option<&'static Json> {
    entries(list)
        .iter()
        .find(|e| e.get("key").and_then(Json::as_str).is_some_and(|k| k.eq_ignore_ascii_case(key)))
}

/// A linear colour as the sRGB Looma keeps, in whole 255ths.
fn srgb(json: Option<&Json>) -> [f32; 3] {
    let list = json.and_then(Json::as_array).unwrap_or(&[]);
    [0, 1, 2].map(|i| {
        let c = list.get(i).and_then(Json::as_f64).unwrap_or(0.5) as f32;
        let s = if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (s.clamp(0.0, 1.0) * 255.0).round() / 255.0
    })
}

fn from_repackshot(key: &str) -> Option<Material> {
    let num = |e: &Json, k: &str| e.get(k).and_then(Json::as_f64).map(|v| v as f32);
    let material = entry("materials", key);
    let fabric_key = match material {
        Some(m) => m.get("fabric")?.as_str()?,
        None => key,
    };
    let physical = entry("fabrics", fabric_key)?;
    let stiffness = material.and_then(|m| num(m, "stiffness")).unwrap_or(1.0);
    let measured = Measured {
        stretch: num(physical, "stretch")? * stiffness,
        shear: num(physical, "shear")? * stiffness,
        bend: num(physical, "bend")? * stiffness,
        damping: num(physical, "damping")?,
    };
    let [stretch, shear, bend] = resistances(&measured);
    let named = material.unwrap_or(physical).get("label")?;
    let names = (named.get("en")?.as_str()?.to_string(), named.get("es")?.as_str()?.to_string());
    let smooth = matches!(fabric_key, "LEATHER_THIN" | "LEATHER_THICK" | "NEOPRENE");
    let mut fabric = Fabric::new(0, &names.0);
    match material {
        Some(m) => {
            fabric.color = srgb(m.get("color"));
            let weave = m.get("weave")?.as_str()?.to_ascii_lowercase();
            fabric.look = Look {
                weave: Weave::from_key(&weave)?,
                weft_color: srgb(m.get("weftColor")),
                threads_per_cm: num(m, "threadCount")?.clamp(limits::THREADS.0, limits::THREADS.1),
                depth: num(m, "weaveDepth")?,
                fuzz: num(m, "fuzz")?,
                roughness: num(m, "roughness")?,
                material: surface(key),
            };
        }
        // A fabric of the measured table has no look there: a plain cloth, or a smooth sheet.
        None if smooth => {
            fabric.color = [58.0 / 255.0; 3];
            fabric.look = Look {
                weave: Weave::Smooth,
                weft_color: fabric.color,
                threads_per_cm: 1.0,
                depth: 0.0,
                fuzz: 0.0,
                roughness: 0.6,
                material: surface(key),
            };
        }
        None => {}
    }
    fabric.weight = material
        .and_then(|m| num(m, "weightGsm"))
        .or_else(|| num(physical, "weightGsm"))?
        .clamp(limits::FABRIC_WEIGHT.0, limits::FABRIC_WEIGHT.1);
    fabric.thickness = num(physical, "thicknessMm")?;
    fabric.stretch_weft = stretch;
    fabric.stretch_warp = stretch;
    fabric.shear = shear;
    fabric.bend_weft = bend;
    fabric.bend_warp = bend;
    fabric.friction = num(physical, "friction")?;
    fabric.measured = Some(measured);
    let group = match key {
        "rubber" | "silicone" | "neoprene" => "rubber",
        "paper" | "cardboard" => "paper",
        k if k.starts_with("leather") => "leather",
        _ => "textile",
    };
    Some(Material { names, group, fabric })
}

/// How a material of this name answers the light.
fn surface(key: &str) -> cc_core::material::Material {
    let key = key.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| key.contains(w));
    let kind = if has(&["leather"]) {
        Kind::Leather
    } else if has(&["satin", "silk"]) {
        Kind::Satin
    } else if has(&["velvet", "suede"]) {
        Kind::Velvet
    } else if has(&["latex", "rubber", "silicone"]) {
        Kind::Shiny
    } else {
        Kind::Matte
    };
    let (colors, amounts) = kind.usual();
    cc_core::material::Material { kind, colors, amounts, ..Default::default() }
}

/// The material of a key.
pub fn find(key: &str) -> Option<Material> {
    if let Some(key) = key.strip_prefix(REPACKSHOT) {
        return from_repackshot(key);
    }
    let (values, color, look, names) = own(key)?;
    let mut fabric = Fabric::new(0, names.0);
    [
        fabric.weight,
        fabric.thickness,
        fabric.stretch_weft,
        fabric.stretch_warp,
        fabric.shear,
        fabric.bend_weft,
        fabric.bend_warp,
        fabric.friction,
    ] = values;
    fabric.color = cc_core::project::color_from_hex(color)?;
    let (weave, threads_per_cm, depth, fuzz, roughness) = look;
    // The crossing threads a shade darker, as undyed cloth has them; denim's are nearly white.
    let weft_color = if weave == Weave::Twill31 {
        [212.0 / 255.0, 212.0 / 255.0, 208.0 / 255.0]
    } else {
        fabric.color.map(|c| (c * 0.92 * 255.0).round() / 255.0)
    };
    fabric.look = Look { weave, weft_color, threads_per_cm, depth, fuzz, roughness, material: surface(key) };
    let group = match key {
        "elastic" | "latex" => "rubber",
        "leather" => "leather",
        _ => "textile",
    };
    Some(Material { names: (names.0.to_string(), names.1.to_string()), group, fabric })
}

/// Gives a fabric the behaviour of a material; its look too when asked.
pub fn apply(fabric: &mut Fabric, material: &Material, look: bool) {
    let from = &material.fabric;
    *fabric = Fabric {
        id: fabric.id,
        name: std::mem::take(&mut fabric.name),
        color: if look { from.color } else { fabric.color },
        look: if look { from.look } else { fabric.look },
        sides: if look { [None; 2] } else { fabric.sides },
        info: std::mem::take(&mut fabric.info),
        folder: fabric.folder,
        ..from.clone()
    };
}

/// Whether a name is one a material gives, in either language.
pub fn is_name(name: &str) -> bool {
    KEYS.iter().filter_map(|k| find(k)).any(|m| m.names.0 == name || m.names.1 == name)
}

/// Every material, for a list to choose from.
pub fn list() -> Json {
    let items = KEYS
        .iter()
        .filter_map(|key| Some((key, find(key)?)))
        .map(|(key, m)| {
            Json::obj()
                .with("key", Json::str(*key))
                .with("name", Json::obj().with("en", Json::str(&m.names.0)).with("es", Json::str(&m.names.1)))
                .with("group", Json::str(m.group))
                .with("origin", Json::str(if key.starts_with(REPACKSHOT) { "repackshot" } else { "looma" }))
                .with("color", Json::str(cc_core::project::color_to_hex(m.fabric.color)))
                .with("weight", m.fabric.weight.into())
        })
        .collect();
    Json::obj().with("materials", Json::Arr(items))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_a_material_and_every_material_of_repackshot_has_a_key() {
        for key in KEYS {
            let m = find(key).unwrap_or_else(|| panic!("{key} is not a material"));
            assert!(!m.names.0.is_empty() && !m.names.1.is_empty());
            // A project with this fabric in it is one the reader accepts.
            let mut doc = cc_core::doc::Document::new();
            apply(&mut doc.fabrics[0], &m, true);
            assert_eq!(cc_core::project::read(&cc_core::project::write(&doc)).as_ref(), Ok(&doc), "{key}");
        }
        for e in entries("materials").iter().chain(entries("fabrics")) {
            let key = format!("{REPACKSHOT}{}", e.get("key").and_then(Json::as_str).unwrap().to_lowercase());
            assert!(KEYS.contains(&key.as_str()), "{key} is in the data and not in the list");
        }
        assert!(find("repackshot.nothing").is_none() && find("nothing").is_none());
    }

    #[test]
    fn repackshots_fabrics_keep_their_measured_values() {
        let denim = find("repackshot.denim").unwrap().fabric;
        assert_eq!(
            denim.measured,
            Some(Measured { stretch: 8000.0, shear: 100.0, bend: 6.0e-5, damping: 1.2 })
        );
        assert_eq!((denim.weight, denim.look.weave), (400.0, Weave::Twill31));
        let rubber = find("repackshot.rubber").unwrap();
        assert_eq!((rubber.fabric.weight, rubber.group), (2000.0, "rubber"));
        // Softer silk and stiffer leather stay so in Looma's own simulator.
        let bend = |k: &str| find(k).unwrap().fabric.bend_warp;
        assert!(bend("repackshot.silk") < bend("repackshot.denim"));
        assert!(bend("repackshot.denim") < bend("repackshot.leather_thick"));
    }
}
