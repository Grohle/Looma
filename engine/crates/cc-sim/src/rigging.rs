//! A skeleton for a body brought from a file: the built-in mannequin is made to its measurements and
//! stood as it stands, each point of its skin then follows the bones of the mannequin's skin nearest to
//! it, and it is taken back to how the skeleton stands by itself. Poses and movements then mean the same
//! on it as on the built-in mannequin.

use crate::human;
use crate::pose::{pose_body, Joints, Skeleton};
use crate::surface::{scan, Landmarks, Surface};
use cc_core::doc::{limits, Avatar, Body};
use cc_core::figure::{Bones, Mapping, Pose, Rigging, JOINTS};
use cc_core::math::{v3, Frame, Vec3};
use rt_cloth::fmath;

/// What rigging a body gives: its skeleton, its skin as the skeleton stands by itself, and the pose in
/// which that skin is the body as it came.
pub struct Rigged {
    pub rigging: Rigging,
    pub rest: Vec<Vec3>,
    pub pose: Pose,
}

/// Degrees from straight down of a direction, seen from the front and from the side.
fn slant(d: Vec3) -> (f32, f32) {
    let deg = 1.0 / fmath::DEG_TO_RAD;
    (fmath::atan2(d.x, -d.y) * deg, fmath::atan2(d.z, -d.y) * deg)
}

fn leg(l: &Landmarks) -> Vec3 {
    (l.ankle - l.leg_top).normalized()
}

/// The pose in which the built-in mannequin's arms and legs go the way the body's do.
fn stance_of(body: &Landmarks, skin: &Surface, joints: &Joints, mine: &Landmarks) -> Pose {
    let rig = human::rig();
    let (arm, thigh) = (slant(body.arm_dir), slant(leg(body)));
    let mut pose = Pose::default();
    for _ in 0..4 {
        let posed = pose_body(rig, joints, skin, mine, &pose).landmarks;
        let (a, t) = (slant(posed.arm_dir), slant(leg(&posed)));
        let [bend, side, twist] = pose.turns[6];
        // Away from the body is the arm's side; forwards, its bend.
        let arm_turn = [bend + (arm.1 - a.1), side + (arm.0 - a.0), twist];
        let [bend, side, twist] = pose.turns[14];
        let leg_turn = [bend + (thigh.1 - t.1), side + (thigh.0 - t.0), twist];
        for (joint, turn) in [(6, arm_turn), (14, leg_turn)] {
            pose.set(joint, turn);
            pose.set(cc_core::figure::JOINTS[joint].mirror, turn);
        }
    }
    pose
}

/// Points of a surface, sorted into cubes for finding the nearest.
struct Cubes {
    lo: Vec3,
    size: f32,
    n: [usize; 3],
    cells: Vec<Vec<u32>>,
}

impl Cubes {
    fn new(points: &[Vec3], size: f32) -> Cubes {
        let (mut lo, mut hi) = (points[0], points[0]);
        for &p in points {
            lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        let n = [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z].map(|d| (d / size) as usize + 1);
        let mut cubes = Cubes { lo, size, n, cells: vec![Vec::new(); n[0] * n[1] * n[2]] };
        for (i, &p) in points.iter().enumerate() {
            let k = cubes.index(cubes.cell(p));
            cubes.cells[k].push(i as u32);
        }
        cubes
    }

    fn cell(&self, p: Vec3) -> [isize; 3] {
        let d = p - self.lo;
        [d.x, d.y, d.z].map(|c| (c / self.size).floor() as isize)
    }

    fn index(&self, c: [isize; 3]) -> usize {
        let c: Vec<usize> = (0..3).map(|k| c[k].clamp(0, self.n[k] as isize - 1) as usize).collect();
        c[0] + self.n[0] * (c[1] + self.n[1] * c[2])
    }

    /// The points within `rings` cubes of `p`, in a fixed order.
    fn near(&self, p: Vec3, rings: isize) -> impl Iterator<Item = u32> + '_ {
        let c = self.cell(p);
        let inside = |k: usize, v: isize| v >= 0 && v < self.n[k] as isize;
        (-rings..=rings)
            .flat_map(move |dz| {
                (-rings..=rings).flat_map(move |dy| {
                    (-rings..=rings).filter_map(move |dx| {
                        let at = [c[0] + dx, c[1] + dy, c[2] + dz];
                        (0..3).all(|k| inside(k, at[k])).then(|| self.cells[self.index(at)].iter().copied())
                    })
                })
            })
            .flatten()
    }
}

