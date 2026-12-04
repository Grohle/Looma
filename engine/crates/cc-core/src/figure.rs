//! What the mannequin is besides its five measurements: how it stands, the finer measurements
//! asked of it, its skin, and the poses and movements kept with the garment.
//!
//! A pose is three angles per joint, counted from how the mannequin stands when nobody has posed
//! it, so a mannequin without a pose is all zeros. The angles of a right joint mean the mirror image
//! of those of the left one: two arms held alike have the same numbers.

use crate::doc::{limits, Body};
use crate::json::Json;
use crate::math::{v3, Vec3};
use crate::project::{clean_name, color_from_hex, color_to_hex, damaged, Obj, ProjectError};

/// A joint a person can turn.
pub struct Joint {
    pub key: &'static str,
    pub title: (&'static str, &'static str),
    /// The joint that carries it; the hips carry everything.
    pub parent: usize,
    /// Its mirror image: itself for those in the middle.
    pub mirror: usize,
    /// How far each of its three angles goes, in degrees.
    pub limits: [(f32, f32); 3],
}

const fn joint(
    key: &'static str,
    en: &'static str,
    es: &'static str,
    parent: usize,
    mirror: usize,
    limits: [(f32, f32); 3],
) -> Joint {
    Joint { key, title: (en, es), parent, mirror, limits }
}

const NO: (f32, f32) = (0.0, 0.0);
const COLLAR: [(f32, f32); 3] = [(-25.0, 30.0), (-15.0, 40.0), NO];
const SHOULDER: [(f32, f32); 3] = [(-80.0, 185.0), (-60.0, 130.0), (-90.0, 90.0)];
const ELBOW: [(f32, f32); 3] = [(-50.0, 100.0), NO, (-90.0, 90.0)];
const WRIST: [(f32, f32); 3] = [(-75.0, 75.0), (-30.0, 30.0), NO];
const THUMB: [(f32, f32); 3] = [(-25.0, 60.0), (-30.0, 30.0), NO];
const FINGER: [(f32, f32); 3] = [(-30.0, 90.0), (-18.0, 18.0), NO];
const THIGH: [(f32, f32); 3] = [(-40.0, 120.0), (-30.0, 60.0), (-45.0, 45.0)];
const KNEE: [(f32, f32); 3] = [(-5.0, 140.0), NO, NO];
const ANKLE: [(f32, f32); 3] = [(-55.0, 35.0), (-25.0, 25.0), (-30.0, 30.0)];
const TOES: [(f32, f32); 3] = [(-40.0, 65.0), NO, NO];
const ROUND: (f32, f32) = (-180.0, 180.0);

/// Every joint, each after the one that carries it.
///
/// The three angles: the first bends (forwards, or the way the joint folds), the second goes to the
/// side (a limb away from the body; the trunk and head to the mannequin's left), the third turns
/// about the bone (the trunk and head to the mannequin's left, a limb outwards).
pub const JOINTS: &[Joint] = &[
    joint("hips", "Hips", "Cadera", 0, 0, [ROUND, ROUND, ROUND]),
    joint("waist", "Waist", "Cintura", 0, 1, [(-30.0, 60.0), (-35.0, 35.0), (-40.0, 40.0)]),
    joint("chest", "Chest", "Pecho", 1, 2, [(-25.0, 35.0), (-20.0, 20.0), (-30.0, 30.0)]),
    joint("neck", "Neck", "Cuello", 2, 3, [(-35.0, 45.0), (-30.0, 30.0), (-45.0, 45.0)]),
    joint("head", "Head", "Cabeza", 3, 4, [(-30.0, 30.0), (-20.0, 20.0), (-40.0, 40.0)]),
    joint("left-collar", "Left collarbone", "Clavícula izquierda", 2, 18, COLLAR),
    joint("left-shoulder", "Left shoulder", "Hombro izquierdo", 5, 19, SHOULDER),
    joint("left-elbow", "Left elbow", "Codo izquierdo", 6, 20, ELBOW),
    joint("left-wrist", "Left wrist", "Muñeca izquierda", 7, 21, WRIST),
    joint("left-thumb", "Left thumb", "Pulgar izquierdo", 8, 22, THUMB),
    joint("left-index", "Left index finger", "Índice izquierdo", 8, 23, FINGER),
    joint("left-middle", "Left middle finger", "Corazón izquierdo", 8, 24, FINGER),
    joint("left-ring", "Left ring finger", "Anular izquierdo", 8, 25, FINGER),
    joint("left-little", "Left little finger", "Meñique izquierdo", 8, 26, FINGER),
    joint("left-thigh", "Left hip joint", "Muslo izquierdo", 0, 27, THIGH),
    joint("left-knee", "Left knee", "Rodilla izquierda", 14, 28, KNEE),
    joint("left-ankle", "Left ankle", "Tobillo izquierdo", 15, 29, ANKLE),
    joint("left-toes", "Left toes", "Dedos del pie izquierdo", 16, 30, TOES),
    joint("right-collar", "Right collarbone", "Clavícula derecha", 2, 5, COLLAR),
    joint("right-shoulder", "Right shoulder", "Hombro derecho", 18, 6, SHOULDER),
    joint("right-elbow", "Right elbow", "Codo derecho", 19, 7, ELBOW),
    joint("right-wrist", "Right wrist", "Muñeca derecha", 20, 8, WRIST),
    joint("right-thumb", "Right thumb", "Pulgar derecho", 21, 9, THUMB),
    joint("right-index", "Right index finger", "Índice derecho", 21, 10, FINGER),
    joint("right-middle", "Right middle finger", "Corazón derecho", 21, 11, FINGER),
    joint("right-ring", "Right ring finger", "Anular derecho", 21, 12, FINGER),
    joint("right-little", "Right little finger", "Meñique derecho", 21, 13, FINGER),
    joint("right-thigh", "Right hip joint", "Muslo derecho", 0, 14, THIGH),
    joint("right-knee", "Right knee", "Rodilla derecha", 27, 15, KNEE),
    joint("right-ankle", "Right ankle", "Tobillo derecho", 28, 16, ANKLE),
    joint("right-toes", "Right toes", "Dedos del pie derecho", 29, 17, TOES),
];

pub const JOINT_COUNT: usize = 31;

/// The joints' keys, for the arguments of commands.
pub const JOINT_KEYS: &[&str] = &{
    let mut keys = [""; JOINT_COUNT];
    let mut i = 0;
    while i < JOINT_COUNT {
        keys[i] = JOINTS[i].key;
        i += 1;
    }
    keys
};

