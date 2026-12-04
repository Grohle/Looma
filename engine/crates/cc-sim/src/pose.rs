//! The skeleton of the built-in mannequin, and its skin following it.
//!
//! The skeleton, how each point of the skin belongs to it and the shapes in `human-rig.bin` are
//! MakeHuman's assets (CC0; see `human`). What a joint's three angles mean, how they are shared
//! among the bones and how a hand or a foot is brought to a place are this file's own.
//!
//! Angles go through `rt_cloth::fmath`, so a pose is the same to the last bit everywhere.

use crate::surface::{Landmarks, Surface};
use cc_core::doc::Placement;
use cc_core::figure::{Pose, JOINTS, JOINT_COUNT};
use cc_core::math::{v3, Frame, Vec3};
use rt_cloth::fmath;

/// A bone of the skeleton: its name, and the one that carries it.
#[derive(Clone, Debug)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
}

/// What the skeleton of every built-in mannequin has alike.
#[derive(Clone, Debug)]
pub struct Rig {
    /// Each after the one that carries it.
    pub bones: Vec<Bone>,
    /// Names of the places marked besides: the crown, the fingertips, the toes.
    pub marks: Vec<String>,
    /// Per point of the skin, the bones it follows; the parts add up to 255.
    pub weights: Vec<Vec<(u8, u8)>>,
}

impl Rig {
    /// A bone or a mark, by name: its place in a list of `Joints`.
    pub fn place(&self, name: &str) -> usize {
        let bone = self.bones.iter().position(|b| b.name == name);
        bone.or_else(|| self.marks.iter().position(|m| m == name).map(|m| m + self.bones.len()))
            .expect("the mannequin's skeleton has every bone this program names")
    }
}

/// Where the bones of a body start, in millimetres, and then its marks.
pub type Joints = Vec<Vec3>;

fn of_columns(x: Vec3, y: Vec3, z: Vec3) -> Frame {
    Frame { origin: Vec3::ZERO, x, y, z }
}

/// The rotation by `degrees` about a unit axis.
pub fn turn(axis: Vec3, degrees: f32) -> Frame {
    if degrees == 0.0 {
        return Frame::IDENTITY;
    }
    let (s, c) = fmath::sin_cos(degrees * fmath::DEG_TO_RAD);
    let about = |v: Vec3| v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c));
    of_columns(about(Vec3::X), about(Vec3::Y), about(Vec3::Z))
}

/// `a` after `b`.
pub fn after(a: &Frame, b: &Frame) -> Frame {
    Frame { origin: a.apply(b.origin), x: a.rotate(b.x), y: a.rotate(b.y), z: a.rotate(b.z) }
}

/// The way back of a frame.
pub fn back(f: &Frame) -> Frame {
    let r = of_columns(v3(f.x.x, f.y.x, f.z.x), v3(f.x.y, f.y.y, f.z.y), v3(f.x.z, f.y.z, f.z.z));
    Frame { origin: -r.rotate(f.origin), ..r }
}

/// The shortest rotation that takes one unit direction to another.
fn align(from: Vec3, to: Vec3) -> Frame {
    let axis = from.cross(to);
    let (s, c) = (axis.length(), from.dot(to));
    if s < 1e-5 {
        return Frame::IDENTITY;
    }
    let axis = axis / s;
    let about = |v: Vec3| v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c));
    of_columns(about(Vec3::X), about(Vec3::Y), about(Vec3::Z))
}

/// The bones each joint starts at: for one on the left, the left one.
const HEADS: [&str; 18] = [
    "root",
    "spine04",
    "spine02",
    "neck01",
    "head",
    "clavicle.L",
    "upperarm01.L",
    "lowerarm01.L",
    "hand.L",
    "finger1-1.L",
    "finger2-1.L",
    "finger3-1.L",
    "finger4-1.L",
    "finger5-1.L",
    "upperleg01.L",
    "lowerleg01.L",
    "foot.L",
    "toes.L",
];

