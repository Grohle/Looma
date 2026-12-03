//! A tape measure for any surface: round it, along it and straight through it.
//!
//! Lengths are taken in two ways, as a person does: along the skin, into every hollow, or taut,
//! touching only what sticks out.

use crate::body::closest_on_triangle;
use crate::cloth::Cloth;
use crate::surface::{hull_perimeter, Surface};
use cc_core::math::{v2, Vec2, Vec3};
use std::collections::BinaryHeap;

/// A surface to measure on. Sewn points of a garment are one point here, half way between the two.
#[derive(Clone, Debug, Default)]
pub struct Skin {
    pub points: Vec<Vec3>,
    /// One for each triangle of the mesh it came from, in its order; joined points may leave one empty.
    pub triangles: Vec<[u32; 3]>,
}

/// A point on a surface: a triangle and the weights of its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub triangle: u32,
    pub weights: [f32; 3],
}

/// Where a plane cuts a surface.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub points: Vec<Vec3>,
    pub closed: bool,
}

impl Chain {
    /// Along the surface.
    pub fn length(&self) -> f32 {
        let open: f32 = self.points.windows(2).map(|w| w[0].distance(w[1])).sum();
        match (self.closed, self.points.first(), self.points.last()) {
            (true, Some(a), Some(b)) => open + a.distance(*b),
            _ => open,
        }
    }

    /// Of a tape pulled tight round a closed curve.
    pub fn taut(&self, normal: Vec3) -> Option<f32> {
        if !self.closed {
            return None;
        }
        let (u, v) = across(normal);
        let flat: Vec<Vec2> = self.points.iter().map(|p| v2(p.dot(u), p.dot(v))).collect();
        Some(hull_perimeter(&flat))
    }

    fn nearest(&self, p: Vec3) -> f32 {
        let n = self.points.len();
        let sides = if self.closed { n } else { n.saturating_sub(1) };
        (0..sides)
            .map(|i| {
                let (a, b) = (self.points[i], self.points[(i + 1) % n]);
                let t = ((p - a).dot(b - a) / (b - a).length_sq().max(1e-9)).clamp(0.0, 1.0);
                p.distance(a.lerp(b, t))
            })
            .fold(f32::INFINITY, f32::min)
    }
}

/// Two directions that make a frame with `n`.
fn across(n: Vec3) -> (Vec3, Vec3) {
    let n = n.normalized();
    let u = if n.y.abs() < 0.9 { Vec3::Y.cross(n) } else { n.cross(Vec3::X) }.normalized();
    (u, n.cross(u))
}

/// Points placed on every edge between its ends, for the search along the surface.
const STEPS: usize = 3;

impl Skin {
    pub fn of_body(surface: &Surface) -> Skin {
        Skin { points: surface.positions.clone(), triangles: surface.triangles.clone() }
    }

    /// The garment as one surface: its pieces joined along the seams that have closed.
    pub fn of_cloth(cloth: &Cloth) -> Skin {
        let mut points = cloth.positions_mm();
        let mut root: Vec<u32> = (0..points.len() as u32).collect();
        fn find(root: &mut [u32], mut i: u32) -> u32 {
            while root[i as usize] != i {
                root[i as usize] = root[root[i as usize] as usize];
                i = root[i as usize];
            }
            i
        }
        for &(a, b) in cloth.seams() {
            if points[a as usize].distance(points[b as usize]) < 5.0 {
                let (a, b) = (find(&mut root, a), find(&mut root, b));
                root[a.max(b) as usize] = a.min(b);
            }
        }
        let mut sum = vec![(Vec3::ZERO, 0.0f32); points.len()];
        let roots: Vec<u32> = (0..points.len() as u32).map(|i| find(&mut root, i)).collect();
        for (i, &r) in roots.iter().enumerate() {
            sum[r as usize].0 += points[i];
            sum[r as usize].1 += 1.0;
        }
        for (i, &r) in roots.iter().enumerate() {
            points[i] = sum[r as usize].0 / sum[r as usize].1;
        }
        let triangles = cloth.triangles.iter().map(|t| t.map(|i| roots[i as usize])).collect();
        Skin { points, triangles }
    }

    fn corners(&self, t: usize) -> [Vec3; 3] {
        self.triangles[t].map(|i| self.points[i as usize])
    }