/// The way back of a frame that is a blend of rotations: near enough a rotation itself, so its inverse
/// is worked out in full rather than by transposing.
fn undo(f: &Frame, p: Vec3) -> Vec3 {
    let (a, b, c) = (f.x, f.y, f.z);
    let det = a.dot(b.cross(c));
    if det.abs() < 1e-6 {
        return p - f.origin;
    }
    let q = p - f.origin;
    // Cramer's rule: the columns' weights that make q.
    v3(q.dot(b.cross(c)) / det, a.dot(q.cross(c)) / det, a.dot(b.cross(q)) / det)
}

/// Gives a body standing on the floor the built-in skeleton. `body` says which of the two built-in
/// mannequins it is made from.
pub fn rig(skin: &Surface, body: Body) -> Result<Rigged, String> {
    let l = scan(skin).map_err(|e| e.to_string())?;
    let g = limits::GIRTH;
    let mannequin = Avatar {
        height: l.height.clamp(limits::HEIGHT.0, limits::HEIGHT.1),
        bust: l.bust_girth.clamp(g.0, g.1),
        waist: l.waist_girth.clamp(g.0, g.1),
        hip: l.hip_girth.clamp(g.0, g.1),
        inseam: l.crotch_y.clamp(400.0, 1200.0),
        ..Avatar::preset(body)
    };
    let (mine, mine_l, joints) = human::build_whole(&mannequin);
    let rig = human::rig();
    let pose = stance_of(&l, &mine, &joints, &mine_l);
    let stance = Skeleton::new(rig, &joints).stance(&pose);
    let posed = pose_body(rig, &joints, &mine, &mine_l, &pose);
    // `pose_body` stands the posed body on the floor: the same lift takes the bones there.
    let lift = posed.surface.positions[0] - {
        let w = &rig.weights[0];
        let v = mine.positions[0];
        w.iter()
            .fold(Vec3::ZERO, |s, &(b, part)| s + stance.bones[b as usize].apply(v) * (part as f32 / 255.0))
    };
    let cubes = Cubes::new(&posed.surface.positions, 30.0);
    let mut weights = Vec::with_capacity(skin.positions.len());
    let mut rest = Vec::with_capacity(skin.positions.len());
    for (&p, &n) in skin.positions.iter().zip(&skin.normals) {
        // The nearest points of the mannequin's skin that face the same way: a point of an arm close to
        // the side is not taken for the side.
        let mut found: Vec<(f32, u32)> = Vec::new();
        for rings in 1..=6 {
            found = cubes
                .near(p, rings)
                .filter(|&i| posed.surface.normals[i as usize].dot(n) > 0.0)
                .map(|i| (posed.surface.positions[i as usize].distance(p), i))
                .collect();
            if found.len() >= 4 {
                break;
            }
        }
        if found.is_empty() {
            found = cubes.near(p, 8).map(|i| (posed.surface.positions[i as usize].distance(p), i)).collect();
        }
        if found.is_empty() {
            return Err("the body is too far from where a mannequin of its measurements stands".into());
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.truncate(4);
        let mut parts = [0f32; cc_core::figure::RIG_BONES];
        for &(d, i) in &found {
            let near = 1.0 / (d + 1.0);
            for &(bone, part) in &rig.weights[i as usize] {
                parts[bone as usize] += near * part as f32;
            }
        }
        let mut kept: Vec<(usize, f32)> = parts.iter().copied().enumerate().filter(|p| p.1 > 0.0).collect();
        kept.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        kept.truncate(4);
        let whole: f32 = kept.iter().map(|k| k.1).sum();
        let mut w: Vec<(u8, u8)> =
            kept.iter().map(|&(b, x)| (b as u8, (x / whole * 255.0).floor() as u8)).collect();
        w.retain(|x| x.1 > 0);
        let short = 255 - w.iter().map(|x| x.1 as u32).sum::<u32>();
        w[0].1 += short as u8;
        // Where the point is when the skeleton stands by itself.
        let mut blend = Frame { origin: Vec3::ZERO, x: Vec3::ZERO, y: Vec3::ZERO, z: Vec3::ZERO };
        for &(bone, part) in &w {
            let f = &stance.bones[bone as usize];
            let k = part as f32 / 255.0;
            blend.origin += f.origin * k;
            blend.x += f.x * k;
            blend.y += f.y * k;
            blend.z += f.z * k;
        }
        rest.push(undo(&blend, p - lift));
        weights.push(w);
    }
    Ok(Rigged { rigging: Rigging { joints, weights }, rest, pose })
}

/// Parts of bones out of 255, the four largest, from shares of any size.
fn to_parts(parts: &[f32]) -> Vec<(u8, u8)> {
    let mut kept: Vec<(usize, f32)> = parts.iter().copied().enumerate().filter(|p| p.1 > 0.0).collect();
    kept.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    kept.truncate(4);
    let whole: f32 = kept.iter().map(|k| k.1).sum();
    let mut w: Vec<(u8, u8)> =
        kept.iter().map(|&(b, x)| (b as u8, (x / whole * 255.0).floor() as u8)).collect();
    w.retain(|x| x.1 > 0);
    let short = 255 - w.iter().map(|x| x.1 as u32).sum::<u32>();
    w[0].1 += short as u8;
    w
}

/// The way a joint's limb goes, seen from the front and the side, as a left one would: a right limb is
/// read as its mirror image.
fn limb_slant(d: Vec3, right: bool) -> (f32, f32) {
    slant(if right { v3(-d.x, d.y, d.z) } else { d })
}

fn bend_between(a: Vec3, b: Vec3) -> f32 {
    rt_cloth::fmath::acos(a.normalized().dot(b.normalized()).clamp(-1.0, 1.0)) / fmath::DEG_TO_RAD
}

/// Gives a body standing on the floor its own skeleton, from a file: the built-in skeleton is put where
/// the file's joints are, by the roles they were given, and each point of the skin follows the bones it
/// followed in the file. `mapping` says which of `bones.joints` plays each role.
pub fn rig_own(skin: &Surface, body: Body, bones: &Bones, mapping: &Mapping) -> Result<Rigged, String> {
    let l = scan(skin).map_err(|e| e.to_string())?;
    let g = limits::GIRTH;
    let mannequin = Avatar {
        height: l.height.clamp(limits::HEIGHT.0, limits::HEIGHT.1),
        bust: l.bust_girth.clamp(g.0, g.1),
        waist: l.waist_girth.clamp(g.0, g.1),
        hip: l.hip_girth.clamp(g.0, g.1),
        inseam: l.crotch_y.clamp(400.0, 1200.0),
        ..Avatar::preset(body)
    };
    let (mine, _, mut joints) = human::build_whole(&mannequin);
    let rig = human::rig();
    let file = |r: usize| mapping[r].map(|k| bones.joints[k as usize].at);
    for &r in cc_core::figure::REQUIRED.iter() {
        if file(r).is_none() {
            return Err(format!("no joint plays the {} yet", JOINTS[r].key));
        }
    }

    // The stance: each limb turned until it goes the way the file's does.
    let mut pose = Pose::default();
    for _ in 0..6 {
        let skeleton = Skeleton::new(rig, &joints);
        let stance = skeleton.stance(&pose);
        let now = pose.clone();
        let at = |j: usize| skeleton.handles(&now, &stance, j).0;
        for (root, middle, end, right) in
            [(6, 7, 8, false), (19, 20, 21, true), (14, 15, 16, false), (27, 28, 29, true)]
        {
            let (Some(a), Some(b), Some(c)) = (file(root), file(middle), file(end)) else { continue };
            let (want, now) = (limb_slant(b - a, right), limb_slant(at(middle) - at(root), right));
            let [bend, side, twist] = pose.turns[root];
            pose.set(root, [bend + (want.1 - now.1), side + (want.0 - now.0), twist]);
            let folds =
                bend_between(b - a, c - b) - bend_between(at(middle) - at(root), at(end) - at(middle));
            let [bend, side, twist] = pose.turns[middle];
            pose.set(middle, [bend + folds, side, twist]);
        }
    }

    // The bones moved to where the file's joints are, and those after them with them.
    let stance = Skeleton::new(rig, &joints).stance(&pose);
    let mut moved = vec![Vec3::ZERO; joints.len()];
    let mut given = vec![false; rig.bones.len()];
    for (r, _) in JOINTS.iter().enumerate() {
        let Some(to) = file(r) else { continue };
        let b = rig.place(&crate::pose::bone_of(r));
        moved[b] = undo(&stance.bones[b], to) - joints[b];
        given[b] = true;
    }
    for (b, bone) in rig.bones.iter().enumerate() {
        if !given[b] {
            moved[b] = bone.parent.map_or(Vec3::ZERO, |p| moved[p]);
        }
    }
    let carrier = |mark: &str| match mark {
        "crown" => "head".to_string(),
        m => m.replace("fingertip", "hand").replace("toetip", "toes"),
    };
    for (k, mark) in rig.marks.iter().enumerate() {
        moved[rig.bones.len() + k] = moved[rig.place(&carrier(mark))];
    }
    for (j, d) in joints.iter_mut().zip(&moved) {
        *j += *d;
    }

    // The file's weights, joint by joint, given to the bone of the nearest role at or above it.
    let mut role_of: Vec<Option<usize>> = vec![None; bones.joints.len()];
    for (r, k) in mapping.iter().enumerate() {
        if let Some(k) = k {
            role_of[*k as usize].get_or_insert(r);
        }
    }
    let root = rig.place("root");
    let bone_for: Vec<usize> = (0..bones.joints.len())
        .map(|k| {
            let mut at = Some(k);
            while let Some(j) = at {
                if let Some(r) = role_of[j] {
                    return rig.place(&crate::pose::bone_of(r));
                }
                at = bones.joints[j].parent;
            }
            root
        })
        .collect();
    let stance = Skeleton::new(rig, &joints).stance(&pose);
    let cubes = Cubes::new(&mine.positions, 30.0);
    let mut weights = Vec::with_capacity(skin.positions.len());
    let mut rest = Vec::with_capacity(skin.positions.len());
    for (i, &p) in skin.positions.iter().enumerate() {
        let mut parts = [0f32; cc_core::figure::RIG_BONES];
        for &(k, share) in bones.weights.get(i).map_or(&[][..], |w| &w[..]) {
            parts[bone_for[k as usize]] += share as f32;
        }
        let w = if parts.iter().any(|&x| x > 0.0) {
            to_parts(&parts)
        } else {
            // A point the file ties to no joint follows the mannequin's skin nearest to it.
            let near = (1..=8).find_map(|rings| {
                cubes.near(p, rings).min_by(|&a, &b| {
                    mine.positions[a as usize]
                        .distance(p)
                        .total_cmp(&mine.positions[b as usize].distance(p))
                        .then(a.cmp(&b))
                })
            });
            match near {
                Some(n) => rig.weights[n as usize].clone(),
                None => vec![(root as u8, 255)],
            }
        };
        let mut blend = Frame { origin: Vec3::ZERO, x: Vec3::ZERO, y: Vec3::ZERO, z: Vec3::ZERO };
        for &(bone, part) in &w {
            let f = &stance.bones[bone as usize];
            let k = part as f32 / 255.0;
            blend.origin += f.origin * k;
            blend.x += f.x * k;
            blend.y += f.y * k;
            blend.z += f.z * k;
        }
        rest.push(undo(&blend, p));
        weights.push(w);
    }
    Ok(Rigged { rigging: Rigging { joints, weights }, rest, pose })
}
