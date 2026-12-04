//! What pictures and movement need of a garment, and what people say of it: the lights and the studio,
//! the timeline with its keys, the remarks, and the versions that were kept. It hangs from the document
//! and goes in the project file.
//!
//! A light of strength 1 lights what faces it a metre away as a thousand candelas do.

use crate::base64;
use crate::doc::{limits, Document, Id};
use crate::json::Json;
use crate::lightfiles::{DomePicture, Profile};
use crate::math::{v2, v3, Vec2, Vec3};
use crate::project::{self, color_from_hex, color_to_hex, damaged, Drape, Obj, ProjectError};
use std::sync::Arc;

pub const MAX_LIGHTS: usize = 64;
pub const MAX_ROWS: usize = 300;
pub const MAX_KEYS: usize = 20_000;
pub const MAX_MARKERS: usize = 500;
pub const MAX_REMARKS: usize = 1000;
pub const MAX_VERSIONS: usize = 40;
/// The most sizes whose drape is kept for the review of sizes.
pub const MAX_FITS: usize = 64;
/// The longest timeline, in frames: an hour at thirty a second.
pub const MAX_FRAMES: f32 = 108_000.0;

// ---- lights -------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightKind {
    Rectangle,
    Sphere,
    Spot,
    Directional,
    Ies,
    Dome,
}

