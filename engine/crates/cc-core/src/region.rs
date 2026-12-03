//! Areas enclosed by lines: several shapes joined, cut by one another or taken apart, and the shape
//! that some lines enclose. Curves stay curves: an edge of the result is an edge it was made from, or
//! the part of one.

use crate::geom;
use crate::math::{v2, Vec2};
use std::collections::BTreeMap;

/// Places closer than this (millimetres) are one.
const SAME: f32 = 0.05;
/// How far to either side of a line its sides are looked at; beyond what `SAME` can move.
const BESIDE: f32 = 0.15;
/// Areas below this (square millimetres) are left over from lines that almost coincide.
const SLIVER: f32 = 20.0;

/// An edge of something: a straight line, or a curve with its Bézier controls.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub start: Vec2,
    pub controls: Vec<Vec2>,
    pub end: Vec2,
}

impl Stroke {
    pub fn line(&self) -> Vec<Vec2> {
        geom::bezier_polyline(self.start, &self.controls, self.end)
    }

    /// The controls of the part between two shares of its length, backwards when the first is larger.
    fn part(&self, from: f32, to: f32) -> Vec<Vec2> {
        if self.controls.is_empty() {
            return Vec::new();
        }
        let (low, high) = (from.min(to), from.max(to));
        let (mut start, mut controls, mut end) = (self.start, self.controls.clone(), self.end);
        if high < 0.9999 {
            (controls, end, _) = geom::split_bezier(start, &controls, end, high);
        }
        if low > 1e-4 {
            let (_, at, rest) = geom::split_bezier(start, &controls, end, low / high);
            (start, controls) = (at, rest);
        }
        debug_assert!(start.is_finite() && end.is_finite());
        if from > to {
            controls.reverse();
        }
        controls
    }
}

/// A corner of a result and the edge that leaves it.
#[derive(Clone, Debug)]
pub struct Corner {
    pub p: Vec2,
    pub controls: Vec<Vec2>,
    /// The stroke the edge is the whole of, running the same way, if it is.
    pub whole: Option<usize>,
    /// The stroke the edge is a part of.
    pub stroke: usize,
}

pub type Ring = Vec<Corner>;

/// The outline of a ring as a polygon.
pub fn polygon(ring: &Ring) -> Vec<Vec2> {
    let n = ring.len();
    (0..n)
        .flat_map(|i| {
            let mut line = geom::bezier_polyline(ring[i].p, &ring[i].controls, ring[(i + 1) % n].p);
            line.pop();
            line
        })
        .collect()
}

/// A short straight piece of a stroke between two points of the web.
#[derive(Clone, Copy, Debug)]
struct Side {
    a: u32,
    b: u32,
    stroke: usize,
    /// The shares of the stroke's length at `a` and `b`.
    ta: f32,
    tb: f32,
}

impl Side {
    fn back(self) -> Side {
        Side { a: self.b, b: self.a, ta: self.tb, tb: self.ta, ..self }
    }
}

/// Lines laid over each other, cut wherever they meet.
pub struct Web {
    strokes: Vec<Stroke>,
    points: Vec<Vec2>,
    sides: Vec<Side>,
}

