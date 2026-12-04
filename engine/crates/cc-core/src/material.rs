//! What a surface is made of, as far as light is concerned: the one description of a material, for both
//! sides of a fabric and for graphics. Everything that draws (the fitting room's shader, `render`, the
//! exports) starts from it.
//!
//! - `kind` says how it answers the light; what only one kind has is in `colors` and `amounts`, read
//!   through `Kind::amounts`.
//! - `maps` are pictures of the document, by id. The colour picture is multiplied by the surface's own
//!   colour (which the owner keeps: `Fabric::color`, `Graphic::color`), so white shows it as it is.
//! - `size` is how large one repeat of the picture is in millimetres of cloth, `angle` how far it is
//!   turned from the warp (degrees, counter-clockwise), `at` where its lower left corner lies in the
//!   fabric's own coordinates: x across (weft), y along (warp).
//!
//! `to_picture` is the one place where a place on the cloth becomes a place on the picture.

use crate::doc::{words, Id};
use crate::json::Json;
use crate::math::{v2, Vec2};
use crate::project::{color_from_hex, color_to_hex, damaged, Obj, ProjectError};

words!(
    /// How a surface answers the light.
    Kind {
        Matte = "matte", Shiny = "shiny", Satin = "satin", Velvet = "velvet", Leather = "leather",
        Metal = "metal", Plastic = "plastic", Glass = "glass", Denim = "denim",
        Iridescent = "iridescent", Glitter = "glitter", Toon = "toon"
    }
);
words!(
    /// What a picture says about a surface.
    Slot {
        Color = "color", Normal = "normal", Roughness = "roughness", Metalness = "metalness",
        Opacity = "opacity", Height = "height", Wash = "wash"
    }
);
words!(
    /// What is done with the colours of the colour picture before the surface's own colour goes on it.
    Recolor { None = "none", Grey = "grey", Switch = "switch" }
);
words!(
    /// How denim was washed.
    Wash {
        Unwashed = "unwashed", Rinse = "rinse", Enzyme = "enzyme", Stone = "stone", Acid = "acid",
        Bleach = "bleach", Ozone = "ozone", Custom = "custom"
    }
);
words!(
    /// How a denim wash is laid over the dyed yarn.
    WashBlend { Normal = "normal", Overlay = "overlay", Screen = "screen", SoftLight = "soft-light" }
);

pub const SLOTS: usize = 7;
/// How large a repeat may be.
pub const SIZE: (f32, f32) = (0.5, 10_000.0);

impl Kind {
    /// What `amounts` holds for this kind, with the range and the usual value of each.
    pub fn amounts(self) -> &'static [(&'static str, f32, f32, f32)] {
        match self {
            Kind::Iridescent => &[("hue_shift", -180.0, 180.0, 0.0), ("weight", 0.0, 1.0, 0.8)],
            Kind::Glitter => &[("number", 0.0, 100.0, 40.0), ("variation", 0.0, 1.0, 0.2)],
            Kind::Toon => &[
                ("hardness", 0.0, 1.0, 0.9),
                ("shift", -1.0, 1.0, 0.0),
                ("rim_power", 0.5, 20.0, 5.0),
                ("rim_lift", 0.0, 1.0, 0.0),
            ],
            Kind::Denim => {
                &[("cycle", 0.0, 1.0, 0.5), ("absorbency", 0.0, 1.0, 0.5), ("concentration", 0.0, 1.0, 0.7)]
            }
            // How deep light goes into it before half of it is gone, as a share of what there is to see.
            Kind::Glass => &[("absorption", 0.0, 1.0, 0.25)],
            _ => &[],
        }
    }

    /// How many of `colors` it uses: the five an iridescent surface reflects, the particles of glitter,
    /// the shadow and the rim of a cartoon.
    pub fn colors(self) -> usize {
        match self {
            Kind::Iridescent => 5,
            Kind::Glitter => 1,
            Kind::Toon => 2,
            _ => 0,
        }
    }

    /// The colours and amounts it starts with.
    pub fn usual(self) -> ([[f32; 3]; 5], [f32; 4]) {
        let of = |v: [u8; 3]| v.map(|c| f32::from(c) / 255.0);
        let colors = match self {
            Kind::Iridescent => {
                [[255, 80, 160], [255, 190, 70], [90, 230, 140], [70, 170, 255], [170, 90, 255]]
            }
            Kind::Glitter => [[255, 244, 214], [255; 3], [255; 3], [255; 3], [255; 3]],
            Kind::Toon => [[90, 90, 110], [0; 3], [255; 3], [255; 3], [255; 3]],
            _ => [[255; 3]; 5],
        };
        let mut amounts = [0.0; 4];
        self.amounts().iter().zip(&mut amounts).for_each(|(a, v)| *v = a.3);
        (colors.map(of), amounts)
    }
}

