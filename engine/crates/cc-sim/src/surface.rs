//! A body as a triangle mesh, and what can be read off it with a tape measure.
//!
//! Nothing here knows where the mesh came from: the same code measures the built-in mannequin
//! and a body imported from a file. A body stands on the floor (y up), faces +z, with its arms
//! away from its sides.

use cc_core::math::{v2, v3, Vec2, Vec3};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surface {
    /// Millimetres.
    pub positions: Vec<Vec3>,
    /// One unit normal per position, pointing out of the body.
    pub normals: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

impl Surface {
    /// A surface from points and triangles; normals are worked out, and the triangles are turned
    /// to face outwards if the mesh was wound the other way.
    pub fn new(positions: Vec<Vec3>, mut triangles: Vec<[u32; 3]>) -> Surface {
        let volume: f64 = triangles
            .iter()
            .map(|t| {
                let (a, b, c) =
                    (positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]);
                a.dot(b.cross(c)) as f64
            })
            .sum();
        if volume < 0.0 {
            for t in triangles.iter_mut() {
                t.swap(1, 2);
            }
        }
        let mut surface = Surface { positions, normals: Vec::new(), triangles };
        surface.update_normals();
        surface
    }

    pub fn update_normals(&mut self) {
        let mut normals = vec![Vec3::ZERO; self.positions.len()];
        for t in &self.triangles {
            let (a, b, c) =
                (self.positions[t[0] as usize], self.positions[t[1] as usize], self.positions[t[2] as usize]);
            // The cross product's length is twice the triangle's area: large faces count for more.
            let face = (b - a).cross(c - a);
            for &i in t {
                normals[i as usize] += face;
            }
        }
        self.normals =
            normals.into_iter().map(|n| if n == Vec3::ZERO { Vec3::Y } else { n.normalized() }).collect();
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        let Some(&first) = self.positions.first() else {
            return (Vec3::ZERO, Vec3::ZERO);
        };
        self.positions.iter().fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }

    /// Moves every point by `offset`.
    pub fn translate(&mut self, offset: Vec3) {
        for p in self.positions.iter_mut() {
            *p += offset;
        }
    }

    /// The closed curves where the horizontal plane at height `y` cuts the surface.
    pub fn slice(&self, y: f32) -> Vec<Loop> {
        self.slice_of(y, self.triangles.iter())
    }

    /// The slices at several heights, which go up: each looks only at the triangles that reach it.
    fn slices(&self, levels: &[f32]) -> Vec<Vec<Loop>> {
        let mut near: Vec<Vec<&[u32; 3]>> = vec![Vec::new(); levels.len()];
        for t in &self.triangles {
            let y = t.map(|i| self.positions[i as usize].y);
            let (lo, hi) = (y[0].min(y[1]).min(y[2]), y[0].max(y[1]).max(y[2]));
            let first = levels.partition_point(|&l| l < lo);
            for (level, list) in levels.iter().zip(near.iter_mut()).skip(first) {
                if *level > hi {
                    break;
                }
                list.push(t);
            }
        }
        levels.iter().zip(near).map(|(&y, list)| self.slice_of(y, list.into_iter())).collect()
    }

    fn slice_of<'a>(&self, y: f32, triangles: impl Iterator<Item = &'a [u32; 3]>) -> Vec<Loop> {
        // A point exactly on the plane counts as above it, so no triangle touches the plane with
        // a corner and every crossing lies strictly inside a mesh edge.
        let above = |i: u32| self.positions[i as usize].y >= y;
        // Each crossed edge, named by its two point indices, and the segments that end on it.
        let mut segments: Vec<[(u32, u32); 2]> = Vec::new();
        for t in triangles {
            let side = [above(t[0]), above(t[1]), above(t[2])];
            if side[0] == side[1] && side[1] == side[2] {
                continue;
            }
            let mut ends = [(0u32, 0u32); 2];
            let mut n = 0;
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                if side[k] != side[(k + 1) % 3] && n < 2 {
                    ends[n] = (a.min(b), a.max(b));
                    n += 1;
                }
            }
            if n == 2 {
                segments.push(ends);
            }
        }
        // Sorted (edge, segment, end) triples let each edge find the other segment that shares it.
        let mut index: Vec<((u32, u32), u32, u8)> = Vec::with_capacity(segments.len() * 2);
        for (s, ends) in segments.iter().enumerate() {
            index.push((ends[0], s as u32, 0));
            index.push((ends[1], s as u32, 1));
        }
        index.sort_unstable();
        let partner = |edge: (u32, u32), not: u32| -> Option<(u32, u8)> {
            let start = index.partition_point(|e| e.0 < edge);
            index[start..].iter().take_while(|e| e.0 == edge).find(|e| e.1 != not).map(|e| (e.1, e.2))
        };
        let point = |edge: (u32, u32)| -> Vec2 {
            let (a, b) = (self.positions[edge.0 as usize], self.positions[edge.1 as usize]);
            let t = if (b.y - a.y).abs() > 1e-9 { ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0) } else { 0.5 };
            v2(a.x + (b.x - a.x) * t, a.z + (b.z - a.z) * t)
        };
        let mut used = vec![false; segments.len()];
        let mut loops = Vec::new();
        for first in 0..segments.len() {
            if used[first] {
                continue;
            }
            let mut points = Vec::new();
            let (mut seg, mut end) = (first as u32, 1u8);
            loop {
                used[seg as usize] = true;
                let edge = segments[seg as usize][end as usize];
                points.push(point(edge));
                match partner(edge, seg) {
                    // Leave the next segment by its other end.
                    Some((next, arrived)) if !used[next as usize] => {
                        seg = next;
                        end = 1 - arrived;
                    }
                    _ => break,
                }
            }
            if points.len() >= 3 {
                loops.push(Loop::new(points));
            }
        }
        loops
    }
}