impl LightKind {
    pub const KEYS: &'static [&'static str] = &["rectangle", "sphere", "spot", "directional", "ies", "dome"];
    const ALL: [LightKind; 6] = [
        LightKind::Rectangle,
        LightKind::Sphere,
        LightKind::Spot,
        LightKind::Directional,
        LightKind::Ies,
        LightKind::Dome,
    ];

    pub fn key(self) -> &'static str {
        LightKind::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<LightKind> {
        LightKind::ALL.into_iter().find(|k| k.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub id: Id,
    pub name: String,
    pub kind: LightKind,
    /// Whether it lights anything.
    pub on: bool,
    /// Whether it is marked in the fitting room, and whether a render shows the lamp itself.
    pub shown: bool,
    pub seen: bool,
    pub color: [f32; 3],
    pub strength: f32,
    pub at: Vec3,
    /// Where it points, in degrees: round from the front towards the mannequin's left, and up.
    pub turn: f32,
    pub tilt: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    /// How far its cone opens, from side to side, and how much wider it fades, in degrees.
    pub cone: f32,
    pub penumbra: f32,
    /// How large a spot is for its shadows, in millimetres.
    pub soft: f32,
    /// A dome's ready-made surroundings, by their place in the engine's list; a picture wins.
    pub surroundings: usize,
    pub picture: Option<Arc<DomePicture>>,
    /// A measured lamp's file, and the lumens asked of it instead of its own.
    pub profile: Option<Arc<(String, Profile)>>,
    pub lumens: Option<f32>,
    /// A dome that is not infinitely far: its surroundings are a sphere `reach` millimetres round the
    /// floor's middle, seen from `projection` millimetres up, and its lower half lies on the floor, the
    /// two blended near the horizon by `blend` (0 to 1).
    pub finite: bool,
    pub reach: f32,
    pub projection: f32,
    pub blend: f32,
}

impl Light {
    pub fn new(id: Id, name: &str, kind: LightKind) -> Light {
        Light {
            id,
            name: name.to_string(),
            kind,
            on: true,
            shown: true,
            seen: false,
            color: [1.0; 3],
            strength: 1.0,
            at: v3(-1200.0, 2100.0, 1600.0),
            turn: 143.0,
            tilt: -25.0,
            width: 900.0,
            height: 900.0,
            radius: 120.0,
            cone: 45.0,
            penumbra: 10.0,
            soft: 60.0,
            surroundings: 0,
            picture: None,
            profile: None,
            lumens: None,
            finite: false,
            reach: 20_000.0,
            projection: 1700.0,
            blend: 0.25,
        }
    }

    /// The numbers a light has and may be given, with their limits: what commands set, files hold and
    /// keys change. `strength` is a multiplier for a dome.
    pub fn numbers(&mut self) -> [(&'static str, &mut f32, f32, f32); 15] {
        [
            ("strength", &mut self.strength, 0.0, 10_000.0),
            ("turn", &mut self.turn, -36_000.0, 36_000.0),
            ("tilt", &mut self.tilt, -90.0, 90.0),
            ("width", &mut self.width, 1.0, 20_000.0),
            ("height", &mut self.height, 1.0, 20_000.0),
            ("radius", &mut self.radius, 1.0, 5000.0),
            ("cone", &mut self.cone, 1.0, 170.0),
            ("penumbra", &mut self.penumbra, 0.0, 80.0),
            ("soft", &mut self.soft, 0.0, 2000.0),
            ("x", &mut self.at.x, -limits::COORD, limits::COORD),
            ("y", &mut self.at.y, -limits::COORD, limits::COORD),
            ("z", &mut self.at.z, -limits::COORD, limits::COORD),
            ("reach", &mut self.reach, 1000.0, 1_000_000.0),
            ("projection", &mut self.projection, 0.0, 100_000.0),
            ("blend", &mut self.blend, 0.0, 1.0),
        ]
    }

    fn to_json(&self, whole: bool) -> Json {
        let mut copy = self.clone();
        let mut o = Json::obj()
            .with("id", self.id.into())
            .with("name", Json::str(&self.name))
            .with("kind", Json::str(self.kind.key()))
            .with("on", self.on.into())
            .with("shown", self.shown.into())
            .with("seen", self.seen.into())
            .with("finite", self.finite.into())
            .with("color", Json::str(color_to_hex(self.color)))
            .with("surroundings", self.surroundings.into());
        for (key, v, _, _) in copy.numbers() {
            o.set(key, (*v).into());
        }
        if let Some(p) = &self.picture {
            o.set(
                "picture",
                if whole {
                    Json::obj()
                        .with("width", p.width.into())
                        .with("height", p.height.into())
                        .with("data", Json::str(base64::encode(&p.rgbe)))
                } else {
                    true.into()
                },
            );
        }
        if let Some(p) = &self.profile {
            o.set("profile", if whole { Json::str(&p.0) } else { true.into() });
        }
        if let Some(l) = self.lumens {
            o.set("lumens", l.into());
        }
        o
    }

    fn read(o: &Obj<'_>, surroundings: usize) -> Result<Light, ProjectError> {
        let kind = o.req("kind")?.as_str().and_then(LightKind::from_key);
        let kind = kind.ok_or_else(|| damaged(&o.at("kind"), "is not a kind of light"))?;
        let mut l = Light::new(o.id("id")?, &o.text("name")?, kind);
        (l.on, l.shown, l.seen) =
            (o.flag_or("on", true)?, o.flag_or("shown", true)?, o.flag_or("seen", false)?);
        l.finite = o.flag_or("finite", false)?;
        l.color = color(o, "color")?;
        for (key, v, lo, hi) in l.numbers() {
            *v = o.num_or(key, lo, hi, *v)?;
        }
        l.surroundings = o.num_or("surroundings", 0.0, surroundings as f32, 0.0)? as usize;
        if let Some(p) = o.json.get("picture").filter(|p| !p.is_null()) {
            let p = Obj::new(p, o.at("picture"))?;
            let (width, height) =
                (p.num("width", 1.0, 256.0)? as usize, p.num("height", 1.0, 128.0)? as usize);
            let data = p.req("data")?.as_str().and_then(|s| base64::decode(s).ok());
            let rgbe = data.filter(|d| d.len() == width * height * 4);
            let rgbe = rgbe.ok_or_else(|| damaged(&p.at("data"), "is not a picture of that size"))?;
            l.picture = Some(Arc::new(DomePicture { width, height, rgbe }));
        }
        if let Some(text) = o.json.get("profile").and_then(Json::as_str) {
            let p = Profile::parse(text)
                .map_err(|e| damaged(&o.at("profile"), &format!("cannot be read: {e}")))?;
            l.profile = Some(Arc::new((text.to_string(), p)));
        }
        if o.json.get("lumens").is_some_and(|v| !v.is_null()) {
            l.lumens = Some(o.num("lumens", 0.0, 1e7)?);
        }
        Ok(l)
    }
}

fn color(o: &Obj<'_>, key: &str) -> Result<[f32; 3], ProjectError> {
    let c = o.req(key)?.as_str().and_then(color_from_hex);
    c.ok_or_else(|| damaged(&o.at(key), "is not a colour"))
}

// ---- the studio ---------------------------------------------------------------------------------

pub const QUALITIES: &[&str] = &["low", "medium", "high", "very-high"];
pub const CAPS: &[&str] = &["none", "low", "medium", "high", "custom"];
pub const CURVES: &[&str] = &["natural", "hsv-exponential", "reinhard"];
/// How the camera's angles are taken: turning round what it looks at, or turning where it stands.
pub const ORIENTATIONS: &[&str] = &["orbit", "standing"];

/// The camera's lens and exposure, how carefully a render is made, and the picture it gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Studio {
    pub panorama: bool,
    pub near: f32,
    pub far: f32,
    pub iso: f32,
    /// One over the seconds the shutter is open.
    pub shutter: f32,
    pub f_number: f32,
    /// Whether what is not at the focus is blurred.
    pub blur: bool,
    pub focus: f32,
    pub stretch_x: f32,
    pub stretch_y: f32,
    pub light_quality: usize,
    pub material_quality: usize,
    pub noise: f32,
    pub minutes: f32,
    pub cap: usize,
    pub cap_value: f32,
    pub clean: f32,
    /// Times each triangle of the cloth is cut in four, so that it bends smoothly.
    pub smooth: f32,
    pub curve: usize,
    pub burn: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub width: f32,
    pub height: f32,
    pub ppi: f32,
    pub clear: bool,
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    pub shadow: bool,
    pub shadow_strength: f32,
    /// Whether a section lets the light in, or only the camera.
    pub section_light: bool,
    /// How its angles turn the camera (see `ORIENTATIONS`).
    pub orientation: usize,
}

impl Default for Studio {
    fn default() -> Studio {
        Studio {
            panorama: false,
            near: 1.0,
            far: 100_000.0,
            iso: 100.0,
            shutter: 60.0,
            f_number: 8.0,
            blur: false,
            focus: 4000.0,
            stretch_x: 1.0,
            stretch_y: 1.0,
            light_quality: 1,
            material_quality: 1,
            noise: 0.05,
            minutes: 20.0,
            cap: 2,
            cap_value: 20.0,
            clean: 1.0,
            smooth: 2.0,
            curve: 0,
            burn: 0.5,
            exposure: 0.0,
            contrast: 0.0,
            width: 1200.0,
            height: 1600.0,
            ppi: 0.0,
            clear: false,
            // Colours a file can hold exactly.
            top: [237.0 / 255.0; 3],
            bottom: [214.0 / 255.0; 3],
            shadow: true,
            shadow_strength: 0.85,
            section_light: false,
            orientation: 0,
        }
    }
}

pub type Numbers<'a> = Vec<(&'static str, &'a mut f32, f32, f32)>;
pub type Flags<'a> = Vec<(&'static str, &'a mut bool)>;
pub type Words<'a> = Vec<(&'static str, &'a mut usize, &'static [&'static str])>;
pub type Colors<'a> = Vec<(&'static str, &'a mut [f32; 3])>;

impl Studio {
    /// Every setting by its name: commands set them, files hold them, and both know the same limits.
    pub fn parts(&mut self) -> (Numbers<'_>, Flags<'_>, Words<'_>, Colors<'_>) {
        (
            vec![
                ("near", &mut self.near, 0.1, 100_000.0),
                ("far", &mut self.far, 1.0, 10_000_000.0),
                ("iso", &mut self.iso, 1.0, 100_000.0),
                ("shutter", &mut self.shutter, 0.01, 100_000.0),
                ("f_number", &mut self.f_number, 0.5, 64.0),
                ("focus", &mut self.focus, 10.0, 100_000.0),
                ("stretch_x", &mut self.stretch_x, 0.1, 10.0),
                ("stretch_y", &mut self.stretch_y, 0.1, 10.0),
                ("noise", &mut self.noise, 0.001, 0.1),
                ("minutes", &mut self.minutes, 0.05, 1440.0),
                ("cap_value", &mut self.cap_value, 0.1, 10_000.0),
                ("clean", &mut self.clean, 0.0, 1.0),
                ("smooth", &mut self.smooth, 0.0, 3.0),
                ("burn", &mut self.burn, 0.0, 1.0),
                ("exposure", &mut self.exposure, -8.0, 8.0),
                ("contrast", &mut self.contrast, -1.0, 1.0),
                ("width", &mut self.width, 16.0, 8192.0),
                ("height", &mut self.height, 16.0, 8192.0),
                ("ppi", &mut self.ppi, 0.0, 2400.0),
                ("shadow_strength", &mut self.shadow_strength, 0.0, 1.0),
            ],
            vec![
                ("panorama", &mut self.panorama),
                ("blur", &mut self.blur),
                ("clear", &mut self.clear),
                ("shadow", &mut self.shadow),
                ("section_light", &mut self.section_light),
            ],
            vec![
                ("light_quality", &mut self.light_quality, QUALITIES),
                ("material_quality", &mut self.material_quality, QUALITIES),
                ("cap", &mut self.cap, CAPS),
                ("curve", &mut self.curve, CURVES),
                ("orientation", &mut self.orientation, ORIENTATIONS),
            ],
            vec![("top", &mut self.top), ("bottom", &mut self.bottom)],
        )
    }

    /// What is wrong with the settings taken together.
    pub fn problem(&self) -> Option<&'static str> {
        if self.near >= self.far {
            return Some("the far limit of what is drawn must be beyond the near one");
        }
        (self.width * self.height > 24e6).then_some("a render may have up to 24 million pixels")
    }

    pub fn to_json(&self) -> Json {
        let mut copy = self.clone();
        let (numbers, flags, words, colors) = copy.parts();
        let mut o = Json::obj();
        numbers.into_iter().for_each(|(k, v, _, _)| o.set(k, (*v).into()));
        flags.into_iter().for_each(|(k, v)| o.set(k, (*v).into()));
        words.into_iter().for_each(|(k, v, list)| o.set(k, Json::str(list[*v])));
        colors.into_iter().for_each(|(k, v)| o.set(k, Json::str(color_to_hex(*v))));
        o
    }

    /// Settings from a file; what it does not name is as it comes.
    pub fn read(json: &Json, path: &str) -> Result<Studio, ProjectError> {
        let o = Obj::new(json, path)?;
        let mut s = Studio::default();
        let (numbers, flags, words, colors) = s.parts();
        for (k, v, lo, hi) in numbers {
            *v = o.num_or(k, lo, hi, *v)?;
        }
        for (k, v) in flags {
            *v = o.flag_or(k, *v)?;
        }
        for (k, v, list) in words {
            if let Some(w) = o.json.get(k).filter(|w| !w.is_null()) {
                let at = w.as_str().and_then(|w| list.iter().position(|l| *l == w));
                *v = at.ok_or_else(|| damaged(&o.at(k), &format!("is not one of: {}", list.join(", "))))?;
            }
        }
        for (k, v) in colors {
            if o.json.get(k).is_some() {
                *v = color(&o, k)?;
            }
        }
        match s.problem() {
            Some(p) => Err(damaged(path, &format!("does not hold together: {p}"))),
            None => Ok(s),
        }
    }
}

// ---- the timeline -------------------------------------------------------------------------------

/// What a row of the timeline moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    Camera,
    Light(Id),
    Simulation,
    Pin(Id),
    Tack(Id),
}

