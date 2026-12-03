//! Areas of a surface laid flat: a surface is cut along lines drawn on it, and each area between them is
//! spread out on the table with as little stretching as it allows.
//!
//! The lines are put into the surface's own triangles, so an area ends exactly where it was drawn and two
//! neighbours share every point of the line between them. Each area is then unfolded by asking every
//! triangle to keep its shape (Liu and others, "A local/global approach to mesh parameterization", 2008):
//! turn by turn, each is given the turn that suits it best, and the points are put where the turned
//! triangles ask together. What cannot be flat is told as stretch.

use crate::tape::{Skin, Spot};
use cc_core::math::{v2, Vec2, Vec3};
use std::collections::{BTreeMap, BinaryHeap};

/// Points nearer than this (millimetres) to a corner, or to a side, of a triangle are taken to be on it.
const AT_CORNER: f32 = 0.35;
const AT_SIDE: f32 = 0.2;

/// A straight bit of a line inside one triangle of the surface.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub triangle: u32,
    pub from: Vec3,
    pub to: Vec3,
}

/// A surface and which triangles meet at each corner: what walking over it takes.
pub struct Ground {
    pub skin: Skin,
    around: Vec<Vec<u32>>,
    normals: Vec<Vec3>,
}

impl Ground {
    pub fn new(skin: Skin) -> Ground {
        let mut around = vec![Vec::new(); skin.points.len()];
        let mut normals = vec![Vec3::ZERO; skin.points.len()];
        for (k, t) in skin.triangles.iter().enumerate() {
            let [a, b, c] = t.map(|i| skin.points[i as usize]);
            let n = (b - a).cross(c - a);
            for &i in t {
                around[i as usize].push(k as u32);
                normals[i as usize] += n;
            }
        }
        normals.iter_mut().for_each(|n| *n = n.normalized());
        Ground { skin, around, normals }
    }

    /// Which way the surface faces at a spot, smoothly.
    pub fn facing(&self, s: Spot) -> Vec3 {
        match self.skin.triangles.get(s.triangle as usize) {
            Some(t) => {
                (0..3).fold(Vec3::ZERO, |n, c| n + self.normals[t[c] as usize] * s.weights[c]).normalized()
            }
            None => Vec3::ZERO,
        }
    }

    fn across(&self, triangle: u32, a: u32, b: u32) -> Option<u32> {
        let other = |t: &&u32| **t != triangle && self.skin.triangles[**t as usize].contains(&b);
        self.around[a as usize].iter().find(other).copied()
    }

    /// The way over the surface from one spot to another that looks straight from outside: where the plane
    /// through both, square to the surface, cuts it. Where there is none, the shortest way.
    pub fn straight(&self, from: Spot, to: Spot) -> Option<Vec<Step>> {
        let (a, b) = (self.skin.at(from)?, self.skin.at(to)?);
        if from.triangle == to.triangle {
            return Some(vec![Step { triangle: from.triangle, from: a, to: b }]);
        }
        let n = self.facing(from) + self.facing(to);
        self.by_plane(from, to, a, b, n).or_else(|| self.shortest(from, to))
    }

    fn by_plane(&self, from: Spot, to: Spot, a: Vec3, b: Vec3, n: Vec3) -> Option<Vec<Step>> {
        let chord = b - a;
        let m = chord.cross(n);
        // Facing the two opposite ways, or along the chord, no plane is the plain choice.
        if n.length() < 0.35 || m.length() < 0.2 * chord.length() * n.length() {
            return None;
        }
        let m = m.normalized();
        let high = |i: u32| (self.skin.points[i as usize] - a).dot(m);
        let crossing = |t: u32, not: Option<(u32, u32)>| -> Vec<((u32, u32), Vec3)> {
            let t = self.skin.triangles[t as usize];
            (0..3)
                .map(|c| (t[c], t[(c + 1) % 3]))
                .filter(|&(i, j)| (high(i) >= 0.0) != (high(j) >= 0.0))
                .filter(|&(i, j)| not.is_none_or(|e| e != (i.min(j), i.max(j))))
                .map(|(i, j)| {
                    let (i, j) = (i.min(j), i.max(j));
                    let (p, q) = (high(i), high(j));
                    let at = self.skin.points[i as usize].lerp(self.skin.points[j as usize], p / (p - q));
                    ((i, j), at)
                })
                .collect()
        };
        let (mut edge, mut at) = crossing(from.triangle, None)
            .into_iter()
            .max_by(|x, y| (x.1 - a).dot(chord).total_cmp(&(y.1 - a).dot(chord)))?;
        let mut way = vec![Step { triangle: from.triangle, from: a, to: at }];
        let (mut here, mut walked) = (from.triangle, a.distance(at));
        let limit = 2.5 * chord.length() + 60.0;
        while walked < limit {
            here = self.across(here, edge.0, edge.1)?;
            if here == to.triangle {
                way.push(Step { triangle: here, from: at, to: b });
                return Some(way);
            }
            let (next, p) = crossing(here, Some(edge)).into_iter().next()?;
            way.push(Step { triangle: here, from: at, to: p });
            walked += at.distance(p);
            (edge, at) = (next, p);
        }
        None
    }

    fn shortest(&self, from: Spot, to: Spot) -> Option<Vec<Step>> {
        let way = self.skin.path(from, to)?;
        let step = |w: &[Vec3]| {
            let spot = self.skin.nearest((w[0] + w[1]) * 0.5)?;
            Some(Step { triangle: spot.triangle, from: w[0], to: w[1] })
        };
        way.windows(2).filter(|w| w[0].distance(w[1]) > 1e-4).map(step).collect()
    }

    /// The way through several spots. The turn at a spot marked as a curve is round: those between two
    /// corners are passed as one smooth line. One list of steps for each span, the last closing the line.
    pub fn course(&self, stops: &[(Spot, bool)], closed: bool) -> Option<Vec<Vec<Step>>> {
        let n = stops.len();
        if n < 2 {
            return None;
        }
        let at: Vec<Vec3> = stops.iter().map(|s| self.skin.at(s.0)).collect::<Option<_>>()?;
        let spans = if closed { n } else { n - 1 };
        let mut out = Vec::with_capacity(spans);
        for i in 0..spans {
            let j = (i + 1) % n;
            let round = |k: usize| stops[k].1 && (closed || (k > 0 && k + 1 < n));
            if !round(i) && !round(j) {
                out.push(self.straight(stops[i].0, stops[j].0)?);
                continue;
            }
            // A cubic through the stops, its tangents from their neighbours where the line is round.
            let tangent = |k: usize, start: bool| {
                if round(k) {
                    let (before, after) = (at[(k + n - 1) % n], at[(k + 1) % n]);
                    let (u, v) = (at[k].distance(before).max(1e-3), after.distance(at[k]).max(1e-3));
                    let t = (at[k] - before) * (v / (u * (u + v))) + (after - at[k]) * (u / (v * (u + v)));
                    t * at[i].distance(at[j])
                } else if start {
                    let far = at[j] - at[i];
                    far * 1.5 - tangent_of(&at, j, n) * (0.5 * far.length())
                } else {
                    let far = at[j] - at[i];
                    far * 1.5 - tangent_of(&at, i, n) * (0.5 * far.length())
                }
            };
            let (t0, t1) = (tangent(i, true), tangent(j, false));
            let parts = ((at[i].distance(at[j]) / 10.0).ceil() as usize).clamp(2, 80);
            let mut steps: Vec<Step> = Vec::new();
            let mut last = stops[i].0;
            for k in 1..=parts {
                let next = if k == parts {
                    stops[j].0
                } else {
                    let t = k as f32 / parts as f32;
                    let (t2, t3) = (t * t, t * t * t);
                    let p = at[i] * (2.0 * t3 - 3.0 * t2 + 1.0)
                        + t0 * (t3 - 2.0 * t2 + t)
                        + at[j] * (3.0 * t2 - 2.0 * t3)
                        + t1 * (t3 - t2);
                    self.skin.nearest(p)?
                };
                steps.extend(self.straight(last, next)?);
                last = next;
            }
            out.push(steps);
        }
        Some(out)
    }
}

/// The unit direction of a smooth line at one of its points.
fn tangent_of(at: &[Vec3], k: usize, n: usize) -> Vec3 {
    let (before, after) = (at[(k + n - 1) % n], at[(k + 1) % n]);
    let (u, v) = (at[k].distance(before).max(1e-3), after.distance(at[k]).max(1e-3));
    ((at[k] - before) * (v / (u * (u + v))) + (after - at[k]) * (u / (v * (u + v)))).normalized()
}

/// A point of the cut surface: on the body, where its length is measured, and where its cloth starts.
#[derive(Clone, Copy, Debug)]
struct Knot {
    on: Vec3,
    measured: Vec3,
    place: Vec3,
}

impl Knot {
    fn mix(a: Knot, b: Knot, t: f32) -> Knot {
        Knot {
            on: a.on.lerp(b.on, t),
            measured: a.measured.lerp(b.measured, t),
            place: a.place.lerp(b.place, t),
        }
    }
}

