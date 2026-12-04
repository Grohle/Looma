//! The built-in mannequin: MakeHuman's body, shaped to the measurements asked for.
//!
//! The base body and its shape targets are MakeHuman's assets, released by the MakeHuman
//! project under CC0 1.0 (see `data/MAKEHUMAN-LICENSE.ASSETS.md` and `data/human.provenance.json`;
//! `tools/makehuman-import.py` packs them). Only the data is used. How the targets are mixed
//! to reach a set of measurements is this file's own: the body is measured with the tape of
//! `surface::scan` and the targets are turned up or down until the tape reads what was asked.

use crate::pose::{Bone, Joints, Rig};
use crate::surface::{scan, settle_on_floor, Landmarks, Surface};
use cc_core::doc::{Avatar, Body};
use cc_core::figure::{Details, DETAILS, DETAIL_COUNT};
use cc_core::math::{v2, v3, Vec3};
use std::sync::OnceLock;

static DATA: &[u8] = include_bytes!("../data/human.bin");
/// The skeleton, how the skin follows it, and the shapes added since the first body.
static RIG: &[u8] = include_bytes!("../data/human-rig.bin");

struct Target {
    name: String,
    /// `(vertex, displacement in millimetres)`.
    moves: Vec<(u16, Vec3)>,
}

struct Human {
    base: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    targets: Vec<Target>,
    rig: Rig,
    /// Where the bones and the marks are in the base body, and how each target moves them.
    joints: Joints,
    joint_targets: Vec<Target>,
}

/// The skeleton of the built-in mannequin.
pub fn rig() -> &'static Rig {
    &human().rig
}

/// A reader over the packed file. The file is part of the program, so a malformed one is a
/// build mistake and stops it at once with a message, rather than being handled.
struct Reader {
    data: &'static [u8],
    at: usize,
}

impl Reader {
    fn bytes(&mut self, n: usize) -> &'static [u8] {
        let slice = self.data.get(self.at..self.at + n).expect("the mannequin's data file is cut short");
        self.at += n;
        slice
    }

    fn u8(&mut self) -> u8 {
        self.bytes(1)[0]
    }

    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.bytes(2).try_into().expect("two bytes"))
    }

    fn i16(&mut self) -> i16 {
        i16::from_le_bytes(self.bytes(2).try_into().expect("two bytes"))
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.bytes(4).try_into().expect("four bytes"))
    }

    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.bytes(4).try_into().expect("four bytes"))
    }

    fn name(&mut self) -> String {
        let len = self.u8() as usize;
        String::from_utf8_lossy(self.bytes(len)).into_owned()
    }

    fn point(&mut self) -> Vec3 {
        v3(self.f32(), self.f32(), self.f32())
    }

    /// The shape targets of a file, each naming points below `count`.
    fn targets(&mut self, count: usize) -> Vec<Target> {
        (0..self.u32())
            .map(|_| {
                let name = self.name();
                let scale = self.f32();
                let moves = (0..self.u32())
                    .map(|_| {
                        let i = self.u16();
                        assert!((i as usize) < count, "a shape target names a missing point");
                        (i, v3(self.i16() as f32, self.i16() as f32, self.i16() as f32) * scale)
                    })
                    .collect();
                Target { name, moves }
            })
            .collect()
    }
}