impl Target {
    pub const KEYS: &'static [&'static str] = &["camera", "light", "simulation", "pin", "tack"];

    pub fn new(of: &str, id: Option<Id>) -> Option<Target> {
        Some(match (of, id) {
            ("camera", _) => Target::Camera,
            ("simulation", _) => Target::Simulation,
            ("light", Some(id)) => Target::Light(id),
            ("pin", Some(id)) => Target::Pin(id),
            ("tack", Some(id)) => Target::Tack(id),
            _ => return None,
        })
    }

    pub fn parts(self) -> (&'static str, Option<Id>) {
        match self {
            Target::Camera => ("camera", None),
            Target::Light(id) => ("light", Some(id)),
            Target::Simulation => ("simulation", None),
            Target::Pin(id) => ("pin", Some(id)),
            Target::Tack(id) => ("tack", Some(id)),
        }
    }
}

/// How a property is shown and kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Length,
    Angle,
    Number,
    Bool,
    Color,
}

/// Something of a target that keys can change over time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Property {
    pub key: &'static str,
    /// The names of its numbers.
    pub parts: &'static [&'static str],
    pub unit: Unit,
    pub lo: f32,
    pub hi: f32,
}

const fn one(key: &'static str, unit: Unit, lo: f32, hi: f32) -> Property {
    Property { key, parts: &["value"], unit, lo, hi }
}

const ON: Property = one("on", Unit::Bool, 0.0, 1.0);
const STRENGTH: Property = one("strength", Unit::Number, 0.0, 10_000.0);
const COLOR: Property =
    Property { key: "color", parts: &["r", "g", "b"], unit: Unit::Color, lo: 0.0, hi: 1.0 };
const PLACE: Property =
    Property { key: "place", parts: &["x", "y", "z"], unit: Unit::Length, lo: -10_000.0, hi: 10_000.0 };
const POINTING: Property =
    Property { key: "pointing", parts: &["turn", "tilt"], unit: Unit::Angle, lo: -36_000.0, hi: 36_000.0 };
const TURN: Property = one("turn", Unit::Angle, -36_000.0, 36_000.0);
const LUMENS: Property = one("lumens", Unit::Number, 0.0, 1e7);

const CAMERA: &[Property] = &[
    Property { key: "aim", parts: &["x", "y", "z"], unit: Unit::Length, lo: -20_000.0, hi: 20_000.0 },
    Property { key: "orbit", parts: &["yaw", "pitch"], unit: Unit::Angle, lo: -36_000.0, hi: 36_000.0 },
    one("distance", Unit::Length, 50.0, 50_000.0),
    one("fov", Unit::Angle, 5.0, 100.0),
];
const SIMULATION: &[Property] =
    &[one("gravity", Unit::Number, 0.0, 100.0), one("air_damping", Unit::Number, 0.0, 1.0)];