/// A surface being cut along lines.
#[derive(Clone)]
pub struct Table {
    knots: Vec<Knot>,
    triangles: Vec<[u32; 3]>,
    around: Vec<Vec<u32>>,
    /// The parts each triangle of the surface is in now.
    parts: Vec<Vec<u32>>,
    /// The triangle of the surface each part is of.
    of: Vec<u32>,
    /// Sides of triangles that are part of a line, and whether the line asks to come out straight.
    marks: BTreeMap<(u32, u32), bool>,
    /// Corners of the lines.
    corners: Vec<u32>,
}

/// An area between the lines.
#[derive(Clone, Debug)]
pub struct Area {
    /// Parts of the cut surface, in order.
    pub faces: Vec<u32>,
    /// Square millimetres on the surface.
    pub size: f32,
}

/// An area laid flat.
#[derive(Clone, Debug)]
pub struct Flat {
    pub points: Vec<Vec2>,
    /// Where each point's cloth starts in the room.
    pub places: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    /// The outline, counter-clockwise: each edge by its points. Its first point is a corner.
    pub edges: Vec<Vec<u32>>,
    /// The points of the cut surface along each edge: an edge sewn to another has its backwards.
    pub along: Vec<Vec<u32>>,
    pub straight: Vec<bool>,
    /// Lines that lie inside and end there, when they are not darts.
    pub inside: Vec<Vec<u32>>,
    pub stretch: Stretch,
}

/// How much a flat piece has to give to lie on the surface it was taken from, as shares: 0.02 is 2 %.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stretch {
    /// Of all of it, either way, along its two main directions.
    pub mean: f32,
    /// All but a fiftieth of it stretches less than this, and has less than this to spare.
    pub most: f32,
    pub spare: f32,
    /// Triangles that came out turned over: none, unless the area cannot be laid flat.
    pub folded: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// A line did not go into the surface.
    Line,
    /// It goes round, as a sleeve does.
    Round,
    /// It is the whole surface.
    Closed,
    /// It overlaps itself when it is laid flat.
    Folded,
}

impl Table {
    /// `measured` and `places` are the same surface where its lengths are read and where cloth is to start.
    pub fn new(skin: &Skin, measured: &[Vec3], places: &[Vec3]) -> Table {
        let mut around = vec![Vec::new(); skin.points.len()];
        for (k, t) in skin.triangles.iter().enumerate() {
            t.iter().for_each(|&i| around[i as usize].push(k as u32));
        }
        let n = skin.triangles.len() as u32;
        let knot = |i: usize| Knot { on: skin.points[i], measured: measured[i], place: places[i] };
        Table {
            knots: (0..skin.points.len()).map(knot).collect(),
            triangles: skin.triangles.clone(),
            around,
            parts: (0..n).map(|k| vec![k]).collect(),
            of: (0..n).collect(),
            marks: BTreeMap::new(),
            corners: Vec::new(),
        }
    }

    /// Says where lengths are measured, and where cloth is to start, of a surface already cut: both by the
    /// surface's own corners.
    pub fn dress(&mut self, skin: &Skin, measured: &[Vec3], places: &[Vec3]) {
        let mut home = vec![u32::MAX; self.knots.len()];
        for (t, &of) in self.triangles.iter().zip(&self.of) {
            t.iter().for_each(|&i| home[i as usize] = of);
        }
        for (i, knot) in self.knots.iter_mut().enumerate() {
            if i < skin.points.len() {
                (knot.measured, knot.place) = (measured[i], places[i]);
            } else if let Some(corners) = skin.triangles.get(home[i] as usize) {
                let w = skin.spot(home[i] as usize, knot.on).weights;
                let mix = |of: &[Vec3]| (0..3).fold(Vec3::ZERO, |p, c| p + of[corners[c] as usize] * w[c]);
                (knot.measured, knot.place) = (mix(measured), mix(places));
            }
        }
    }

    /// Cuts along a line given span by span. A span's ends are corners unless `round` says otherwise.
    pub fn cut(
        &mut self,
        spans: &[Vec<Step>],
        round: &[bool],
        closed: bool,
        straight: bool,
    ) -> Result<(), Trouble> {
        for (k, span) in spans.iter().enumerate() {
            let mut last = None;
            for (i, s) in span.iter().enumerate() {
                let a = match last {
                    Some(v) => v,
                    None => self.insert(s.triangle, s.from),
                };
                if last.is_none() && (!round.get(k).copied().unwrap_or(false) || (k == 0 && !closed)) {
                    self.corners.push(a);
                }
                // Where it leaves one triangle for another the point is one that both have.
                let b = match span.get(i + 1).filter(|n| n.triangle != s.triangle) {
                    Some(n) => self.insert_between(s.triangle, n.triangle, s.to),
                    None => self.insert(s.triangle, s.to),
                };
                self.connect(s.triangle, a, b, straight)?;
                last = Some(b);
            }
            if let Some(v) = last.filter(|_| k + 1 == spans.len() && !closed) {
                self.corners.push(v);
            }
        }
        Ok(())
    }

    fn frame(&self, t: u32) -> impl Fn(Vec3) -> Vec2 {
        let [a, b, c] = self.triangles[t as usize].map(|i| self.knots[i as usize].on);
        let x = (b - a).normalized();
        let n = (b - a).cross(c - a).normalized();
        let y = n.cross(x);
        move |p: Vec3| v2((p - a).dot(x), (p - a).dot(y))
    }

    /// The point of the cut surface at a place of the border between two of the surface's triangles.
    fn insert_between(&mut self, one: u32, other: u32, p: Vec3) -> u32 {
        let corners = |t: u32| self.parts[t as usize].iter().flat_map(|&k| self.triangles[k as usize]);
        let theirs: Vec<u32> = corners(other).collect();
        let mut shared: Vec<u32> = corners(one).filter(|i| theirs.contains(i)).collect();
        shared.sort_unstable();
        shared.dedup();
        let near = |i: &u32| self.knots[*i as usize].on.distance(p);
        match shared.iter().copied().min_by(|a, b| near(a).total_cmp(&near(b))) {
            Some(i) if near(&i) < AT_CORNER => return i,
            None => return self.insert(one, p),
            _ => {}
        }
        // The side they share that it is nearest to.
        let mut best = (f32::INFINITY, 0, 0, 0.0);
        for &t in &self.parts[one as usize] {
            let v = self.triangles[t as usize];
            for c in 0..3 {
                let (a, b) = (v[c], v[(c + 1) % 3]);
                if shared.binary_search(&a).is_err() || shared.binary_search(&b).is_err() {
                    continue;
                }
                let (q, r) = (self.knots[a as usize].on, self.knots[b as usize].on);
                let share = ((p - q).dot(r - q) / (r - q).length_sq().max(1e-9)).clamp(0.0, 1.0);
                let off = q.lerp(r, share).distance(p);
                if off < best.0 {
                    best = (off, a, b, share);
                }
            }
        }
        if best.0 > 1.0 {
            return self.insert(one, p);
        }
        self.split_side(best.1, best.2, best.3)
    }

    /// The point of the cut surface at a place of one of the surface's triangles, made if there is none.
    fn insert(&mut self, triangle: u32, p: Vec3) -> u32 {
        let parts = &self.parts[triangle as usize];
        let near = |i: &u32| self.knots[*i as usize].on.distance(p);
        let corner =
            parts.iter().flat_map(|&t| self.triangles[t as usize]).min_by(|a, b| near(a).total_cmp(&near(b)));
        let corner = corner.expect("a triangle has parts");
        if near(&corner) < AT_CORNER {
            return corner;
        }
        // The part it is in: the one whose sides it is least outside of.
        let mut best = (f32::NEG_INFINITY, 0u32, 0usize);
        for &t in parts {
            let flat = self.frame(t);
            let q = flat(p);
            let v = self.triangles[t as usize].map(|i| flat(self.knots[i as usize].on));
            let inside = |c: usize| {
                let (a, b) = (v[c], v[(c + 1) % 3]);
                (b - a).cross(q - a) / (b - a).length().max(1e-6)
            };
            let (c, least) =
                (0..3).map(|c| (c, inside(c))).min_by(|a, b| a.1.total_cmp(&b.1)).expect("three");
            if least > best.0 {
                best = (least, t, c);
            }
        }
        let (least, t, c) = best;
        let v = self.triangles[t as usize];
        if least < AT_SIDE {
            let (a, b) = (v[c], v[(c + 1) % 3]);
            let (p0, p1) = (self.knots[a as usize].on, self.knots[b as usize].on);
            let share = ((p - p0).dot(p1 - p0) / (p1 - p0).length_sq().max(1e-9)).clamp(0.0, 1.0);
            return self.split_side(a, b, share);
        }
        let [a, b, c] = v.map(|i| self.knots[i as usize]);
        let n = (b.on - a.on).cross(c.on - a.on);
        let all = n.length_sq().max(1e-12);
        let u = (c.on - b.on).cross(p - b.on).dot(n) / all;
        let w = (a.on - c.on).cross(p - c.on).dot(n) / all;
        let rest = (1.0 - u - w).max(1e-6);
        let ab = Knot::mix(a, b, (w / (u + w).max(1e-6)).clamp(0.0, 1.0));
        let new = self.knots.len() as u32;
        self.knots.push(Knot::mix(ab, c, rest.clamp(0.0, 1.0)));
        self.around.push(Vec::new());
        self.replace(t, &[[v[0], v[1], new], [v[1], v[2], new], [v[2], v[0], new]]);
        new
    }