fn human() -> &'static Human {
    static HUMAN: OnceLock<Human> = OnceLock::new();
    HUMAN.get_or_init(|| {
        let mut r = Reader { data: DATA, at: 0 };
        assert_eq!(r.bytes(8), b"CCHUMAN1", "the mannequin's data file has the wrong signature");
        let (vertices, body_quads, eye_quads) = (r.u32() as usize, r.u32() as usize, r.u32() as usize);
        let base: Vec<Vec3> = (0..vertices).map(|_| r.point()).collect();
        let mut triangles = Vec::with_capacity((body_quads + eye_quads) * 2);
        for _ in 0..body_quads + eye_quads {
            let q = [r.u16() as u32, r.u16() as u32, r.u16() as u32, r.u16() as u32];
            assert!(q.iter().all(|&i| (i as usize) < vertices), "the mannequin's data names a missing point");
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
        }
        let mut targets = r.targets(vertices);

        let mut r = Reader { data: RIG, at: 0 };
        assert_eq!(r.bytes(8), b"CCHRIG01", "the skeleton's data file has the wrong signature");
        let bones: Vec<Bone> = (0..r.u32() as usize)
            .map(|i| {
                let name = r.name();
                let parent = r.u16();
                let parent = (parent != 0xffff).then_some(parent as usize);
                assert!(parent.is_none_or(|p| p < i), "a bone comes before the one that carries it");
                Bone { name, parent }
            })
            .collect();
        let marks: Vec<String> = (0..r.u32()).map(|_| r.name()).collect();
        let joints: Joints = (0..bones.len() + marks.len()).map(|_| r.point()).collect();
        let joint_targets = r.targets(joints.len());
        targets.extend(r.targets(vertices));
        let weights = (0..vertices)
            .map(|_| {
                let parts: Vec<(u8, u8)> = (0..r.u8()).map(|_| (r.u8(), r.u8())).collect();
                let whole: u32 = parts.iter().map(|p| p.1 as u32).sum();
                assert!(whole == 255 && parts.iter().all(|p| (p.0 as usize) < bones.len()));
                parts
            })
            .collect();
        Human { base, triangles, targets, rig: Rig { bones, marks, weights }, joints, joint_targets }
    })
}

/// How much of each named target is mixed in. A negative amount of `x` uses `x-decr` (or, for
/// the build, the light body) where a positive one uses `x-incr` (or the heavy body).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Mix {
    /// -1 the lightest build, +1 the heaviest.
    build: f32,
    bust: f32,
    waist: f32,
    hips: f32,
    /// Longer (+) or shorter (-) legs.
    legs: f32,
    /// How much of each of `DETAILS` is mixed in.
    more: [f32; DETAIL_COUNT],
}

/// The target behind each of `DETAILS`; hands and head are scaled instead.
const BEHIND: [&str; DETAIL_COUNT] = [
    "neck-circ",
    "shoulder-dist",
    "underbust-circ",
    "breast-dist",
    "upperarm-circ",
    "wrist-circ",
    "upperarm-length",
    "lowerarm-length",
    "",
    "thigh-circ",
    "knee-circ",
    "calf-circ",
    "ankle-circ",
    "napetowaist-dist",
    "waisttohip-dist",
    "neck-height",
    "breast-height",
    "breast-dist",
    "breast-point",
    "buttocks",
    "belly",
    "bulge",
    "",
    "",
    "napetowaist-dist",
    "",
    "breast-height",
    "hip-volume",
    "hip-volume",
    "hip-dips",
    "crotch-gap",
];

/// The skin's points and the skeleton's, mixed alike.
struct Shape {
    points: Vec<Vec3>,
    joints: Joints,
}

impl Shape {
    fn add(&mut self, name: &str, amount: f32) {
        if amount == 0.0 {
            return;
        }
        let h = human();
        for (points, targets) in [(&mut self.points, &h.targets), (&mut self.joints, &h.joint_targets)] {
            if let Some(target) = targets.iter().find(|t| t.name == name) {
                for &(i, d) in &target.moves {
                    points[i as usize] += d * amount;
                }
            }
        }
    }

    /// A measure target turned up (`-incr`) or down (`-decr`).
    fn add_signed(&mut self, name: &str, amount: f32) {
        if amount >= 0.0 {
            self.add(&format!("{name}-incr"), amount);
        } else {
            self.add(&format!("{name}-decr"), -amount);
        }
    }

    /// Scales what a bone carries about where it starts, as much as each point belongs to it.
    fn scale_from(&mut self, bone: &str, by: f32) {
        if by == 1.0 {
            return;
        }
        let h = human();
        let root = h.rig.place(bone);
        let mut carried = vec![false; h.joints.len()];
        for (i, b) in h.rig.bones.iter().enumerate() {
            carried[i] = i == root || b.parent.is_some_and(|p| carried[p]);
        }
        let from = self.joints[root];
        for (p, weights) in self.points.iter_mut().zip(&h.rig.weights) {
            let part: f32 =
                weights.iter().filter(|w| carried[w.0 as usize]).map(|w| w.1 as f32 / 255.0).sum();
            *p += (*p - from) * (part * (by - 1.0));
        }
        // The marks go with what they are on.
        let side = bone.split_once('.').map_or("", |(_, side)| side);
        let of = h.rig.bones.len();
        for (k, mark) in h.rig.marks.iter().enumerate() {
            carried[of + k] = (bone == "head" && mark == "crown") || (*mark == format!("fingertip.{side}"));
        }
        for (p, carried) in self.joints.iter_mut().zip(carried) {
            if carried {
                *p = from + (*p - from) * by;
            }
        }
    }
}