/// What can be keyed of a target in this garment; nothing when the garment has no such thing.
pub fn properties(doc: &Document, target: Target) -> &'static [Property] {
    match target {
        Target::Camera => CAMERA,
        Target::Simulation => SIMULATION,
        Target::Pin(id) if doc.pins.iter().any(|p| p.id == id) => &[ON],
        Target::Tack(id) if doc.tacks.iter().any(|t| t.id == id) => {
            const { &[ON, one("thread", Unit::Length, 0.0, 1000.0)] }
        }
        Target::Light(id) => match doc.stage.lights.iter().find(|l| l.id == id).map(|l| l.kind) {
            Some(LightKind::Rectangle) => {
                const {
                    &[
                        ON,
                        STRENGTH,
                        COLOR,
                        one("width", Unit::Length, 1.0, 20_000.0),
                        one("height", Unit::Length, 1.0, 20_000.0),
                        PLACE,
                        POINTING,
                    ]
                }
            }
            Some(LightKind::Sphere) => {
                const { &[ON, STRENGTH, COLOR, one("radius", Unit::Length, 1.0, 5000.0), PLACE] }
            }
            Some(LightKind::Spot) => {
                const {
                    &[
                        ON,
                        STRENGTH,
                        COLOR,
                        one("cone", Unit::Angle, 1.0, 170.0),
                        one("penumbra", Unit::Angle, 0.0, 80.0),
                        one("soft", Unit::Length, 0.0, 2000.0),
                        PLACE,
                        POINTING,
                    ]
                }
            }
            Some(LightKind::Directional) => &[ON, STRENGTH, COLOR, POINTING],
            Some(LightKind::Ies) => &[ON, COLOR, LUMENS, PLACE, POINTING],
            // A dome's distance is held by keys even while it is not finite: `keyable` leaves it out then.
            Some(LightKind::Dome) => {
                const {
                    &[
                        ON,
                        STRENGTH,
                        TURN,
                        one("reach", Unit::Length, 1000.0, 1_000_000.0),
                        one("projection", Unit::Length, 0.0, 100_000.0),
                        one("blend", Unit::Number, 0.0, 1.0),
                    ]
                }
            }
            None => &[],
        },
        _ => &[],
    }
}

/// What can be keyed of a target now: what it holds, less a dome's distance while it is not finite (its
/// keys wait, hidden, until it is again).
pub fn keyable(doc: &Document, target: Target) -> Vec<&'static Property> {
    let waits = match target {
        Target::Light(id) => {
            doc.stage.lights.iter().any(|l| l.id == id && l.kind == LightKind::Dome && !l.finite)
        }
        _ => false,
    };
    properties(doc, target)
        .iter()
        .filter(|p| !(waits && ["reach", "projection", "blend"].contains(&p.key)))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Linear,
    Cubic,
    Constant,
}

impl Way {
    pub const KEYS: &'static [&'static str] = &["linear", "cubic", "constant"];

    pub fn key(self) -> &'static str {
        Way::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Way> {
        [Way::Linear, Way::Cubic, Way::Constant].into_iter().find(|w| w.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// May fall between two frames.
    pub frame: f32,
    /// As many as the property has parts; the others are 0.
    pub value: [f32; 3],
    /// How it goes on to the next key.
    pub way: Way,
    /// Its own slopes for a smooth curve, in value a frame; without them they are worked out.
    pub slopes: Option<Slopes>,
}

/// The handles of a key on the graph: the slope the curve arrives with and the one it leaves with, for
/// each part, and whether they move apart or as one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slopes {
    pub into: [f32; 3],
    pub out: [f32; 3],
    pub broken: bool,
}

/// The steepest a handle may be, in value a frame.
pub const STEEPEST: f32 = 1e6;

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub property: String,
    pub on: bool,
    /// By frame, no two on the same.
    pub keys: Vec<Key>,
}

impl Layer {
    /// The value at a frame; nothing without keys.
    pub fn at(&self, frame: f32) -> Option<[f32; 3]> {
        let keys = &self.keys;
        let (first, last) = (keys.first()?, keys.last()?);
        if frame <= first.frame {
            return Some(first.value);
        }
        if frame >= last.frame {
            return Some(last.value);
        }
        let i = keys.partition_point(|k| k.frame <= frame) - 1;
        let (a, b) = (&keys[i], &keys[i + 1]);
        let t = (frame - a.frame) / (b.frame - a.frame);
        Some(match a.way {
            Way::Constant => a.value,
            Way::Linear => std::array::from_fn(|k| a.value[k] + (b.value[k] - a.value[k]) * t),
            Way::Cubic => {
                let (t2, t3, long) = (t * t, t * t * t, b.frame - a.frame);
                let (leaves, arrives) = (self.slope(i, false), self.slope(i + 1, true));
                std::array::from_fn(|k| {
                    (2.0 * t3 - 3.0 * t2 + 1.0) * a.value[k]
                        + (t3 - 2.0 * t2 + t) * long * leaves[k]
                        + (3.0 * t2 - 2.0 * t3) * b.value[k]
                        + (t3 - t2) * long * arrives[k]
                })
            }
        })
    }

    /// The slope at key `j`, as the curve arrives at it or leaves it: its own handle's, or, worked out,
    /// that between its neighbours (at the ends, that of the stretch).
    pub fn slope(&self, j: usize, arriving: bool) -> [f32; 3] {
        let keys = &self.keys;
        if let Some(s) = keys[j].slopes {
            return if arriving { s.into } else { s.out };
        }
        let (p, n) = (&keys[j.saturating_sub(1)], &keys[(j + 1).min(keys.len() - 1)]);
        let long = n.frame - p.frame;
        std::array::from_fn(|k| if long > 0.0 { (n.value[k] - p.value[k]) / long } else { 0.0 })
    }

    /// Puts a key in its place, over one that is on the same frame.
    pub fn put(&mut self, key: Key) {
        let i = self.keys.partition_point(|k| k.frame < key.frame - SAME);
        if self.keys.get(i).is_some_and(|k| (k.frame - key.frame).abs() <= SAME) {
            self.keys[i] = key;
        } else {
            self.keys.insert(i, key);
        }
    }

    pub fn index(&self, frame: f32) -> Option<usize> {
        self.keys.iter().position(|k| (k.frame - frame).abs() <= SAME)
    }
}