/// The joint whose angles are told, in this order, by the one on the left.
fn left_of(joint: usize) -> usize {
    joint.min(JOINTS[joint].mirror)
}

fn right_name(name: &str) -> String {
    name.replace(".L", ".R")
}

pub fn bone_of(joint: usize) -> String {
    let name = HEADS[left_of(joint)];
    if joint == left_of(joint) {
        name.to_string()
    } else {
        right_name(name)
    }
}

/// A skeleton in the body it belongs to, standing by itself.
pub struct Skeleton<'a> {
    rig: &'a Rig,
    joints: &'a Joints,
    /// The three axes of each joint, in the standing body.
    axes: [[Vec3; 3]; JOINT_COUNT],
}

/// Where the bones are once posed: for each, what takes a point of the standing body to the room.
pub struct Stance {
    pub bones: Vec<Frame>,
}

impl<'a> Skeleton<'a> {
    pub fn new(rig: &'a Rig, joints: &'a Joints) -> Skeleton<'a> {
        let mut axes = [[Vec3::ZERO; 3]; JOINT_COUNT];
        for (j, slot) in axes.iter_mut().enumerate() {
            let left = left_of(j);
            let right = j != left;
            // A right joint's axes are read off the mirror image of its side. A rotation's mirror
            // image turns the other way, about the mirrored axis.
            let at = |name: &str| {
                if right {
                    let p = joints[rig.place(&right_name(name))];
                    v3(-p.x, p.y, p.z)
                } else {
                    joints[rig.place(name)]
                }
            };
            let own = axes_of(left, &at);
            *slot = if right { own.map(|a| v3(a.x, -a.y, -a.z)) } else { own };
        }
        Skeleton { rig, joints, axes }
    }

    /// Where a joint is while the mannequin stands by itself.
    pub fn joint_at(&self, joint: usize) -> Vec3 {
        self.joints[self.rig.place(&bone_of(joint))]
    }

    /// The rotation of a joint's angles, each times its share.
    fn rotation(&self, pose: &Pose, joint: usize, share: [f32; 3]) -> Frame {
        let (a, t) = (&self.axes[joint], &pose.turns[joint]);
        let bend = turn(a[0], t[0] * share[0]);
        let side = turn(a[1], t[1] * share[1]);
        let twist = turn(a[2], t[2] * share[2]);
        after(&bend, &after(&side, &twist))
    }

    /// How a bone turns on the one that carries it.
    fn own_turn(&self, pose: &Pose, bone: &str) -> Frame {
        let (stem, side) = match bone.split_once('.') {
            Some((stem, side)) => (stem, if side == "R" { 13 } else { 0 }),
            None => (bone, 0),
        };
        let all = |joint: usize, share: f32| self.rotation(pose, joint, [share; 3]);
        // Part of a swing is taken by the bone before the joint, as the shoulder blade and the pelvis
        // do; half of a twist by the far half of the limb, so the skin winds along it.
        let root = |joint: usize, share: f32| self.rotation(pose, joint, [share, share, 0.0]);
        let rest = |joint: usize, share: f32| {
            after(&back(&root(joint, share)), &self.rotation(pose, joint, [1.0, 1.0, 0.5]))
        };
        let twist = |joint: usize, share: f32| self.rotation(pose, joint, [0.0, 0.0, share]);
        match stem {
            "root" => all(0, 1.0),
            "spine05" => all(1, 0.3),
            "spine04" | "spine03" => all(1, 0.35),
            "spine02" => all(2, 0.55),
            "spine01" => all(2, 0.45),
            "neck01" | "neck02" => all(3, 0.35),
            "neck03" => all(3, 0.3),
            "head" => all(4, 1.0),
            "clavicle" => all(5 + side, 1.0),
            "shoulder01" => root(6 + side, BLADE),
            "upperarm01" => rest(6 + side, BLADE),
            "upperarm02" => twist(6 + side, 0.5),
            "lowerarm01" => self.rotation(pose, 7 + side, [1.0, 1.0, 0.3]),
            "lowerarm02" => twist(7 + side, 0.7),
            "hand" => all(8 + side, 1.0),
            "pelvis" => root(14 + side, PELVIS),
            "upperleg01" => rest(14 + side, PELVIS),
            "upperleg02" => twist(14 + side, 0.5),
            "lowerleg01" => all(15 + side, 1.0),
            "foot" => all(16 + side, 1.0),
            "toes" => all(17 + side, 1.0),
            _ => match stem.strip_prefix("finger").and_then(|s| s.split_once('-')) {
                Some((finger, part)) => {
                    let joint = 8 + side + finger.parse::<usize>().unwrap_or(1);
                    match part {
                        "1" => all(joint, 1.0),
                        "2" => self.rotation(pose, joint, [1.0, 0.0, 0.0]),
                        _ => self.rotation(pose, joint, [0.6, 0.0, 0.0]),
                    }
                }
                None => Frame::IDENTITY,
            },
        }
    }

    /// The bones in a pose, the hips held where they are by themselves.
    pub fn stance(&self, pose: &Pose) -> Stance {
        let mut bones: Vec<Frame> = Vec::with_capacity(self.rig.bones.len());
        for (i, bone) in self.rig.bones.iter().enumerate() {
            let own = self.own_turn(pose, &bone.name);
            let head = self.joints[i];
            let (turned, at) = match bone.parent {
                Some(p) => (after(&Frame { origin: Vec3::ZERO, ..bones[p] }, &own), bones[p].apply(head)),
                None => (own, head + v3(pose.at.x, 0.0, pose.at.z)),
            };
            bones.push(Frame { origin: at - turned.rotate(head), ..turned });
        }
        Stance { bones }
    }

    /// Where a joint is in a stance, and the axes its three angles turn about there.
    pub fn handles(&self, pose: &Pose, stance: &Stance, joint: usize) -> (Vec3, [Vec3; 3]) {
        let bone = self.rig.place(&bone_of(joint));
        let name = &self.rig.bones[bone].name;
        // The shoulder's, the thigh's and the waist's angles are counted from what carries the bone that
        // takes the first part of their swing.
        let mut parent = self.rig.bones[bone].parent;
        if ["upperarm01", "upperleg01", "spine04"].iter().any(|n| name.starts_with(n)) {
            parent = parent.and_then(|p| self.rig.bones[p].parent);
        }
        let carried = parent.map_or(Frame::IDENTITY, |p| stance.bones[p]);
        let (a, t) = (&self.axes[joint], &pose.turns[joint]);
        let bend = turn(a[0], t[0]);
        let side = after(&bend, &turn(a[1], t[1]));
        let at = stance.bones[bone].apply(self.joints[bone]);
        (at, [carried.rotate(a[0]), carried.rotate(bend.rotate(a[1])), carried.rotate(side.rotate(a[2]))])
    }
}