pub fn joint_index(key: &str) -> Option<usize> {
    JOINTS.iter().position(|j| j.key == key)
}

/// Whether a joint belongs to a hand: what a hand pose keeps.
pub fn is_finger(joint: usize) -> bool {
    matches!(joint, 9..=13 | 22..=26)
}

/// How far the mannequin may be put from where it stands, in millimetres.
pub const PLACE: f32 = 3000.0;

/// How the mannequin stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    /// Degrees, three per joint.
    pub turns: [[f32; 3]; JOINT_COUNT],
    /// Where its hips are put, from where they are by themselves. It stands on the floor; `y` is how
    /// far above it is held.
    pub at: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Pose { turns: [[0.0; 3]; JOINT_COUNT], at: Vec3::ZERO }
    }
}

impl Pose {
    pub fn is_standing(&self) -> bool {
        *self == Pose::default()
    }

    /// A pose from the joints that are not at rest.
    pub fn of(turns: &[(usize, [f32; 3])]) -> Pose {
        let mut pose = Pose::default();
        for &(joint, turn) in turns {
            pose.set(joint, turn);
        }
        pose
    }

    /// Turns a joint, as far as it goes.
    pub fn set(&mut self, joint: usize, turn: [f32; 3]) {
        for ((slot, v), (lo, hi)) in self.turns[joint].iter_mut().zip(turn).zip(JOINTS[joint].limits) {
            // Adding zero turns -0 into 0, so the same pose is written the same way.
            *slot = crate::math::clamp(v, lo, hi) + 0.0;
        }
    }

    /// The mirror image: what the left side does, the right one does.
    pub fn mirrored(&self) -> Pose {
        let mut out = Pose { at: v3(0.0 - self.at.x, self.at.y, self.at.z), ..Pose::default() };
        for (j, joint) in JOINTS.iter().enumerate() {
            let [bend, side, twist] = self.turns[joint.mirror];
            let middle = joint.mirror == j;
            out.turns[j] = if middle { [bend, 0.0 - side, 0.0 - twist] } else { [bend, side, twist] };
        }
        out
    }

    /// The pose a share of the way to another.
    pub fn toward(&self, to: &Pose, t: f32) -> Pose {
        let mut out = self.clone();
        for (a, b) in out.turns.iter_mut().zip(&to.turns) {
            for (a, b) in a.iter_mut().zip(b) {
                *a += (*b - *a) * t;
            }
        }
        out.at = self.at.lerp(to.at, t);
        out
    }

    /// Takes the fingers of another pose and nothing else.
    pub fn take_hands(&mut self, from: &Pose) {
        for j in (0..JOINT_COUNT).filter(|&j| is_finger(j)) {
            self.turns[j] = from.turns[j];
        }
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        for (joint, turn) in JOINTS.iter().zip(&self.turns) {
            if *turn != [0.0; 3] {
                o.set(joint.key, Json::Arr(turn.iter().map(|&v| v.into()).collect()));
            }
        }
        if self.at != Vec3::ZERO {
            o.set("at", Json::Arr(vec![self.at.x.into(), self.at.y.into(), self.at.z.into()]));
        }
        o
    }

    pub fn read(json: &Json, path: &str) -> Result<Pose, ProjectError> {
        let mut pose = Pose::default();
        let Json::Obj(fields) = json else {
            return Err(damaged(path, "is not a pose"));
        };
        for (key, value) in fields {
            let here = format!("{path}.{key}");
            let three = match value.as_array() {
                Some([a, b, c]) => match (a.as_f32(), b.as_f32(), c.as_f32()) {
                    (Some(a), Some(b), Some(c)) => [a, b, c],
                    _ => return Err(damaged(&here, "is not three numbers")),
                },
                _ => return Err(damaged(&here, "is not three numbers")),
            };
            if key == "at" {
                if three.iter().any(|v| !v.is_finite() || v.abs() > PLACE) || three[1] < 0.0 {
                    return Err(damaged(&here, "is too far from where the mannequin stands"));
                }
                pose.at = v3(three[0], three[1], three[2]);
                continue;
            }
            let joint = joint_index(key).ok_or_else(|| damaged(&here, "is not a joint"))?;
            let fits = |(v, (lo, hi)): (&f32, &(f32, f32))| *v >= *lo && *v <= *hi;
            if !three.iter().zip(&JOINTS[joint].limits).all(fits) {
                return Err(damaged(&here, "turns further than the joint does"));
            }
            pose.turns[joint] = three;
        }
        Ok(pose)
    }
}

/// A measurement asked of the mannequin beyond its main five, or a shape of its body.
pub struct Detail {
    pub key: &'static str,
    pub title: (&'static str, &'static str),
    /// `true` when it is a length a tape reads, in millimetres; a shape goes from -100 to 100, and 0 is
    /// the body as it comes.
    pub length: bool,
    pub limits: (f32, f32),
}

const fn length(key: &'static str, en: &'static str, es: &'static str, lo: f32, hi: f32) -> Detail {
    Detail { key, title: (en, es), length: true, limits: (lo, hi) }
}

const fn form(key: &'static str, en: &'static str, es: &'static str) -> Detail {
    Detail { key, title: (en, es), length: false, limits: (-100.0, 100.0) }
}