/// Keys this near are on the same frame.
pub const SAME: f32 = 0.005;

/// An object of the timeline, with what is keyed of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub target: Target,
    pub on: bool,
    pub layers: Vec<Layer>,
    /// Blocks over runs of its keys, moved, cut and copied as one.
    pub clips: Vec<Clip>,
}

/// A block over the keys of a row from `start` up to, not including, `end`: moved, stretched, split,
/// merged, cut, copied and pasted as one. `shade` is one of six greys it is drawn in.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub id: Id,
    pub name: String,
    pub start: f32,
    pub end: f32,
    pub shade: u8,
}

/// The most clips a row may hold, and the greys they are drawn in.
pub const MAX_CLIPS: usize = 100;
pub const SHADES: u8 = 6;

impl Row {
    /// Whether a clip lies over the frames from `start` up to `end`, other than `but`.
    pub fn clip_over(&self, start: f32, end: f32, but: Option<Id>) -> bool {
        self.clips.iter().any(|c| Some(c.id) != but && c.start < end && start < c.end)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub id: Id,
    pub name: String,
    pub frame: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub fps: f32,
    /// How long it is, in frames.
    pub length: f32,
    /// The frames that are played.
    pub start: f32,
    pub end: f32,
    pub rows: Vec<Row>,
    pub markers: Vec<Marker>,
}

impl Default for Timeline {
    fn default() -> Timeline {
        Timeline { fps: 30.0, length: 300.0, start: 0.0, end: 150.0, rows: Vec::new(), markers: Vec::new() }
    }
}

impl Timeline {
    pub fn row(&self, target: Target) -> Option<&Row> {
        self.rows.iter().find(|r| r.target == target)
    }

    /// The value of a property at a frame, when the timeline says one.
    pub fn at(&self, target: Target, property: &str, frame: f32) -> Option<[f32; 3]> {
        let row = self.row(target).filter(|r| r.on)?;
        row.layers.iter().find(|l| l.on && l.property == property)?.at(frame)
    }

    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.rows.iter().flat_map(|r| &r.layers).flat_map(|l| &l.keys)
    }

    fn to_json(&self) -> Json {
        let key = |k: &Key, parts: usize| {
            let mut list = vec![Json::f32(k.frame), Json::str(k.way.key())];
            list.extend(k.value[..parts].iter().map(|&v| Json::f32(v)));
            if let Some(s) = k.slopes {
                let side = |v: &[f32; 3]| Json::Arr(v[..parts].iter().map(|&x| Json::f32(x)).collect());
                list.push(
                    Json::obj()
                        .with("in", side(&s.into))
                        .with("out", side(&s.out))
                        .with("broken", s.broken.into()),
                );
            }
            Json::Arr(list)
        };
        let rows = self.rows.iter().map(|r| {
            let (of, id) = r.target.parts();
            let layers = r.layers.iter().map(|l| {
                // How many numbers a property has is known by its name alone.
                let parts = parts_of(&l.property);
                Json::obj()
                    .with("property", Json::str(&l.property))
                    .with("on", l.on.into())
                    .with("keys", Json::Arr(l.keys.iter().map(|k| key(k, parts)).collect()))
            });
            let mut o = Json::obj().with("of", Json::str(of));
            if let Some(id) = id {
                o.set("id", id.into());
            }
            let o = o.with("on", r.on.into()).with("layers", Json::Arr(layers.collect()));
            if r.clips.is_empty() {
                return o;
            }
            let clips = r.clips.iter().map(|c| {
                Json::obj()
                    .with("id", c.id.into())
                    .with("name", Json::str(&c.name))
                    .with("start", Json::f32(c.start))
                    .with("end", Json::f32(c.end))
                    .with("shade", u32::from(c.shade).into())
            });
            o.with("clips", Json::Arr(clips.collect()))
        });
        let markers = self.markers.iter().map(|m| {
            Json::obj().with("id", m.id.into()).with("name", Json::str(&m.name)).with("frame", m.frame.into())
        });
        Json::obj()
            .with("fps", self.fps.into())
            .with("length", self.length.into())
            .with("start", self.start.into())
            .with("end", self.end.into())
            .with("rows", Json::Arr(rows.collect()))
            .with("markers", Json::Arr(markers.collect()))
    }