    fn replace(&mut self, t: u32, with: &[[u32; 3]]) {
        for i in self.triangles[t as usize] {
            self.around[i as usize].retain(|&k| k != t);
        }
        for (k, v) in with.iter().enumerate() {
            let at = if k == 0 {
                self.triangles[t as usize] = *v;
                t
            } else {
                let home = self.of[t as usize];
                self.triangles.push(*v);
                self.of.push(home);
                let at = self.triangles.len() as u32 - 1;
                self.parts[home as usize].push(at);
                at
            };
            v.iter().for_each(|&i| self.around[i as usize].push(at));
        }
    }

    fn split_side(&mut self, a: u32, b: u32, share: f32) -> u32 {
        let (p, q) = (self.knots[a as usize], self.knots[b as usize]);
        let length = p.on.distance(q.on);
        if share * length < AT_CORNER {
            return a;
        }
        if (1.0 - share) * length < AT_CORNER {
            return b;
        }
        let new = self.knots.len() as u32;
        self.knots.push(Knot::mix(p, q, share));
        self.around.push(Vec::new());
        let both: Vec<u32> =
            self.around[a as usize].iter().copied().filter(|t| self.around[b as usize].contains(t)).collect();
        for t in both {
            let v = self.triangles[t as usize];
            let swap = |from: u32| v.map(|i| if i == from { new } else { i });
            self.replace(t, &[swap(b), swap(a)]);
        }
        if let Some(straight) = self.marks.remove(&(a.min(b), a.max(b))) {
            self.mark(a, new, straight);
            self.mark(new, b, straight);
        }
        new
    }

    fn mark(&mut self, a: u32, b: u32, straight: bool) {
        *self.marks.entry((a.min(b), a.max(b))).or_insert(false) |= straight;
    }

    /// Marks the straight way between two points of one of the surface's triangles.
    fn connect(&mut self, triangle: u32, from: u32, to: u32, straight: bool) -> Result<(), Trouble> {
        let mut here = from;
        for _ in 0..400 {
            if here == to {
                return Ok(());
            }
            let flat = self.frame(self.parts[triangle as usize][0]);
            let at = |i: u32| flat(self.knots[i as usize].on);
            let (o, d) = (at(here), at(to) - at(here));
            let long = d.length().max(1e-6);
            let own: Vec<u32> = self.around[here as usize]
                .iter()
                .copied()
                .filter(|&t| self.of[t as usize] == triangle)
                .collect();
            let mut next: Option<u32> = None;
            let mut through: Option<(u32, u32, f32)> = None;
            for &t in &own {
                let v = self.triangles[t as usize];
                let k = v.iter().position(|&i| i == here).expect("it is around the point");
                let (x, y) = (v[(k + 1) % 3], v[(k + 2) % 3]);
                if x == to || y == to {
                    next = Some(to);
                    break;
                }
                for i in [x, y] {
                    let e = at(i) - o;
                    let (off, far) = (d.cross(e) / long, d.dot(e) / long);
                    if off.abs() < AT_SIDE && far > 0.0 && far < long {
                        next = Some(i);
                    }
                }
                let (ex, ey) = (at(x) - o, at(y) - o);
                let (cx, cy) = (d.cross(ex), d.cross(ey));
                if cx < 0.0 && cy > 0.0 {
                    through = Some((x, y, cx / (cx - cy)));
                }
            }
            let step = match (next, through) {
                (Some(i), _) => i,
                (None, Some((x, y, share))) => self.split_side(x, y, share),
                // Off the triangle by a hair: on along its border.
                (None, None) => own
                    .iter()
                    .flat_map(|&t| self.triangles[t as usize])
                    .filter(|&i| i != here && at(i).distance(at(to)) < long)
                    .min_by(|&i, &j| {
                        let off = |i: u32| (d.cross(at(i) - o) / long).abs();
                        off(i).total_cmp(&off(j))
                    })
                    .ok_or(Trouble::Line)?,
            };
            self.mark(here, step, straight);
            here = step;
        }
        Err(Trouble::Line)
    }

    /// Takes the loose ends of lines that all but reach another line onto it, up to `reach` away.
    pub fn tie_ends(&mut self, reach: f32) {
        let mut degree: BTreeMap<u32, u32> = BTreeMap::new();
        for &(a, b) in self.marks.keys() {
            *degree.entry(a).or_default() += 1;
            *degree.entry(b).or_default() += 1;
        }
        let ends: Vec<u32> = degree.iter().filter(|d| *d.1 == 1).map(|d| *d.0).collect();
        for end in ends {
            // The nearest point of a line that is not this line's own last stretch, along the triangles' sides.
            let mut best: BTreeMap<u32, (f32, u32)> = BTreeMap::new();
            let mut open = BinaryHeap::new();
            best.insert(end, (0.0, end));
            open.push((std::cmp::Reverse(0.0f32.to_bits()), end));
            let mut own = vec![end];
            let mut k = 0;
            while k < own.len() && own.len() < 400 {
                let here = own[k];
                k += 1;
                if degree.get(&here).copied().unwrap_or(0) > 2 {
                    continue;
                }
                let near = self.marks.keys().filter(|m| m.0 == here || m.1 == here);
                let near: Vec<u32> = near.map(|m| if m.0 == here { m.1 } else { m.0 }).collect();
                for i in near {
                    let p = self.knots[i as usize].on;
                    if !own.contains(&i) && p.distance(self.knots[end as usize].on) < 4.0 * reach {
                        own.push(i);
                    }
                }
            }
            let mut found = None;
            while let Some((std::cmp::Reverse(bits), i)) = open.pop() {
                let d = f32::from_bits(bits);
                if d > reach {
                    break;
                }
                if best.get(&i).is_some_and(|b| b.0 < d) {
                    continue;
                }
                if degree.contains_key(&i) && !own.contains(&i) {
                    found = Some(i);
                    break;
                }
                for t in self.around[i as usize].clone() {
                    for j in self.triangles[t as usize] {
                        let far = d + self.knots[i as usize].on.distance(self.knots[j as usize].on);
                        if best.get(&j).is_none_or(|b| far < b.0) {
                            best.insert(j, (far, i));
                            open.push((std::cmp::Reverse(far.to_bits()), j));
                        }
                    }
                }
            }
            let Some(mut i) = found else { continue };
            self.corners.push(i);
            while i != end {
                let back = best[&i].1;
                self.mark(i, back, false);
                i = back;
            }
        }
    }

    /// The areas the lines part the surface into, except the one that is the rest of it.
    pub fn areas(&self) -> Vec<Area> {
        let mut seen = vec![false; self.triangles.len()];
        let mut out: Vec<Area> = Vec::new();
        for start in 0..self.triangles.len() as u32 {
            if seen[start as usize] {
                continue;
            }
            let faces = self.fill(start, &mut seen);
            let size = faces.iter().map(|&t| self.face_size(t)).sum();
            out.push(Area { faces, size });
        }
        if let Some(k) = (0..out.len()).max_by(|&a, &b| out[a].size.total_cmp(&out[b].size)) {
            out.remove(k);
        }
        // Slivers between two lines drawn almost over each other, and parts of the body (eyes, teeth) that
        // no line touches, are not areas a person drew.
        let touched = |a: &Area| {
            a.faces.iter().any(|&t| {
                let v = self.triangles[t as usize];
                (0..3).any(|c| self.is_marked(v[c], v[(c + 1) % 3]))
            })
        };
        out.retain(|a| a.size > 400.0 && touched(a));
        out
    }

    fn face_size(&self, t: u32) -> f32 {
        let [a, b, c] = self.triangles[t as usize].map(|i| self.knots[i as usize].on);
        0.5 * (b - a).cross(c - a).length()
    }

    fn is_marked(&self, a: u32, b: u32) -> bool {
        self.marks.contains_key(&(a.min(b), a.max(b)))
    }

    fn fill(&self, start: u32, seen: &mut [bool]) -> Vec<u32> {
        let mut faces = vec![start];
        seen[start as usize] = true;
        let mut k = 0;
        while k < faces.len() {
            let t = faces[k];
            k += 1;
            let v = self.triangles[t as usize];
            for c in 0..3 {
                let (a, b) = (v[c], v[(c + 1) % 3]);
                if self.is_marked(a, b) {
                    continue;
                }
                for &o in &self.around[a as usize] {
                    if !seen[o as usize] && self.triangles[o as usize].contains(&b) {
                        seen[o as usize] = true;
                        faces.push(o);
                    }
                }
            }
        }
        faces.sort_unstable();
        faces
    }

    /// Whether an area has a corner of the surface as it was before it was cut.
    pub fn has_corner(&self, area: &Area, corner: u32) -> bool {
        area.faces.iter().any(|&t| self.triangles[t as usize].contains(&corner))
    }