/// The share of an arm's swing that its shoulder blade takes, and of a leg's that the pelvis does.
const BLADE: f32 = 0.34;
const PELVIS: f32 = 0.2;

/// The axes of a joint of the left side, or of the middle.
fn axes_of(joint: usize, at: &dyn Fn(&str) -> Vec3) -> [Vec3; 3] {
    let along = |a: &str, b: &str| (at(b) - at(a)).normalized();
    // Across the palm towards the thumb, along the hand, and the way its fingers close.
    let hand = || {
        let along = along("hand.L", "finger3-1.L");
        let across = at("finger2-1.L") - at("finger5-1.L");
        let across = (across - along * across.dot(along)).normalized();
        (along, across, along.cross(across))
    };
    match joint {
        0..=4 => [Vec3::X, -Vec3::Z, Vec3::Y],
        5 => [-Vec3::Y, Vec3::Z, Vec3::X],
        6 => [-Vec3::X, Vec3::Z, -along("upperarm01.L", "lowerarm01.L")],
        7 => {
            let upper = along("upperarm01.L", "lowerarm01.L");
            let fore = along("lowerarm01.L", "hand.L");
            [upper.cross(fore).normalized(), Vec3::Z, -fore]
        }
        8 => {
            let (along, across, palm) = hand();
            [-across, palm, along]
        }
        9 => {
            let (_, across, palm) = hand();
            let out = along("finger1-1.L", "finger1-2.L");
            // The thumb closes across the palm: half the way the fingers do, half towards them.
            let close = (palm * 0.5 - across).normalized();
            let bend = out.cross(close).normalized();
            [bend, out.cross(bend).normalized(), out]
        }
        10..=13 => {
            let (_, across, palm) = hand();
            let (a, b) = ["finger2", "finger3", "finger4", "finger5"]
                .map(|f| (format!("{f}-1.L"), format!("{f}-2.L")))[joint - 10]
                .clone();
            let out = along(&a, &b);
            [-(across - out * across.dot(out)).normalized(), palm, out]
        }
        14 => [-Vec3::X, Vec3::Z, -along("upperleg01.L", "lowerleg01.L")],
        15 => [Vec3::X, Vec3::Z, -along("lowerleg01.L", "foot.L")],
        16 => [-Vec3::X, Vec3::Z, Vec3::Y],
        _ => [-Vec3::X, Vec3::Z, Vec3::Y],
    }
}

