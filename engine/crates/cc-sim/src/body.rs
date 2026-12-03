//! The body the cloth is fitted on: a surface to draw, and a grid of distances to it that the
//! cloth collides with.
//!
//! The grid is made from the surface itself, so what is seen is what the cloth rests on,
//! whether the body is the built-in mannequin or one imported from a file.

use crate::human;
use crate::pose::{self, Joints, Rig, Skeleton, Stance};
pub use crate::surface::Landmarks;
use crate::surface::{scan, settle_on_floor, Surface};
use cc_core::doc::{Avatar, Body, Placement};
use cc_core::figure::{Pose, DETAIL_COUNT};
use cc_core::math::{v3, Frame, Vec3};
use std::sync::Arc;

/// Distances are exact within this many cells of the surface; further away the grid only knows
/// "far outside" or "deep inside", which is all a collision needs.
const BAND_CELLS: f32 = 3.0;

/// How far points are from a body's skin, sampled on a regular grid: negative inside.
#[derive(Clone, Debug)]
pub struct BodyGrid {
    pub origin: Vec3,
    pub cell: f32,
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    /// Millimetres at the grid's corners, x fastest, then y, then z.
    pub d: Vec<f32>,
    pub landmarks: Landmarks,
}

/// A body ready to be dressed.
#[derive(Clone, Debug)]
pub struct BodyModel {
    pub surface: Surface,
    pub grid: BodyGrid,
}

/// A body standing by itself, before any pose: what takes time to shape, kept while only its pose
/// changes.
#[derive(Clone, Debug)]
pub struct Standing {
    pub surface: Surface,
    pub landmarks: Landmarks,
    /// Where its skeleton is; a body brought from a file has none until it is given one.
    pub joints: Option<Joints>,
    /// The skeleton a body brought from a file was given, with how its own skin follows it; the
    /// built-in mannequin's is `human::rig`.
    pub own: Option<Arc<Rig>>,
}

impl Standing {
    /// The avatar's body: the one it brought from a file if it has one, otherwise the built-in
    /// mannequin shaped to its measurements.
    pub fn build(avatar: &Avatar) -> Standing {
        match &avatar.custom {
            Some(mesh) => {
                let mut surface = Surface::new(mesh.positions.clone(), mesh.triangles.clone());
                // A body given a skeleton stands as the skeleton does, which is where it was put.
                if avatar.figure.rig.is_none() {
                    settle_on_floor(&mut surface);
                }
                // An imported body was scanned when it was brought in; should that ever fail
                // here, proportions stand in so the garment can still be opened.
                let landmarks =
                    scan(&surface).unwrap_or_else(|_| human::fallback_landmarks(surface.bounds().1.y));
                match &avatar.figure.rig {
                    Some(rig) if rig.weights.len() == surface.positions.len() => {
                        let h = human::rig();
                        let own = Rig {
                            bones: h.bones.clone(),
                            marks: h.marks.clone(),
                            weights: rig.weights.clone(),
                        };
                        Standing {
                            surface,
                            landmarks,
                            joints: Some(rig.joints.clone()),
                            own: Some(Arc::new(own)),
                        }
                    }
                    _ => Standing { surface, landmarks, joints: None, own: None },
                }
            }
            None => {
                let (surface, landmarks, joints) = human::build_whole(avatar);
                Standing { surface, landmarks, joints: Some(joints), own: None }
            }
        }
    }

    /// The skeleton's bones and how the skin follows them.
    pub fn rig(&self) -> &Rig {
        self.own.as_deref().unwrap_or_else(|| human::rig())
    }