fn shape(body: Body, mix: Mix, height: f32) -> (Surface, Joints) {
    let h = human();
    let sex = body.key();
    let mut s = Shape { points: h.base.clone(), joints: h.joints.clone() };
    s.add(sex, 1.0);
    if mix.build >= 0.0 {
        s.add(&format!("{sex}-heavy"), mix.build);
    } else {
        s.add(&format!("{sex}-light"), -mix.build);
    }
    s.add_signed("bust-circ", mix.bust);
    // The band under the bust follows it part of the way, so a larger bust is not a shelf.
    s.add_signed("underbust-circ", mix.bust * 0.5);
    s.add_signed("waist-circ", mix.waist);
    s.add_signed("hips-circ", mix.hips);
    s.add_signed("upperleg-height", mix.legs);
    s.add_signed("lowerleg-height", mix.legs);
    for (name, amount) in BEHIND.iter().zip(mix.more) {
        s.add_signed(name, amount);
    }
    // From the neck to the wrist is the arm's whole length: both of its parts at once.
    s.add_signed("upperarm-length", mix.more[NECK_WRIST]);
    s.add_signed("lowerarm-length", mix.more[NECK_WRIST]);
    for side in ["hand.L", "hand.R"] {
        s.scale_from(side, 1.0 + mix.more[HAND] + 0.25 * mix.more[HANDS]);
    }
    s.scale_from("head", 1.0 + 0.2 * mix.more[HEAD]);
    let Shape { mut points, mut joints } = s;
    // Scale to the height asked for, then stand it on the floor.
    let (lo, hi) = points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
    let scale = height / (hi - lo).max(1.0);
    for p in points.iter_mut().chain(joints.iter_mut()) {
        *p *= scale;
    }
    let first = points[0];
    let mut surface = Surface::new(points, h.triangles.clone());
    settle_on_floor(&mut surface);
    let moved = surface.positions[0] - first;
    for p in joints.iter_mut() {
        *p += moved;
    }
    (surface, joints)
}

/// Where in `DETAILS` the sizes of the hands and the head are.
const HAND: usize = 8;
const HANDS: usize = 22;
const HEAD: usize = 23;
/// And of the lengths that move the body as a shape does.
const BREAST_HEIGHT: usize = 16;
const NECK_WRIST: usize = 25;
const NECK_APEX: usize = 26;
const HIGH_HIP: usize = 27;
const HIP_VOLUME: usize = 28;

/// A body, its landmarks and its skeleton.
type Built = (Surface, Landmarks, Joints);

/// Points of the skin that the finer tapes start from, found once on the body each sex starts as and
/// the same points of the mesh ever after: a tape then reads what changed, not where it was laid.
struct Spots {
    /// The furthest forward point of each breast.
    apex: [usize; 2],
    /// Over the shoulder joints.
    shoulder: [usize; 2],
    /// Down the middle of the back, from the nape to the waist.
    back: Vec<usize>,
    /// Down the middle of the front, from the hollow at the base of the neck to the waist.
    front: Vec<usize>,
    /// At the side of the waist, of the hip and of the neck.
    waist: usize,
    hip: usize,
    neck: usize,
}