    pub fn at(&self, spot: Spot) -> Option<Vec3> {
        let t = self.triangles.get(spot.triangle as usize)?;
        Some((0..3).fold(Vec3::ZERO, |p, c| p + self.points[t[c] as usize] * spot.weights[c]))
    }

    /// Which way the surface faces at a spot.
    pub fn normal(&self, spot: Spot) -> Vec3 {
        match self.triangles.get(spot.triangle as usize) {
            Some(_) => {
                let [a, b, c] = self.corners(spot.triangle as usize);
                (b - a).cross(c - a).normalized()
            }
            None => Vec3::ZERO,
        }
    }

    /// A place of the surface as a spot of one of its triangles.
    pub fn spot(&self, t: usize, p: Vec3) -> Spot {
        let [a, b, c] = self.corners(t);
        let n = (b - a).cross(c - a);
        let all = n.length_sq().max(1e-12);
        let (u, v) = ((c - b).cross(p - b).dot(n) / all, (a - c).cross(p - c).dot(n) / all);
        Spot { triangle: t as u32, weights: [u, v, 1.0 - u - v] }
    }

    /// The point of the surface nearest to `p`.
    pub fn nearest(&self, p: Vec3) -> Option<Spot> {
        let mut best = (f32::INFINITY, 0, Vec3::ZERO);
        for t in 0..self.triangles.len() {
            let [a, b, c] = self.corners(t);
            let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
            if p.distance(p.max(lo).min(hi)) >= best.0 {
                continue;
            }
            let q = closest_on_triangle(p, a, b, c);
            if p.distance(q) < best.0 && (b - a).cross(c - a).length_sq() > 1e-9 {
                best = (p.distance(q), t, q);
            }
        }
        best.0.is_finite().then(|| self.spot(best.1, best.2))
    }

    /// Where a ray first meets the surface.
    pub fn hit(&self, origin: Vec3, direction: Vec3) -> Option<(Spot, Vec3, f32)> {
        let d = direction.normalized();
        let mut best: Option<(f32, usize)> = None;
        for t in 0..self.triangles.len() {
            let [a, b, c] = self.corners(t);
            let (e1, e2) = (b - a, c - a);
            let h = d.cross(e2);
            let det = e1.dot(h);
            if det.abs() < 1e-9 {
                continue;
            }
            let s = origin - a;
            let q = s.cross(e1);
            let (u, v, far) = (s.dot(h) / det, d.dot(q) / det, e2.dot(q) / det);
            if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far > 1e-3 && best.is_none_or(|(n, _)| far < n) {
                best = Some((far, t));
            }
        }
        let (far, t) = best?;
        let p = origin + d * far;
        Some((self.spot(t, p), p, far))
    }

    /// The curves where a plane cuts the surface.
    pub fn cut(&self, through: Vec3, normal: Vec3) -> Vec<Chain> {
        let n = normal.normalized();
        // A point exactly on the plane counts as above it: every crossing is inside an edge.
        let high: Vec<f32> = self.points.iter().map(|p| (*p - through).dot(n)).collect();
        let mut ends: Vec<((u32, u32), u32)> = Vec::new();
        let mut segments: Vec<[(u32, u32); 2]> = Vec::new();
        for t in &self.triangles {
            let mut cross = [(0, 0); 2];
            let mut k = 0;
            for c in 0..3 {
                let (a, b) = (t[c], t[(c + 1) % 3]);
                if a != b && (high[a as usize] >= 0.0) != (high[b as usize] >= 0.0) && k < 2 {
                    cross[k] = (a.min(b), a.max(b));
                    k += 1;
                }
            }
            if k == 2 && cross[0] != cross[1] {
                ends.extend(cross.map(|e| (e, segments.len() as u32)));
                segments.push(cross);
            }
        }
        ends.sort_unstable();
        let others = |edge: (u32, u32)| {
            let start = ends.partition_point(|e| e.0 < edge);
            ends[start..].iter().take_while(move |e| e.0 == edge).map(|e| e.1)
        };
        let point = |(a, b): (u32, u32)| {
            let (ha, hb) = (high[a as usize], high[b as usize]);
            self.points[a as usize].lerp(self.points[b as usize], (ha / (ha - hb)).clamp(0.0, 1.0))
        };
        let mut used = vec![false; segments.len()];
        let mut chains = Vec::new();
        // Curves that end at the edge of the cloth first, from that end; what is left is closed.
        let loose = (0..segments.len()).flat_map(|s| [(s, 0), (s, 1)]);
        let starts: Vec<(usize, usize)> = loose
            .filter(|&(s, e)| others(segments[s][e]).count() == 1)
            .chain((0..segments.len()).map(|s| (s, 0)))
            .collect();
        for (start, from) in starts {
            if used[start] {
                continue;
            }
            let first = segments[start][from];
            let (mut s, mut edge) = (start, first);
            let mut points = vec![point(first)];
            let closed = loop {
                used[s] = true;
                edge = if segments[s][0] == edge { segments[s][1] } else { segments[s][0] };
                if edge == first {
                    break true;
                }
                points.push(point(edge));
                match others(edge).find(|&o| !used[o as usize]) {
                    Some(next) => s = next as usize,
                    None => break false,
                }
            };
            chains.push(Chain { points, closed });
        }
        chains
    }