    fn read(o: &Obj<'_>, doc: &Document) -> Result<Timeline, ProjectError> {
        let mut t = Timeline {
            fps: o.num("fps", 1.0, 240.0)?,
            length: o.num("length", 1.0, MAX_FRAMES)?,
            start: o.num("start", 0.0, MAX_FRAMES)?,
            end: o.num("end", 0.0, MAX_FRAMES)?,
            ..Timeline::default()
        };
        if t.start > t.end || t.end > t.length {
            return Err(damaged(&o.at("end"), "is not between the start and the length"));
        }
        let mut count = 0;
        for (i, r) in o.list("rows", MAX_ROWS)?.iter().enumerate() {
            let r = Obj::new(r, format!("{}.rows[{i}]", o.path))?;
            let id = if r.json.get("id").is_some() { Some(r.id("id")?) } else { None };
            let target = r.req("of")?.as_str().and_then(|of| Target::new(of, id));
            let target = target.ok_or_else(|| damaged(&r.at("of"), "is nothing that can be animated"))?;
            let known = properties(doc, target);
            if known.is_empty() || t.row(target).is_some() {
                return Err(damaged(&r.at("id"), "names something that does not exist, or twice"));
            }
            let mut row = Row { target, on: r.flag_or("on", true)?, layers: Vec::new(), clips: Vec::new() };
            let clips = if r.json.get("clips").is_some() { r.list("clips", MAX_CLIPS)? } else { &[] };
            for (j, c) in clips.iter().enumerate() {
                let c = Obj::new(c, format!("{}.clips[{j}]", r.path))?;
                let (start, end) = (c.num("start", 0.0, MAX_FRAMES)?, c.num("end", 0.0, MAX_FRAMES)?);
                let clip = Clip {
                    id: c.id("id")?,
                    name: c.text("name")?,
                    start,
                    end,
                    shade: c.num_or("shade", 0.0, f32::from(SHADES - 1), 0.0)? as u8,
                };
                let taken = t.rows.iter().chain([&row]).flat_map(|r| &r.clips).any(|x| x.id == clip.id);
                if end <= start || row.clip_over(start, end, None) || taken {
                    return Err(damaged(
                        &c.path,
                        "is empty, lies over another clip, or has the id of another",
                    ));
                }
                row.clips.push(clip);
            }
            for (j, l) in r.list("layers", 20)?.iter().enumerate() {
                let l = Obj::new(l, format!("{}.layers[{j}]", r.path))?;
                let name = l.req("property")?.as_str().unwrap_or("");
                let property = known.iter().find(|p| p.key == name);
                let property =
                    property.filter(|_| row.layers.iter().all(|l| l.property != name)).ok_or_else(|| {
                        damaged(&l.at("property"), "cannot be animated there, or is there twice")
                    })?;
                let mut layer =
                    Layer { property: name.to_string(), on: l.flag_or("on", true)?, keys: Vec::new() };
                for (n, k) in l.list("keys", MAX_KEYS)?.iter().enumerate() {
                    let wrong = || damaged(&format!("{}.keys[{n}]", l.path), "is not a key in its place");
                    let parts = property.parts.len();
                    let list = k
                        .as_array()
                        .filter(|k| k.len() == 2 + parts || k.len() == 3 + parts)
                        .ok_or_else(wrong)?;
                    let frame =
                        list[0].as_f32().filter(|f| (0.0..=MAX_FRAMES).contains(f)).ok_or_else(wrong)?;
                    let way = list[1].as_str().and_then(Way::from_key).ok_or_else(wrong)?;
                    let mut value = [0.0; 3];
                    for (v, x) in value.iter_mut().zip(&list[2..2 + parts]) {
                        *v = x
                            .as_f32()
                            .filter(|x| (property.lo..=property.hi).contains(x))
                            .ok_or_else(wrong)?;
                    }
                    if layer.keys.last().is_some_and(|k| k.frame + SAME >= frame) {
                        return Err(wrong());
                    }
                    let slopes = match list.get(2 + parts) {
                        None => None,
                        Some(h) => {
                            let side = |key: &str| -> Option<[f32; 3]> {
                                let l = h.get(key)?.as_array().filter(|l| l.len() == parts)?;
                                let mut out = [0.0; 3];
                                for (o, x) in out.iter_mut().zip(l) {
                                    *o = x.as_f32().filter(|x| x.abs() <= STEEPEST)?;
                                }
                                Some(out)
                            };
                            let broken = h.get("broken").and_then(Json::as_bool).ok_or_else(wrong)?;
                            Some(Slopes {
                                into: side("in").ok_or_else(wrong)?,
                                out: side("out").ok_or_else(wrong)?,
                                broken,
                            })
                        }
                    };
                    layer.keys.push(Key { frame, value, way, slopes });
                    count += 1;
                }
                row.layers.push(layer);
            }
            t.rows.push(row);
        }
        if count > MAX_KEYS {
            return Err(damaged(&o.at("rows"), &format!("have more than {MAX_KEYS} keys")));
        }
        for (i, m) in o.list("markers", MAX_MARKERS)?.iter().enumerate() {
            let m = Obj::new(m, format!("{}.markers[{i}]", o.path))?;
            let (id, name, frame) = (m.id("id")?, m.text("name")?, m.num("frame", 0.0, MAX_FRAMES)?);
            if t.markers.iter().any(|m| m.id == id) {
                return Err(damaged(&m.at("id"), "is there twice"));
            }
            t.markers.push(Marker { id, name, frame });
        }
        Ok(t)
    }
}

/// How many numbers the property of a name has.
pub fn parts_of(property: &str) -> usize {
    match property {
        "aim" | "color" | "place" => 3,
        "orbit" | "pointing" => 2,
        _ => 1,
    }
}

// ---- remarks and versions -----------------------------------------------------------------------

/// Something a person said of the garment, where they said it: a note, or lines drawn on the cloth.
#[derive(Clone, Debug, PartialEq)]
pub struct Remark {
    pub id: Id,
    pub text: String,
    /// Places on pieces. One is a note; more are a line.
    pub places: Vec<(Id, Vec2)>,
    pub closed: bool,
    /// Whether the line passes smoothly by its places.
    pub curved: bool,
}

/// A garment as it was when a person kept it, with how it hung.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub id: Id,
    pub name: String,
    pub note: String,
    /// When, as the person's clock said.
    pub when: String,
    pub garment: Arc<Document>,
    pub drape: Option<Arc<Drape>>,
}

/// How the garment hung in one of its sizes, kept for the review of sizes: the garment as it was when it
/// was draped, and its drape. `size` names the size as `review.sizes` does: `size:12` or `pair:3`.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub size: String,
    pub garment: Arc<Document>,
    pub drape: Arc<Drape>,
}

impl Fit {
    /// The sizes a key names, as the production has them: one size, or the sizes of a pair.
    pub fn sizes_of(doc: &Document, key: &str) -> Option<Vec<Id>> {
        let (kind, id) = key.split_once(':')?;
        let id: Id = id.parse().ok()?;
        let p = &doc.production;
        match kind {
            "size" => p.group_of(id).map(|_| vec![id]),
            "pair" => p.pairs.iter().find(|x| x.id == id).map(|x| x.sizes.iter().map(|s| s.1).collect()),
            _ => None,
        }
    }

    /// Whether the garment is still what was draped: the same in all but what is worn, the stage and the
    /// kept drapes themselves.
    pub fn current(&self, doc: &Document) -> bool {
        let plain = |d: &Document| {
            let mut d = d.clone();
            d.stage = Stage::default();
            d.production.worn.clear();
            d
        };
        let mut now = plain(doc);
        // A pair of sizes with a mannequin of its own was draped on it: the pair says what it is.
        let own_body = self.size.strip_prefix("pair:").and_then(|id| id.parse::<Id>().ok());
        if own_body.is_some_and(|id| doc.production.pairs.iter().any(|x| x.id == id && x.body.is_some())) {
            now.avatar = self.garment.avatar.clone();
        }
        plain(&self.garment) == now
    }

