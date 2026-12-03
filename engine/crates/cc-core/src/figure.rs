//! What the mannequin is besides its five measurements: how it stands, the finer measurements
//! asked of it, its skin, and the poses and movements kept with the garment.
//!
//! A pose is three angles per joint, counted from how the mannequin stands when nobody has posed
//! it, so a mannequin without a pose is all zeros. The angles of a right joint mean the mirror image
//! of those of the left one: two arms held alike have the same numbers.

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
];

pub const DETAIL_COUNT: usize = 24;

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
        let text = figure.to_json().to_compact();
        assert_eq!(Figure::read(&Json::parse(&text).unwrap(), "f").unwrap(), figure);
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
        ] {
            let e = Figure::read(&Json::parse(bad).unwrap(), "f").unwrap_err().to_string();
            assert!(e.contains(place), "{bad}: {e}");
        }
    }
}