    /// The ring a plane cuts that passes nearest to a point.
    pub fn ring(&self, through: Vec3, normal: Vec3) -> Option<Chain> {
        self.cut(through, normal)
            .into_iter()
            .filter(|c| c.points.len() >= 3)
            .min_by(|a, b| a.nearest(through).total_cmp(&b.nearest(through)))
    }

    /// The ring a plane cuts that goes round a point inside the body.
    pub fn around(&self, inside: Vec3, normal: Vec3) -> Option<Chain> {
        let (u, v) = across(normal);
        let flat = |p: Vec3| v2(p.dot(u), p.dot(v));
        self.cut(inside, normal).into_iter().find(|c| {
            let line: Vec<Vec2> = c.points.iter().map(|&p| flat(p)).collect();
            c.closed && cc_core::geom::point_in_polygon(flat(inside), &line)
        })
    }

    /// The shortest way along the surface from one spot to another, or nothing when the two are on
    /// parts that do not touch.
    pub fn path(&self, from: Spot, to: Spot) -> Option<Vec<Vec3>> {
        let (a, b) = (self.at(from)?, self.at(to)?);
        if from.triangle == to.triangle {
            return Some(vec![a, b]);
        }
        let n = self.points.len();
        let whole = |t: &[u32; 3]| t[0] != t[1] && t[1] != t[2] && t[2] != t[0];
        let mut edges: Vec<(u32, u32)> = self
            .triangles
            .iter()
            .filter(|t| whole(t))
            .flat_map(|t| (0..3).map(|c| (t[c].min(t[(c + 1) % 3]), t[c].max(t[(c + 1) % 3]))))
            .collect();
        edges.sort_unstable();
        edges.dedup();
        let index = |a: u32, b: u32| edges.binary_search(&(a.min(b), a.max(b))).unwrap_or(0);
        // The triangles round every corner: those of an edge are the ones its two ends share.
        let mut around: Vec<(u32, u32)> = Vec::with_capacity(self.triangles.len() * 3);
        for (k, t) in self.triangles.iter().enumerate().filter(|(_, t)| whole(t)) {
            around.extend(t.map(|i| (i, k as u32)));
        }
        around.sort_unstable();
        let of_corner = |i: u32| {
            let start = around.partition_point(|e| e.0 < i);
            around[start..].iter().take_while(move |e| e.0 == i).map(|e| e.1)
        };
        // Nodes: the corners, then `STEPS` on each edge, then the two ends.
        let (start, goal) = (n + edges.len() * STEPS, n + edges.len() * STEPS + 1);
        let place = |node: usize| -> Vec3 {
            if node < n {
                self.points[node]
            } else if node == start {
                a
            } else if node == goal {
                b
            } else {
                let (e, k) = ((node - n) / STEPS, (node - n) % STEPS);
                let t = (k + 1) as f32 / (STEPS + 1) as f32;
                self.points[edges[e].0 as usize].lerp(self.points[edges[e].1 as usize], t)
            }
        };
        let of_triangle = |t: u32| -> [usize; 3 + 3 * STEPS] {
            let t = self.triangles[t as usize];
            let mut out = [0; 3 + 3 * STEPS];
            for c in 0..3 {
                out[c] = t[c] as usize;
                let e = index(t[c], t[(c + 1) % 3]);
                for k in 0..STEPS {
                    out[3 + c * STEPS + k] = n + e * STEPS + k;
                }
            }
            out
        };
        let mut best = vec![f32::INFINITY; goal + 1];
        let mut back = vec![u32::MAX; goal + 1];
        // Ordered by the bits of the distance: positive floats sort as integers do.
        let mut open = BinaryHeap::new();
        let key = |d: f32, node: usize| (std::cmp::Reverse(d.to_bits()), node as u32);
        best[start] = 0.0;
        open.push(key(a.distance(b), start));
        while let Some((std::cmp::Reverse(bits), node)) = open.pop() {
            let node = node as usize;
            if node == goal {
                break;
            }
            let here = place(node);
            if f32::from_bits(bits) > best[node] + here.distance(b) + 1e-3 {
                continue;
            }
            let mut faces: Vec<u32> = Vec::new();
            if node == start {
                faces.push(from.triangle);
            } else if node < n {
                faces.extend(of_corner(node as u32));
            } else {
                let (u, v) = edges[(node - n) / STEPS];
                faces.extend(of_corner(u).filter(|&t| self.triangles[t as usize].contains(&v)));
            }
            for face in faces {
                let mut reach = |next: usize| {
                    let d = best[node] + here.distance(place(next));
                    if d < best[next] - 1e-5 {
                        best[next] = d;
                        back[next] = node as u32;
                        open.push(key(d + place(next).distance(b), next));
                    }
                };
                of_triangle(face).into_iter().for_each(&mut reach);
                if face == to.triangle {
                    reach(goal);
                }
            }
        }
        if !best[goal].is_finite() {
            return None;
        }
        let mut nodes = vec![goal];
        while let Some(&last) = nodes.last().filter(|&&l| l != start) {
            nodes.push(back[last] as usize);
        }
        nodes.reverse();
        let mut path: Vec<Vec3> = nodes.iter().map(|&k| place(k)).collect();
        // The nodes were only places to try: each crossing now slides along its edge until the way
        // is as short as it gets.
        for _ in 0..24 {
            for k in 1..path.len() - 1 {
                if nodes[k] < n {
                    continue;
                }
                let e = edges[(nodes[k] - n) / STEPS];
                let (p, q) = (self.points[e.0 as usize], self.points[e.1 as usize]);
                let d = (q - p).normalized();
                let side = |x: Vec3| {
                    let along = (x - p).dot(d);
                    (along, (x - p - d * along).length())
                };
                // Unfolded flat, the shortest way crosses where the two heights share the length.
                let ((u, hu), (v, hv)) = (side(path[k - 1]), side(path[k + 1]));
                if hu + hv > 1e-6 {
                    let t = (u * hv + v * hu) / (hu + hv);
                    path[k] = p + d * t.clamp(0.0, (q - p).length());
                }
            }
        }
        Some(path)
    }