    /// Its skeleton, if it has one.
    pub fn skeleton(&self) -> Option<Skeleton<'_>> {
        self.joints.as_ref().map(|joints| Skeleton::new(self.rig(), joints))
    }

    /// Where its bones are in a pose, standing on the floor.
    pub fn stance(&self, pose: &Pose) -> Option<Stance> {
        let joints = self.joints.as_ref()?;
        Some(pose::pose_body(self.rig(), joints, &self.surface, &self.landmarks, pose).stance)
    }

    /// Where a piece placed round the body goes when its pose changes.
    pub fn carry_placement(&self, from: &Stance, to: &Stance, placement: &Placement) -> Placement {
        match &self.joints {
            Some(joints) => pose::carry_placement(self.rig(), joints, from, to, placement),
            None => *placement,
        }
    }

    /// What takes one of the arrangement's volumes from the body standing by itself to a pose.
    pub fn volume_frame(&self, key: &str, pose: &Pose) -> Frame {
        match (&self.joints, self.stance(pose)) {
            (Some(joints), Some(stance)) if !pose.is_standing() => {
                pose::volume_frame(self.rig(), joints, &stance, key)
            }
            _ => Frame::IDENTITY,
        }
    }

    /// What a tape reads for each of `cc_core::figure::DETAILS`: only on the built-in mannequin, whose
    /// skin the tapes know their way on.
    pub fn tapes(&self, body: Body) -> Option<[f32; DETAIL_COUNT]> {
        match (&self.joints, &self.own) {
            (Some(joints), None) => Some(human::tapes(body, &self.surface, joints)),
            _ => None,
        }
    }

    /// The body in a pose, and where its landmarks are then. One without a skeleton stays as it is.
    pub fn posed(&self, pose: &Pose) -> (Surface, Landmarks) {
        match &self.joints {
            Some(joints) => {
                let p = pose::pose_body(self.rig(), joints, &self.surface, &self.landmarks, pose);
                (p.surface, p.landmarks)
            }
            None => (self.surface.clone(), self.landmarks),
        }
    }
}

impl BodyModel {
    pub fn build(avatar: &Avatar, cell: f32) -> BodyModel {
        let (surface, landmarks) = Standing::build(avatar).posed(&avatar.figure.pose);
        let grid = BodyGrid::from_surface(&surface, landmarks, cell);
        BodyModel { surface, grid }
    }
}

/// The closest point to `p` on the triangle `a b c`.
pub(crate) fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    // Walk the regions of the triangle's plane: nearest to a corner, to an edge, or inside.
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-20 {
        return a;
    }
    a + ab * (vb / denom) + ac * (vc / denom)
}

impl BodyGrid {
    /// A grid of no body: everywhere is far from it.
    pub fn empty(landmarks: Landmarks) -> BodyGrid {
        BodyGrid { origin: Vec3::ZERO, cell: 1.0, nx: 0, ny: 0, nz: 0, d: Vec::new(), landmarks }
    }

    pub fn from_surface(surface: &Surface, landmarks: Landmarks, cell: f32) -> BodyGrid {
        BodyGrid::with_band(surface, landmarks, cell, BAND_CELLS)
    }