    /// Whether an area has a spot of the surface in it.
    pub fn holds(&self, area: &Area, spot: Spot, p: Vec3) -> bool {
        let Some(parts) = self.parts.get(spot.triangle as usize) else { return false };
        let outside = |&t: &u32| {
            let flat = self.frame(t);
            let q = flat(p);
            let v = self.triangles[t as usize].map(|i| flat(self.knots[i as usize].on));
            (0..3)
                .map(|c| {
                    let (a, b) = (v[c], v[(c + 1) % 3]);
                    -(b - a).cross(q - a) / (b - a).length().max(1e-6)
                })
                .fold(f32::NEG_INFINITY, f32::max)
        };
        let here = parts.iter().min_by(|a, b| outside(a).total_cmp(&outside(b)));
        here.is_some_and(|t| area.faces.binary_search(t).is_ok())
    }

    /// The rim of an area, as places on the surface.
    pub fn rim(&self, area: &Area) -> Vec<Vec<Vec3>> {
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for &t in &area.faces {
            let v = self.triangles[t as usize];
            for c in 0..3 {
                let (a, b) = (v[c], v[(c + 1) % 3]);
                let inside = |o: &&u32| {
                    **o != t
                        && self.triangles[**o as usize].contains(&b)
                        && area.faces.binary_search(o).is_ok()
                };
                if !self.around[a as usize].iter().any(|o| inside(&o)) {
                    next.entry(a).or_default().push(b);
                }
            }
        }
        let mut rims = Vec::new();
        while let Some((&start, _)) = next.iter().next() {
            let (mut rim, mut here) = (Vec::new(), start);
            while let Some(list) = next.get_mut(&here) {
                rim.push(self.knots[here as usize].on);
                let to = list.pop().expect("lists are never left empty");
                if list.is_empty() {
                    next.remove(&here);
                }
                here = to;
            }
            rims.push(rim);
        }
        rims
    }

    /// Several areas as one: what lies between them is no longer a line.
    pub fn join(&mut self, areas: &[&Area]) -> Area {
        let mut faces: Vec<u32> = areas.iter().flat_map(|a| a.faces.iter().copied()).collect();
        faces.sort_unstable();
        let inner: Vec<(u32, u32)> = self
            .marks
            .keys()
            .copied()
            .filter(|&(a, b)| {
                let both = self.around[a as usize]
                    .iter()
                    .filter(|t| self.triangles[**t as usize].contains(&b))
                    .filter_map(|t| areas.iter().position(|x| x.faces.binary_search(t).is_ok()))
                    .collect::<Vec<_>>();
                both.len() == 2 && both[0] != both[1]
            })
            .collect();
        for m in inner {
            self.marks.remove(&m);
        }
        Area { faces, size: areas.iter().map(|a| a.size).sum() }
    }

    /// Lays areas flat. With `darts`, a line that ends inside an area opens it; without, it is only drawn.
    pub fn flatten(&mut self, areas: &[Area], darts: bool) -> Vec<Result<Flat, Trouble>> {
        // Where lines meet, end or turn is a corner, the same for the areas on both sides.
        let mut degree: BTreeMap<u32, u32> = BTreeMap::new();
        for &(a, b) in self.marks.keys() {
            *degree.entry(a).or_default() += 1;
            *degree.entry(b).or_default() += 1;
        }
        let mut corner = vec![false; self.knots.len()];
        self.corners.iter().for_each(|&c| corner[c as usize] = true);
        degree.iter().filter(|d| *d.1 != 2).for_each(|d| corner[*d.0 as usize] = true);
        let mut cut: Vec<Result<Sheet, Trouble>> = areas.iter().map(|a| self.sheet(a, darts)).collect();
        // An outline has three corners at least.
        for sheet in cut.iter_mut().flatten() {
            let n = sheet.rim.len();
            loop {
                let at: Vec<usize> =
                    (0..n).filter(|&k| corner[sheet.knot[sheet.rim[k] as usize] as usize]).collect();
                if at.len() >= 3 || n < 3 {
                    break;
                }
                let first = at.first().copied().unwrap_or(0);
                // Half way along the longest way round between two.
                let mut best = (0usize, first);
                for (k, &a) in at.iter().enumerate() {
                    let b = at[(k + 1) % at.len()];
                    let long = if at.len() == 1 { n } else { (b + n - a) % n };
                    if long > best.0 {
                        best = (long, (a + long / 2) % n);
                    }
                }
                corner[sheet.knot[sheet.rim[best.1] as usize] as usize] = true;
            }
        }
        cut.into_iter().map(|s| s.and_then(|s| self.lay(s, &corner))).collect()
    }

    /// An area as a mesh of its own, opened along the lines that reach its rim.
    fn sheet(&self, area: &Area, darts: bool) -> Result<Sheet, Trouble> {
        let mut closed: Vec<(u32, u32)> = Vec::new();
        for _ in 0..40 {
            let sheet = self.open(area, &closed);
            if sheet.rims.is_empty() {
                return Err(Trouble::Closed);
            }
            let pair = |r: &Vec<u32>, k: usize| {
                let (a, b) = (sheet.knot[r[k] as usize], sheet.knot[r[(k + 1) % r.len()] as usize]);
                (a.min(b), a.max(b))
            };
            // Lines both of whose sides are of this area: on the rim they are darts, elsewhere slits.
            let mut count: BTreeMap<(u32, u32), u32> = BTreeMap::new();
            for r in &sheet.rims {
                (0..r.len()).for_each(|k| *count.entry(pair(r, k)).or_default() += 1);
            }
            let outer = (0..sheet.rims.len())
                .filter(|&i| (0..sheet.rims[i].len()).any(|k| count[&pair(&sheet.rims[i], k)] == 1))
                .collect::<Vec<_>>();
            let heal: Vec<(u32, u32)> = if !darts && outer.len() == 1 {
                // Opened by a line that only ends inside it: closed again from its tip.
                self.loose(&count, &sheet)
            } else {
                Vec::new()
            };
            let slits: Vec<(u32, u32)> = (0..sheet.rims.len())
                .filter(|i| !outer.contains(i))
                .flat_map(|i| (0..sheet.rims[i].len()).map(move |k| (i, k)))
                .map(|(i, k)| pair(&sheet.rims[i], k))
                .collect();
            if slits.is_empty() && heal.is_empty() {
                if sheet.rims.len() != 1 {
                    return Err(Trouble::Round);
                }
                return Ok(Sheet { inside: closed, rim: sheet.rims[0].clone(), ..sheet });
            }
            closed.extend(slits.into_iter().chain(heal));
            closed.sort_unstable();
            closed.dedup();
        }
        Err(Trouble::Round)
    }

    /// The lines of an area that hang from its rim by one end only.
    fn loose(&self, count: &BTreeMap<(u32, u32), u32>, _sheet: &Sheet) -> Vec<(u32, u32)> {
        let mut twice: Vec<(u32, u32)> = count.iter().filter(|c| *c.1 == 2).map(|c| *c.0).collect();
        let once: Vec<(u32, u32)> = count.iter().filter(|c| *c.1 == 1).map(|c| *c.0).collect();
        let mut out = Vec::new();
        loop {
            let mut degree: BTreeMap<u32, u32> = BTreeMap::new();
            for &(a, b) in twice.iter().chain(&once) {
                *degree.entry(a).or_default() += 1;
                *degree.entry(b).or_default() += 1;
            }
            let (tips, rest): (Vec<_>, Vec<_>) =
                twice.iter().partition(|m| degree[&m.0] == 1 || degree[&m.1] == 1);
            if tips.is_empty() {
                return out;
            }
            out.extend(tips);
            twice = rest;
        }
    }

    fn open(&self, area: &Area, closed: &[(u32, u32)]) -> Sheet {
        let n = area.faces.len();
        let slot: BTreeMap<u32, u32> = area.faces.iter().enumerate().map(|(k, &t)| (t, k as u32)).collect();
        // Every triangle has corners of its own; they are joined across the sides that are no line.
        let mut root: Vec<u32> = (0..3 * n as u32).collect();
        fn find(root: &mut [u32], mut i: u32) -> u32 {
            while root[i as usize] != i {
                root[i as usize] = root[root[i as usize] as usize];
                i = root[i as usize];
            }
            i
        }
        let mut rim_sides: Vec<(u32, u32)> = Vec::new();
        for (k, &t) in area.faces.iter().enumerate() {
            let v = self.triangles[t as usize];
            for c in 0..3 {
                let (a, b) = (v[c], v[(c + 1) % 3]);
                let side = (a.min(b), a.max(b));
                let whole = !self.marks.contains_key(&side) || closed.binary_search(&side).is_ok();
                let other = self.around[a as usize]
                    .iter()
                    .find(|o| **o != t && self.triangles[**o as usize].contains(&b))
                    .and_then(|o| slot.get(o));
                match other.filter(|_| whole) {
                    Some(&o) => {
                        let w = self.triangles[area.faces[o as usize] as usize];
                        for i in [a, b] {
                            let mine = 3 * k as u32 + v.iter().position(|&x| x == i).expect("shared") as u32;
                            let theirs = 3 * o + w.iter().position(|&x| x == i).expect("shared") as u32;
                            let (x, y) = (find(&mut root, mine), find(&mut root, theirs));
                            root[x.max(y) as usize] = x.min(y);
                        }
                    }
                    None => rim_sides.push((3 * k as u32 + c as u32, 3 * k as u32 + (c as u32 + 1) % 3)),
                }
            }
        }
        let mut name: BTreeMap<u32, u32> = BTreeMap::new();
        let mut knot = Vec::new();
        let mut triangles = Vec::with_capacity(n);
        for (k, &t) in area.faces.iter().enumerate() {
            let v = self.triangles[t as usize];
            triangles.push([0, 1, 2].map(|c| {
                let r = find(&mut root, (3 * k + c) as u32);
                *name.entry(r).or_insert_with(|| {
                    knot.push(v[c]);
                    knot.len() as u32 - 1
                })
            }));
        }
        let named = |root: &mut [u32], i: u32| name[&find(root, i)];
        let mut next: BTreeMap<u32, u32> = BTreeMap::new();
        for (a, b) in rim_sides {
            let (a, b) = (named(&mut root, a), named(&mut root, b));
            next.insert(a, b);
        }
        let mut rims = Vec::new();
        while let Some((&start, _)) = next.iter().next() {
            let (mut rim, mut here) = (Vec::new(), start);
            while let Some(to) = next.remove(&here) {
                rim.push(here);
                here = to;
            }
            rims.push(rim);
        }
        Sheet { knot, triangles, rims, rim: Vec::new(), inside: Vec::new() }
    }