pub const DETAILS: &[Detail] = &[
    length("neck", "Neck", "Cuello", 220.0, 650.0),
    length("shoulders", "Shoulder to shoulder", "De hombro a hombro", 250.0, 650.0),
    length("under-bust", "Under bust", "Bajo el pecho", 400.0, 1700.0),
    length("apex", "Apex to apex", "Entre ápices del pecho", 80.0, 400.0),
    length("upper-arm", "Upper arm", "Brazo", 150.0, 650.0),
    length("wrist", "Wrist", "Muñeca", 100.0, 300.0),
    length("arm-upper", "Shoulder to elbow", "Del hombro al codo", 180.0, 480.0),
    length("arm-lower", "Elbow to wrist", "Del codo a la muñeca", 150.0, 420.0),
    length("hand", "Hand length", "Longitud de la mano", 100.0, 300.0),
    length("thigh", "Thigh", "Muslo", 300.0, 1100.0),
    length("knee", "Knee", "Rodilla", 220.0, 800.0),
    length("calf", "Calf", "Pantorrilla", 200.0, 750.0),
    length("ankle", "Ankle", "Tobillo", 140.0, 450.0),
    length("back-waist", "Centre back neck to waist", "Talle espalda", 250.0, 620.0),
    length("waist-hip", "Waist to hip", "De la cintura a la cadera", 80.0, 400.0),
    length("neck-height", "Height at the side of the neck", "Altura al lado del cuello", 700.0, 2100.0),
    form("breast-height", "Breast height", "Altura del pecho"),
    form("breast-spacing", "Breast spacing", "Separación del pecho"),
    form("breast-shape", "Breast shape", "Forma del pecho"),
    form("seat", "Fullness of the seat", "Volumen de los glúteos"),
    form("belly", "Belly", "Vientre"),
    form("crotch", "Crotch volume", "Volumen de la entrepierna"),
    form("hands", "Size of the hands", "Tamaño de las manos"),
    form("head", "Size of the head", "Tamaño de la cabeza"),
    length("front-waist", "Centre front neck to waist", "Talle delantero", 200.0, 620.0),
    length("neck-wrist", "Centre front neck to wrist", "Del centro del cuello a la muñeca", 450.0, 1100.0),
    length("neck-apex", "Neck to bust point", "Del cuello al ápice del pecho", 120.0, 480.0),
    length("high-hip", "High hip", "Cadera alta", 450.0, 1800.0),
    form("hip-volume", "Fullness of the hips", "Volumen de las caderas"),
    form("hip-dips", "Hip dips", "Hendidura lateral de la cadera"),
    form("crotch-gap", "Gap at the crotch", "Separación de la entrepierna"),
];

pub const DETAIL_COUNT: usize = 31;

/// Measurements that move the body by the same means: asking for one gives up what was asked of the
/// others, which it would otherwise pull against.
pub fn rivals(k: usize) -> &'static [usize] {
    match DETAILS[k].key {
        "back-waist" => &[24],
        "front-waist" => &[13],
        "arm-upper" | "arm-lower" => &[25],
        "neck-wrist" => &[6, 7],
        "high-hip" => &[28],
        "hip-volume" => &[27],
        _ => &[],
    }
}

pub const DETAIL_KEYS: &[&str] = &{
    let mut keys = [""; DETAIL_COUNT];
    let mut i = 0;
    while i < DETAIL_COUNT {
        keys[i] = DETAILS[i].key;
        i += 1;
    }
    keys
};

pub fn detail_index(key: &str) -> Option<usize> {
    DETAILS.iter().position(|d| d.key == key)
}

/// The finer measurements asked for; the others are what the body gives.
pub type Details = [Option<f32>; DETAIL_COUNT];

pub fn details_json(details: &Details) -> Json {
    let mut o = Json::obj();
    for (d, v) in DETAILS.iter().zip(details) {
        if let Some(v) = v {
            o.set(d.key, (*v).into());
        }
    }
    o
}

pub fn read_details(json: &Json, path: &str) -> Result<Details, ProjectError> {
    let mut out: Details = [None; DETAIL_COUNT];
    let Json::Obj(fields) = json else {
        return Err(damaged(path, "is not a list of measurements"));
    };
    for (key, value) in fields {
        let here = format!("{path}.{key}");
        let k = detail_index(key).ok_or_else(|| damaged(&here, "is not a measurement of the mannequin"))?;
        let (lo, hi) = DETAILS[k].limits;
        match value.as_f32() {
            Some(v) if v >= lo && v <= hi => out[k] = Some(v),
            _ => return Err(damaged(&here, &format!("is not between {lo} and {hi}"))),
        }
    }
    Ok(out)
}

fn read_color(o: &Obj<'_>) -> Result<[f32; 3], ProjectError> {
    o.req("color")?
        .as_str()
        .and_then(color_from_hex)
        .ok_or_else(|| damaged(&o.at("color"), "is not a colour like #a1b2c3"))
}

/// A pose with a name, kept with the garment.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPose {
    pub name: String,
    pub pose: Pose,
}

/// A pose of a movement, and the seconds taken to reach it from the one before.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub pose: Pose,
    pub seconds: f32,
}

/// What a movement is played as: its poses one after another, again and again if it loops.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Motion {
    pub name: String,
    pub beats: Vec<Beat>,
    pub loops: bool,
}

pub const MAX_POSES: usize = 200;
pub const MAX_BEATS: usize = 500;
pub const BEAT: (f32, f32) = (0.05, 60.0);

impl Motion {
    pub fn to_json(&self) -> Json {
        let beat = |b: &Beat| Json::obj().with("pose", b.pose.to_json()).with("seconds", b.seconds.into());
        Json::obj()
            .with("name", Json::str(&self.name))
            .with("loops", self.loops.into())
            .with("beats", Json::Arr(self.beats.iter().map(beat).collect()))
    }

    pub fn read(json: &Json, path: &str) -> Result<Motion, ProjectError> {
        let o = Obj::new(json, path)?;
        let mut beats = Vec::new();
        for (i, b) in o.list("beats", MAX_BEATS)?.iter().enumerate() {
            let b = Obj::new(b, format!("{path}.beats[{i}]"))?;
            beats.push(Beat {
                pose: Pose::read(b.req("pose")?, &b.at("pose"))?,
                seconds: b.num_or("seconds", BEAT.0, BEAT.1, 1.0)?,
            });
        }
        if beats.is_empty() {
            return Err(damaged(&o.at("beats"), "is empty"));
        }
        Ok(Motion { name: o.text("name")?, beats, loops: o.flag_or("loops", false)? })
    }
}

/// How the skin meets the cloth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    /// What each fabric's friction is multiplied by on the body, at rest and sliding.
    pub hold: f32,
    pub slide: f32,
    /// sRGB, each channel 0 to 1; without one, the plain grey of a mannequin.
    pub color: Option<[f32; 3]>,
}

pub const FRICTION: (f32, f32) = (0.0, 10.0);

impl Default for Skin {
    fn default() -> Self {
        Skin { hold: 1.0, slide: 1.0, color: None }
    }
}

/// A bust cup: its name, and how much larger the bust is than the band under it, in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Cup {
    pub name: String,
    pub ease: f32,
}

pub const CUP_EASE: (f32, f32) = (0.0, 600.0);
pub const MAX_CUPS: usize = 30;

/// The cups of European bra sizes: from AA, whose bust is 10 to 12 cm larger than the band, in steps
/// of 2 cm; each is told by the middle of its step.
pub fn european_cups() -> Vec<Cup> {
    ["AA", "A", "B", "C", "D", "E", "F", "G", "H"]
        .iter()
        .enumerate()
        .map(|(k, name)| Cup { name: name.to_string(), ease: 110.0 + 20.0 * k as f32 })
        .collect()
}

