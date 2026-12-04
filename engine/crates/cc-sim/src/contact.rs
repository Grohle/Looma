//! Cloth against cloth: points kept out of the triangles they are not joined to.
//!
//! At the start of a frame every point is paired with the triangles it could reach in it; at every
//! step each pair is checked and pushed apart to the cloth's thickness. A point stays on the side
//! of a triangle it was on when the step began, so cloth cannot pass through cloth; between pieces
//! of different layers the side is not where the point was but where it belongs: the higher layer
//! outside.
//!
//! Points sewn together are one point here, and a point is never paired with triangles within two
//! sides of it: the cloth's own links keep those apart.
//!
//! What this does not see is two sides crossing with no corner inside the other's triangle. With
//! pieces meshed alike that needs a fold sharper than the mesh can make, and the next step catches
//! one of the corners.

use cc_core::math::Vec3;

/// A point further from a triangle than this many times the reach is never on its wrong side by a
/// layer's fault: it is another part of the garment (the far side of a sleeve).
const LAYER_REACH: f32 = 0.03;
/// The longest way (metres) a point is looked after within a frame.
const MAX_MARGIN: f32 = 0.045;
/// Friction of cloth on cloth.
const FRICTION: f32 = 0.35;
/// Cloth that begins a step already too close, or on its wrong side, is moved out no faster than this,
/// metres per second, and leaves with no speed of its own: it is put right, not shot out.
const EASE_SPEED: f32 = 1.0;
/// How much closer than it began (metres) a step must bring cloth of one layer to its neighbour for the
/// two to count as pressed together.
const PRESSED: f32 = 1e-5;

/// What does not change while the cloth keeps its mesh.
#[derive(Clone, Debug, Default)]
pub struct Contacts {
    /// Point to the lowest point it is sewn to.
    group: Vec<u32>,
    /// For every group, the groups within two sides, sorted (rows of a table, `start` to `start`).
    near_start: Vec<u32>,
    near: Vec<u32>,
    layer: Vec<i32>,
    /// Half the room each point takes, metres.
    half: Vec<f32>,
    layered: bool,
    /// Pairs of this frame: point, triangle.
    pairs: Vec<(u32, u32)>,
    /// Points that buttons and zippers bring together. See `fasten::together`.
    pub fastened: Vec<(u32, u32)>,
}

impl Contacts {
    pub fn new(
        points: usize,
        triangles: &[[u32; 3]],
        seams: &[(u32, u32)],
        layer: Vec<i32>,
        half: Vec<f32>,
    ) -> Contacts {
        let mut group: Vec<u32> = (0..points as u32).collect();
        fn root(group: &mut [u32], mut i: u32) -> u32 {
            while group[i as usize] != i {
                group[i as usize] = group[group[i as usize] as usize];
                i = group[i as usize];
            }
            i
        }
        for &(a, b) in seams {
            let (a, b) = (root(&mut group, a), root(&mut group, b));
            group[a.max(b) as usize] = a.min(b);
        }
        for i in 0..points as u32 {
            group[i as usize] = root(&mut group, i);
        }
        let mut beside: Vec<Vec<u32>> = vec![Vec::new(); points];
        for t in triangles {
            for k in 0..3 {
                let (a, b) = (group[t[k] as usize], group[t[(k + 1) % 3] as usize]);
                beside[a as usize].push(b);
                beside[b as usize].push(a);
            }
        }
        for list in &mut beside {
            list.sort_unstable();
            list.dedup();
        }
        let (mut near_start, mut near) = (vec![0u32], Vec::new());
        for i in 0..points {
            let mut list: Vec<u32> = vec![i as u32];
            for &j in &beside[i] {
                list.push(j);
                list.extend_from_slice(&beside[j as usize]);
            }
            list.sort_unstable();
            list.dedup();
            near.extend_from_slice(&list);
            near_start.push(near.len() as u32);
        }
        let layered = layer.windows(2).any(|w| w[0] != w[1]);
        Contacts { group, near_start, near, layer, half, layered, pairs: Vec::new(), fastened: Vec::new() }
    }

    /// Whether any two pieces are on different layers.
    pub fn layered(&self) -> bool {
        self.layered
    }