fn spots(body: Body) -> &'static Spots {
    static SPOTS: [OnceLock<Spots>; 2] = [OnceLock::new(), OnceLock::new()];
    SPOTS[body as usize].get_or_init(|| {
        let start = Avatar::preset(body);
        let (surface, joints) = shape(body, Mix::default(), start.height);
        let l = scan(&surface).unwrap_or_else(|_| fallback_landmarks(start.height));
        let rig = rig();
        let joint = |name: &str| joints[rig.place(name)];
        let best = |score: &dyn Fn(Vec3) -> Option<f32>| {
            let scored = surface.positions.iter().enumerate().filter_map(|(i, &p)| Some((i, score(p)?)));
            scored.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map_or(0, |found| found.0)
        };
        let apex = [1.0f32, -1.0].map(|side| {
            best(&|p| {
                let on =
                    (p.x * side - l.bust.x * 0.5).abs() < l.bust.x * 0.35 && (p.y - l.bust_y).abs() < 70.0;
                on.then_some(p.z)
            })
        });
        let shoulder = ["upperarm01.L", "upperarm01.R"].map(|name| {
            let at = joint(name);
            best(&|p| (v2(p.x - at.x, p.z - at.z).length() < 14.0 && p.y > at.y).then_some(p.y))
        });
        // At a height, the point of the skin furthest to the left of the trunk.
        let level = |y: f32, reach: f32| {
            best(&|p| ((p.y - y).abs() < 14.0 && p.x < reach).then(|| p.x - (p.y - y).abs() * 2.0))
        };
        let nape = joint("neck01").y;
        let mut back: Vec<usize> = (0..surface.positions.len())
            .filter(|&i| {
                let p = surface.positions[i];
                p.x.abs() < 0.8 && p.z < joint("spine03").z && p.y <= nape && p.y >= l.waist_y
            })
            .collect();
        back.sort_by(|&a, &b| surface.positions[b].y.total_cmp(&surface.positions[a].y));
        // The collarbones start at the hollow of the neck.
        let notch = joint("clavicle.L").y;
        let mut front: Vec<usize> = (0..surface.positions.len())
            .filter(|&i| {
                let p = surface.positions[i];
                p.x.abs() < 0.8 && p.z > joint("spine03").z && p.y <= notch && p.y >= l.waist_y
            })
            .collect();
        front.sort_by(|&a, &b| surface.positions[b].y.total_cmp(&surface.positions[a].y));
        Spots {
            apex,
            shoulder,
            back,
            front,
            waist: level(l.waist_y, l.waist.x + 8.0),
            hip: level(l.hip_y, l.hip.x + 8.0),
            neck: level(l.neck_y, l.shoulder.x * 0.6),
        }
    })
}

/// The length of a tape round the body at a point of it, across a direction.
pub fn girth_across(surface: &Surface, at: Vec3, along: Vec3) -> f32 {
    // Seen with `along` upright, the cut is a level slice.
    let up = along.normalized();
    let side = if up.x.abs() < 0.7 { Vec3::X } else { Vec3::Z };
    let x = (side - up * side.dot(up)).normalized();
    let z = x.cross(up);
    let turned = Surface {
        positions: surface.positions.iter().map(|&p| v3(x.dot(p), up.dot(p), z.dot(p))).collect(),
        normals: Vec::new(),
        triangles: surface.triangles.clone(),
    };
    let (middle, level) = (v2(x.dot(at), z.dot(at)), up.dot(at));
    let loops = turned.slice(level + 0.013);
    let inside = |l: &&crate::surface::Loop| cc_core::geom::point_in_polygon(middle, &l.points);
    let near = |l: &&crate::surface::Loop| (l.centre() - middle).length();
    loops
        .iter()
        .filter(inside)
        .min_by(|a, b| a.girth.total_cmp(&b.girth))
        .or_else(|| loops.iter().min_by(|a, b| near(a).total_cmp(&near(b))))
        .map_or(0.0, |l| l.girth)
}