/// A body in a pose.
pub struct Posed {
    pub surface: Surface,
    pub landmarks: Landmarks,
    pub stance: Stance,
}

/// The standing body, posed. It stands on the floor, `pose.at.y` above it.
pub fn pose_body(rig: &Rig, joints: &Joints, surface: &Surface, landmarks: &Landmarks, pose: &Pose) -> Posed {
    let skeleton = Skeleton::new(rig, joints);
    let mut stance = skeleton.stance(pose);
    if pose.is_standing() {
        stance.bones.fill(Frame::IDENTITY);
        return Posed { surface: surface.clone(), landmarks: *landmarks, stance };
    }
    let mut out = surface.clone();
    for (p, weights) in out.positions.iter_mut().zip(&rig.weights) {
        let v = *p;
        *p = weights.iter().fold(Vec3::ZERO, |sum, &(bone, part)| {
            sum + stance.bones[bone as usize].apply(v) * (part as f32 / 255.0)
        });
    }
    let lowest = out.positions.iter().fold(f32::MAX, |lo, p| lo.min(p.y));
    let lift = v3(0.0, pose.at.y - lowest, 0.0);
    out.translate(lift);
    for bone in stance.bones.iter_mut() {
        bone.origin += lift;
    }
    out.update_normals();
    let landmarks = landmarks_in(rig, &stance, landmarks, out.bounds().1.y);
    Posed { surface: out, landmarks, stance }
}

/// Where the landmarks of the standing body are in a stance. What a tape reads on it (girths, half
/// widths, thicknesses) stays: those are the body's measures, not the pose's.
fn landmarks_in(rig: &Rig, stance: &Stance, l: &Landmarks, top: f32) -> Landmarks {
    let by = |bone: &str, p: Vec3| stance.bones[rig.place(bone)].apply(p);
    let up = |bone: &str, y: f32| by(bone, v3(0.0, y, 0.0)).y;
    let shoulder = by("upperarm01.L", l.shoulder);
    let wrist = by("lowerarm02.L", l.shoulder + l.arm_dir * l.arm_length);
    Landmarks {
        height: top,
        crotch_y: up("root", l.crotch_y),
        hip_y: up("root", l.hip_y),
        waist_y: up("spine04", l.waist_y),
        bust_y: up("spine01", l.bust_y),
        armpit_y: up("spine01", l.armpit_y),
        shoulder_y: up("spine01", l.shoulder_y),
        neck_y: up("spine01", l.neck_y),
        shoulder,
        arm_dir: (wrist - shoulder).normalized(),
        arm_length: (wrist - shoulder).length(),
        leg_top: by("upperleg01.L", l.leg_top),
        ankle: by("lowerleg02.L", l.ankle),
        ..*l
    }
}