/// What the overall width of the body is given by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Width {
    /// The bust girth.
    #[default]
    Bust,
    /// The girth under the bust, with the bust as a cup above it.
    UnderBust,
    /// The body's weight: its girths grow or shrink together.
    Weight,
}

impl Width {
    pub const KEYS: &'static [&'static str] = &["bust", "under-bust", "weight"];

    pub fn key(self) -> &'static str {
        Self::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Width> {
        [Width::Bust, Width::UnderBust, Width::Weight].into_iter().find(|w| w.key() == key)
    }
}

/// What the overall height of the body is given by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stature {
    /// From the floor to the top of the head.
    #[default]
    Total,
    /// From the floor to the side of the neck, where the shoulder starts: heads differ from one
    /// person to another, so this says more of the body a garment hangs from.
    Neck,
    /// From the floor to the crotch.
    Inseam,
}

impl Stature {
    pub const KEYS: &'static [&'static str] = &["total", "neck", "inseam"];

    pub fn key(self) -> &'static str {
        Self::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<Stature> {
        [Stature::Total, Stature::Neck, Stature::Inseam].into_iter().find(|s| s.key() == key)
    }
}

/// How the mannequin is sized: what its width and its height are given by, whether its detailed
/// measurements follow when those change, and the cups its bust can be chosen from.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizing {
    pub width: Width,
    pub stature: Stature,
    /// The detailed measurements asked for grow and shrink with the overall ones.
    pub linked: bool,
    pub cups: Vec<Cup>,
}

impl Default for Sizing {
    fn default() -> Self {
        Sizing { width: Width::Bust, stature: Stature::Total, linked: false, cups: european_cups() }
    }
}

impl Sizing {
    /// The cup nearest to a difference between bust and under bust, and how far from it that is.
    pub fn cup_of(&self, ease: f32) -> Option<(&Cup, f32)> {
        self.cups.iter().map(|c| (c, ease - c.ease)).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    }

    /// Only what is not as it comes.
    pub fn to_json(&self) -> Json {
        let base = Sizing::default();
        let mut o = Json::obj();
        if self.width != base.width {
            o.set("width", Json::str(self.width.key()));
        }
        if self.stature != base.stature {
            o.set("stature", Json::str(self.stature.key()));
        }
        if self.linked {
            o.set("linked", true.into());
        }
        if self.cups != base.cups {
            let cup = |c: &Cup| Json::obj().with("name", Json::str(&c.name)).with("ease", c.ease.into());
            o.set("cups", Json::Arr(self.cups.iter().map(cup).collect()));
        }
        o
    }

    pub fn read(json: &Json, path: &str) -> Result<Sizing, ProjectError> {
        let o = Obj::new(json, path)?;
        let base = Sizing::default();
        let word = |key: &str| -> Result<Option<&str>, ProjectError> {
            match o.json.get(key) {
                None => Ok(None),
                Some(v) => v.as_str().map(Some).ok_or_else(|| damaged(&o.at(key), "is not a word")),
            }
        };
        let width = match word("width")? {
            None => base.width,
            Some(w) => Width::from_key(w)
                .ok_or_else(|| damaged(&o.at("width"), "is not bust, under-bust or weight"))?,
        };
        let stature = match word("stature")? {
            None => base.stature,
            Some(w) => Stature::from_key(w)
                .ok_or_else(|| damaged(&o.at("stature"), "is not total, neck or inseam"))?,
        };
        let cups = match o.json.get("cups") {
            None => base.cups,
            Some(_) => {
                let mut cups: Vec<Cup> = Vec::new();
                for (i, c) in o.list("cups", MAX_CUPS)?.iter().enumerate() {
                    let c = Obj::new(c, format!("{path}.cups[{i}]"))?;
                    let name = c.text("name")?;
                    if cups.iter().any(|x| x.name == name) {
                        return Err(damaged(&c.at("name"), "names two cups"));
                    }
                    let ease = match c.json.get("ease").and_then(Json::as_f32) {
                        Some(v) if (CUP_EASE.0..=CUP_EASE.1).contains(&v) => v,
                        _ => {
                            return Err(damaged(
                                &c.at("ease"),
                                &format!("is not between {} and {}", CUP_EASE.0, CUP_EASE.1),
                            ))
                        }
                    };
                    cups.push(Cup { name, ease });
                }
                cups
            }
        };
        Ok(Sizing { width, stature, linked: o.flag_or("linked", false)?, cups })
    }
}

/// The skeleton given to a body brought from a file: where the built-in mannequin's bones and marks are
/// in it, and which of them each point of its skin follows. Its skin is kept as the skeleton stands by
/// itself; the pose it was brought in with is the mannequin's pose.
#[derive(Clone, Debug, PartialEq)]
pub struct Rigging {
    pub joints: Vec<Vec3>,
    /// Per point of the skin, bones and their parts, which add up to 255.
    pub weights: Vec<Vec<(u8, u8)>>,
}

/// The bones of the built-in skeleton, and its bones and marks together.
pub const RIG_BONES: usize = 68;
/// How many times a mannequin's drawn surface may be divided.
pub const MAX_DIVIDE: u8 = 2;
pub const RIG_POINTS: usize = 73;

impl Rigging {
    /// Its compact binary form, in base64.
    pub fn to_json(&self) -> Json {
        let mut b: Vec<u8> = Vec::new();
        b.extend((self.joints.len() as u32).to_le_bytes());
        for p in &self.joints {
            for c in [p.x, p.y, p.z] {
                b.extend(c.to_le_bytes());
            }
        }
        b.extend((self.weights.len() as u32).to_le_bytes());
        for w in &self.weights {
            b.push(w.len() as u8);
            for &(bone, part) in w {
                b.extend([bone, part]);
            }
        }
        Json::str(crate::base64::encode(&b))
    }