/// What a tape reads for each of `DETAILS` that is a length, in millimetres; 0 for the others.
pub fn tapes(body: Body, surface: &Surface, joints: &Joints) -> [f32; DETAIL_COUNT] {
    let (rig, spots) = (rig(), spots(body));
    let joint = |name: &str| joints[rig.place(name)];
    let skin = |i: usize| surface.positions[i];
    // The largest or the smallest girth between two joints, at some shares of the way.
    let between = |a: &str, b: &str, shares: &[f32]| -> Vec<f32> {
        let (a, b) = (joint(a), joint(b));
        shares.iter().map(|&t| girth_across(surface, a.lerp(b, t), b - a)).collect()
    };
    let most = |g: Vec<f32>| g.into_iter().fold(0.0, f32::max);
    let least = |g: Vec<f32>| g.into_iter().fold(f32::MAX, f32::min);
    let apex = spots.apex.map(skin);
    let height = surface.bounds().1.y;
    let chest = v3(0.0, (apex[0].y + apex[1].y) * 0.5 - height * 0.045, joint("spine02").z);
    let (shoulder, elbow, wrist) = (skin(spots.shoulder[0]), joint("lowerarm01.L"), joint("hand.L"));
    let mut out = [0.0; DETAIL_COUNT];
    for (slot, d) in out.iter_mut().zip(DETAILS) {
        *slot = match d.key {
            "neck" => girth_across(surface, joint("neck02"), joint("neck03") - joint("neck01")),
            "shoulders" => skin(spots.shoulder[0]).distance(skin(spots.shoulder[1])),
            "under-bust" => girth_across(surface, chest, Vec3::Y),
            "apex" => apex[0].distance(apex[1]),
            "upper-arm" => most(between("upperarm02.L", "lowerarm01.L", &[0.05, 0.2, 0.35, 0.5])),
            "wrist" => least(between("lowerarm02.L", "hand.L", &[0.7, 0.85, 0.97])),
            "arm-upper" => shoulder.distance(elbow),
            "arm-lower" => elbow.distance(wrist),
            "hand" => wrist.distance(joint("fingertip.L")),
            "thigh" => most(between("upperleg02.L", "lowerleg01.L", &[0.2, 0.28, 0.36])),
            "knee" => girth_across(surface, joint("lowerleg01.L"), Vec3::Y),
            "calf" => most(between("lowerleg01.L", "lowerleg02.L", &[0.3, 0.5, 0.7, 0.9])),
            "ankle" => least(between("lowerleg02.L", "foot.L", &[0.5, 0.65, 0.8, 0.92])),
            "back-waist" => spots.back.windows(2).map(|w| skin(w[0]).distance(skin(w[1]))).sum(),
            "front-waist" => spots.front.windows(2).map(|w| skin(w[0]).distance(skin(w[1]))).sum(),
            "neck-wrist" => {
                let notch = spots.front.first().map_or(shoulder, |&i| skin(i));
                notch.distance(shoulder) + shoulder.distance(elbow) + elbow.distance(wrist)
            }
            "neck-apex" => skin(spots.neck).distance(apex[0]),
            // Half way from the hip to the waist, round the trunk.
            "high-hip" => {
                let y = (skin(spots.waist).y + skin(spots.hip).y) * 0.5;
                girth_across(surface, v3(0.0, y, joint("root").z), Vec3::Y)
            }
            "waist-hip" => skin(spots.waist).y - skin(spots.hip).y,
            "neck-height" => skin(spots.neck).y,
            _ => 0.0,
        };
    }
    out
}

/// The mannequin for an avatar's measurements, and where its parts are.
///
/// Bust, waist, hip and inseam are matched by turning the corresponding targets up or down and
/// measuring again, a few times over; the tape then reads the measurements to within a few
/// millimetres whenever they describe a body the targets can reach. Measurements beyond their
/// reach give the nearest body, and `Landmarks` reports what the tape really reads.
pub fn build(avatar: &Avatar) -> (Surface, Landmarks) {
    let (surface, landmarks, _) = build_whole(avatar);
    (surface, landmarks)
}

/// The same, with the body's skeleton.
pub fn build_whole(avatar: &Avatar) -> Built {
    let built = build_main(avatar);
    if avatar.figure.details.iter().all(Option::is_none) {
        return built.0;
    }
    refine(avatar, built)
}