/// A part of the body that pieces are put round: from one bone's start to another's.
struct Limb {
    from: &'static str,
    to: &'static str,
    /// The bones that carry its two ends.
    ends: (&'static str, &'static str),
    /// About how thick it is, for pieces that lie beside it rather than round it.
    thick: f32,
}

const LIMBS: [Limb; 6] = [
    Limb { from: "root", to: "spine04", ends: ("root", "root"), thick: 130.0 },
    Limb { from: "spine04", to: "neck02", ends: ("spine02", "spine02"), thick: 130.0 },
    Limb { from: "upperarm01.L", to: "hand.L", ends: ("upperarm01.L", "lowerarm02.L"), thick: 45.0 },
    Limb { from: "upperarm01.R", to: "hand.R", ends: ("upperarm01.R", "lowerarm02.R"), thick: 45.0 },
    Limb { from: "upperleg02.L", to: "foot.L", ends: ("upperleg01.L", "lowerleg02.L"), thick: 70.0 },
    Limb { from: "upperleg02.R", to: "foot.R", ends: ("upperleg01.R", "lowerleg02.R"), thick: 70.0 },
];

fn to_segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + d * t)
}

/// What takes a limb from the standing body to a stance: rigid, so a piece put round it keeps its shape.
fn limb_frame(rig: &Rig, joints: &Joints, stance: &Stance, limb: &Limb) -> Frame {
    let (a, b) = (joints[rig.place(limb.from)], joints[rig.place(limb.to)]);
    let carry = stance.bones[rig.place(limb.ends.0)];
    let (to_a, to_b) = (carry.apply(a), stance.bones[rig.place(limb.ends.1)].apply(b));
    let turned = Frame { origin: Vec3::ZERO, ..carry };
    let straight = align(turned.rotate((b - a).normalized()), (to_b - to_a).normalized());
    let turned = after(&straight, &turned);
    Frame { origin: to_a - turned.rotate(a), ..turned }
}

/// What takes a part of the body, named as the arrangement names its volumes, from the standing body to
/// a stance.
pub fn volume_frame(rig: &Rig, joints: &Joints, stance: &Stance, key: &str) -> Frame {
    match key {
        "left-arm" => limb_frame(rig, joints, stance, &LIMBS[2]),
        "right-arm" => limb_frame(rig, joints, stance, &LIMBS[3]),
        "left-leg" => limb_frame(rig, joints, stance, &LIMBS[4]),
        "right-leg" => limb_frame(rig, joints, stance, &LIMBS[5]),
        "neck" => stance.bones[rig.place("neck01")],
        _ => stance.bones[rig.place("spine03")],
    }
}

/// Where a piece placed round the body in one stance goes when the body takes another: it stays with
/// the limb it is round.
pub fn carry_placement(
    rig: &Rig,
    joints: &Joints,
    from: &Stance,
    to: &Stance,
    placement: &Placement,
) -> Placement {
    let frame = placement.frame();
    let axis = frame.origin - frame.z * placement.radius.max(0.0);
    let off = |limb: &Limb| {
        let then = back(&limb_frame(rig, joints, from, limb)).apply(axis);
        let far = to_segment(then, joints[rig.place(limb.from)], joints[rig.place(limb.to)]);
        if placement.radius > 0.0 {
            far
        } else {
            (far - limb.thick).max(0.0)
        }
    };
    let Some(limb) = LIMBS.iter().min_by(|a, b| off(a).total_cmp(&off(b))) else {
        return *placement;
    };
    let was = limb_frame(rig, joints, from, limb);
    let is = limb_frame(rig, joints, to, limb);
    let moved = after(&after(&is, &back(&was)), &frame);
    let (yaw, pitch, roll) = moved.euler_deg();
    Placement { origin: moved.origin, yaw, pitch, roll, radius: placement.radius }
}