    /// Reads it back, for a skin of `points` points.
    pub fn read(json: &Json, path: &str, points: usize) -> Result<Rigging, ProjectError> {
        let bad = |why: &str| damaged(path, why);
        let bytes = json
            .as_str()
            .and_then(|t| crate::base64::decode(t).ok())
            .ok_or_else(|| bad("is not a skeleton"))?;
        let mut at = 0usize;
        let mut take = |n: usize| -> Result<&[u8], ProjectError> {
            let slice = bytes.get(at..at + n).ok_or_else(|| bad("is cut short"))?;
            at += n;
            Ok(slice)
        };
        let u32_of = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
        if u32_of(take(4)?) != RIG_POINTS {
            return Err(bad("is not the built-in mannequin's skeleton"));
        }
        let mut joints = Vec::with_capacity(RIG_POINTS);
        for _ in 0..RIG_POINTS {
            let s = take(12)?;
            let c = |k: usize| f32::from_le_bytes([s[k], s[k + 1], s[k + 2], s[k + 3]]);
            let p = v3(c(0), c(4), c(8));
            if ![p.x, p.y, p.z].iter().all(|v| v.is_finite() && v.abs() < 10_000.0) {
                return Err(bad("puts a bone out of the room"));
            }
            joints.push(p);
        }
        if u32_of(take(4)?) != points {
            return Err(bad("is not for this body's skin"));
        }
        let mut weights = Vec::with_capacity(points);
        for _ in 0..points {
            let n = take(1)?[0] as usize;
            if n == 0 || n > 8 {
                return Err(bad("ties a point of the skin to no bone"));
            }
            let parts: Vec<(u8, u8)> = take(n * 2)?.chunks(2).map(|c| (c[0], c[1])).collect();
            let whole: u32 = parts.iter().map(|p| p.1 as u32).sum();
            if whole != 255 || parts.iter().any(|p| p.0 as usize >= RIG_BONES) {
                return Err(bad("ties a point of the skin to bones that are not there"));
            }
            weights.push(parts);
        }
        if at != bytes.len() {
            return Err(bad("has more than a skeleton"));
        }
        Ok(Rigging { joints, weights })
    }
}

/// Hair of a simple shape of Looma's own, laid over the head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hair {
    pub style: HairStyle,
    pub color: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HairStyle {
    /// Close to the head, to the nape.
    Short,
    /// Down to the jaw at the sides and the back.
    Bob,
    /// Short over the head and gathered in a bun at the back.
    Bun,
}

impl HairStyle {
    pub const KEYS: &'static [&'static str] = &["short", "bob", "bun"];

    pub fn key(self) -> &'static str {
        Self::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<HairStyle> {
        [HairStyle::Short, HairStyle::Bob, HairStyle::Bun].into_iter().find(|s| s.key() == key)
    }
}

/// Shoes of a simple shape of Looma's own, made round the feet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shoes {
    pub style: ShoeStyle,
    /// How high the heel is, in millimetres: what the heel of the foot is raised by when it is.
    pub heel: f32,
    pub color: [f32; 3],
    /// The feet stand on the heels; otherwise flat, as if barefoot.
    pub raised: bool,
}

pub const HEEL: (f32, f32) = (0.0, 150.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShoeStyle {
    /// Low, below the ankle.
    Low,
    /// Up the calf.
    Boots,
}

impl ShoeStyle {
    pub const KEYS: &'static [&'static str] = &["low", "boots"];

    pub fn key(self) -> &'static str {
        Self::KEYS[self as usize]
    }

    pub fn from_key(key: &str) -> Option<ShoeStyle> {
        [ShoeStyle::Low, ShoeStyle::Boots].into_iter().find(|s| s.key() == key)
    }
}

/// The skeleton a body brought from a file came with, in millimetres where the body stands, and how
/// each point of its skin follows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bones {
    pub joints: Vec<crate::meshio::FileJoint>,
    /// Per point of the skin, joints and their shares out of 65535.
    pub weights: Vec<Vec<(u16, u16)>>,
}

impl Bones {
    /// Its compact binary form, in base64.
    pub fn to_json(&self) -> Json {
        let mut b: Vec<u8> = Vec::new();
        b.extend((self.joints.len() as u32).to_le_bytes());
        for j in &self.joints {
            let name = j.name.as_bytes();
            let name = &name[..name.len().min(255)];
            b.push(name.len() as u8);
            b.extend(name);
            b.extend(j.parent.map_or(0xffff, |p| p as u16).to_le_bytes());
            for c in [j.at.x, j.at.y, j.at.z] {
                b.extend(c.to_le_bytes());
            }
        }
        b.extend((self.weights.len() as u32).to_le_bytes());
        for w in &self.weights {
            b.push(w.len() as u8);
            for &(joint, share) in w {
                b.extend(joint.to_le_bytes());
                b.extend(share.to_le_bytes());
            }
        }
        Json::str(crate::base64::encode(&b))
    }

    /// Reads it back, for a skin of `points` points.
    pub fn read(json: &Json, path: &str, points: usize) -> Result<Bones, ProjectError> {
        let bad = |why: &str| damaged(path, why);
        let bytes = json
            .as_str()
            .and_then(|t| crate::base64::decode(t).ok())
            .ok_or_else(|| bad("is not a skeleton"))?;
        let mut at = 0usize;
        let mut take = |n: usize| -> Result<&[u8], ProjectError> {
            let slice = bytes.get(at..at + n).ok_or_else(|| bad("is cut short"))?;
            at += n;
            Ok(slice)
        };
        let count = u32::from_le_bytes(take(4)?.try_into().unwrap_or([0; 4])) as usize;
        if count == 0 || count > crate::meshio::skin_limit() {
            return Err(bad("has no joints, or too many"));
        }
        let mut joints = Vec::with_capacity(count);
        for _ in 0..count {
            let n = take(1)?[0] as usize;
            let name = String::from_utf8_lossy(take(n)?).into_owned();
            let p = take(2)?;
            let parent = u16::from_le_bytes([p[0], p[1]]);
            let c = take(12)?;
            let f = |k: usize| f32::from_le_bytes([c[k], c[k + 1], c[k + 2], c[k + 3]]);
            let at = v3(f(0), f(4), f(8));
            if ![at.x, at.y, at.z].iter().all(|v| v.is_finite() && v.abs() < 10_000.0) {
                return Err(bad("puts a joint out of the room"));
            }
            let parent = (parent != 0xffff).then_some(parent as usize);
            if parent.is_some_and(|p| p >= count) {
                return Err(bad("hangs a joint from one that is not there"));
            }
            joints.push(crate::meshio::FileJoint { name, parent, at });
        }
        // A skeleton is a tree: going up from any joint ends.
        for start in 0..count {
            let (mut j, mut steps) = (Some(start), 0);
            while let Some(k) = j {
                steps += 1;
                if steps > count {
                    return Err(bad("hangs its joints in a ring"));
                }
                j = joints[k].parent;
            }
        }
        if u32::from_le_bytes(take(4)?.try_into().unwrap_or([0; 4])) as usize != points {
            return Err(bad("is not for this body's skin"));
        }
        let mut weights = Vec::with_capacity(points);
        for _ in 0..points {
            let n = take(1)?[0] as usize;
            if n > 8 {
                return Err(bad("ties a point of the skin to too many joints"));
            }
            let parts: Vec<(u16, u16)> = take(n * 4)?
                .chunks(4)
                .map(|c| (u16::from_le_bytes([c[0], c[1]]), u16::from_le_bytes([c[2], c[3]])))
                .collect();
            if parts.iter().any(|p| p.0 as usize >= count) {
                return Err(bad("ties a point of the skin to a joint that is not there"));
            }
            weights.push(parts);
        }
        if at != bytes.len() {
            return Err(bad("has more than a skeleton"));
        }
        Ok(Bones { joints, weights })
    }
}