    /// The length of a tape pulled taut over a way along the surface: it bridges the hollows.
    pub fn taut(&self, path: &[Vec3], facing: Vec3) -> f32 {
        let (Some(&a), Some(&b)) = (path.first(), path.last()) else { return 0.0 };
        let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
        let chord = b - a;
        let x = chord.normalized();
        let out = (facing - x * facing.dot(x)).normalized();
        if x == Vec3::ZERO || out == Vec3::ZERO {
            return length;
        }
        // The outer side of the hull between the two ends, seen from the side.
        let end = chord.length();
        let mut hull: Vec<Vec2> = vec![v2(0.0, 0.0)];
        for p in path[1..].iter().map(|p| v2((*p - a).dot(x), (*p - a).dot(out))) {
            if p.x < hull.last().map_or(0.0, |h| h.x) - 1.0 || p.x > end + 1.0 {
                // The way doubles back: it is wrapped round, and there is no bridging it from here.
                return length;
            }
            while hull.len() >= 2 {
                let (g, h) = (hull[hull.len() - 2], hull[hull.len() - 1]);
                if (h - g).cross(p - h) < 0.0 {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        hull.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>().clamp(end, length.max(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::v3;

    /// The side of a cylinder, open at both ends, with a ridge of triangles of uneven size.
    fn tube(radius: f32, height: f32, sides: u32, rows: u32) -> Skin {
        let mut skin = Skin::default();
        for r in 0..=rows {
            for k in 0..sides {
                let a = k as f32 / sides as f32 * std::f32::consts::TAU;
                skin.points.push(v3(radius * a.sin(), height * r as f32 / rows as f32, radius * a.cos()));
            }
        }
        for r in 0..rows {
            for k in 0..sides {
                let (a, b) = (r * sides + k, r * sides + (k + 1) % sides);
                skin.triangles.extend([[a, b, b + sides], [a, b + sides, a + sides]]);
            }
        }
        skin
    }

    #[test]
    fn a_ring_round_a_cylinder_level_and_tilted() {
        let skin = tube(100.0, 400.0, 180, 9);
        let ring = skin.ring(v3(0.0, 150.0, 100.0), Vec3::Y).unwrap();
        assert!(ring.closed);
        let round = std::f32::consts::TAU * 100.0;
        assert!((ring.length() - round).abs() < 0.2 && (ring.taut(Vec3::Y).unwrap() - round).abs() < 0.2);
        // Tilted by 45 degrees the cut is an ellipse of half axes 100 and 141.4.
        let tilted = skin.ring(v3(100.0, 200.0, 0.0), v3(0.0, 1.0, 1.0)).unwrap();
        let ellipse = cc_core::geom::ellipse_circumference(100.0, 141.421);
        assert!((tilted.length() - ellipse).abs() < 1.0, "{} for {ellipse}", tilted.length());
        // Cut along its length it is two open lines as long as it is tall.
        let lines = skin.cut(v3(0.3, 0.0, 0.0), Vec3::X);
        assert_eq!(lines.len(), 2);
        assert!(lines
            .iter()
            .all(|l| !l.closed && (l.length() - 400.0).abs() < 0.1 && l.taut(Vec3::X).is_none()));
    }

    #[test]
    fn the_way_along_a_cylinder_is_a_helix() {
        let skin = tube(100.0, 400.0, 72, 11);
        let at = |angle: f32, y: f32| {
            let a = angle.to_radians();
            skin.nearest(v3(100.0 * a.sin(), y, 100.0 * a.cos())).unwrap()
        };
        for (angle, rise) in [(90.0f32, 0.0), (90.0, 200.0), (150.0, 330.0), (3.0, 350.0)] {
            let (a, b) = (at(0.0, 20.0), at(angle, 20.0 + rise));
            let path = skin.path(a, b).unwrap();
            let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
            let helix = (angle.to_radians() * 100.0).hypot(rise);
            assert!((length / helix - 1.0).abs() < 0.004, "{length} for {helix}");
        }
    }

    #[test]
    fn a_taut_tape_bridges_a_hollow() {
        // A strip with a V-shaped dip 60 across and 40 deep in the middle of 200.
        let xs = [0.0, 70.0, 100.0, 130.0, 200.0];
        let mut skin = Skin::default();
        for x in xs {
            let z = if x == 100.0 { -40.0 } else { 0.0 };
            skin.points.extend([v3(x, 0.0, z), v3(x, 50.0, z)]);
        }
        for k in 0..4u32 {
            let a = k * 2;
            skin.triangles.extend([[a, a + 2, a + 3], [a, a + 3, a + 1]]);
        }
        let (a, b) = (skin.nearest(v3(0.0, 25.0, 5.0)).unwrap(), skin.nearest(v3(200.0, 25.0, 5.0)).unwrap());
        let path = skin.path(a, b).unwrap();
        let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
        assert!((length - 240.0).abs() < 0.5, "along the skin {length}");
        assert!((skin.taut(&path, Vec3::Z) - 200.0).abs() < 0.1);
        // Seen from behind the dip is a ridge 40 high, and the tape goes straight over its top.
        assert!((skin.taut(&path, -Vec3::Z) - 2.0 * 100f32.hypot(40.0)).abs() < 0.5);
        assert!((skin.normal(a) - Vec3::Z).length() < 1e-5);
        let (_, p, far) = skin.hit(v3(20.0, 10.0, 90.0), -Vec3::Z).unwrap();
        assert!((far - 90.0).abs() < 1e-3 && p.z.abs() < 1e-3);
    }

    #[test]
    fn two_parts_that_do_not_touch_have_no_way_between_them() {
        let mut skin = tube(50.0, 100.0, 12, 1);
        let other = tube(50.0, 100.0, 12, 1);
        let base = skin.points.len() as u32;
        skin.points.extend(other.points.iter().map(|p| *p + v3(300.0, 0.0, 0.0)));
        skin.triangles.extend(other.triangles.iter().map(|t| t.map(|i| i + base)));
        let (a, b) =
            (skin.nearest(v3(0.0, 50.0, 60.0)).unwrap(), skin.nearest(v3(300.0, 50.0, 60.0)).unwrap());
        assert!(skin.path(a, b).is_none());
    }
}