/// See the head of this file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub kind: Kind,
    /// 0 is cloth, 1 is metal. Multiplied by its map.
    pub metalness: f32,
    /// How much of the room it reflects; 0.5 is what its kind usually does.
    pub reflection: f32,
    /// The colour of what it reflects.
    pub specular: [f32; 3],
    /// 1 hides what is behind. Multiplied by its map.
    pub opacity: f32,
    /// Light it gives off by itself. Black is none.
    pub emission: [f32; 3],
    /// Pictures by their place in `Slot`.
    pub maps: [Option<Id>; SLOTS],
    /// How strong the normal map is; with none, the relief is guessed from the colour picture.
    pub relief: f32,
    /// What white is above black in the height map, in millimetres.
    pub height: f32,
    /// Where the height map is below this share there is no cloth.
    pub clip: f32,
    /// How strongly the roughness map works on the roughness, and whether black is what is rough in it.
    pub rough_map: f32,
    pub rough_invert: bool,
    /// The opacity map is read from its transparency instead of from its light.
    pub by_alpha: bool,
    pub recolor: Recolor,
    /// Contrast and light of the shades of a picture in grey.
    pub shadow: [f32; 2],
    pub size: Vec2,
    pub angle: f32,
    pub at: Vec2,
    /// Left to right, and top to bottom.
    pub flip: [bool; 2],
    /// Laid once over the sheet for textures instead of repeating over the fabric: how much of the sheet
    /// the picture covers across and up.
    pub unified: Option<[f32; 2]>,
    pub wash: Wash,
    pub wash_blend: WashBlend,
    pub colors: [[f32; 3]; 5],
    pub amounts: [f32; 4],
}

impl Default for Material {
    fn default() -> Material {
        let (colors, amounts) = Kind::Matte.usual();
        Material {
            kind: Kind::Matte,
            metalness: 0.0,
            reflection: 0.5,
            specular: [1.0; 3],
            opacity: 1.0,
            emission: [0.0; 3],
            maps: [None; SLOTS],
            relief: 0.0,
            height: 0.0,
            clip: 0.0,
            rough_map: 1.0,
            rough_invert: false,
            by_alpha: false,
            recolor: Recolor::None,
            shadow: [1.0, 1.0],
            size: v2(100.0, 100.0),
            angle: 0.0,
            at: Vec2::ZERO,
            flip: [false; 2],
            unified: None,
            wash: Wash::Unwashed,
            wash_blend: WashBlend::Normal,
            colors,
            amounts,
        }
    }
}

/// `x = a[0] u + a[1] v + a[2]`, `y = a[3] u + a[4] v + a[5]`.
pub type Affine = [f32; 6];

pub fn apply(m: &Affine, p: Vec2) -> Vec2 {
    v2(m[0] * p.x + m[1] * p.y + m[2], m[3] * p.x + m[4] * p.y + m[5])
}

/// First `first`, then `then`.
pub fn after(then: &Affine, first: &Affine) -> Affine {
    let (t, f) = (then, first);
    [
        t[0] * f[0] + t[1] * f[3],
        t[0] * f[1] + t[1] * f[4],
        t[0] * f[2] + t[1] * f[5] + t[2],
        t[3] * f[0] + t[4] * f[3],
        t[3] * f[1] + t[4] * f[4],
        t[3] * f[2] + t[4] * f[5] + t[5],
    ]
}

/// From millimetres to a picture of this size with its lower left corner `at`, turned by `angle`: 0 to 1
/// across from the left and 0 to 1 down from the top.
pub fn onto_picture(size: Vec2, at: Vec2, angle: f32, flip: [bool; 2]) -> Affine {
    let (s, c) = angle.to_radians().sin_cos();
    let (w, h) = (size.x.max(1e-3), size.y.max(1e-3));
    let m = [c / w, s / w, -(c * at.x + s * at.y) / w, s / h, -c / h, 1.0 + (c * at.y - s * at.x) / h];
    let turn = |on: bool, r: [f32; 3]| if on { [-r[0], -r[1], 1.0 - r[2]] } else { r };
    let (u, v) = (turn(flip[0], [m[0], m[1], m[2]]), turn(flip[1], [m[3], m[4], m[5]]));
    [u[0], u[1], u[2], v[0], v[1], v[2]]
}