/// How a pose is worked out so that joints reach places.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reach<'a> {
    /// Joints kept as they are turned.
    pub stiff: &'a [usize],
    /// The whole body follows, not only the limb.
    pub whole: bool,
}

/// The pose in which joints are at the places given, or as near as the joints let them, starting from
/// another. Damped least squares over the angles, each kept within its joint's limits. Places are in
/// the room as `Skeleton::stance` has it: before the body is stood on the floor.
pub fn reach(skeleton: &Skeleton<'_>, from: &Pose, goals: &[(usize, Vec3)], how: Reach<'_>) -> Pose {
    let mut pose = from.clone();
    // The joints that can help one to its place: those that carry it.
    let carriers = |end: usize| {
        let mut list = Vec::new();
        let mut at = end;
        while at != 0 {
            at = JOINTS[at].parent;
            // An arm by itself starts at its shoulder, a leg at its thigh.
            if !how.whole && !matches!(at, 6..=8 | 14..=16 | 19..=21 | 27..=29) {
                break;
            }
            // The hips turn the whole body: a hand reaching for something does not lay it down.
            if at != 0 {
                list.push(at);
            }
        }
        list
    };
    let chains: Vec<Vec<usize>> = goals.iter().map(|g| carriers(g.0)).collect();
    let mut free: Vec<(usize, usize)> = Vec::new();
    for (j, joint) in JOINTS.iter().enumerate() {
        if how.stiff.contains(&j) || !chains.iter().any(|c| c.contains(&j)) {
            continue;
        }
        free.extend((0..3).filter(|&k| joint.limits[k].0 < joint.limits[k].1).map(|k| (j, k)));
    }
    if free.is_empty() {
        return pose;
    }
    // A limb held straight does not know which way to fold: one that has to come nearer starts bent.
    let start = skeleton.stance(&pose);
    for ((goal, to), chain) in goals.iter().zip(&chains) {
        let Some(&hinge) = chain.iter().find(|j| matches!(**j, 7 | 15 | 20 | 28)) else { continue };
        let root = skeleton.handles(&pose, &start, JOINTS[hinge].parent).0;
        let now = skeleton.handles(&pose, &start, *goal).0;
        if !how.stiff.contains(&hinge) && to.distance(root) < now.distance(root) - 1.0 {
            let mut turn = pose.turns[hinge];
            turn[0] += 8.0;
            pose.set(hinge, turn);
        }
    }
    // Trunk and shoulder blades give less than arms and legs, so they follow a reach, not lead it.
    let ease = |j: usize| if matches!(j, 1..=5 | 18) { 0.35f32 } else { 1.0 };
    let rows = goals.len() * 3;
    // A step that overshoots is not the last word: the nearest the goals were all met is kept.
    let mut best = (f32::MAX, pose.clone());
    for _ in 0..80 {
        let stance = skeleton.stance(&pose);
        let here: Vec<Vec3> = goals.iter().map(|g| skeleton.handles(&pose, &stance, g.0).0).collect();
        let off: f32 = goals.iter().zip(&here).map(|(g, p)| g.1.distance(*p)).sum();
        if off < best.0 {
            best = (off, pose.clone());
        }
        let mut error = Vec::with_capacity(rows);
        for (g, p) in goals.iter().zip(&here) {
            // No more than a step of a hand at a time: far goals are walked to.
            let d = g.1 - *p;
            let far = d.length();
            let d = if far > 80.0 { d * (80.0 / far) } else { d };
            error.extend([d.x, d.y, d.z]);
        }
        if error.iter().all(|e| e.abs() < 0.2) {
            break;
        }
        // How each angle moves each goal: the axis across the arm from the joint to it, per radian.
        let mut columns: Vec<Vec<f32>> = Vec::with_capacity(free.len());
        let mut last: Option<(usize, (Vec3, [Vec3; 3]))> = None;
        for &(j, k) in &free {
            let (at, axes) = match last {
                Some((was, h)) if was == j => h,
                _ => skeleton.handles(&pose, &stance, j),
            };
            last = Some((j, (at, axes)));
            let mut column = Vec::with_capacity(rows);
            for (p, chain) in here.iter().zip(&chains) {
                let d = if chain.contains(&j) { axes[k].cross(*p - at) * ease(j) } else { Vec3::ZERO };
                column.extend([d.x, d.y, d.z]);
            }
            columns.push(column);
        }
        // (J J^T + damping) y = error, then the step is J^T y.
        let mut m = vec![0.0f32; rows * (rows + 1)];
        for r in 0..rows {
            for c in 0..rows {
                m[r * (rows + 1) + c] = columns.iter().map(|col| col[r] * col[c]).sum();
            }
            m[r * (rows + 1) + r] += 200.0;
            m[r * (rows + 1) + rows] = error[r];
        }
        let y = solve(&mut m, rows);
        let steps: Vec<f32> = free
            .iter()
            .zip(&columns)
            .map(|(&(j, _), column)| {
                column.iter().zip(&y).map(|(a, b)| a * b).sum::<f32>() * ease(j) * (180.0 / fmath::PI)
            })
            .collect();
        // No joint turns further at once than its effect can be told from where it is now.
        let most = steps.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let scale = if most > 6.0 { 6.0 / most } else { 1.0 };
        for (&(j, k), step) in free.iter().zip(&steps) {
            let mut turn = pose.turns[j];
            turn[k] += step * scale;
            pose.set(j, turn);
        }
    }
    let mut pose = best.1;
    // A foot that is put somewhere stays as level as it was, whatever the leg above it does.
    for foot in
        [16usize, 29].into_iter().filter(|f| goals.iter().any(|g| g.0 == *f) && !how.stiff.contains(f))
    {
        let (knee, thigh) = (foot - 1, foot - 2);
        let by = |j: usize, k: usize| pose.turns[j][k] - from.turns[j][k];
        let mut turn = pose.turns[foot];
        turn[0] += by(knee, 0) - by(thigh, 0);
        turn[1] -= by(thigh, 1);
        pose.set(foot, turn);
    }
    // To a hundredth of a degree: what a person can tell, and short in a file.
    for j in 0..JOINT_COUNT {
        if pose.turns[j] != from.turns[j] {
            pose.set(j, pose.turns[j].map(|v| (v * 100.0).round() / 100.0));
        }
    }
    pose
}

/// Gaussian elimination of `n` equations, rows of `n + 1`.
fn solve(m: &mut [f32], n: usize) -> Vec<f32> {
    let w = n + 1;
    for c in 0..n {
        let pivot = (c..n).max_by(|&a, &b| m[a * w + c].abs().total_cmp(&m[b * w + c].abs())).unwrap_or(c);
        if m[pivot * w + c].abs() < 1e-12 {
            continue;
        }
        for k in 0..w {
            m.swap(c * w + k, pivot * w + k);
        }
        for r in c + 1..n {
            let f = m[r * w + c] / m[c * w + c];
            for k in c..w {
                m[r * w + k] -= f * m[c * w + k];
            }
        }
    }
    let mut x = vec![0.0f32; n];
    for r in (0..n).rev() {
        let sum: f32 = (r + 1..n).map(|k| m[r * w + k] * x[k]).sum();
        let d = m[r * w + r];
        x[r] = if d.abs() < 1e-12 { 0.0 } else { (m[r * w + n] - sum) / d };
    }
    x
}