    fn lay(&self, sheet: Sheet, corner: &[bool]) -> Result<Flat, Trouble> {
        let measured: Vec<Vec3> = sheet.knot.iter().map(|&k| self.knots[k as usize].measured).collect();
        let n = sheet.rim.len();
        let start = (0..n).find(|&k| corner[sheet.knot[sheet.rim[k] as usize] as usize]).unwrap_or(0);
        let mut edges: Vec<Vec<u32>> = Vec::new();
        for k in 0..n {
            let i = sheet.rim[(start + k) % n];
            if k == 0 || corner[sheet.knot[i as usize] as usize] {
                if let Some(e) = edges.last_mut() {
                    e.push(i);
                }
                edges.push(vec![i]);
            } else if let Some(e) = edges.last_mut() {
                e.push(i);
            }
        }
        let first = edges.first().and_then(|e| e.first()).copied();
        if let (Some(first), Some(e)) = (first, edges.last_mut()) {
            e.push(first);
        }
        let along: Vec<Vec<u32>> =
            edges.iter().map(|e| e.iter().map(|&i| sheet.knot[i as usize]).collect()).collect();
        let straight: Vec<bool> = along
            .iter()
            .map(|e| {
                e.windows(2)
                    .all(|w| self.marks.get(&(w[0].min(w[1]), w[0].max(w[1]))).copied().unwrap_or(false))
            })
            .collect();
        let kept: Vec<&Vec<u32>> = edges.iter().zip(&straight).filter(|e| *e.1).map(|e| e.0).collect();
        let flat = unfold(&measured, &sheet.triangles, &sheet.rim, &kept);
        let stretch = stretch(&flat, &measured, &sheet.triangles);
        if stretch.folded > 0 {
            return Err(Trouble::Folded);
        }
        // Up on the body is up on the table; on what lies level, the front is.
        let turn = [Vec3::Y, Vec3::Z]
            .into_iter()
            .map(|up| heading(&flat, &measured, &sheet.triangles, up))
            .find(|h| h.length() > 0.25)
            .unwrap_or(v2(0.0, 1.0))
            .normalized();
        // Turning by this takes `turn` onto the y axis.
        let points =
            flat.iter().map(|p| v2(p.x * turn.y - p.y * turn.x, p.x * turn.x + p.y * turn.y)).collect();
        // Lines that only lie inside, as ways through their points.
        let of: BTreeMap<u32, u32> = sheet.knot.iter().enumerate().map(|(k, &v)| (v, k as u32)).collect();
        let inside = chains(&sheet.inside, corner)
            .into_iter()
            .map(|c| c.into_iter().filter_map(|v| of.get(&v).copied()).collect())
            .collect();
        Ok(Flat {
            points,
            places: sheet.knot.iter().map(|&k| self.knots[k as usize].place).collect(),
            triangles: sheet.triangles,
            edges,
            along,
            straight,
            inside,
            stretch,
        })
    }
}

/// An area with points of its own.
#[derive(Debug)]
struct Sheet {
    /// The point of the cut surface each one is.
    knot: Vec<u32>,
    triangles: Vec<[u32; 3]>,
    rims: Vec<Vec<u32>>,
    rim: Vec<u32>,
    inside: Vec<(u32, u32)>,
}

/// Sides put one after another, parted at corners and where more than two meet.
fn chains(sides: &[(u32, u32)], corner: &[bool]) -> Vec<Vec<u32>> {
    let mut near: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &(a, b) in sides {
        near.entry(a).or_default().push(b);
        near.entry(b).or_default().push(a);
    }
    let ends: Vec<u32> =
        near.iter().filter(|n| n.1.len() != 2 || corner[*n.0 as usize]).map(|n| *n.0).collect();
    let mut used = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for start in ends.iter().copied().chain(near.keys().copied().collect::<Vec<_>>()) {
        for &first in &near[&start] {
            let key = |a: u32, b: u32| (a.min(b), a.max(b));
            if !used.insert(key(start, first)) {
                continue;
            }
            let mut chain = vec![start, first];
            let mut here = first;
            while !ends.contains(&here) {
                let Some(&to) = near[&here].iter().find(|&&t| !used.contains(&key(here, t))) else { break };
                used.insert(key(here, to));
                chain.push(to);
                here = to;
            }
            out.push(chain);
        }
    }
    out
}

type P = [f64; 2];

/// A triangle laid flat by itself.
fn own_shape(p: [Vec3; 3]) -> [P; 3] {
    let d = |a: Vec3, b: Vec3| [(b.x - a.x) as f64, (b.y - a.y) as f64, (b.z - a.z) as f64];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (e, f) = (d(p[0], p[1]), d(p[0], p[2]));
    let long = dot(e, e).sqrt().max(1e-9);
    let x = dot(e, f) / long;
    [[0.0, 0.0], [long, 0.0], [x, (dot(f, f) - x * x).max(1e-12).sqrt()]]
}

/// Spreads a piece of surface on the plane so that its triangles keep their shape as well as they can.
/// `rim` runs round it; the edges in `straight` are drawn out straight.
fn unfold(points: &[Vec3], triangles: &[[u32; 3]], rim: &[u32], straight: &[&Vec<u32>]) -> Vec<Vec2> {
    let n = points.len();
    let shapes: Vec<[P; 3]> = triangles.iter().map(|t| own_shape(t.map(|i| points[i as usize]))).collect();
    // How stiff each side of a triangle is: the cotangent of the angle that faces it. A side that faces a
    // very open angle would push instead of pull; it is left almost loose.
    let stiff: Vec<[f64; 3]> = shapes
        .iter()
        .map(|s| {
            [0, 1, 2].map(|c| {
                let (a, b, o) = (s[c], s[(c + 1) % 3], s[(c + 2) % 3]);
                let (u, v) = ([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]]);
                let cross = (u[0] * v[1] - u[1] * v[0]).abs().max(1e-9);
                ((u[0] * v[0] + u[1] * v[1]) / cross).clamp(0.02, 20.0)
            })
        })
        .collect();
    let mut rows: BTreeMap<(u32, u32), f64> = BTreeMap::new();
    for (t, w) in triangles.iter().zip(&stiff) {
        for c in 0..3 {
            let (a, b) = (t[c], t[(c + 1) % 3]);
            *rows.entry((a, b)).or_default() -= w[c];
            *rows.entry((b, a)).or_default() -= w[c];
        }
    }
    let mut first = vec![0usize; n + 1];
    let (mut column, mut value) = (Vec::with_capacity(rows.len()), Vec::with_capacity(rows.len()));
    let mut diagonal = vec![0.0f64; n];
    for (&(a, b), &w) in &rows {
        first[a as usize + 1] += 1;
        column.push(b as usize);
        value.push(w);
        diagonal[a as usize] -= w;
    }
    (0..n).for_each(|i| first[i + 1] += first[i]);
    let mut kept = vec![false; n];
    straight.iter().flat_map(|e| e.iter()).for_each(|&i| kept[i as usize] = true);
    // What holds the whole in place, and the straight edges on their lines.
    let tie: Vec<f64> = (0..n).map(|i| diagonal[i] * if kept[i] { 4.0 } else { 1e-7 }).collect();
    let system = System { first, column, value, diagonal: (0..n).map(|i| diagonal[i] + tie[i]).collect() };

    let mut start = spread(points, triangles, &shapes);
    let mut best: Option<(usize, f64, Vec<P>)> = None;
    for attempt in 0..2 {
        let mut now = start;
        let mut before = f64::INFINITY;
        for round in 0..260 {
            let mut asked = vec![[0.0f64; 2]; n];
            let mut energy = 0.0;
            for ((t, s), w) in triangles.iter().zip(&shapes).zip(&stiff) {
                // The turn that takes the triangle's own shape nearest to where it is.
                let (mut cos, mut sin) = (0.0, 0.0);
                let mut sides = [([0.0; 2], [0.0; 2]); 3];
                for c in 0..3 {
                    let d = (c + 1) % 3;
                    let (u, v) = (now[t[c] as usize], now[t[d] as usize]);
                    let (e, f) = ([s[c][0] - s[d][0], s[c][1] - s[d][1]], [u[0] - v[0], u[1] - v[1]]);
                    cos += w[c] * (e[0] * f[0] + e[1] * f[1]);
                    sin += w[c] * (e[0] * f[1] - e[1] * f[0]);
                    sides[c] = (e, f);
                }
                let long = (cos * cos + sin * sin).sqrt().max(1e-12);
                let (cos, sin) = (cos / long, sin / long);
                for c in 0..3 {
                    let (e, f) = sides[c];
                    let r = [cos * e[0] - sin * e[1], sin * e[0] + cos * e[1]];
                    for k in 0..2 {
                        asked[t[c] as usize][k] += w[c] * r[k];
                        asked[t[(c + 1) % 3] as usize][k] -= w[c] * r[k];
                        energy += w[c] * (f[k] - r[k]) * (f[k] - r[k]);
                    }
                }
            }
            let mut hold = now.clone();
            for e in straight {
                let (a, b) = (now[e[0] as usize], now[e[e.len() - 1] as usize]);
                // The line through the middle of the edge, the way its ends lie.
                let long = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-9);
                let d = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
                let share = 1.0 / e.len() as f64;
                let m = e.iter().fold([0.0, 0.0], |m, &i| {
                    [m[0] + now[i as usize][0] * share, m[1] + now[i as usize][1] * share]
                });
                for &i in e.iter() {
                    let p = now[i as usize];
                    let along = (p[0] - m[0]) * d[0] + (p[1] - m[1]) * d[1];
                    hold[i as usize] = [m[0] + d[0] * along, m[1] + d[1] * along];
                }
            }
            for i in 0..n {
                for k in 0..2 {
                    asked[i][k] += tie[i] * hold[i][k];
                }
            }
            system.solve(&mut now, &asked, 40);
            let still = (before - energy).abs() < 1e-7 * energy.max(1e-9) || energy < 1e-9;
            before = energy;
            if still && round > 30 {
                break;
            }
        }
        let turned = triangles
            .iter()
            .filter(|t| {
                let [a, b, c] = t.map(|i| now[i as usize]);
                (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) <= 0.0
            })
            .count();
        if best.as_ref().is_none_or(|b| (turned, before) < (b.0, b.1)) {
            best = Some((turned, before, now));
        }
        if turned == 0 || attempt == 1 {
            break;
        }
        // Unrolled from its middle it folded over: from a disc, where nothing can be turned over.
        start = disc(points, &system, &tie, rim);
    }
    let flat = best.map(|b| b.2).unwrap_or_default();
    flat.iter().map(|p| v2(p[0] as f32, p[1] as f32)).collect()
}