/// How often a picture of `size` turned by `angle` degrees repeats across the fabric and along it; 0 in a
/// direction in which it does not within a few repeats.
pub fn lattice(size: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.to_radians().sin_cos();
    let (u, v) = (v2(c, s) * size.x, v2(-s, c) * size.y);
    let along = |across: bool| {
        let mut best = f32::INFINITY;
        for i in 0..=12i32 {
            for j in -12..=12i32 {
                let p = u * i as f32 + v * j as f32;
                let (on, off) = if across { (p.x, p.y) } else { (p.y, p.x) };
                if off.abs() < 0.05 && on.abs() > 0.1 {
                    best = best.min(on.abs());
                }
            }
        }
        if best <= 5000.0 {
            // To a hundredth of a millimetre: a turned size is never exact.
            (best * 100.0).round() / 100.0
        } else {
            0.0
        }
    };
    v2(along(true), along(false))
}

/// The shortest length that is a whole number of times both `a` and `b` (0 is no repeat), up to 5 m; when
/// there is none, the longer of the two, which is the design the eye follows.
pub fn common_repeat(a: f32, b: f32) -> f32 {
    if a <= 0.0 || b <= 0.0 {
        return a.max(b);
    }
    let (short, long) = (a.min(b), a.max(b));
    for k in 1..=64 {
        let length = long * k as f32;
        if length > 5000.0 {
            break;
        }
        let times = (length / short).round();
        if (length - times * short).abs() < 0.05 {
            return (length * 100.0).round() / 100.0;
        }
    }
    long
}

impl Material {
    pub fn map(&self, slot: Slot) -> Option<Id> {
        self.maps[slot as usize]
    }

    /// From a place on the fabric to a place on its pictures; beyond 0 to 1 they repeat.
    pub fn to_picture(&self) -> Affine {
        onto_picture(self.size, self.at, self.angle, self.flip)
    }

    /// How often the picture repeats across the fabric and along it; 0 in a direction in which it does not
    /// within a few repeats, because it is turned.
    pub fn repeat(&self) -> Vec2 {
        if self.map(Slot::Color).is_none() || self.unified.is_some() {
            return Vec2::ZERO;
        }
        lattice(self.size, self.angle)
    }

    pub fn uses(&self, image: Id) -> bool {
        self.maps.contains(&Some(image))
    }

    /// What is written: only what is not as usual.
    pub fn to_json(&self) -> Json {
        let base = Material::default();
        let mut o = Json::obj();
        let hex = |c: [f32; 3]| Json::str(color_to_hex(c));
        macro_rules! put {
            ($($key:literal: $field:ident => $value:expr),* $(,)?) => {
                $(if self.$field != base.$field { o.set($key, $value); })*
            };
        }
        put!(
            "kind": kind => Json::str(self.kind.key()),
            "metalness": metalness => self.metalness.into(),
            "reflection": reflection => self.reflection.into(),
            "specular": specular => hex(self.specular),
            "opacity": opacity => self.opacity.into(),
            "emission": emission => hex(self.emission),
            "relief": relief => self.relief.into(),
            "height": height => self.height.into(),
            "clip": clip => self.clip.into(),
            "roughMap": rough_map => self.rough_map.into(),
            "roughInvert": rough_invert => self.rough_invert.into(),
            "byAlpha": by_alpha => self.by_alpha.into(),
            "recolor": recolor => Json::str(self.recolor.key()),
            "shadow": shadow => Json::Arr(self.shadow.iter().map(|&v| Json::f32(v)).collect()),
            "size": size => crate::project::vec2_json(self.size),
            "angle": angle => self.angle.into(),
            "at": at => crate::project::vec2_json(self.at),
            "flip": flip => Json::Arr(self.flip.iter().map(|&v| v.into()).collect()),
            "unified": unified =>
                self.unified.map_or(Json::Null, |u| Json::Arr(u.iter().map(|&v| Json::f32(v)).collect())),
            "wash": wash => Json::str(self.wash.key()),
            "washBlend": wash_blend => Json::str(self.wash_blend.key()),
            "colors": colors => Json::Arr(self.colors.iter().map(|&c| hex(c)).collect()),
            "amounts": amounts => Json::Arr(self.amounts.iter().map(|&v| Json::f32(v)).collect()),
        );
        let mut maps = Json::obj();
        for (slot, id) in Slot::KEYS.iter().zip(self.maps) {
            if let Some(id) = id {
                maps.set(slot, id.into());
            }
        }
        if maps.as_object().is_some_and(|m| !m.is_empty()) {
            o.set("maps", maps);
        }
        o
    }