    /// Pairs of points that seams bring together, for a simulator that keeps points apart: every
    /// two points whose groups are within two sides of each other and are not of the same piece.
    pub fn sewn_pairs(&self, piece: &[u32]) -> Vec<(u32, u32)> {
        let mut members: Vec<Vec<u32>> = vec![Vec::new(); self.group.len()];
        for (i, &g) in self.group.iter().enumerate() {
            members[g as usize].push(i as u32);
        }
        let mut out = Vec::new();
        for (i, &g) in self.group.iter().enumerate() {
            for &h in self.row(g) {
                for &j in &members[h as usize] {
                    if (i as u32) < j && (piece[i] != piece[j as usize] || g == h) {
                        out.push((i as u32, j));
                    }
                }
            }
        }
        out.extend_from_slice(&self.fastened);
        out.sort_unstable();
        out.dedup();
        out
    }

    fn row(&self, group: u32) -> &[u32] {
        let g = group as usize;
        &self.near[self.near_start[g] as usize..self.near_start[g + 1] as usize]
    }

    /// Finds the pairs that could touch within the coming `time` seconds. `only_layers` leaves out
    /// pairs of the same layer.
    pub fn gather(
        &mut self,
        pos: &[Vec3],
        vel: &[Vec3],
        triangles: &[[u32; 3]],
        time: f32,
        only_layers: bool,
    ) {
        self.pairs.clear();
        if triangles.is_empty() || (only_layers && !self.layered) {
            return;
        }
        let mut pairs = std::mem::take(&mut self.pairs);
        // A lone point flung about must not make everything else slow: the reach is each point's own.
        let reach: Vec<f32> = vel
            .iter()
            .zip(&self.half)
            .map(|(v, h)| (v.length() * time * 1.5).min(MAX_MARGIN) + 2.0 * h + 0.002)
            .collect();
        let mut centre = Vec::with_capacity(triangles.len());
        let mut size = Vec::with_capacity(triangles.len());
        let mut largest = 0.0f32;
        for t in triangles {
            let [a, b, c] = t.map(|i| pos[i as usize]);
            let m = (a + b + c) * (1.0 / 3.0);
            let radius = m.distance(a).max(m.distance(b)).max(m.distance(c));
            let r = radius + t.iter().map(|&i| reach[i as usize]).fold(0.0, f32::max);
            largest = largest.max(r);
            centre.push(m);
            size.push(r);
        }
        let widest = reach.iter().copied().fold(0.0, f32::max);
        let layers = if self.layered { LAYER_REACH } else { 0.0 };
        let cell = (largest + widest.max(layers)).max(1e-4);
        let coord = |p: Vec3| [p.x, p.y, p.z].map(|c| (c / cell).floor() as i32);
        let table = (2 * triangles.len()).next_power_of_two();
        let slot = |c: [i32; 3]| {
            let h = (c[0] as u32).wrapping_mul(73_856_093)
                ^ (c[1] as u32).wrapping_mul(19_349_663)
                ^ (c[2] as u32).wrapping_mul(83_492_791);
            h as usize & (table - 1)
        };
        // Triangles sorted into the slots of a table, in their own order.
        let mut start = vec![0u32; table + 1];
        let slots: Vec<usize> = centre.iter().map(|&m| slot(coord(m))).collect();
        for &s in &slots {
            start[s + 1] += 1;
        }
        for s in 0..table {
            start[s + 1] += start[s];
        }
        let mut fill = start.clone();
        let mut cells = vec![0u32; triangles.len()];
        for (t, &s) in slots.iter().enumerate() {
            cells[fill[s] as usize] = t as u32;
            fill[s] += 1;
        }
        let mut seen: Vec<usize> = Vec::with_capacity(27);
        for (i, &p) in pos.iter().enumerate() {
            let c = coord(p);
            seen.clear();
            for (dx, dy, dz) in
                (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| (x, y, z))))
            {
                let s = slot([c[0] + dx, c[1] + dy, c[2] + dz]);
                if !seen.contains(&s) {
                    seen.push(s);
                }
            }
            let row = self.row(self.group[i]);
            for &s in &seen {
                for &t in &cells[start[s] as usize..start[s + 1] as usize] {
                    let tri = triangles[t as usize];
                    let other_layer = self.layer[tri[0] as usize] != self.layer[i];
                    if only_layers && !other_layer {
                        continue;
                    }
                    let r = size[t as usize] + if other_layer { reach[i].max(LAYER_REACH) } else { reach[i] };
                    if (p - centre[t as usize]).length_sq() >= r * r {
                        continue;
                    }
                    if tri.iter().any(|&j| row.binary_search(&self.group[j as usize]).is_ok()) {
                        continue;
                    }
                    pairs.push((i as u32, t));
                }
            }
        }
        self.pairs = pairs;
    }

    /// Pushes apart the pairs that are too close or have passed each other. `prev` is where the
    /// step, of `dt` seconds, began. `eased` gets how far each point was moved for having begun it
    /// badly, which is not motion: whoever takes the speed from the positions leaves it out.
    pub fn solve(
        &self,
        pos: &mut [Vec3],
        prev: &[Vec3],
        eased: &mut [Vec3],
        inv_mass: &[f32],
        triangles: &[[u32; 3]],
        dt: f32,
    ) {
        for &(p, t) in &self.pairs {
            let p = p as usize;
            let tri = triangles[t as usize].map(|i| i as usize);
            let [a, b, c] = tri.map(|i| pos[i]);
            let x = pos[p];
            let (e1, e2, d) = (b - a, c - a, x - a);
            let cross = e1.cross(e2);
            let area2 = cross.length();
            if area2 < 1e-10 {
                continue;
            }
            let n = cross / area2;
            let gap = self.half[p] + self.half[tri[0]];
            let height = d.dot(n);
            let (lp, lt) = (self.layer[p], self.layer[tri[0]]);
            let [pa, pb, pc] = tri.map(|i| prev[i]);
            let before = (prev[p] - pa).dot((pb - pa).cross(pc - pa).normalized());
            let side = if lp != lt {
                if height.abs() > LAYER_REACH {
                    continue;
                }
                if lp > lt {
                    1.0
                } else {
                    -1.0
                }
            } else if before >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let depth = gap - side * height;
            if depth <= 0.0 {
                continue;
            }
            // Where on the triangle the point is, as shares of its corners.
            let inv = 1.0 / (area2 * area2);
            let v = d.cross(e2).dot(cross) * inv;
            let w = e1.cross(d).dot(cross) * inv;
            let u = 1.0 - v - w;
            if u < 0.0 || v < 0.0 || w < 0.0 {
                continue;
            }
            let share = [u, v, w];
            let wp = inv_mass[p];
            let sum = wp + (0..3).map(|k| share[k] * share[k] * inv_mass[tri[k]]).sum::<f32>();
            if sum <= 0.0 {
                continue;
            }
            // What of it was so when the step began, and what the step brought.
            let old = (gap - side * before).clamp(0.0, depth);
            // Cloth that began the step too close is put right slowly and leaves with no speed: between
            // layers always, within a layer while nothing presses the two together. Pressed together (a
            // seam pulling a piece through another) it is held apart at once and the push is motion, as
            // before easing: eased, what pressed would undo the easing at every step and be paid back as
            // speed, until the cloth crumpled.
            let pressed = lp == lt && depth - old > PRESSED;
            let (out, push) = if pressed {
                (Vec3::ZERO, n * (side * depth.min(gap + 0.002) / sum))
            } else {
                let out = n * (side * old.min(EASE_SPEED * dt) / sum);
                (out, out + n * (side * (depth - old) / sum))
            };
            // Friction: the two slide past each other less than they would.
            let moved =
                (x - prev[p]) - (0..3).fold(Vec3::ZERO, |m, k| m + (pos[tri[k]] - prev[tri[k]]) * share[k]);
            let slide = moved - n * moved.dot(n);
            let length = slide.length();
            let hold = if length > 1e-9 { (FRICTION * depth.min(gap) / length).min(1.0) } else { 0.0 };
            let total = push - slide * (hold / sum);
            pos[p] += total * wp;
            eased[p] += out * wp;
            for k in 0..3 {
                let w = share[k] * inv_mass[tri[k]];
                pos[tri[k]] -= total * w;
                eased[tri[k]] -= out * w;
            }
        }
    }
}