/// Which joint of a body's own skeleton plays each of the built-in joints' roles, by its index.
pub type Mapping = [Option<u16>; JOINT_COUNT];

/// The roles that must be played for the body to be posed: hips, shoulders, elbows, wrists, hip joints,
/// knees and ankles.
pub const REQUIRED: [usize; 13] = [0, 6, 7, 8, 14, 15, 16, 19, 20, 21, 27, 28, 29];

/// A size of a table of sizes: the mannequin's measurements under a label.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeRow {
    pub label: String,
    pub body: Body,
    pub height: f32,
    pub bust: f32,
    pub waist: f32,
    pub hip: f32,
    pub inseam: f32,
    pub details: Details,
}

pub const MAX_ROWS: usize = 80;
pub const INSEAM: (f32, f32) = (400.0, 1200.0);

impl SizeRow {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj()
            .with("label", Json::str(&self.label))
            .with("body", Json::str(self.body.key()))
            .with("height", self.height.into())
            .with("bust", self.bust.into())
            .with("waist", self.waist.into())
            .with("hip", self.hip.into())
            .with("inseam", self.inseam.into());
        if self.details != [None; DETAIL_COUNT] {
            o.set("details", details_json(&self.details));
        }
        o
    }

    pub fn read(json: &Json, path: &str) -> Result<SizeRow, ProjectError> {
        let o = Obj::new(json, path)?;
        let body = o.req("body")?.as_str().and_then(Body::from_key);
        let number = |key: &str, (lo, hi): (f32, f32)| -> Result<f32, ProjectError> {
            match o.req(key)?.as_f32() {
                Some(v) if v >= lo && v <= hi => Ok(v),
                _ => Err(damaged(&o.at(key), &format!("is not between {lo} and {hi}"))),
            }
        };
        Ok(SizeRow {
            label: o.text("label")?,
            body: body.ok_or_else(|| damaged(&o.at("body"), "is not female or male"))?,
            height: number("height", limits::HEIGHT)?,
            bust: number("bust", limits::GIRTH)?,
            waist: number("waist", limits::GIRTH)?,
            hip: number("hip", limits::GIRTH)?,
            inseam: number("inseam", INSEAM)?,
            details: match o.json.get("details") {
                Some(d) => read_details(d, &o.at("details"))?,
                None => [None; DETAIL_COUNT],
            },
        })
    }
}

/// Everything about the mannequin that is not its main measurements.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub pose: Pose,
    pub details: Details,
    pub skin: Skin,
    /// Whether the cloth rests on it. When not, the garment ignores it.
    pub solid: bool,
    pub poses: Vec<SavedPose>,
    pub motion: Option<Motion>,
    pub sizing: Sizing,
    /// Sizes kept with the garment, to put the mannequin in one or another.
    pub table: Vec<SizeRow>,
    /// The skeleton of a body brought from a file, once it has been given one. It is stored with the
    /// body's mesh, not with the rest of the figure.
    pub rig: Option<std::sync::Arc<Rigging>>,
    /// The skeleton a body brought from a file came with (stored with its mesh), which of its joints
    /// plays which role, and the pose the body stood in when it was given a skeleton.
    pub bones: Option<std::sync::Arc<Bones>>,
    pub mapping: Mapping,
    pub registered: Option<Pose>,
    /// How many times its surface is divided where it is drawn, to look smoother: 0 to 2.
    pub divide: u8,
    pub hair: Option<Hair>,
    pub shoes: Option<Shoes>,
}

impl Default for Figure {
    fn default() -> Self {
        Figure {
            pose: Pose::default(),
            details: [None; DETAIL_COUNT],
            skin: Skin::default(),
            solid: true,
            poses: Vec::new(),
            motion: None,
            sizing: Sizing::default(),
            table: Vec::new(),
            rig: None,
            bones: None,
            mapping: [None; JOINT_COUNT],
            registered: None,
            divide: 0,
            hair: None,
            shoes: None,
        }
    }
}

impl Figure {
    /// Only what is not as it comes: a project whose mannequin nobody posed says nothing of it.
    pub fn to_json(&self) -> Json {
        let base = Figure::default();
        let mut o = Json::obj();
        if self.pose != base.pose {
            o.set("pose", self.pose.to_json());
        }
        if self.details != base.details {
            o.set("details", details_json(&self.details));
        }
        if self.skin != base.skin {
            let mut skin =
                Json::obj().with("hold", self.skin.hold.into()).with("slide", self.skin.slide.into());
            if let Some(color) = self.skin.color {
                skin.set("color", Json::str(color_to_hex(color)));
            }
            o.set("skin", skin);
        }
        if !self.solid {
            o.set("solid", false.into());
        }
        if !self.poses.is_empty() {
            let saved =
                |p: &SavedPose| Json::obj().with("name", Json::str(&p.name)).with("pose", p.pose.to_json());
            o.set("poses", Json::Arr(self.poses.iter().map(saved).collect()));
        }
        if let Some(motion) = &self.motion {
            o.set("motion", motion.to_json());
        }
        if self.sizing != base.sizing {
            o.set("sizing", self.sizing.to_json());
        }
        if !self.table.is_empty() {
            o.set("table", Json::Arr(self.table.iter().map(SizeRow::to_json).collect()));
        }
        if self.mapping.iter().any(Option::is_some) {
            let mut m = Json::obj();
            for (joint, k) in JOINTS.iter().zip(&self.mapping) {
                if let Some(k) = k {
                    m.set(joint.key, (*k as u32).into());
                }
            }
            o.set("mapping", m);
        }
        if let Some(p) = &self.registered {
            o.set("registered", p.to_json());
        }
        if self.divide > 0 {
            o.set("divide", (self.divide as u32).into());
        }
        if let Some(h) = &self.hair {
            o.set(
                "hair",
                Json::obj()
                    .with("style", Json::str(h.style.key()))
                    .with("color", Json::str(color_to_hex(h.color))),
            );
        }
        if let Some(z) = &self.shoes {
            let shoes = Json::obj()
                .with("style", Json::str(z.style.key()))
                .with("heel", z.heel.into())
                .with("color", Json::str(color_to_hex(z.color)))
                .with("raised", z.raised.into());
            o.set("shoes", shoes);
        }
        o
    }