/// A symmetric matrix by rows, its diagonal apart.
struct System {
    first: Vec<usize>,
    column: Vec<usize>,
    value: Vec<f64>,
    diagonal: Vec<f64>,
}

impl System {
    fn times(&self, x: &[P], out: &mut [P]) {
        for i in 0..x.len() {
            let mut sum = [self.diagonal[i] * x[i][0], self.diagonal[i] * x[i][1]];
            for e in self.first[i]..self.first[i + 1] {
                let q = x[self.column[e]];
                sum[0] += self.value[e] * q[0];
                sum[1] += self.value[e] * q[1];
            }
            out[i] = sum;
        }
    }

    /// Conjugate gradients from where `x` is, both coordinates at once.
    fn solve(&self, x: &mut [P], b: &[P], steps: usize) {
        let n = x.len();
        let dot = |a: &[P], b: &[P]| {
            a.iter().zip(b).fold([0.0f64; 2], |s, (p, q)| [s[0] + p[0] * q[0], s[1] + p[1] * q[1]])
        };
        let mut ax = vec![[0.0; 2]; n];
        self.times(x, &mut ax);
        let mut r: Vec<P> = (0..n).map(|i| [b[i][0] - ax[i][0], b[i][1] - ax[i][1]]).collect();
        let eased =
            |r: &[P]| -> Vec<P> { r.iter().zip(&self.diagonal).map(|(p, d)| [p[0] / d, p[1] / d]).collect() };
        let mut z = eased(&r);
        let mut p = z.clone();
        let mut rz = dot(&r, &z);
        let start = rz;
        for _ in 0..steps {
            self.times(&p, &mut ax);
            let pap = dot(&p, &ax);
            let a = [0, 1].map(|k| if pap[k] > 1e-300 { rz[k] / pap[k] } else { 0.0 });
            for i in 0..n {
                for k in 0..2 {
                    x[i][k] += a[k] * p[i][k];
                    r[i][k] -= a[k] * ax[i][k];
                }
            }
            z = eased(&r);
            let new = dot(&r, &z);
            if (0..2).all(|k| new[k] <= 1e-12 * start[k] + 1e-18) {
                break;
            }
            let beta = [0, 1].map(|k| if rz[k] > 1e-300 { new[k] / rz[k] } else { 0.0 });
            rz = new;
            for i in 0..n {
                for k in 0..2 {
                    p[i][k] = z[i][k] + beta[k] * p[i][k];
                }
            }
        }
    }
}

/// Unrolls a surface from its middle outwards, each point where the triangles already laid put it.
fn spread(points: &[Vec3], triangles: &[[u32; 3]], shapes: &[[P; 3]]) -> Vec<P> {
    let n = points.len();
    let middle = points.iter().fold(Vec3::ZERO, |s, &p| s + p) / n.max(1) as f32;
    let far = |t: &[u32; 3]| t.iter().map(|&i| points[i as usize].distance(middle)).sum::<f32>();
    let Some(seed) = (0..triangles.len()).min_by(|&a, &b| far(&triangles[a]).total_cmp(&far(&triangles[b])))
    else {
        return vec![[0.0; 2]; n];
    };
    let mut around = vec![Vec::new(); n];
    for (k, t) in triangles.iter().enumerate() {
        t.iter().for_each(|&i| around[i as usize].push(k));
    }
    let mut at = vec![[0.0f64; 2]; n];
    let mut laid = vec![false; n];
    let mut reach = vec![f32::INFINITY; n];
    let mut open = BinaryHeap::new();
    for c in 0..3 {
        let i = triangles[seed][c] as usize;
        (at[i], laid[i], reach[i]) = (shapes[seed][c], true, 0.0);
    }
    let touch =
        |i: usize, laid: &[bool], reach: &mut [f32], open: &mut BinaryHeap<(std::cmp::Reverse<u32>, u32)>| {
            for &t in &around[i] {
                for j in triangles[t].map(|j| j as usize) {
                    let d = reach[i] + points[i].distance(points[j]);
                    if !laid[j] && d < reach[j] {
                        reach[j] = d;
                        open.push((std::cmp::Reverse(d.to_bits()), j as u32));
                    }
                }
            }
        };
    for i in triangles[seed] {
        touch(i as usize, &laid, &mut reach, &mut open);
    }
    while let Some((_, i)) = open.pop() {
        let i = i as usize;
        if laid[i] {
            continue;
        }
        let (mut sum, mut count) = ([0.0, 0.0], 0.0);
        for &t in &around[i] {
            let c = triangles[t].iter().position(|&j| j as usize == i).expect("it is around it");
            let (a, b) = (triangles[t][(c + 1) % 3] as usize, triangles[t][(c + 2) % 3] as usize);
            if !laid[a] || !laid[b] {
                continue;
            }
            // The triangle's own shape put on the side that is laid.
            let s = shapes[t];
            let (p, q, o) = (s[(c + 1) % 3], s[(c + 2) % 3], s[c]);
            let (e, f) = ([q[0] - p[0], q[1] - p[1]], [at[b][0] - at[a][0], at[b][1] - at[a][1]]);
            let long = (e[0] * e[0] + e[1] * e[1]).sqrt() * (f[0] * f[0] + f[1] * f[1]).sqrt();
            let (cos, sin) =
                ((e[0] * f[0] + e[1] * f[1]) / long.max(1e-9), (e[0] * f[1] - e[1] * f[0]) / long.max(1e-9));
            let d = [o[0] - p[0], o[1] - p[1]];
            sum[0] += at[a][0] + cos * d[0] - sin * d[1];
            sum[1] += at[a][1] + sin * d[0] + cos * d[1];
            count += 1.0;
        }
        if count == 0.0 {
            // Only a corner of it touches what is laid: it comes when a neighbour has.
            reach[i] = f32::INFINITY;
            continue;
        }
        (at[i], laid[i]) = ([sum[0] / count, sum[1] / count], true);
        touch(i, &laid, &mut reach, &mut open);
    }
    at
}