fn build_main(avatar: &Avatar) -> (Built, Mix) {
    let wanted = [avatar.bust, avatar.waist, avatar.hip, avatar.inseam];
    let read = |l: &Landmarks| [l.bust_girth, l.waist_girth, l.hip_girth, l.crotch_y];
    let get = |m: &Mix| [m.bust, m.waist, m.hips, m.legs];
    let measure = |mix: Mix| -> Option<Built> {
        let (surface, joints) = shape(avatar.body, mix, avatar.height);
        scan(&surface).ok().map(|l| (surface, l, joints))
    };

    let mut mix = Mix::default();
    let Some(mut best) = measure(mix) else {
        // The packed body always scans; this keeps a damaged build from crashing the application.
        let (surface, joints) = shape(avatar.body, mix, avatar.height);
        return ((surface, fallback_landmarks(avatar.height), joints), mix);
    };

    // First the build: light, average or heavy, by how the waist and hip asked for compare
    // with the average body's. The measure targets then only have to do the rest.
    let girth = |l: &Landmarks| l.waist_girth + l.hip_girth;
    let ask = avatar.waist + avatar.hip;
    let average = girth(&best.1);
    let toward = if ask >= average { 1.0 } else { -1.0 };
    if let Some(extreme) = measure(Mix { build: toward, ..mix }) {
        let span = girth(&extreme.1) - average;
        if span.abs() > 1.0 {
            mix.build = (toward * (ask - average) / span).clamp(-1.0, 1.0);
        }
    }
    if let Some(m) = measure(mix) {
        best = m;
    }

    // Then each measure, by the secant method: two readings give how much the tape moves for a
    // given amount of the target, which says how much more to turn it.
    let limit = [2.0f32, 2.0, 2.0, 1.2];
    let mut previous: Option<(Mix, [f32; 4])> = None;
    for _ in 0..10 {
        let now = read(&best.1);
        let amounts = get(&mix);
        let mut next = amounts;
        for k in 0..4 {
            let error = wanted[k] - now[k];
            if error.abs() < 0.5 {
                continue;
            }
            // Millimetres of tape per unit of target: measured when two readings differ, and
            // otherwise a first guess (a full target moves a girth by roughly a seventh).
            let rate = match &previous {
                Some((before, read_before))
                    if (amounts[k] - get(before)[k]).abs() > 1e-3
                        && (now[k] - read_before[k]).abs() > 0.05 =>
                {
                    (now[k] - read_before[k]) / (amounts[k] - get(before)[k])
                }
                _ => wanted[k].max(300.0) * 0.14,
            };
            if rate > 1.0 {
                next[k] = (amounts[k] + error / rate).clamp(-limit[k], limit[k]);
            }
        }
        if next == amounts {
            break;
        }
        previous = Some((mix, now));
        mix = Mix { bust: next[0], waist: next[1], hips: next[2], legs: next[3], ..mix };
        match measure(mix) {
            Some(m) => best = m,
            None => break,
        }
    }
    (best, mix)
}