impl Web {
    pub fn new(strokes: Vec<Stroke>) -> Web {
        struct Piece {
            stroke: usize,
            p: Vec2,
            q: Vec2,
            t: [f32; 2],
            cuts: Vec<f32>,
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for (stroke, s) in strokes.iter().enumerate() {
            let line = s.line();
            let total = geom::polyline_length(&line).max(1e-6);
            let mut walked = 0.0;
            for w in line.windows(2) {
                let next = walked + w[0].distance(w[1]);
                let t = [walked / total, next / total];
                if next > walked {
                    pieces.push(Piece { stroke, p: w[0], q: w[1], t, cuts: vec![0.0, 1.0] });
                }
                walked = next;
            }
        }
        for i in 0..pieces.len() {
            for j in i + 1..pieces.len() {
                let (head, tail) = pieces.split_at_mut(j);
                let (a, b) = (&mut head[i], &mut tail[0]);
                let apart = |u: f32, v: f32, s: f32, t: f32| u.max(v) + SAME < s.min(t);
                if apart(a.p.x, a.q.x, b.p.x, b.q.x)
                    || apart(b.p.x, b.q.x, a.p.x, a.q.x)
                    || apart(a.p.y, a.q.y, b.p.y, b.q.y)
                    || apart(b.p.y, b.q.y, a.p.y, a.q.y)
                {
                    continue;
                }
                if let Some((t, u)) = geom::crossing(a.p, a.q, b.p, b.q) {
                    a.cuts.push(t);
                    b.cuts.push(u);
                }
                // An end that lies on the other: lines that run together are cut alike.
                for end in [b.p, b.q] {
                    let (q, t) = geom::closest_on_segment(end, a.p, a.q);
                    if q.distance(end) < SAME {
                        a.cuts.push(t);
                    }
                }
                for end in [a.p, a.q] {
                    let (q, t) = geom::closest_on_segment(end, b.p, b.q);
                    if q.distance(end) < SAME {
                        b.cuts.push(t);
                    }
                }
            }
        }
        let mut web = Web { strokes, points: Vec::new(), sides: Vec::new() };
        // Points by the cell they are in, so that near ones are found without looking at all.
        let mut cells: BTreeMap<(i32, i32), Vec<u32>> = BTreeMap::new();
        let mut known: BTreeMap<(u32, u32), ()> = BTreeMap::new();
        for piece in &mut pieces {
            piece.cuts.sort_by(f32::total_cmp);
            let mut before: Option<(u32, f32)> = None;
            for &t in &piece.cuts {
                let p = piece.p.lerp(piece.q, t);
                let cell = |v: f32| (v / 1.0).floor() as i32;
                let (cx, cy) = (cell(p.x), cell(p.y));
                let found = (cx - 1..=cx + 1)
                    .flat_map(|x| (cy - 1..=cy + 1).map(move |y| (x, y)))
                    .filter_map(|c| cells.get(&c))
                    .flatten()
                    .copied()
                    .find(|&i| web.points[i as usize].distance(p) < SAME);
                let here = found.unwrap_or_else(|| {
                    web.points.push(p);
                    cells.entry((cx, cy)).or_default().push(web.points.len() as u32 - 1);
                    web.points.len() as u32 - 1
                });
                let at = piece.t[0] + (piece.t[1] - piece.t[0]) * t;
                if let Some((last, from)) = before {
                    if last != here && known.insert((last.min(here), last.max(here)), ()).is_none() {
                        web.sides.push(Side { a: last, b: here, stroke: piece.stroke, ta: from, tb: at });
                    }
                    if last != here {
                        before = Some((here, at));
                    }
                } else {
                    before = Some((here, at));
                }
            }
        }
        web
    }

    /// Calls back with a place on each side of every line: somewhere in every area there is.
    pub fn beside(&self, mut look: impl FnMut(Vec2)) {
        for s in &self.sides {
            let (a, b) = (self.at(s.a), self.at(s.b));
            let d = (b - a).normalized();
            let (middle, n) = ((a + b) * 0.5, v2(-d.y, d.x) * BESIDE);
            look(middle + n);
            look(middle - n);
        }
    }

    fn at(&self, i: u32) -> Vec2 {
        self.points[i as usize]
    }

    /// The areas where what `inside` says of a place is `wanted`, as rings: those that run
    /// counter-clockwise are outlines, the others holes.
    pub fn areas<T: PartialEq>(&self, inside: impl Fn(Vec2) -> T, wanted: impl Fn(&T) -> bool) -> Vec<Ring> {
        let mut border: Vec<Side> = Vec::new();
        for &s in &self.sides {
            let (a, b) = (self.at(s.a), self.at(s.b));
            let d = (b - a).normalized();
            let (middle, n) = ((a + b) * 0.5, v2(-d.y, d.x) * BESIDE);
            match (wanted(&inside(middle + n)), wanted(&inside(middle - n))) {
                (true, false) => border.push(s),
                (false, true) => border.push(s.back()),
                _ => {}
            }
        }
        let mut rings = Vec::new();
        while let Some(first) = border.pop() {
            let mut walk = vec![first];
            while walk[walk.len() - 1].b != first.a {
                let last = walk[walk.len() - 1];
                let back = self.at(last.a) - self.at(last.b);
                // The area is to the left: its next side is the first one clockwise from where the
                // last came from.
                let turn = |s: &Side| {
                    let d = self.at(s.b) - self.at(s.a);
                    let angle = back.cross(d).atan2(back.dot(d));
                    if angle >= -1e-6 {
                        std::f32::consts::TAU - angle
                    } else {
                        -angle
                    }
                };
                let next = (0..border.len())
                    .filter(|&k| border[k].a == last.b)
                    .min_by(|&i, &j| turn(&border[i]).total_cmp(&turn(&border[j])));
                let Some(k) = next else { break };
                walk.push(border.swap_remove(k));
            }
            if walk[walk.len() - 1].b == first.a {
                rings.extend(self.ring(&walk));
            }
        }
        rings
    }

    /// The outside of all that the lines enclose together, if they enclose anything.
    pub fn enclosed(&self) -> Option<Ring> {
        let mut sides = self.sides.clone();
        // Lines that lead nowhere enclose nothing.
        loop {
            let mut ends = vec![0u32; self.points.len()];
            for s in &sides {
                ends[s.a as usize] += 1;
                ends[s.b as usize] += 1;
            }
            let before = sides.len();
            sides.retain(|s| ends[s.a as usize] > 1 && ends[s.b as usize] > 1);
            if sides.len() == before {
                break;
            }
        }
        let both: Vec<Side> = sides.iter().flat_map(|s| [*s, s.back()]).collect();
        let lowest = both.iter().map(|s| s.a).min_by(|&i, &j| {
            let (p, q) = (self.at(i), self.at(j));
            p.y.total_cmp(&q.y).then(p.x.total_cmp(&q.x))
        })?;
        // Round the outside, counter-clockwise: at each point the first side met sweeping through it.
        let next = |at: u32, back: Vec2| {
            let turn = |s: &Side| {
                let d = self.at(s.b) - self.at(s.a);
                let angle = back.cross(d).atan2(back.dot(d));
                if angle <= 1e-6 {
                    angle + std::f32::consts::TAU
                } else {
                    angle
                }
            };
            both.iter().filter(|s| s.a == at).min_by(|s, t| turn(s).total_cmp(&turn(t))).copied()
        };
        let first = next(lowest, v2(0.0, -1.0))?;
        let mut walk = vec![first];
        while walk[walk.len() - 1].b != lowest && walk.len() <= both.len() {
            let last = walk[walk.len() - 1];
            walk.push(next(last.b, self.at(last.a) - self.at(last.b))?);
        }
        self.ring(&walk)
    }

    /// The sides of a closed walk as edges: those that follow each other on one stroke are one.
    fn ring(&self, walk: &[Side]) -> Option<Ring> {
        let n = walk.len();
        let area = geom::signed_area(&walk.iter().map(|s| self.at(s.a)).collect::<Vec<_>>());
        if area.abs() < SLIVER {
            return None;
        }
        let follows = |s: &Side, t: &Side| {
            s.stroke == t.stroke
                && (s.tb - t.ta).abs() < 2e-3
                && (s.tb > s.ta) == (t.tb > t.ta)
                && (1e-4..=0.9999).contains(&t.ta)
        };
        let start = (0..n).find(|&i| !follows(&walk[(i + n - 1) % n], &walk[i])).unwrap_or(0);
        let mut runs: Vec<(Side, Side)> = Vec::new();
        for k in 0..n {
            let s = walk[(start + k) % n];
            match runs.last_mut() {
                Some(run) if follows(&run.1, &s) => run.1 = s,
                _ => runs.push((s, s)),
            }
        }
        let mut ring: Ring = runs
            .iter()
            .map(|(a, b)| {
                let whole = a.ta < 1e-4 && b.tb > 0.9999;
                let controls = self.strokes[a.stroke].part(a.ta, b.tb);
                Corner { p: self.at(a.a), controls, whole: whole.then_some(a.stroke), stroke: a.stroke }
            })
            .collect();
        // Where two straight edges of different things go on in one line there is no corner.
        let mut k = 0;
        while k < ring.len() && ring.len() > 3 {
            let m = ring.len();
            let (before, here, after) = (&ring[(k + m - 1) % m], &ring[k], &ring[(k + 1) % m]);
            let (u, v) = ((here.p - before.p).normalized(), (after.p - here.p).normalized());
            let joined = runs[(k + m - 1) % m].1.stroke != runs[k].0.stroke;
            let straight = before.controls.is_empty() && here.controls.is_empty();
            if joined && straight && u.dot(v) > 0.0 && u.cross(v).abs() < 0.004 {
                let b = (k + m - 1) % m;
                ring[b].whole = None;
                runs[b].1 = runs[k].1;
                ring.remove(k);
                runs.remove(k);
            } else {
                k += 1;
            }
        }
        // An outline has at least three corners.
        while ring.len() < 3 {
            let k = (0..ring.len()).max_by_key(|&k| ring[k].controls.len())?;
            let end = ring[(k + 1) % ring.len()].p;
            let (first, p, second) = if ring[k].controls.is_empty() {
                (vec![], ring[k].p.lerp(end, 0.5), vec![])
            } else {
                geom::split_bezier(ring[k].p, &ring[k].controls, end, 0.5)
            };
            (ring[k].controls, ring[k].whole) = (first, None);
            let stroke = ring[k].stroke;
            ring.insert(k + 1, Corner { p, controls: second, whole: None, stroke });
        }
        Some(ring)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(corners: &[(f32, f32)]) -> Vec<Stroke> {
        let n = corners.len();
        let p = |i: usize| v2(corners[i % n].0, corners[i % n].1);
        (0..n).map(|i| Stroke { start: p(i), controls: vec![], end: p(i + 1) }).collect()
    }

    fn square(x: f32, y: f32, size: f32) -> Vec<Stroke> {
        shape(&[(x, y), (x + size, y), (x + size, y + size), (x, y + size)])
    }

    fn poly(s: &[Stroke]) -> Vec<Vec2> {
        s.iter().flat_map(|s| s.line()[..s.line().len() - 1].to_vec()).collect()
    }

    fn area(r: &Ring) -> f32 {
        geom::signed_area(&polygon(r))
    }

    fn two(a: &[Stroke], b: &[Stroke], wanted: fn(&(bool, bool)) -> bool) -> Vec<Ring> {
        let (p, q) = (poly(a), poly(b));
        let web = Web::new([a.to_vec(), b.to_vec()].concat());
        web.areas(|x| (geom::point_in_polygon(x, &p), geom::point_in_polygon(x, &q)), wanted)
    }

    #[test]
    fn two_squares_are_joined_cut_and_taken_apart() {
        let (a, b) = (square(0.0, 0.0, 100.0), square(60.0, 60.0, 100.0));
        let joined = two(&a, &b, |s| s.0 || s.1);
        assert_eq!((joined.len(), joined[0].len()), (1, 8));
        assert!((area(&joined[0]) - 18_400.0).abs() < 1.0);
        let cut = two(&a, &b, |s| s.0 && !s.1);
        assert_eq!((cut.len(), cut[0].len()), (1, 6));
        assert!((area(&cut[0]) - 8_400.0).abs() < 1.0);
        let shared = two(&a, &b, |s| s.0 && s.1);
        assert!((area(&shared[0]) - 1_600.0).abs() < 1.0);
        assert!(shared[0].iter().all(|c| c.controls.is_empty()));
    }

    #[test]
    fn pieces_that_share_a_side_become_one_without_its_corners() {
        let joined = two(&square(0.0, 0.0, 100.0), &square(100.02, 0.0, 100.0), |s| s.0 || s.1);
        assert_eq!((joined.len(), joined[0].len()), (1, 4), "{joined:?}");
        assert!((area(&joined[0]) - 20_002.0).abs() < 8.0);
        // Only touching at a corner, they stay two.
        let apart = two(&square(0.0, 0.0, 100.0), &square(100.0, 100.0, 100.0), |s| s.0 || s.1);
        assert_eq!(apart.len(), 2);
    }

    #[test]
    fn a_cutter_inside_leaves_a_hole_and_a_curve_stays_a_curve() {
        let holed = two(&square(0.0, 0.0, 100.0), &square(30.0, 30.0, 40.0), |s| s.0 && !s.1);
        let mut areas: Vec<f32> = holed.iter().map(area).collect();
        areas.sort_by(f32::total_cmp);
        assert!((areas[0] + 1_600.0).abs() < 1.0 && (areas[1] - 10_000.0).abs() < 1.0);
        // A square whose top bulges, cut across the bulge.
        let mut a = square(0.0, 0.0, 100.0);
        a[2].controls = vec![v2(70.0, 160.0), v2(30.0, 160.0)];
        let whole = geom::signed_area(&poly(&a));
        let left =
            two(&a, &shape(&[(50.0, -10.0), (200.0, -10.0), (200.0, 300.0), (50.0, 300.0)]), |s| s.0 && !s.1);
        assert!((area(&left[0]) - 0.5 * whole).abs() < 4.0, "{} {whole}", area(&left[0]));
        assert_eq!(left[0].iter().filter(|c| c.controls.len() == 2).count(), 1);
        assert_eq!(left[0].iter().filter(|c| c.whole.is_some()).count(), 1);
    }

    #[test]
    fn lines_that_cross_enclose_a_shape() {
        let line = |a: (f32, f32), b: (f32, f32)| Stroke {
            start: v2(a.0, a.1),
            controls: vec![],
            end: v2(b.0, b.1),
        };
        let mut lines = vec![
            line((-10.0, 0.0), (110.0, 0.0)),
            line((100.0, -10.0), (100.0, 80.0)),
            line((120.0, 70.0), (-20.0, 70.0)),
            line((0.0, 90.0), (0.0, -5.0)),
        ];
        let ring = Web::new(lines.clone()).enclosed().unwrap();
        assert_eq!(ring.len(), 4);
        assert!((area(&ring) - 7_000.0).abs() < 1.0);
        lines.pop();
        assert!(Web::new(lines).enclosed().is_none());
    }
}