    /// What `grade.wear` leaves worn for the sizes of a key: those that are not their group's base.
    pub fn worn_of(doc: &Document, key: &str) -> Option<Vec<Id>> {
        let sizes = Fit::sizes_of(doc, key)?;
        let mut worn: Vec<Id> =
            sizes.into_iter().filter(|s| doc.production.group_of(*s).is_some_and(|g| g.base != *s)).collect();
        worn.sort_unstable();
        Some(worn)
    }
}

// ---- all of it ----------------------------------------------------------------------------------

/// Everything about pictures, movement and remarks. Its ids are its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// None of them is the default lighting, which the engine knows; `dark` says there is to be none.
    pub lights: Vec<Light>,
    pub dark: bool,
    pub studio: Studio,
    pub timeline: Timeline,
    pub remarks: Vec<Remark>,
    pub versions: Vec<Version>,
    pub fits: Vec<Fit>,
}

impl Stage {
    /// An id nothing of the stage has.
    pub fn new_id(&self) -> Id {
        let lights = self.lights.iter().map(|l| l.id);
        let markers = self.timeline.markers.iter().map(|m| m.id);
        let markers = markers.chain(self.timeline.rows.iter().flat_map(|r| &r.clips).map(|c| c.id));
        let remarks = self.remarks.iter().map(|r| r.id);
        let versions = self.versions.iter().map(|v| v.id);
        lights.chain(markers).chain(remarks).chain(versions).max().unwrap_or(0) + 1
    }

    /// For the interface, without what is large; with `whole`, as it is stored.
    pub fn to_json(&self, whole: bool) -> Json {
        let remarks = self.remarks.iter().map(|r| {
            let places = r
                .places
                .iter()
                .map(|(p, at)| Json::Arr(vec![(*p).into(), Json::f32(at.x), Json::f32(at.y)]))
                .collect();
            Json::obj()
                .with("id", r.id.into())
                .with("text", Json::str(&r.text))
                .with("places", Json::Arr(places))
                .with("closed", r.closed.into())
                .with("curved", r.curved.into())
        });
        let versions = self.versions.iter().map(|v| {
            let o = Json::obj()
                .with("id", v.id.into())
                .with("name", Json::str(&v.name))
                .with("note", Json::str(&v.note))
                .with("when", Json::str(&v.when));
            if whole {
                o.with("garment", project::garment_json(&v.garment, v.drape.as_deref()))
            } else {
                o.with("patterns", v.garment.patterns.len().into()).with("draped", v.drape.is_some().into())
            }
        });
        let mut o = Json::obj()
            .with("lights", Json::Arr(self.lights.iter().map(|l| l.to_json(whole)).collect()))
            .with("dark", self.dark.into())
            .with("remarks", Json::Arr(remarks.collect()))
            .with("versions", Json::Arr(versions.collect()));
        if !self.fits.is_empty() || !whole {
            let fits = self.fits.iter().map(|f| {
                let o = Json::obj().with("size", Json::str(&f.size));
                if whole {
                    o.with("garment", project::garment_json(&f.garment, Some(&f.drape)))
                } else {
                    o
                }
            });
            o.set("fits", Json::Arr(fits.collect()));
        }
        if !whole || self.studio != Studio::default() {
            o.set("studio", self.studio.to_json());
        }
        if !whole || self.timeline != Timeline::default() {
            o.set("timeline", self.timeline.to_json());
        }
        o
    }

    /// The lights of a settings file or of the project.
    pub fn read_lights(json: &Json, path: &str, surroundings: usize) -> Result<Vec<Light>, ProjectError> {
        let list = json.as_array().filter(|l| l.len() <= MAX_LIGHTS);
        let list = list.ok_or_else(|| damaged(path, &format!("is not a list of at most {MAX_LIGHTS}")))?;
        let mut lights: Vec<Light> = Vec::new();
        for (i, l) in list.iter().enumerate() {
            let o = Obj::new(l, format!("{path}[{i}]"))?;
            let light = Light::read(&o, surroundings)?;
            if lights.iter().any(|l| l.id == light.id) {
                return Err(damaged(&o.at("id"), "is there twice"));
            }
            lights.push(light);
        }
        Ok(lights)
    }

    /// Reads what a project holds into `doc`, whose pieces, pins and tacks are already there.
    pub fn read(json: Option<&Json>, doc: &mut Document, nested: bool) -> Result<(), ProjectError> {
        let Some(json) = json else { return Ok(()) };
        let o = Obj::new(json, "garment.stage")?;
        let empty = Json::Arr(Vec::new());
        let lights = o.json.get("lights").unwrap_or(&empty);
        doc.stage.lights = Stage::read_lights(lights, &o.at("lights"), 1000)?;
        doc.stage.dark = o.flag_or("dark", false)?;
        if let Some(s) = o.json.get("studio") {
            doc.stage.studio = Studio::read(s, &o.at("studio"))?;
        }
        if o.json.get("timeline").is_some() {
            doc.stage.timeline = Timeline::read(&o.child("timeline")?, doc)?;
        }
        let list = if o.json.get("remarks").is_some() { o.list("remarks", MAX_REMARKS)? } else { &[] };
        for (i, r) in list.iter().enumerate() {
            let r = Obj::new(r, format!("{}.remarks[{i}]", o.path))?;
            let mut places = Vec::new();
            for p in r.list("places", 200)? {
                let wrong = || damaged(&r.at("places"), "hold something that is no place on a piece");
                let [piece, x, y] = p.as_array().ok_or_else(wrong)? else { return Err(wrong()) };
                let (piece, x, y) = (piece.as_u32(), x.as_f32(), y.as_f32());
                let (Some(piece), Some(x), Some(y)) = (piece, x, y) else { return Err(wrong()) };
                let near = |v: f32| v.is_finite() && v.abs() <= limits::COORD;
                if doc.pattern(piece).is_none() || !near(x) || !near(y) {
                    return Err(wrong());
                }
                places.push((piece, v2(x, y)));
            }
            let remark = Remark {
                id: r.id("id")?,
                text: clean_text(r.json.get("text").and_then(Json::as_str).unwrap_or("")),
                places,
                closed: r.flag_or("closed", false)?,
                curved: r.flag_or("curved", false)?,
            };
            if remark.places.is_empty() || doc.stage.remarks.iter().any(|x| x.id == remark.id) {
                return Err(damaged(&r.path, "has no place, or the id of another"));
            }
            doc.stage.remarks.push(remark);
        }
        let list = if o.json.get("versions").is_some() { o.list("versions", MAX_VERSIONS)? } else { &[] };
        for (i, v) in list.iter().enumerate() {
            let path = format!("{}.versions[{i}]", o.path);
            let v = Obj::new(v, path.clone())?;
            if nested {
                return Err(damaged(&path, "is inside another version"));
            }
            let (garment, drape) = project::read_garment(v.req("garment")?, true)
                .map_err(|e| damaged(&path, &format!("cannot be read: {e}")))?;
            let text = |key: &str| clean_text(v.json.get(key).and_then(Json::as_str).unwrap_or(""));
            let version = Version {
                id: v.id("id")?,
                name: v.text("name")?,
                note: text("note"),
                when: text("when"),
                garment: Arc::new(garment),
                drape: drape.map(Arc::new),
            };
            if doc.stage.versions.iter().any(|x| x.id == version.id) {
                return Err(damaged(&v.at("id"), "is there twice"));
            }
            doc.stage.versions.push(version);
        }
        let list = if o.json.get("fits").is_some() { o.list("fits", MAX_FITS)? } else { &[] };
        for (i, f) in list.iter().enumerate() {
            let path = format!("{}.fits[{i}]", o.path);
            let f = Obj::new(f, path.clone())?;
            if nested {
                return Err(damaged(&path, "is inside another garment"));
            }
            let size = f.text("size")?;
            if Fit::sizes_of(doc, &size).is_none() || doc.stage.fits.iter().any(|x| x.size == size) {
                return Err(damaged(&f.at("size"), "names no size of the garment, or one twice"));
            }
            let (garment, drape) = project::read_garment(f.req("garment")?, true)
                .map_err(|e| damaged(&path, &format!("cannot be read: {e}")))?;
            let drape = drape.ok_or_else(|| damaged(&path, "has no drape"))?;
            doc.stage.fits.push(Fit { size, garment: Arc::new(garment), drape: Arc::new(drape) });
        }
        Ok(())
    }
}