/// Shapes a body further, to the finer measurements: each is a target turned up or down as the main
/// ones are, all of them together, since an arm's length or a neck's height moves the rest a little.
fn refine(avatar: &Avatar, (built, mut mix): (Built, Mix)) -> Built {
    let asked: &Details = &avatar.figure.details;
    for (k, _) in DETAILS.iter().enumerate().filter(|(_, d)| !d.length) {
        mix.more[k] = asked[k].unwrap_or(0.0) / 100.0;
    }
    if asked[HAND].is_some() {
        mix.more[HANDS] = 0.0;
    }
    // A length from the neck to the bust point puts the breasts where it says.
    if asked[NECK_APEX].is_some() {
        mix.more[BREAST_HEIGHT] = 0.0;
    }
    // Both of its targets at once are a lot: the whole of the shape is six tenths of them, as far as the
    // hip girth asked for can still be held.
    mix.more[HIP_VOLUME] *= 0.6;
    // The high hip is made by the hips' fullness.
    if asked[HIGH_HIP].is_some() {
        mix.more[HIP_VOLUME] = 0.0;
    }
    let lengths: Vec<usize> =
        (0..DETAIL_COUNT).filter(|&k| DETAILS[k].length && asked[k].is_some()).collect();
    let main = [avatar.bust, avatar.waist, avatar.hip, avatar.inseam];
    let wanted: Vec<f32> = main.into_iter().chain(lengths.iter().filter_map(|&k| asked[k])).collect();
    let get = |m: &Mix| -> Vec<f32> {
        [m.bust, m.waist, m.hips, m.legs].into_iter().chain(lengths.iter().map(|&k| m.more[k])).collect()
    };
    let put = |m: &Mix, v: &[f32]| -> Mix {
        let mut m = Mix { bust: v[0], waist: v[1], hips: v[2], legs: v[3], ..*m };
        for (&k, &v) in lengths.iter().zip(&v[4..]) {
            m.more[k] = v;
        }
        m
    };
    let limit = |k: usize| match k {
        0..=2 => 2.0f32,
        3 => 1.2,
        _ if lengths[k - 4] == HAND => 0.45,
        _ if lengths[k - 4] == NECK_APEX => 1.2,
        _ => 1.8,
    };
    let measure = |mix: &Mix| -> Option<(Built, Vec<f32>)> {
        let (surface, joints) = shape(avatar.body, *mix, avatar.height);
        let l = scan(&surface).ok()?;
        let mut read = vec![l.bust_girth, l.waist_girth, l.hip_girth, l.crotch_y];
        if !lengths.is_empty() {
            let t = tapes(avatar.body, &surface, &joints);
            read.extend(lengths.iter().map(|&k| t[k]));
        }
        Some(((surface, l, joints), read))
    };
    let Some((mut best, mut now)) = measure(&mix) else {
        return built;
    };
    let mut off = f32::MAX;
    let mut previous: Option<(Vec<f32>, Vec<f32>)> = None;
    let mut amounts = get(&mix);
    let mut found = best.clone();
    for _ in 0..14 {
        let worst = wanted.iter().zip(&now).map(|(w, n)| (w - n).abs()).fold(0.0, f32::max);
        if worst < off {
            off = worst;
            found = best.clone();
        }
        let mut next = amounts.clone();
        for k in 0..wanted.len() {
            let error = wanted[k] - now[k];
            if error.abs() < 0.5 {
                continue;
            }
            // As in `build_main`, except that a target may move its tape the other way: a longer neck
            // brings the shoulders of a body of the same height down.
            let first = match k.checked_sub(4).map(|k| DETAILS[lengths[k]].key) {
                Some("neck-height") => -30.0,
                // Breasts set higher are nearer the neck.
                Some("neck-apex") => -35.0,
                Some("hand") => now[k],
                _ => wanted[k] * 0.14,
            };
            let rate = match &previous {
                Some((before, read)) if (amounts[k] - before[k]).abs() > 1e-3 => {
                    let measured = (now[k] - read[k]) / (amounts[k] - before[k]);
                    // A reading that another target disturbed is not one to go by.
                    if measured * first > 0.0 && measured.abs() > first.abs() * 0.15 {
                        measured
                    } else {
                        first
                    }
                }
                _ => first,
            };
            next[k] = (amounts[k] + (error / rate).clamp(-0.7, 0.7)).clamp(-limit(k), limit(k));
        }
        if next == amounts {
            break;
        }
        previous = Some((amounts, now));
        amounts = next;
        mix = put(&mix, &amounts);
        match measure(&mix) {
            Some((b, n)) => (best, now) = (b, n),
            None => return found,
        }
    }
    let worst = wanted.iter().zip(&now).map(|(w, n)| (w - n).abs()).fold(0.0, f32::max);
    if worst < off {
        best
    } else {
        found
    }
}