/// The surface inside a circle as long as its rim.
fn disc(points: &[Vec3], system: &System, tie: &[f64], rim: &[u32]) -> Vec<P> {
    let m = rim.len();
    let step = |k: usize| points[rim[k] as usize].distance(points[rim[(k + 1) % m] as usize]) as f64;
    let total: f64 = (0..m).map(step).sum();
    let radius = total / std::f64::consts::TAU;
    let mut at = vec![[0.0f64; 2]; points.len()];
    let mut heavy = System {
        first: system.first.clone(),
        column: system.column.clone(),
        value: system.value.clone(),
        diagonal: system.diagonal.iter().zip(tie).map(|(d, t)| d - t).collect(),
    };
    let mut b = vec![[0.0f64; 2]; points.len()];
    let mut walked = 0.0;
    for (k, &i) in rim.iter().enumerate() {
        let (sin, cos) = (std::f64::consts::TAU * walked / total).sin_cos();
        let i = i as usize;
        at[i] = [radius * cos, radius * sin];
        let hold = heavy.diagonal[i] * 1e4;
        heavy.diagonal[i] += hold;
        b[i] = at[i].map(|x| x * hold);
        walked += step(k);
    }
    heavy.solve(&mut at, &b, 2000);
    at
}

/// The gradient of a flat triangle into the room: where its x and its y go.
fn gradient(p: [Vec2; 3], q: [Vec3; 3]) -> Option<(Vec3, Vec3, f32)> {
    let (e, f) = (p[1] - p[0], p[2] - p[0]);
    let area = e.cross(f);
    if area.abs() < 1e-9 {
        return None;
    }
    let (u, v) = (q[1] - q[0], q[2] - q[0]);
    Some(((u * f.y - v * e.y) / area, (v * e.x - u * f.x) / area, area))
}

/// Which way on the plane a direction of the room points, on average.
fn heading(flat: &[Vec2], points: &[Vec3], triangles: &[[u32; 3]], way: Vec3) -> Vec2 {
    let (mut sum, mut all) = (Vec2::ZERO, 0.0);
    for t in triangles {
        if let Some((x, y, area)) = gradient(t.map(|i| flat[i as usize]), t.map(|i| points[i as usize])) {
            sum += v2(x.dot(way), y.dot(way)) * area;
            all += area;
        }
    }
    sum / all.max(1e-9)
}