    /// Reads what `to_json` wrote; `images` are the pictures there are.
    pub fn read(json: Option<&Json>, path: String, images: &[Id]) -> Result<Material, ProjectError> {
        let base = Material::default();
        let Some(json) = json.filter(|j| !j.is_null()) else { return Ok(base) };
        let o = Obj::new(json, path)?;
        let word = |key: &str| o.json.get(key).and_then(Json::as_str).unwrap_or("");
        let color = |key: &str, otherwise: [f32; 3]| match o.json.get(key) {
            None => Ok(otherwise),
            Some(c) => c
                .as_str()
                .and_then(color_from_hex)
                .ok_or_else(|| damaged(&o.at(key), "is not a colour like #a1b2c3")),
        };
        let kind = Kind::from_key(word("kind")).unwrap_or(Kind::Matte);
        let (mut colors, mut amounts) = kind.usual();
        if let Some(list) = o.json.get("colors") {
            let wrong = || damaged(&o.at("colors"), "is not a list of five colours");
            let list = list.as_array().filter(|l| l.len() == 5).ok_or_else(wrong)?;
            for (to, c) in colors.iter_mut().zip(list) {
                *to = c.as_str().and_then(color_from_hex).ok_or_else(wrong)?;
            }
        }
        if let Some(list) = o.json.get("amounts") {
            let wrong = || damaged(&o.at("amounts"), "is not a list of four numbers in their ranges");
            let list = list.as_array().filter(|l| l.len() == 4).ok_or_else(wrong)?;
            for (k, v) in list.iter().enumerate() {
                let (lo, hi) = kind.amounts().get(k).map_or((-1.0e3, 1.0e3), |a| (a.1, a.2));
                amounts[k] = v.as_f32().filter(|v| (lo..=hi).contains(v)).ok_or_else(wrong)?;
            }
        }
        let mut maps = [None; SLOTS];
        if o.json.get("maps").is_some() {
            let m = o.child("maps")?;
            for (slot, to) in Slot::KEYS.iter().zip(&mut maps) {
                if m.json.get(slot).is_some() {
                    let id = m.id(slot)?;
                    if !images.contains(&id) {
                        return Err(damaged(&m.at(slot), "names a picture that does not exist"));
                    }
                    *to = Some(id);
                }
            }
        }
        let pair = |key: &str, lo: f32, hi: f32, otherwise: [f32; 2]| match o.json.get(key) {
            None => Ok(otherwise),
            Some(v) => match v.as_array().map(|a| a.iter().filter_map(Json::as_f32).collect::<Vec<_>>()) {
                Some(p) if p.len() == 2 && p.iter().all(|v| (lo..=hi).contains(v)) => Ok([p[0], p[1]]),
                _ => Err(damaged(&o.at(key), &format!("is not a pair of numbers from {lo} to {hi}"))),
            },
        };
        let size = pair("size", SIZE.0, SIZE.1, [base.size.x, base.size.y])?;
        let at = pair("at", -1.0e4, 1.0e4, [0.0; 2])?;
        let flip = match o.json.get("flip") {
            None => [false; 2],
            Some(f) => match f.as_array() {
                Some([a, b]) => [a.as_bool().unwrap_or(false), b.as_bool().unwrap_or(false)],
                _ => return Err(damaged(&o.at("flip"), "is not a pair of true or false")),
            },
        };
        Ok(Material {
            kind,
            metalness: o.num_or("metalness", 0.0, 1.0, 0.0)?,
            reflection: o.num_or("reflection", 0.0, 1.0, 0.5)?,
            specular: color("specular", base.specular)?,
            opacity: o.num_or("opacity", 0.0, 1.0, 1.0)?,
            emission: color("emission", base.emission)?,
            maps,
            relief: o.num_or("relief", 0.0, 4.0, 0.0)?,
            height: o.num_or("height", 0.0, 50.0, 0.0)?,
            clip: o.num_or("clip", 0.0, 1.0, 0.0)?,
            rough_map: o.num_or("roughMap", 0.0, 2.0, 1.0)?,
            rough_invert: o.flag_or("roughInvert", false)?,
            by_alpha: o.flag_or("byAlpha", false)?,
            recolor: Recolor::from_key(word("recolor")).unwrap_or(Recolor::None),
            shadow: pair("shadow", 0.0, 4.0, base.shadow)?,
            size: v2(size[0], size[1]),
            angle: o.num_or("angle", -360.0, 360.0, 0.0)?,
            at: v2(at[0], at[1]),
            flip,
            unified: match o.json.get("unified") {
                None | Some(Json::Null) => None,
                Some(_) => Some(pair("unified", 0.01, 1.0, [1.0; 2])?),
            },
            wash: Wash::from_key(word("wash")).unwrap_or(Wash::Unwashed),
            wash_blend: WashBlend::from_key(word("washBlend")).unwrap_or(WashBlend::Normal),
            colors,
            amounts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec2, b: Vec2) -> bool {
        a.distance(b) < 1e-4
    }

    #[test]
    fn a_place_on_the_cloth_is_a_place_on_the_picture() {
        let mut m = Material { size: v2(200.0, 100.0), at: v2(10.0, 20.0), ..Material::default() };
        let t = m.to_picture();
        // Its lower left corner, its upper right one, and half a repeat further up.
        assert!(near(apply(&t, v2(10.0, 20.0)), v2(0.0, 1.0)));
        assert!(near(apply(&t, v2(210.0, 120.0)), v2(1.0, 0.0)));
        assert!(near(apply(&t, v2(10.0, 170.0)), v2(0.0, -0.5)));
        // Turned a quarter: what was to the right of the corner is now above it.
        m.angle = 90.0;
        assert!(near(apply(&m.to_picture(), v2(10.0, 220.0)), v2(1.0, 1.0)));
        assert!(near(apply(&m.to_picture(), v2(-90.0, 20.0)), v2(0.0, 0.0)));
        (m.angle, m.flip) = (0.0, [true, false]);
        assert!(near(apply(&m.to_picture(), v2(10.0, 20.0)), v2(1.0, 1.0)));
        m.flip = [false, true];
        assert!(near(apply(&m.to_picture(), v2(10.0, 20.0)), v2(0.0, 0.0)));
        let both = after(&t, &[0.0, -1.0, 0.0, 1.0, 0.0, 0.0]);
        assert!(near(apply(&both, v2(3.0, 4.0)), apply(&t, v2(-4.0, 3.0))));
    }

    #[test]
    fn a_turned_picture_repeats_where_its_lattice_crosses_the_threads() {
        let mut m = Material { size: v2(120.0, 80.0), ..Material::default() };
        assert_eq!(m.repeat(), Vec2::ZERO, "with no picture there is no design");
        m.maps[0] = Some(1);
        assert_eq!(m.repeat(), v2(120.0, 80.0));
        m.angle = 90.0;
        assert_eq!(m.repeat(), v2(80.0, 120.0));
        (m.angle, m.size) = (45.0, v2(100.0, 100.0));
        assert_eq!(m.repeat(), v2(141.42, 141.42));
        m.angle = 17.3;
        assert_eq!(m.repeat(), Vec2::ZERO);
    }

    #[test]
    fn it_is_written_short_and_read_back_the_same() {
        assert_eq!(Material::default().to_json(), Json::obj());
        let (colors, amounts) = Kind::Toon.usual();
        let m = Material {
            kind: Kind::Toon,
            opacity: 0.25,
            maps: [Some(4), None, None, None, Some(5), None, None],
            size: v2(31.5, 20.0),
            flip: [true, false],
            wash: Wash::Stone,
            colors,
            amounts,
            ..Material::default()
        };
        let json = m.to_json();
        let read = |json: &Json, images: &[Id]| Material::read(Some(json), "m".into(), images);
        assert_eq!(read(&json, &[4, 5]).unwrap(), m);
        assert!(read(&json, &[4]).unwrap_err().to_string().contains("m.maps.opacity"));
        for bad in [r#"{"opacity":2}"#, r#"{"size":[0,10]}"#, r#"{"specular":"red"}"#, r#"{"colors":[]}"#] {
            assert!(read(&Json::parse(bad).unwrap(), &[]).is_err(), "{bad}");
        }
    }
}