/// Several lines of text, without control characters, at most two thousand letters.
pub fn clean_text(s: &str) -> String {
    s.chars().filter(|c| *c == '\n' || !c.is_control()).take(2000).collect::<String>().trim().to_string()
}

impl Document {
    /// Lets go what hangs from something that is gone.
    pub fn settle_stage(&mut self) {
        if self.stage == Stage::default() {
            return;
        }
        let mut stage = std::mem::take(&mut self.stage);
        stage.remarks.retain_mut(|r| {
            r.places.retain(|p| self.pattern(p.0).is_some());
            !r.places.is_empty()
        });
        // A kept drape goes with its size.
        stage.fits.retain(|f| Fit::sizes_of(self, &f.size).is_some());
        self.stage = stage;
        let mut rows = std::mem::take(&mut self.stage.timeline.rows);
        rows.retain_mut(|r| {
            let known = properties(self, r.target);
            r.layers.retain(|l| known.iter().any(|p| p.key == l.property));
            !known.is_empty()
        });
        self.stage.timeline.rows = rows;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(way: Way, keys: &[(f32, f32)]) -> Layer {
        let keys =
            keys.iter().map(|&(frame, v)| Key { frame, value: [v, 0.0, 0.0], way, slopes: None }).collect();
        Layer { property: "fov".into(), on: true, keys }
    }

    #[test]
    fn values_go_from_key_to_key_each_way() {
        let at = |l: &Layer, f: f32| l.at(f).unwrap()[0];
        let l = layer(Way::Linear, &[(10.0, 0.0), (20.0, 100.0), (40.0, 0.0)]);
        assert_eq!(
            [0.0, 10.0, 15.0, 20.0, 30.0, 99.0].map(|f| at(&l, f)),
            [0.0, 0.0, 50.0, 100.0, 50.0, 0.0]
        );
        let c = layer(Way::Constant, &[(10.0, 0.0), (20.0, 100.0), (40.0, 0.0)]);
        assert_eq!([19.9, 20.0, 39.0, 40.0].map(|f| at(&c, f)), [0.0, 100.0, 100.0, 0.0]);
        // A cubic passes by its keys without a corner, and with two keys is a straight line.
        let q = layer(Way::Cubic, &[(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)]);
        assert_eq!((at(&q, 10.0), at(&q, 20.0)), (10.0, 0.0));
        let slope = |f: f32| (at(&q, f + 0.01) - at(&q, f - 0.01)) / 0.02;
        assert!(slope(10.0).abs() < 0.01 && at(&q, 5.0) > 5.5);
        assert!((at(&layer(Way::Cubic, &[(0.0, 0.0), (10.0, 10.0)]), 3.0) - 3.0).abs() < 1e-5);
        assert!(layer(Way::Linear, &[]).at(1.0).is_none());
    }

    #[test]
    fn a_key_put_on_another_takes_its_place() {
        let mut l = layer(Way::Linear, &[(0.0, 1.0), (10.0, 2.0)]);
        for (frame, v) in [(5.0, 9.0), (10.0, 7.0), (12.5, 3.0)] {
            l.put(Key { frame, value: [v, 0.0, 0.0], way: Way::Cubic, slopes: None });
        }
        let all: Vec<(f32, f32)> = l.keys.iter().map(|k| (k.frame, k.value[0])).collect();
        assert_eq!(all, [(0.0, 1.0), (5.0, 9.0), (10.0, 7.0), (12.5, 3.0)]);
        assert_eq!((l.index(12.5), l.index(12.0)), (Some(3), None));
    }

    #[test]
    fn every_property_has_as_many_numbers_as_its_name_says() {
        let mut doc = Document::new();
        for (i, kind) in LightKind::ALL.into_iter().enumerate() {
            doc.stage.lights.push(Light::new(i as Id + 1, "x", kind));
        }
        let targets = (1..=6).map(Target::Light).chain([Target::Camera, Target::Simulation]);
        for p in targets.flat_map(|t| properties(&doc, t)) {
            assert_eq!(parts_of(p.key), p.parts.len(), "{}", p.key);
        }
        assert_eq!((parts_of("thread"), properties(&doc, Target::Light(9)).len()), (1, 0));
    }
}