/// Landmarks by proportion alone, for a body that could not be measured.
pub(crate) fn fallback_landmarks(h: f32) -> Landmarks {
    Landmarks {
        height: h,
        crotch_y: 0.47 * h,
        hip_y: 0.52 * h,
        waist_y: 0.63 * h,
        bust_y: 0.72 * h,
        armpit_y: 0.76 * h,
        shoulder_y: 0.82 * h,
        neck_y: 0.86 * h,
        hip: v2(0.1 * h, 0.07 * h),
        waist: v2(0.075 * h, 0.055 * h),
        bust: v2(0.09 * h, 0.07 * h),
        hip_girth: 0.56 * h,
        waist_girth: 0.41 * h,
        bust_girth: 0.52 * h,
        front: 0.08 * h,
        back: 0.08 * h,
        shoulder: v3(0.11 * h, 0.8 * h, 0.0),
        arm_dir: v3(0.62, -0.78, 0.0),
        arm_length: 0.33 * h,
        upper_arm_radius: 0.027 * h,
        wrist_radius: 0.016 * h,
        neck_radius: 0.03 * h,
        leg_top: v3(0.05 * h, 0.5 * h, 0.0),
        ankle: v3(0.07 * h, 0.05 * h, 0.0),
        thigh_radius: 0.05 * h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packed_body_loads_and_is_a_closed_figure() {
        let h = human();
        assert!(h.base.len() > 13_000 && h.triangles.len() > 26_000);
        for name in [
            "female",
            "male",
            "female-heavy",
            "male-light",
            "bust-circ-incr",
            "waist-circ-decr",
            "hips-circ-incr",
            "upperleg-height-incr",
        ] {
            assert!(
                h.targets.iter().any(|t| t.name == name && !t.moves.is_empty()),
                "target {name} is missing"
            );
        }
        let (surface, _) = shape(Body::Female, Mix::default(), 1680.0);
        let (lo, hi) = surface.bounds();
        assert!(lo.y.abs() < 1e-2 && (hi.y - 1680.0).abs() < 1e-1, "{lo:?} {hi:?}");
        // Faces outwards: the volume enclosed is that of a person.
        let litres: f32 = surface
            .triangles
            .iter()
            .map(|t| {
                let (a, b, c) = (
                    surface.positions[t[0] as usize],
                    surface.positions[t[1] as usize],
                    surface.positions[t[2] as usize],
                );
                a.dot(b.cross(c)) / 6.0
            })
            .sum::<f32>()
            / 1.0e6;
        assert!((35.0..95.0).contains(&litres), "volume {litres} l");
    }

    #[test]
    fn the_scan_finds_a_body_where_a_body_is() {
        for body in [Body::Female, Body::Male] {
            let (surface, _) = shape(body, Mix::default(), 1700.0);
            let l = scan(&surface).unwrap();
            assert!(l.crotch_y > 700.0 && l.crotch_y < 900.0, "{body:?} crotch {}", l.crotch_y);
            assert!(
                l.hip_y > l.crotch_y - 60.0 && l.waist_y > l.hip_y && l.bust_y > l.waist_y,
                "{body:?} {l:?}"
            );
            assert!(
                l.armpit_y > l.bust_y - 40.0 && l.shoulder_y > l.armpit_y && l.neck_y > l.armpit_y,
                "{body:?} {l:?}"
            );
            assert!(l.waist_girth < l.hip_girth && l.waist_girth < l.bust_girth, "{body:?} {l:?}");
            assert!((600.0..1300.0).contains(&l.bust_girth) && (500.0..1200.0).contains(&l.waist_girth));
            // The left arm hangs down and out, and is about as long as an arm.
            assert!(l.arm_dir.x > 0.2 && l.arm_dir.y < -0.5, "{body:?} arm {:?}", l.arm_dir);
            assert!((420.0..720.0).contains(&l.arm_length), "{body:?} arm {}", l.arm_length);
            assert!(l.shoulder.x > 120.0 && l.shoulder.x < 260.0, "{body:?} shoulder {:?}", l.shoulder);
            assert!((25.0..80.0).contains(&l.upper_arm_radius) && (40.0..130.0).contains(&l.thigh_radius));
            assert!(l.leg_top.x > 40.0 && l.ankle.y < 200.0);
        }
    }

    #[test]
    fn the_tape_reads_the_measurements_asked_for() {
        for body in [Body::Female, Body::Male] {
            let base = Avatar::preset(body);
            for (bust, waist, hip, inseam) in [
                (base.bust, base.waist, base.hip, base.inseam),
                (base.bust + 80.0, base.waist + 100.0, base.hip + 70.0, base.inseam - 20.0),
                (base.bust - 60.0, base.waist - 50.0, base.hip - 60.0, base.inseam + 20.0),
            ] {
                let avatar = Avatar { bust, waist, hip, inseam, ..base.clone() };
                let (surface, l) = build(&avatar);
                assert!((surface.bounds().1.y - avatar.height).abs() < 0.5);
                for (name, got, want) in [
                    ("bust", l.bust_girth, bust),
                    ("waist", l.waist_girth, waist),
                    ("hip", l.hip_girth, hip),
                    ("inseam", l.crotch_y, inseam),
                ] {
                    assert!(
                        (got - want).abs() < 8.0,
                        "{body:?} {name}: the tape reads {got:.0}, asked for {want:.0}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_same_measurements_give_the_same_body() {
        let avatar = Avatar::preset(Body::Female);
        assert_eq!(build(&avatar).0.positions, build(&avatar).0.positions);
    }
}