    pub(crate) fn read(json: &Json, path: &str) -> Result<Figure, ProjectError> {
        let o = Obj::new(json, path)?;
        let base = Figure::default();
        let mut poses: Vec<SavedPose> = Vec::new();
        if o.json.get("poses").is_some() {
            for (i, p) in o.list("poses", MAX_POSES)?.iter().enumerate() {
                let p = Obj::new(p, format!("{path}.poses[{i}]"))?;
                let name = p.text("name")?;
                if poses.iter().any(|q| q.name == name) {
                    return Err(damaged(&p.at("name"), "names two poses"));
                }
                poses.push(SavedPose { name, pose: Pose::read(p.req("pose")?, &p.at("pose"))? });
            }
        }
        Ok(Figure {
            pose: match o.json.get("pose") {
                Some(p) => Pose::read(p, &o.at("pose"))?,
                None => base.pose,
            },
            details: match o.json.get("details") {
                Some(d) => read_details(d, &o.at("details"))?,
                None => base.details,
            },
            skin: match o.json.get("skin") {
                Some(_) => {
                    let s = o.child("skin")?;
                    Skin {
                        hold: s.num_or("hold", FRICTION.0, FRICTION.1, 1.0)?,
                        slide: s.num_or("slide", FRICTION.0, FRICTION.1, 1.0)?,
                        color: match s.json.get("color") {
                            None | Some(Json::Null) => None,
                            Some(c) => Some(
                                c.as_str()
                                    .and_then(color_from_hex)
                                    .ok_or_else(|| damaged(&s.at("color"), "is not a colour like #a1b2c3"))?,
                            ),
                        },
                    }
                }
                None => base.skin,
            },
            solid: o.flag_or("solid", true)?,
            poses,
            motion: match o.json.get("motion") {
                Some(m) => Some(Motion::read(m, &o.at("motion"))?),
                None => None,
            },
            sizing: match o.json.get("sizing") {
                Some(z) => Sizing::read(z, &o.at("sizing"))?,
                None => base.sizing,
            },
            table: {
                let mut rows: Vec<SizeRow> = Vec::new();
                if o.json.get("table").is_some() {
                    for (i, r) in o.list("table", MAX_ROWS)?.iter().enumerate() {
                        let row = SizeRow::read(r, &format!("{path}.table[{i}]"))?;
                        if rows.iter().any(|x| x.label.eq_ignore_ascii_case(&row.label)) {
                            return Err(damaged(&format!("{path}.table[{i}].label"), "names two sizes"));
                        }
                        rows.push(row);
                    }
                }
                rows
            },
            rig: None,
            bones: None,
            mapping: {
                let mut m: Mapping = [None; JOINT_COUNT];
                if let Some(Json::Obj(fields)) = o.json.get("mapping") {
                    for (key, value) in fields {
                        let here = format!("{path}.mapping.{key}");
                        let role = joint_index(key).ok_or_else(|| damaged(&here, "is not a joint"))?;
                        let k = value.as_u32().filter(|&k| (k as usize) < crate::meshio::skin_limit());
                        m[role] =
                            Some(k.ok_or_else(|| damaged(&here, "is not a joint of the body's skeleton"))?
                                as u16);
                    }
                } else if o.json.get("mapping").is_some() {
                    return Err(damaged(&o.at("mapping"), "is not a list of joints"));
                }
                m
            },
            registered: match o.json.get("registered") {
                Some(p) => Some(Pose::read(p, &o.at("registered"))?),
                None => None,
            },
            divide: o.num_or("divide", 0.0, MAX_DIVIDE as f32, 0.0)?.round() as u8,
            hair: match o.json.get("hair") {
                None => None,
                Some(_) => {
                    let h = o.child("hair")?;
                    let style = h.req("style")?.as_str().and_then(HairStyle::from_key);
                    Some(Hair {
                        style: style.ok_or_else(|| damaged(&h.at("style"), "is not short, bob or bun"))?,
                        color: read_color(&h)?,
                    })
                }
            },
            shoes: match o.json.get("shoes") {
                None => None,
                Some(_) => {
                    let z = o.child("shoes")?;
                    let style = z.req("style")?.as_str().and_then(ShoeStyle::from_key);
                    Some(Shoes {
                        style: style.ok_or_else(|| damaged(&z.at("style"), "is not low or boots"))?,
                        heel: z.num_or("heel", HEEL.0, HEEL.1, 0.0)?,
                        color: read_color(&z)?,
                        raised: z.flag_or("raised", false)?,
                    })
                }
            },
        })
    }

    /// The same figure on a body of another size: lengths asked of this body are not that one's.
    pub fn for_another_size(&self) -> Figure {
        let mut figure = self.clone();
        for (slot, _) in figure.details.iter_mut().zip(DETAILS).filter(|(_, d)| d.length) {
            *slot = None;
        }
        figure
    }

    /// Lets go of what a body brought from a file had: its skeleton, its own, and which plays which role.
    pub fn forget_file(&mut self) {
        self.rig = None;
        self.bones = None;
        self.mapping = [None; JOINT_COUNT];
        self.registered = None;
    }

    /// The same figure without what a body brought from a file had.
    pub fn without_file(&self) -> Figure {
        let mut f = self.clone();
        f.forget_file();
        f
    }