/// What a flat shape has to give, triangle by triangle, to be the surface.
fn stretch(flat: &[Vec2], points: &[Vec3], triangles: &[[u32; 3]]) -> Stretch {
    let mut out = Stretch::default();
    let mut all: Vec<(f32, f32, f32)> = Vec::with_capacity(triangles.len());
    let (mut sum, mut total) = (0.0f64, 0.0f64);
    for t in triangles {
        let q = t.map(|i| points[i as usize]);
        let size = 0.5 * (q[1] - q[0]).cross(q[2] - q[0]).length();
        let Some((x, y, area)) = gradient(t.map(|i| flat[i as usize]), q).filter(|g| g.2 > 0.0) else {
            out.folded += usize::from(size > 1e-3);
            continue;
        };
        debug_assert!(area > 0.0);
        let (a, b, c) = (x.dot(x), x.dot(y), y.dot(y));
        let (mid, off) = (0.5 * (a + c), (0.25 * (a - c) * (a - c) + b * b).sqrt());
        let (large, small) = ((mid + off).sqrt() - 1.0, (mid - off).max(0.0).sqrt() - 1.0);
        sum += (0.5 * (large.abs() + small.abs()) * size) as f64;
        total += size as f64;
        all.push((large, small, size));
    }
    out.mean = (sum / total.max(1e-9)) as f32;
    let mut far = |of: fn(&(f32, f32, f32)) -> f32| {
        all.sort_by(|p, q| of(q).total_cmp(&of(p)));
        let mut over = 0.0f64;
        all.iter()
            .find(|v| {
                over += v.2 as f64;
                over > 0.02 * total
            })
            .map_or(0.0, |v| of(v).max(0.0))
    };
    out.most = far(|v| v.0);
    out.spare = far(|v| -v.1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tube along y, `sides` round, closed with flat ends.
    fn tube(radius: impl Fn(f32) -> f32, height: f32, sides: usize, rings: usize) -> Skin {
        let mut points = Vec::new();
        for r in 0..=rings {
            let y = height * r as f32 / rings as f32;
            for k in 0..sides {
                let (s, c) = (std::f32::consts::TAU * k as f32 / sides as f32).sin_cos();
                points.push(Vec3 { x: radius(y) * s, y, z: radius(y) * c });
            }
        }
        let mut triangles = Vec::new();
        let at = |r: usize, k: usize| (r * sides + k % sides) as u32;
        for r in 0..rings {
            for k in 0..sides {
                triangles.push([at(r, k), at(r, k + 1), at(r + 1, k + 1)]);
                triangles.push([at(r, k), at(r + 1, k + 1), at(r + 1, k)]);
            }
        }
        for k in 1..sides - 1 {
            triangles.push([at(0, 0), at(0, k + 1), at(0, k)]);
            triangles.push([at(rings, 0), at(rings, k), at(rings, k + 1)]);
        }
        Skin { points, triangles }
    }

    fn spot(g: &Ground, x: f32, y: f32, z: f32) -> Spot {
        g.skin.nearest(Vec3 { x, y, z }).unwrap()
    }

    fn table(g: &Ground) -> Table {
        Table::new(&g.skin, &g.skin.points, &g.skin.points)
    }

    #[test]
    fn a_patch_of_a_cylinder_unrolls_without_stretching() {
        let g = Ground::new(tube(|_| 100.0, 400.0, 48, 20));
        let a = 0.7f32;
        let (s, c) = (100.0 * a.sin(), 100.0 * a.cos());
        let corners = [(s, 110.0, c), (s, 290.0, c), (-s, 290.0, c), (-s, 110.0, c)];
        let stops: Vec<(Spot, bool)> = corners.iter().map(|p| (spot(&g, p.0, p.1, p.2), false)).collect();
        let mut t = table(&g);
        t.cut(&g.course(&stops, true).unwrap(), &[false; 4], true, false).unwrap();
        let areas = t.areas();
        assert_eq!(areas.len(), 1);
        assert!((areas[0].size - 140.0 * 180.0).abs() < 200.0, "{}", areas[0].size);
        assert!(t.holds(&areas[0], spot(&g, 0.0, 200.0, 100.0), Vec3 { x: 0.0, y: 200.0, z: 100.0 }));
        assert!(!t.holds(&areas[0], spot(&g, 0.0, 200.0, -100.0), Vec3 { x: 0.0, y: 200.0, z: -100.0 }));
        let flat = t.flatten(&areas, true).remove(0).unwrap();
        assert!(flat.stretch.mean < 0.002 && flat.stretch.most < 0.01, "{:?}", flat.stretch);
        assert_eq!(flat.edges.len(), 4);
        let length = |e: &Vec<u32>| -> f32 {
            e.windows(2).map(|w| flat.points[w[0] as usize].distance(flat.points[w[1] as usize])).sum()
        };
        let mut sides: Vec<f32> = flat.edges.iter().map(length).collect();
        sides.sort_by(f32::total_cmp);
        assert!((sides[0] - 140.0).abs() < 1.0 && (sides[3] - 180.0).abs() < 1.0, "{sides:?}");
        // Up stays up.
        let high = |i: usize| flat.points[i].y - flat.places[i].y;
        let all: Vec<f32> = (0..flat.points.len()).map(high).collect();
        let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |m, &v| (m.0.min(v), m.1.max(v)));
        assert!(hi - lo < 1.0, "from {lo} to {hi}");
    }

    #[test]
    fn a_sleeve_needs_a_seam_and_then_lies_flat() {
        // A cone: it unrolls without stretching, once it is open.
        let g = Ground::new(tube(|y| 40.0 + 0.1 * y, 300.0, 40, 24));
        let ring = |y: f32| {
            let r = 40.0 + 0.1 * y;
            let stops: Vec<(Spot, bool)> = [(r, 0.0), (0.0, r), (-r, 0.0), (0.0, -r)]
                .iter()
                .map(|p| (spot(&g, p.0, y, p.1), true))
                .collect();
            g.course(&stops, true).unwrap()
        };
        let mut t = table(&g);
        for y in [50.0, 250.0] {
            t.cut(&ring(y), &[true; 4], true, false).unwrap();
        }
        let find = |t: &Table| {
            let areas = t.areas();
            let here = Vec3 { x: 55.0, y: 150.0, z: 0.0 };
            areas.into_iter().find(|a| t.holds(a, g.skin.nearest(here).unwrap(), here))
        };
        // The tube between the rings is the largest of the three parts: here it is the rest of the body.
        assert!(find(&t).is_none());
        let long = Area {
            faces: t.fill(
                t.parts[g.skin.nearest(Vec3 { x: 55.0, y: 150.0, z: 0.0 }).unwrap().triangle as usize][0],
                &mut vec![false; t.triangles.len()],
            ),
            size: 1.0,
        };
        assert!(matches!(t.flatten(&[long], true)[0], Err(Trouble::Round)));
        let (a, b) = (spot(&g, 0.0, 50.0, -45.0), spot(&g, 0.0, 250.0, -65.0));
        t.cut(&g.course(&[(a, false), (b, false)], false).unwrap(), &[false], false, false).unwrap();
        let start = t.parts[g.skin.nearest(Vec3 { x: 55.0, y: 150.0, z: 0.0 }).unwrap().triangle as usize][0];
        let area = Area { faces: t.fill(start, &mut vec![false; t.triangles.len()]), size: 1.0 };
        let flat = t.flatten(&[area], true).remove(0).unwrap();
        assert!(flat.stretch.mean < 0.004 && flat.stretch.most < 0.02, "{:?}", flat.stretch);
        // Two of its edges are the two sides of one line.
        let pairs =
            flat.along.iter().filter(|e| flat.along.iter().any(|f| f.iter().rev().eq(e.iter()))).count();
        assert_eq!((flat.along.len(), pairs), (4, 2));
    }

    /// A ball by latitude, its poles up and down.
    fn ball(radius: f32, sides: usize, rings: usize) -> Skin {
        let mut points = vec![Vec3 { x: 0.0, y: -radius, z: 0.0 }];
        for r in 1..rings {
            let (sy, cy) = (std::f32::consts::PI * (r as f32 / rings as f32 - 0.5)).sin_cos();
            for k in 0..sides {
                let (s, c) = (std::f32::consts::TAU * k as f32 / sides as f32).sin_cos();
                points.push(Vec3 { x: radius * cy * s, y: radius * sy, z: radius * cy * c });
            }
        }
        points.push(Vec3 { x: 0.0, y: radius, z: 0.0 });
        let top = points.len() as u32 - 1;
        let at = |r: usize, k: usize| (1 + r * sides + k % sides) as u32;
        let mut triangles = Vec::new();
        for k in 0..sides {
            triangles.push([0, at(0, k + 1), at(0, k)]);
            triangles.push([top, at(rings - 2, k), at(rings - 2, k + 1)]);
            for r in 0..rings - 2 {
                triangles.push([at(r, k), at(r, k + 1), at(r + 1, k + 1)]);
                triangles.push([at(r, k), at(r + 1, k + 1), at(r + 1, k)]);
            }
        }
        Skin { points, triangles }
    }

    #[test]
    fn a_dart_takes_the_stretch_out_of_a_dome() {
        let g = Ground::new(ball(100.0, 48, 32));
        // A cap of the ball, 60 degrees wide from its middle.
        let a = 1.0f32;
        let rim: Vec<(Spot, bool)> = (0..8)
            .map(|k| {
                let (s, c) = (std::f32::consts::TAU * k as f32 / 8.0).sin_cos();
                (spot(&g, 100.0 * a.sin() * s, 100.0 * a.sin() * c, 100.0 * a.cos()), true)
            })
            .collect();
        let cap = g.course(&rim, true).unwrap();
        let mut plain = table(&g);
        plain.cut(&cap, &[true; 8], true, false).unwrap();
        let areas = plain.areas();
        let whole = plain.flatten(&areas, true).remove(0).unwrap();
        assert!(whole.stretch.mean > 0.02 && whole.stretch.folded == 0, "{:?}", whole.stretch);
        // A round shape without a corner is given three.
        assert_eq!(whole.edges.len(), 3);
        let mut cut = table(&g);
        cut.cut(&cap, &[true; 8], true, false).unwrap();
        let tip = spot(&g, 0.0, 0.0, 100.0);
        cut.cut(&g.course(&[(rim[0].0, false), (tip, false)], false).unwrap(), &[false], false, false)
            .unwrap();
        cut.tie_ends(4.0);
        let areas = cut.areas();
        assert_eq!(areas.len(), 1, "a line that ends inside parts nothing");
        let darted = cut.flatten(&areas, true).remove(0).unwrap();
        assert!(
            darted.stretch.mean < 0.75 * whole.stretch.mean,
            "{:?} against {:?}",
            darted.stretch,
            whole.stretch
        );
        // The two sides of the dart are as long as each other and open.
        let side: Vec<&Vec<u32>> = darted
            .edges
            .iter()
            .zip(&darted.along)
            .filter(|(_, e)| darted.along.iter().any(|f| f.iter().rev().eq(e.iter())))
            .map(|e| e.0)
            .collect();
        assert_eq!(side.len(), 2);
        let p = |i: u32| darted.points[i as usize];
        let gap = [side[0][0], *side[0].last().unwrap()]
            .iter()
            .flat_map(|&i| [side[1][0], *side[1].last().unwrap()].map(|j| p(i).distance(p(j))))
            .fold(0.0f32, f32::max);
        assert!(gap > 20.0, "the dart opens {gap}");
        // Not a dart: the same area, whole, with the line drawn on it.
        let drawn = cut.flatten(&areas, false).remove(0).unwrap();
        assert_eq!(drawn.inside.len(), 1);
        assert!((drawn.stretch.mean - whole.stretch.mean).abs() < 0.004);
    }

    #[test]
    fn a_line_can_be_asked_to_come_out_straight() {
        let g = Ground::new(ball(120.0, 48, 32));
        let p = |u: f32, v: f32| {
            let (x, y) = (120.0 * u.sin() * v.cos(), 120.0 * v.sin());
            spot(&g, x, y, (120.0f32 * 120.0 - x * x - y * y).max(0.0).sqrt())
        };
        let square =
            [(p(-0.6, -0.5), false), (p(0.6, -0.5), false), (p(0.6, 0.5), false), (p(-0.6, 0.5), false)];
        for straight in [false, true] {
            let mut t = table(&g);
            let course = g.course(&square, true).unwrap();
            t.cut(&course[..1], &[false], false, straight).unwrap();
            t.cut(&course[1..], &[false; 3], false, false).unwrap();
            let areas = t.areas();
            assert_eq!(areas.len(), 1);
            let flat = t.flatten(&areas, true).remove(0).unwrap();
            let bow = |e: &Vec<u32>| {
                let q = |i: u32| flat.points[i as usize];
                let (a, b) = (q(e[0]), q(*e.last().unwrap()));
                let d = (b - a).normalized();
                e.iter().map(|&i| (q(i) - a).cross(d).abs()).fold(0.0f32, f32::max)
            };
            let least = flat.edges.iter().map(bow).fold(f32::MAX, f32::min);
            assert_eq!(flat.straight.iter().filter(|s| **s).count(), usize::from(straight));
            if straight {
                let k = flat.straight.iter().position(|s| *s).unwrap();
                assert!(bow(&flat.edges[k]) < 0.4, "bows {}", bow(&flat.edges[k]));
            } else {
                assert!(least > 1.5, "bows only {least}");
            }
        }
    }

    /// Rays towards the body from a place in front of it or behind it.
    fn on_body(g: &Ground, x: f32, y: f32, front: bool) -> Spot {
        let from = Vec3 { x, y, z: if front { 900.0 } else { -900.0 } };
        g.skin.hit(from, Vec3 { x: 0.0, y: 0.0, z: if front { -1.0 } else { 1.0 } }).unwrap().0
    }

    #[test]
    fn a_body_is_dressed_piece_by_piece() {
        let (body, lm) = crate::human::build(&cc_core::doc::Avatar::preset(cc_core::doc::Body::Female));
        let g = Ground::new(Skin::of_body(&body));
        let t0 = std::time::Instant::now();
        let mut t = table(&g);
        eprintln!("table {:?}, {} triangles", t0.elapsed(), g.skin.triangles.len());
        let (w, b, n) = (lm.waist_y, lm.bust_y, lm.neck_y);
        eprintln!(
            "waist {w} bust {b} neck {n} shoulder {:?} armpit {} bust {:?}",
            lm.shoulder, lm.armpit_y, lm.bust
        );
        let side = 0.8 * lm.waist.x;
        let line = |pts: &[(f32, f32, bool)], front: bool| -> Vec<(Spot, bool)> {
            pts.iter().map(|p| (on_body(&g, p.0, p.1, front), p.2)).collect()
        };
        let shoulder = lm.shoulder.x - 15.0;
        let outline = line(
            &[
                (0.0, w, false),
                (side, w, false),
                (0.78 * lm.bust.x, lm.armpit_y - 20.0, false),
                (shoulder - 35.0, lm.armpit_y + 50.0, true),
                (shoulder, lm.shoulder_y - 25.0, false),
                (60.0, n - 25.0, false),
                (35.0, n - 70.0, true),
                (0.0, n - 90.0, false),
            ],
            true,
        );
        let t0 = std::time::Instant::now();
        let course = g.course(&outline, true).unwrap();
        eprintln!("course {:?}", t0.elapsed());
        t.cut(&course, &outline.iter().map(|o| o.1).collect::<Vec<_>>(), true, false).unwrap();
        let areas = t.areas();
        eprintln!("areas {:?} {:?}", areas.iter().map(|a| a.size / 100.0).collect::<Vec<_>>(), t0.elapsed());
        let flat = t.flatten(&areas, true);
        for f in flat {
            eprintln!("{:?} {:?}", f.map(|f| (f.stretch, f.points.len(), f.edges.len())), t0.elapsed());
        }
        let dart = line(&[(0.45 * side, w, false), (lm.bust.x * 0.55, b - 10.0, false)], true);
        t.cut(&g.course(&dart, false).unwrap(), &[false], false, false).unwrap();
        t.tie_ends(4.0);
        let areas = t.areas();
        let t0 = std::time::Instant::now();
        for f in t.flatten(&areas, true) {
            eprintln!("dart {:?} {:?}", f.map(|f| (f.stretch, f.points.len(), f.edges.len())), t0.elapsed());
        }
    }
}