/// One closed curve of a slice, in the horizontal plane: `x` is the body's x, `y` is its z.
#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    pub points: Vec<Vec2>,
    pub lo: Vec2,
    pub hi: Vec2,
    /// The length of a tape pulled tight around the curve.
    pub girth: f32,
}

impl Loop {
    fn new(points: Vec<Vec2>) -> Loop {
        let (lo, hi) = cc_core::geom::bounds(&points);
        let girth = hull_perimeter(&points);
        Loop { points, lo, hi, girth }
    }

    pub fn centre(&self) -> Vec2 {
        (self.lo + self.hi) * 0.5
    }

    pub fn width(&self) -> f32 {
        self.hi.x - self.lo.x
    }

    pub fn depth(&self) -> f32 {
        self.hi.y - self.lo.y
    }

    /// Whether the body's middle (x = 0) passes through this curve.
    pub fn spans_middle(&self) -> bool {
        self.lo.x < 0.0 && self.hi.x > 0.0
    }
}

/// Perimeter of the convex hull of some points.
pub fn hull_perimeter(points: &[Vec2]) -> f32 {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup();
    if pts.len() < 3 {
        return pts.windows(2).map(|w| w[0].distance(w[1]) * 2.0).sum();
    }
    let mut hull: Vec<Vec2> = Vec::with_capacity(pts.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let n = pts.len();
        for k in 0..n {
            let p = if pass == 0 { pts[k] } else { pts[n - 1 - k] };
            while hull.len() >= start + 2
                && (hull[hull.len() - 1] - hull[hull.len() - 2]).cross(p - hull[hull.len() - 1]) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    (0..hull.len()).map(|i| hull[i].distance(hull[(i + 1) % hull.len()])).sum()
}

/// Where the parts of a body are, for arranging patterns around it and drafting blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landmarks {
    pub height: f32,
    pub crotch_y: f32,
    pub hip_y: f32,
    pub waist_y: f32,
    pub bust_y: f32,
    pub armpit_y: f32,
    pub shoulder_y: f32,
    /// Height of the side of the neck, where a shoulder seam ends.
    pub neck_y: f32,
    /// Half widths (x) and half depths (y) of the torso at three levels.
    pub hip: Vec2,
    pub waist: Vec2,
    pub bust: Vec2,
    /// Tape measures of the torso at the same three levels.
    pub hip_girth: f32,
    pub waist_girth: f32,
    pub bust_girth: f32,
    /// How far the torso reaches in front of and behind the body's axis.
    pub front: f32,
    pub back: f32,
    /// The shoulder joint of the body's left arm (positive x); the right one mirrors it.
    pub shoulder: Vec3,
    /// Unit direction of the left arm, from shoulder to wrist.
    pub arm_dir: Vec3,
    pub arm_length: f32,
    pub upper_arm_radius: f32,
    pub wrist_radius: f32,
    pub neck_radius: f32,
    /// The top of the left leg and its ankle.
    pub leg_top: Vec3,
    pub ankle: Vec3,
    pub thigh_radius: f32,
}

impl Landmarks {
    /// Those of nothing that has a body's parts.
    pub const NONE: Landmarks = Landmarks {
        height: 0.0,
        crotch_y: 0.0,
        hip_y: 0.0,
        waist_y: 0.0,
        bust_y: 0.0,
        armpit_y: 0.0,
        shoulder_y: 0.0,
        neck_y: 0.0,
        hip: Vec2::ZERO,
        waist: Vec2::ZERO,
        bust: Vec2::ZERO,
        hip_girth: 0.0,
        waist_girth: 0.0,
        bust_girth: 0.0,
        front: 0.0,
        back: 0.0,
        shoulder: Vec3::ZERO,
        arm_dir: Vec3::ZERO,
        arm_length: 0.0,
        upper_arm_radius: 0.0,
        wrist_radius: 0.0,
        neck_radius: 0.0,
        leg_top: Vec3::ZERO,
        ankle: Vec3::ZERO,
        thigh_radius: 0.0,
    };
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScanError {
    /// The mesh does not look like a standing body; the string says what was missing.
    NotABody(String),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::NotABody(why) => write!(f, "this does not look like a standing body: {why}"),
        }
    }
}