    /// A grid whose distances are exact only within `band` cells of the skin: while a body moves, its
    /// grid is made again at every frame, and the cloth is never far from it.
    pub fn with_band(surface: &Surface, landmarks: Landmarks, cell: f32, band: f32) -> BodyGrid {
        let cell = cell.clamp(4.0, 40.0);
        let band = band * cell;
        let (lo, hi) = surface.bounds();
        let pad = band + cell;
        let origin = lo - v3(pad, pad, pad);
        let size = hi - lo + v3(pad, pad, pad) * 2.0;
        let nx = (size.x / cell).ceil() as usize + 1;
        let ny = (size.y / cell).ceil() as usize + 1;
        let nz = (size.z / cell).ceil() as usize + 1;
        let at = |i: usize, j: usize, k: usize| i + nx * (j + ny * k);
        let corner = |i: usize, j: usize, k: usize| origin + v3(i as f32, j as f32, k as f32) * cell;
        let index = |v: f32, o: f32, n: usize| (((v - o) / cell).floor().max(0.0) as usize).min(n - 1);

        // Distance, without its sign: each triangle writes to the corners within the band of it.
        let mut d = vec![band; nx * ny * nz];
        for t in &surface.triangles {
            let (a, b, c) = (
                surface.positions[t[0] as usize],
                surface.positions[t[1] as usize],
                surface.positions[t[2] as usize],
            );
            let reach = v3(band, band, band);
            // No point of the triangle is further from its middle than this; the margin is for the
            // rounding of the last bits, so that skipping never changes a distance.
            let middle = (a + b + c) / 3.0;
            let radius = middle.distance(a).max(middle.distance(b)).max(middle.distance(c)) + 0.01;
            let (tlo, thi) = (a.min(b).min(c) - reach, a.max(b).max(c) + reach);
            let (i0, j0, k0) =
                (index(tlo.x, origin.x, nx), index(tlo.y, origin.y, ny), index(tlo.z, origin.z, nz));
            let (i1, j1, k1) = (
                index(thi.x + cell, origin.x, nx),
                index(thi.y + cell, origin.y, ny),
                index(thi.z + cell, origin.z, nz),
            );
            let far = (band + radius) * (band + radius);
            for k in k0..=k1 {
                for j in j0..=j1 {
                    let row = corner(0, j, k) - middle;
                    let off = row.y * row.y + row.z * row.z;
                    if off > far {
                        continue;
                    }
                    for i in i0..=i1 {
                        let x = row.x + i as f32 * cell;
                        let slot = &mut d[at(i, j, k)];
                        if x * x + off > (*slot + radius) * (*slot + radius) {
                            continue;
                        }
                        let p = corner(i, j, k);
                        let dist = p.distance(closest_on_triangle(p, a, b, c));
                        if dist < *slot {
                            *slot = dist;
                        }
                    }
                }
            }
        }

        // Inside or outside: a line through the body enters and leaves it in turn, so a corner
        // is inside when an odd number of crossings lie before it. Three lines, one along each
        // axis, vote: a small hole in the surface misleads one line but rarely two.
        let mut votes = vec![0u8; nx * ny * nz];
        // The lines pass a hair off the grid's own lines, so they never run exactly through an
        // edge or a corner of a triangle.
        let nudge = [cell * 0.017_31, cell * 0.029_37];
        let n = [nx, ny, nz];
        let o = [origin.x, origin.y, origin.z];
        let get = |p: Vec3, a: usize| [p.x, p.y, p.z][a] as f64;
        for (u, v, w) in [(0usize, 1usize, 2usize), (1, 2, 0), (2, 0, 1)] {
            // `u` and `v` are the two axes across the line, `w` the axis along it.
            let step = cell as f64;
            let (ou, ov) = ((o[u] + nudge[0]) as f64, (o[v] + nudge[1]) as f64);
            let mut hits: Vec<(u32, f32)> = Vec::new();
            for t in &surface.triangles {
                let p = [
                    surface.positions[t[0] as usize],
                    surface.positions[t[1] as usize],
                    surface.positions[t[2] as usize],
                ];
                let (pu, pv, pw) = (p.map(|q| get(q, u)), p.map(|q| get(q, v)), p.map(|q| get(q, w)));
                let area = (pu[1] - pu[0]) * (pv[2] - pv[0]) - (pu[2] - pu[0]) * (pv[1] - pv[0]);
                if area.abs() < 1e-9 {
                    continue;
                }
                let span = |c: &[f64; 3]| (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
                let ((lo_u, hi_u), (lo_v, hi_v)) = (span(&pu), span(&pv));
                let first = |lo: f64, origin: f64| ((lo - origin) / step).ceil().max(0.0) as usize;
                let mut a = first(lo_u, ou);
                while a < n[u] && ou + a as f64 * step <= hi_u {
                    let su = ou + a as f64 * step;
                    let mut b = first(lo_v, ov);
                    while b < n[v] && ov + b as f64 * step <= hi_v {
                        let sv = ov + b as f64 * step;
                        // Barycentric weights of the line's foot in the triangle's shadow.
                        let w1 = ((su - pu[0]) * (pv[2] - pv[0]) - (pu[2] - pu[0]) * (sv - pv[0])) / area;
                        let w2 = ((pu[1] - pu[0]) * (sv - pv[0]) - (su - pu[0]) * (pv[1] - pv[0])) / area;
                        if w1 >= 0.0 && w2 >= 0.0 && w1 + w2 <= 1.0 {
                            let along = pw[0] + (pw[1] - pw[0]) * w1 + (pw[2] - pw[0]) * w2;
                            hits.push(((a + n[u] * b) as u32, along as f32));
                        }
                        b += 1;
                    }
                    a += 1;
                }
            }
            hits.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
            let mut h = 0;
            while h < hits.len() {
                let column = hits[h].0;
                let end = h + hits[h..].iter().take_while(|x| x.0 == column).count();
                let (a, b) = (column as usize % n[u], column as usize / n[u]);
                let mut crossed = h;
                for c in 0..n[w] {
                    let pos = o[w] + c as f32 * cell;
                    while crossed < end && hits[crossed].1 < pos {
                        crossed += 1;
                    }
                    if (crossed - h) % 2 == 1 {
                        let mut ijk = [0usize; 3];
                        ijk[u] = a;
                        ijk[v] = b;
                        ijk[w] = c;
                        votes[at(ijk[0], ijk[1], ijk[2])] += 1;
                    }
                }
                h = end;
            }
        }
        for (dist, vote) in d.iter_mut().zip(&votes) {
            if *vote >= 2 {
                *dist = -*dist;
            }
        }
        BodyGrid { origin, cell, nx, ny, nz, d, landmarks }
    }

    fn at(&self, i: usize, j: usize, k: usize) -> f32 {
        self.d[i + self.nx * (j + self.ny * k)]
    }

    /// The cell containing `p` and the position inside it, or `None` outside the grid.
    fn locate(&self, p: Vec3) -> Option<(usize, usize, usize, Vec3)> {
        let q = (p - self.origin) / self.cell;
        if !(q.x >= 0.0 && q.y >= 0.0 && q.z >= 0.0) {
            return None;
        }
        let (i, j, k) = (q.x as usize, q.y as usize, q.z as usize);
        if i + 1 >= self.nx || j + 1 >= self.ny || k + 1 >= self.nz {
            return None;
        }
        Some((i, j, k, v3(q.x - i as f32, q.y - j as f32, q.z - k as f32)))
    }

    /// Distance from `p` to the skin; far from the body (outside the grid) a large distance.
    pub fn distance(&self, p: Vec3) -> f32 {
        let Some((i, j, k, f)) = self.locate(p) else {
            return 1.0e4;
        };
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let x00 = lerp(self.at(i, j, k), self.at(i + 1, j, k), f.x);
        let x10 = lerp(self.at(i, j + 1, k), self.at(i + 1, j + 1, k), f.x);
        let x01 = lerp(self.at(i, j, k + 1), self.at(i + 1, j, k + 1), f.x);
        let x11 = lerp(self.at(i, j + 1, k + 1), self.at(i + 1, j + 1, k + 1), f.x);
        lerp(lerp(x00, x10, f.y), lerp(x01, x11, f.y), f.z)
    }

    /// Unit direction pointing away from the skin at `p`.
    pub fn normal(&self, p: Vec3) -> Vec3 {
        let e = self.cell * 0.5;
        let g = v3(
            self.distance(p + v3(e, 0.0, 0.0)) - self.distance(p - v3(e, 0.0, 0.0)),
            self.distance(p + v3(0.0, e, 0.0)) - self.distance(p - v3(0.0, e, 0.0)),
            self.distance(p + v3(0.0, 0.0, e)) - self.distance(p - v3(0.0, 0.0, e)),
        );
        let n = g.normalized();
        if n == Vec3::ZERO {
            Vec3::Y
        } else {
            n
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_point_is_never_further_than_a_corner() {
        let (a, b, c) = (v3(0.0, 0.0, 0.0), v3(10.0, 0.0, 0.0), v3(0.0, 10.0, 0.0));
        // Above the inside: straight down. Beyond an edge: on the edge. Beyond a corner: the corner.
        assert_eq!(closest_on_triangle(v3(2.0, 3.0, 7.0), a, b, c), v3(2.0, 3.0, 0.0));
        assert_eq!(closest_on_triangle(v3(5.0, -4.0, 1.0), a, b, c), v3(5.0, 0.0, 0.0));
        assert_eq!(closest_on_triangle(v3(-3.0, -3.0, 0.0), a, b, c), a);
        assert_eq!(closest_on_triangle(v3(20.0, -1.0, 0.0), a, b, c), b);
        let on_slope = closest_on_triangle(v3(8.0, 8.0, 0.0), a, b, c);
        assert!((on_slope - v3(5.0, 5.0, 0.0)).length() < 1e-5);
    }

    fn sphere(radius: f32, centre: Vec3) -> Surface {
        let (rings, around) = (24usize, 36usize);
        let mut positions = Vec::new();
        for r in 0..=rings {
            let lat = std::f32::consts::PI * r as f32 / rings as f32;
            for s in 0..around {
                let lon = std::f32::consts::TAU * s as f32 / around as f32;
                positions.push(centre + v3(lat.sin() * lon.cos(), lat.cos(), lat.sin() * lon.sin()) * radius);
            }
        }
        let mut triangles = Vec::new();
        for r in 0..rings {
            for s in 0..around {
                let (a, b) = ((r * around + s) as u32, (r * around + (s + 1) % around) as u32);
                let (c, d) = (a + around as u32, b + around as u32);
                triangles.push([a, b, c]);
                triangles.push([b, d, c]);
            }
        }
        Surface::new(positions, triangles)
    }

    fn any_landmarks() -> Landmarks {
        crate::human::build(&Avatar::preset(Body::Female)).1
    }

    #[test]
    fn the_grid_of_a_sphere_reads_distance_to_it() {
        let centre = v3(0.0, 300.0, 0.0);
        let grid = BodyGrid::from_surface(&sphere(200.0, centre), any_landmarks(), 10.0);
        for (p, want) in [
            (centre + v3(210.0, 0.0, 0.0), 10.0),
            (centre + v3(0.0, 190.0, 0.0), -10.0),
            (centre + v3(0.0, 0.0, -205.0), 5.0),
            (centre + v3(120.0, 120.0, 120.0), 7.8),
        ] {
            let got = grid.distance(p);
            assert!((got - want).abs() < 2.5, "{p:?}: {got} against {want}");
        }
        // Far from the surface only the side is known.
        assert!(grid.distance(centre) < -20.0);
        assert!(grid.distance(centre + v3(260.0, 0.0, 0.0)) > 20.0);
        assert!(grid.distance(v3(5000.0, 0.0, 0.0)) > 1000.0);
        let n = grid.normal(centre + v3(0.0, 203.0, 0.0));
        assert!(n.y > 0.97, "{n:?}");
    }

    #[test]
    fn the_mannequin_is_solid_where_a_body_is() {
        let avatar = Avatar::preset(Body::Female);
        let model = BodyModel::build(&avatar, 12.0);
        let (grid, l) = (&model.grid, model.grid.landmarks);
        assert!(grid.distance(v3(0.0, l.waist_y, 0.0)) < 0.0, "the middle of the waist is inside");
        assert!(grid.distance(v3(0.0, l.bust_y, l.front + 60.0)) > 0.0, "in front of the chest is outside");
        assert!(grid.distance(v3(0.0, l.crotch_y * 0.5, 0.0)) > 0.0, "there is air between the legs");
        assert!(grid.distance(v3(l.leg_top.x, l.crotch_y * 0.6, l.leg_top.z)) < 0.0, "a thigh is solid");
        assert!(grid.distance(v3(0.0, avatar.height + 30.0, 0.0)) > 0.0, "above the head is outside");
        // Every point of the skin reads close to zero.
        let worst =
            model.surface.positions.iter().step_by(37).map(|&p| grid.distance(p).abs()).fold(0.0, f32::max);
        assert!(worst < 6.0, "a skin point reads {worst} mm from the skin");
        // Left and right agree on which side of the skin a point is.
        for p in [v3(150.0, l.bust_y, 60.0), v3(80.0, l.hip_y, -40.0), v3(260.0, l.waist_y, 0.0)] {
            assert_eq!(grid.distance(p) < 0.0, grid.distance(v3(-p.x, p.y, p.z)) < 0.0, "{p:?}");
        }
    }
}