    /// Keeps a pose under a name, in place of the one that had it. `false` when there is no room.
    pub fn keep_pose(&mut self, name: &str, pose: Pose) -> bool {
        let name = clean_name(name);
        if let Some(old) = self.poses.iter_mut().find(|p| p.name == name) {
            old.pose = pose;
        } else if self.poses.len() < MAX_POSES {
            self.poses.push(SavedPose { name, pose });
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_agree_with_themselves() {
        assert_eq!((JOINTS.len(), DETAILS.len()), (JOINT_COUNT, DETAIL_COUNT));
        for (j, joint) in JOINTS.iter().enumerate() {
            assert!(joint.parent < j || j == 0, "{} comes before what carries it", joint.key);
            assert_eq!(JOINTS[joint.mirror].mirror, j, "{}", joint.key);
            let other = JOINTS[joint.mirror].key;
            assert_eq!(joint.key.replace("left", "right"), other.replace("left", "right"));
            assert_eq!(JOINTS[JOINTS[joint.parent].mirror].key, JOINTS[JOINTS[joint.mirror].parent].key);
            assert_eq!(joint_index(joint.key), Some(j));
            assert!(joint.limits.iter().all(|(lo, hi)| *lo <= 0.0 && *hi >= 0.0));
        }
        assert_eq!((0..JOINT_COUNT).filter(|&j| is_finger(j)).count(), 10);
        for (k, d) in DETAILS.iter().enumerate() {
            assert!(rivals(k).iter().all(|&r| r != k && rivals(r).contains(&k)), "{}", d.key);
        }
        let cups = european_cups();
        assert_eq!(
            (cups[0].name.as_str(), cups[0].ease, cups[3].name.as_str(), cups[3].ease),
            ("AA", 110.0, "C", 170.0)
        );
        let sizing = Sizing::default();
        assert_eq!(sizing.cup_of(176.0).map(|(c, off)| (c.name.as_str(), off)), Some(("C", 6.0)));
    }

    #[test]
    fn a_pose_stays_within_the_joints_and_mirrors_back() {
        let mut pose = Pose::of(&[(2, [10.0, 5.0, -7.0]), (6, [500.0, -3.0, 2.0]), (28, [60.0, 9.0, 0.0])]);
        pose.at = v3(30.0, 0.0, -10.0);
        assert_eq!(pose.turns[6], [185.0, -3.0, 2.0]);
        assert_eq!(pose.turns[28], [60.0, 0.0, 0.0], "a knee does not go to the side");
        let other = pose.mirrored();
        assert_eq!(other.turns[2], [10.0, -5.0, 7.0]);
        assert_eq!(other.turns[19], pose.turns[6]);
        assert_eq!(other.turns[15], pose.turns[28]);
        assert_eq!(other.at.x, -30.0);
        assert_eq!(other.mirrored(), pose);
        assert_eq!(pose.toward(&other, 0.5).turns[2], [10.0, 0.0, 0.0]);
    }

    #[test]
    fn a_figure_travels_and_a_damaged_one_is_refused() {
        assert_eq!(Figure::default().to_json(), Json::obj());
        let mut figure = Figure { solid: false, ..Figure::default() };
        figure.pose = Pose::of(&[(6, [20.0, -40.0, 1.5])]);
        figure.details[0] = Some(360.0);
        figure.details[17] = Some(-25.0);
        figure.skin = Skin { hold: 2.0, slide: 0.5, color: Some([1.0, 0.0, 128.0 / 255.0]) };
        assert!(figure.keep_pose("Mine", figure.pose.clone()));
        figure.motion = Some(Motion {
            name: "Step".into(),
            beats: vec![Beat { pose: figure.pose.clone(), seconds: 0.5 }],
            loops: true,
        });
        figure.details[24] = Some(400.0);
        figure.sizing = Sizing {
            width: Width::UnderBust,
            stature: Stature::Neck,
            linked: true,
            cups: vec![Cup { name: "Mine".into(), ease: 145.0 }],
        };
        figure.table.push(SizeRow {
            label: "M".into(),
            body: Body::Male,
            height: 1760.0,
            bust: 960.0,
            waist: 820.0,
            hip: 980.0,
            inseam: 810.0,
            details: figure.details,
        });
        figure.hair = Some(Hair { style: HairStyle::Bun, color: [0.2, 0.1, 0.0] });
        figure.shoes = Some(Shoes { style: ShoeStyle::Boots, heel: 60.0, color: [0.0; 3], raised: true });
        let text = figure.to_json().to_compact();
        assert_eq!(Figure::read(&Json::parse(&text).unwrap(), "f").unwrap().to_json(), figure.to_json());
        for (bad, place) in [
            (r#"{"pose":{"elbow":[1,2,3]}}"#, "f.pose.elbow"),
            (r#"{"pose":{"left-elbow":[1,2]}}"#, "f.pose.left-elbow"),
            (r#"{"pose":{"left-elbow":[300,0,0]}}"#, "f.pose.left-elbow"),
            (r#"{"pose":{"at":[0,-5,0]}}"#, "f.pose.at"),
            (r#"{"details":{"neck":9000}}"#, "f.details.neck"),
            (r#"{"details":{"nose":10}}"#, "f.details.nose"),
            (r#"{"skin":{"color":"red"}}"#, "f.skin.color"),
            (r#"{"poses":[{"name":"a","pose":{}},{"name":"a","pose":{}}]}"#, "f.poses[1].name"),
            (r#"{"motion":{"name":"a","beats":[]}}"#, "f.motion.beats"),
            (r#"{"motion":{"name":"a","beats":[{"pose":{},"seconds":0}]}}"#, "f.motion.beats[0].seconds"),
            (r#"{"sizing":{"width":"girth"}}"#, "f.sizing.width"),
            (r#"{"sizing":{"stature":3}}"#, "f.sizing.stature"),
            (
                r#"{"sizing":{"cups":[{"name":"A","ease":130},{"name":"A","ease":150}]}}"#,
                "f.sizing.cups[1].name",
            ),
            (r#"{"sizing":{"cups":[{"name":"A","ease":-5}]}}"#, "f.sizing.cups[0].ease"),
            (r#"{"details":{"neck-apex":20}}"#, "f.details.neck-apex"),
            (r##"{"hair":{"style":"mohawk","color":"#000000"}}"##, "f.hair.style"),
            (r##"{"shoes":{"style":"low","heel":400,"color":"#000000"}}"##, "f.shoes.heel"),
            (r#"{"shoes":{"style":"low","color":"black"}}"#, "f.shoes.color"),
            (
                r#"{"table":[{"label":"S","body":"female","height":1600,"bust":80,"waist":700,"hip":900,"inseam":700}]}"#,
                "f.table[0].bust",
            ),
            (
                r#"{"table":[{"label":"S","body":"cat","height":1600,"bust":800,"waist":700,"hip":900,"inseam":700}]}"#,
                "f.table[0].body",
            ),
            (
                r#"{"table":[{"label":"S","body":"female","height":1600,"bust":800,"waist":700,"hip":900,"inseam":700},{"label":"s","body":"female","height":1600,"bust":800,"waist":700,"hip":900,"inseam":700}]}"#,
                "f.table[1].label",
            ),
        ] {
            let e = Figure::read(&Json::parse(bad).unwrap(), "f").unwrap_err().to_string();
            assert!(e.contains(place), "{bad}: {e}");
        }
    }
}