/// The torso's curve in a slice: the one the body's middle passes through, if any.
fn torso(loops: &[Loop]) -> Option<&Loop> {
    loops.iter().filter(|l| l.spans_middle()).max_by(|a, b| a.girth.total_cmp(&b.girth))
}

/// Reads a body's landmarks off its surface by slicing it from the floor up.
///
/// The body must stand on y = 0 and be centred on x = 0, as `settle_on_floor` leaves it.
pub fn scan(surface: &Surface) -> Result<Landmarks, ScanError> {
    let not = |why: &str| ScanError::NotABody(why.to_string());
    let (lo, hi) = surface.bounds();
    let height = hi.y;
    if !(height > 300.0 && height < 3000.0) {
        return Err(not("it is not between 0.3 and 3 metres tall (is the file in other units?)"));
    }
    // Standing, a body is its own longest measure, or nearly so with the arms held out level.
    let across = (hi.x - lo.x).max(hi.z - lo.z);
    if height < across * 0.75 {
        return Err(not(
            "it is lying down: it is longer across than it is tall (is another axis up in the file?)",
        ));
    }
    let step = (height / 340.0).max(2.0);
    let levels: Vec<f32> = (1..).map(|k| k as f32 * step).take_while(|&y| y < height - step).collect();
    let slices = surface.slices(&levels.iter().map(|&y| y + 0.137).collect::<Vec<f32>>());
    let at = |y: f32| -> usize {
        (((y / step).round() as isize) - 1).clamp(0, levels.len() as isize - 1) as usize
    };

    // The crotch: going up the legs, the first level at which one curve spans the body's middle
    // and stays (a few levels in a row), rather than two separate legs.
    let leg_range = at(height * 0.25)..at(height * 0.62);
    let crotch_i = leg_range
        .clone()
        .find(|&i| {
            (i..i + 4)
                .all(|k| slices.get(k).is_some_and(|s| torso(s).is_some_and(|t| t.width() > height * 0.08)))
        })
        .ok_or_else(|| not("no crotch was found: the legs do not part below a torso"))?;
    let crotch_y = levels[crotch_i];

    // The armpit: going up the torso, the level at which its curve suddenly takes in the arms.
    // Below it the arms are curves of their own (or far away); above it the shoulders join.
    let mut armpit_i = None;
    let mut widths: Vec<f32> = Vec::new();
    for i in crotch_i + 3..at(height * 0.9) {
        let Some(t) = torso(&slices[i]) else { break };
        // Compare with the typical width so far, so a wide hip is not mistaken for shoulders.
        let mut sorted = widths.clone();
        sorted.sort_by(f32::total_cmp);
        let typical = sorted.get(sorted.len() / 2).copied().unwrap_or(t.width());
        if widths.len() > 8 && t.width() > typical * 1.35 && levels[i] > crotch_y + height * 0.15 {
            armpit_i = Some(i);
            break;
        }
        widths.push(t.width());
    }
    let armpit_i =
        armpit_i.ok_or_else(|| not("no armpit was found: the arms must be held away from the sides"))?;
    let armpit_y = levels[armpit_i - 1];
    let trunk = armpit_y - crotch_y;

    // Girths of the torso between crotch and armpit: hip is the fullest of the lower part,
    // waist the narrowest above it, bust the fullest above the waist.
    let girth = |i: usize| torso(&slices[i]).map_or(0.0, |t| t.girth);
    let range = |a: f32, b: f32| at(crotch_y + trunk * a)..=at(crotch_y + trunk * b).min(armpit_i - 1);
    let hip_i = range(0.1, 0.45).max_by(|&a, &b| girth(a).total_cmp(&girth(b))).unwrap_or(crotch_i);
    let waist_i =
        (hip_i..=at(crotch_y + trunk * 0.78)).min_by(|&a, &b| girth(a).total_cmp(&girth(b))).unwrap_or(hip_i);
    let bust_i = (waist_i..armpit_i).max_by(|&a, &b| girth(a).total_cmp(&girth(b))).unwrap_or(waist_i);
    let half = |i: usize| torso(&slices[i]).map_or(Vec2::ZERO, |t| v2(t.width() * 0.5, t.depth() * 0.5));
    let mut front = 0.0f32;
    let mut back = 0.0f32;
    for slice in slices.iter().take(armpit_i).skip(crotch_i) {
        if let Some(t) = torso(slice) {
            front = front.max(t.hi.y);
            back = back.max(-t.lo.y);
        }
    }

    // The neck: above the shoulders, the narrowest level before the head widens again.
    let neck_i = (armpit_i..at(height * 0.95))
        .filter(|&i| torso(&slices[i]).is_some())
        .min_by(|&a, &b| {
            torso(&slices[a])
                .map_or(f32::MAX, Loop::width)
                .total_cmp(&torso(&slices[b]).map_or(f32::MAX, Loop::width))
        })
        .ok_or_else(|| not("no neck was found above the shoulders"))?;
    let neck = torso(&slices[neck_i]).ok_or_else(|| not("no neck was found above the shoulders"))?;
    let neck_radius = neck.girth / std::f32::consts::TAU;
    // The side of the neck, where the shoulder line starts: going down from the neck's
    // narrowest level, where the body has become half as wide again.
    let side_neck_i = (armpit_i..neck_i)
        .rev()
        .find(|&i| torso(&slices[i]).is_some_and(|t| t.width() > neck.width() * 1.5))
        .unwrap_or(armpit_i);
    let neck_y = levels[(side_neck_i + 1).min(neck_i)];

    // The left arm: its curves below the armpit, from which come its axis and thickness.
    let mut arm: Vec<(f32, &Loop)> = Vec::new();
    for i in (at(crotch_y)..armpit_i).rev() {
        let body = torso(&slices[i]);
        let candidate = slices[i]
            .iter()
            .filter(|l| l.lo.x > 0.0 && body.is_none_or(|b| l.lo.x >= b.hi.x - 1.0))
            .max_by(|a, b| a.hi.x.total_cmp(&b.hi.x));
        match candidate {
            Some(l) => arm.push((levels[i], l)),
            None if arm.len() > 3 => break,
            None => {}
        }
    }
    let (shoulder, arm_dir, arm_length, upper_arm_radius, wrist_radius);
    let shoulder_y;
    if arm.len() >= 6 {
        // Arms hanging away from the body: every level cuts the arm in an oval. Its axis runs
        // through their centres; its thickness is their depth, which the arm's slope does not
        // stretch.
        let top = &arm[..arm.len().min(6)];
        upper_arm_radius = top.iter().map(|(_, l)| l.depth() * 0.5).sum::<f32>() / top.len() as f32;
        let wrist_k = (arm.len() / 2..arm.len())
            .min_by(|&a, &b| arm[a].1.girth.total_cmp(&arm[b].1.girth))
            .unwrap_or(arm.len() - 1);
        wrist_radius = arm[wrist_k].1.depth().min(arm[wrist_k].1.width()) * 0.5;
        let p = |k: usize| v3(arm[k].1.centre().x, arm[k].0, arm[k].1.centre().y);
        let (upper, wrist) = (p(1), p(wrist_k));
        arm_dir = (wrist - upper).normalized();
        // The joint sits on the axis, about one arm's thickness above the armpit.
        let rise = armpit_y + upper_arm_radius * 1.1 - upper.y;
        shoulder = upper + arm_dir * (rise / arm_dir.y.min(-0.2));
        arm_length = (wrist - shoulder).length();
        shoulder_y = shoulder.y + upper_arm_radius;
    } else {
        // Arms held out level: the hand is the body's furthest point to the side.
        let reach = hi.x;
        let hand: Vec<Vec3> =
            surface.positions.iter().copied().filter(|p| p.x > reach - height * 0.05).collect();
        let tip = hand.iter().fold(Vec3::ZERO, |a, &b| a + b) / hand.len().max(1) as f32;
        let chest = half(bust_i);
        upper_arm_radius = (chest.x * 0.3).max(25.0);
        wrist_radius = upper_arm_radius * 0.6;
        shoulder = v3(chest.x * 1.05, tip.y.max(armpit_y + upper_arm_radius), 0.0);
        arm_dir = (tip - shoulder).normalized();
        arm_length = ((tip - shoulder).length() - height * 0.1).max(height * 0.2);
        shoulder_y = shoulder.y + upper_arm_radius;
    }

    // The left leg, just below the crotch and at its thinnest near the floor.
    let leg = |i: usize| {
        slices[i]
            .iter()
            .filter(|l| l.centre().x > 0.0 && l.lo.x > -height * 0.02)
            .max_by(|a, b| a.girth.total_cmp(&b.girth))
    };
    let thigh = leg(crotch_i.saturating_sub(3)).ok_or_else(|| not("no leg was found below the crotch"))?;
    let ankle_i = (at(height * 0.02)..at(height * 0.12)).filter(|&i| leg(i).is_some()).min_by(|&a, &b| {
        leg(a).map_or(f32::MAX, |l| l.girth).total_cmp(&leg(b).map_or(f32::MAX, |l| l.girth))
    });
    let ankle = match ankle_i.and_then(|i| leg(i).map(|l| (i, l))) {
        Some((i, l)) => v3(l.centre().x, levels[i], l.centre().y),
        None => v3(thigh.centre().x, height * 0.05, 0.0),
    };

    Ok(Landmarks {
        height,
        crotch_y,
        hip_y: levels[hip_i],
        waist_y: levels[waist_i],
        bust_y: levels[bust_i],
        armpit_y,
        shoulder_y,
        neck_y,
        hip: half(hip_i),
        waist: half(waist_i),
        bust: half(bust_i),
        hip_girth: girth(hip_i),
        waist_girth: girth(waist_i),
        bust_girth: girth(bust_i),
        front,
        back,
        shoulder,
        arm_dir,
        arm_length,
        upper_arm_radius,
        wrist_radius,
        neck_radius,
        leg_top: v3(thigh.centre().x, crotch_y + height * 0.03, thigh.centre().y),
        ankle,
        thigh_radius: thigh.width().min(thigh.depth()) * 0.5,
    })
}

/// Stands a body on the floor and centres it: its lowest point goes to y = 0, and the middle of
/// its torso (found at 55 % of its height) to x = 0, z = 0.
pub fn settle_on_floor(surface: &mut Surface) {
    let (lo, hi) = surface.bounds();
    surface.translate(v3(-(lo.x + hi.x) * 0.5, -lo.y, 0.0));
    let height = hi.y - lo.y;
    let loops = surface.slice(height * 0.55);
    if let Some(t) = torso(&loops).or(loops.iter().max_by(|a, b| a.girth.total_cmp(&b.girth))) {
        let c = t.centre();
        surface.translate(v3(-c.x, 0.0, -c.y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box, as twelve triangles.
    fn cuboid(lo: Vec3, hi: Vec3) -> Surface {
        let p = |i: usize| {
            v3(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            )
        };
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let triangles = quads.iter().flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]).collect();
        Surface::new((0..8).map(p).collect(), triangles)
    }

    #[test]
    fn a_box_is_sliced_into_its_outline() {
        let s = cuboid(v3(-100.0, 0.0, -50.0), v3(100.0, 300.0, 50.0));
        let loops = s.slice(120.0);
        assert_eq!(loops.len(), 1);
        let l = &loops[0];
        assert!((l.girth - 600.0).abs() < 1e-2, "girth {}", l.girth);
        assert!((l.width() - 200.0).abs() < 1e-3 && (l.depth() - 100.0).abs() < 1e-3);
        assert!(l.spans_middle());
        assert!(s.slice(400.0).is_empty());
        // Normals point outwards whichever way the triangles were wound.
        let mut inside_out = s.clone();
        for t in inside_out.triangles.iter_mut() {
            t.swap(0, 1);
        }
        let fixed = Surface::new(inside_out.positions, inside_out.triangles);
        for (p, n) in fixed.positions.iter().zip(&fixed.normals) {
            assert!((*p - v3(0.0, 150.0, 0.0)).dot(*n) > 0.0);
        }
    }

    #[test]
    fn two_boxes_give_two_curves() {
        let mut a = cuboid(v3(20.0, 0.0, -40.0), v3(120.0, 300.0, 40.0));
        let b = cuboid(v3(-120.0, 0.0, -40.0), v3(-20.0, 300.0, 40.0));
        let offset = a.positions.len() as u32;
        a.positions.extend(&b.positions);
        a.triangles.extend(b.triangles.iter().map(|t| [t[0] + offset, t[1] + offset, t[2] + offset]));
        let loops = a.slice(100.0);
        assert_eq!(loops.len(), 2);
        assert!(loops.iter().all(|l| !l.spans_middle() && (l.girth - 360.0).abs() < 1e-2));
    }

    #[test]
    fn hull_perimeter_ignores_dents() {
        let dented = [v2(0.0, 0.0), v2(10.0, 0.0), v2(10.0, 10.0), v2(5.0, 2.0), v2(0.0, 10.0)];
        assert!((hull_perimeter(&dented) - 40.0).abs() < 1e-4);
    }

    #[test]
    fn things_that_are_not_bodies_are_refused_with_a_reason() {
        let s = cuboid(v3(-100.0, 0.0, -50.0), v3(100.0, 1700.0, 50.0));
        assert!(matches!(scan(&s), Err(ScanError::NotABody(_))));
        let tiny = cuboid(v3(-1.0, 0.0, -1.0), v3(1.0, 17.0, 1.0));
        let e = scan(&tiny).unwrap_err();
        assert!(e.to_string().contains("units"), "{e}");
    }
}
