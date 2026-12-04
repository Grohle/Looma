//! Cutting on the fold: the half of a piece that lies on doubled fabric, the whole of one that is
//! drawn as a half, and which pieces come out of one cut.

use super::Session;
use cc_core::doc::{reverse, Allowance, Id, Notch, Pattern, Point, Role, Symbol};
use cc_core::geom;
use cc_core::math::{v2, Vec2};
use cc_core::production::{MirrorCut, OnFold};
use cc_core::region::{Stroke, Web};

/// How far (millimetres) two halves may differ and still be one the mirror of the other.
const ALIKE: f32 = 2.0;

/// Moves everything of a piece.
fn place(p: &mut Pattern, to: impl Fn(Vec2) -> Vec2) {
    for q in p.points.iter_mut() {
        q.p = to(q.p);
        q.curve.iter_mut().for_each(|c| *c = to(*c));
    }
    p.move_inner(to);
}

/// Whether one outline is another seen in a mirror that stands upright, wherever each of them is.
fn mirrored(a: &[Vec2], b: &[Vec2]) -> bool {
    let middle = |p: &[Vec2]| {
        let (lo, hi) = geom::bounds(p);
        (lo + hi) * 0.5
    };
    let size = |p: &[Vec2]| {
        let (lo, hi) = geom::bounds(p);
        hi - lo
    };
    let (s, t) = (size(a), size(b));
    if (s.x - t.x).abs() > ALIKE || (s.y - t.y).abs() > ALIKE {
        return false;
    }
    let (m, n) = (middle(a), middle(b));
    a.iter().all(|&q| geom::distance_to_polygon(v2(2.0 * m.x - q.x, q.y) - m + n, b) < ALIKE)
}

/// The grain upright.
fn upright(p: &Pattern) -> Vec<Vec2> {
    let turn = -p.cutting.grain.to_radians();
    p.outline().iter().map(|q| q.rotated(turn)).collect()
}

/// The right half of a piece, its cut edge on the fold: on x = 0, the piece to its right.
fn half(p: &Pattern) -> Option<Pattern> {
    let mut p = p.clone();
    let turn = -p.cutting.grain.to_radians();
    place(&mut p, |q| q.rotated(turn));
    p.cutting.grain = 0.0;
    let outline = p.outline();
    let (lo, hi) = geom::bounds(&outline);
    let x = (lo.x + hi.x) * 0.5;
    place(&mut p, |q| q - v2(x, 0.0));
    let outline = p.outline();
    let n = p.points.len();
    let mut strokes: Vec<Stroke> = (0..n)
        .map(|i| Stroke { start: p.points[i].p, controls: p.edge_controls(i), end: p.points[(i + 1) % n].p })
        .collect();
    strokes.push(Stroke { start: v2(0.0, lo.y - 50.0), controls: vec![], end: v2(0.0, hi.y + 50.0) });
    let right = |q: Vec2| q.x > 0.0 && geom::point_in_polygon(q, &outline);
    let mut rings = Web::new(strokes).areas(right, |r| *r);
    if rings.len() != 1 {
        return None;
    }
    let ring = rings.pop()?;
    let mut out = Vec::new();
    let mut widths = Vec::new();
    let mut notches = Vec::new();
    for (k, c) in ring.iter().enumerate() {
        // Never stored: any number that is nobody's will do.
        let id = u32::MAX - k as u32;
        out.push(Point { id, p: c.p, curve: c.controls.clone(), bezier: !c.controls.is_empty() });
        let Some(from) = p.points.get(c.stroke).map(|q| q.id) else { continue };
        widths.extend(p.allowance_at(from).map(|a| Allowance { point: id, ..a.clone() }));
        if c.whole.is_some() {
            notches.extend(
                p.cutting
                    .notches
                    .iter()
                    .filter(|n| n.point == from)
                    .map(|n| Notch { point: id, ..n.clone() }),
            );
        }
    }
    p.points = out;
    p.cutting.allowances = widths;
    p.cutting.notches = notches;
    p.inner.retain(|l| l.polyline().iter().any(|q| q.x > 0.5));
    Some(p)
}

/// A half with the edge `i` on the fold: on x = 0, the piece to its right.
fn on_edge(p: &Pattern, i: usize) -> Pattern {
    let (s, e) = (p.points[i].p, p.points[(i + 1) % p.points.len()].p);
    let d = (e - s).normalized();
    let into = v2(-d.y, d.x);
    let mut out = p.clone();
    place(&mut out, |q| v2((q - s).dot(into), -(q - s).dot(d)));
    out.cutting.grain = 0.0;
    out.cutting.allowances.retain(|a| a.point != p.points[i].id);
    out
}

/// The whole of a piece drawn as a half, unfolded about its edge `i`.
fn whole(p: &Pattern, i: usize) -> Pattern {
    let n = p.points.len();
    let (s, e) = (p.points[i].p, p.points[(i + 1) % n].p);
    let u = (e - s).normalized();
    let mirror = |q: Vec2| s + u * (2.0 * (q - s).dot(u)) - (q - s);
    // Round from the end of the fold to its start, then the same seen in the mirror, backwards.
    let mut first: Vec<Point> = (1..=n).map(|k| p.points[(i + k) % n].clone()).collect();
    if let Some(last) = first.last_mut() {
        (last.curve, last.bezier) = (vec![], false);
    }
    let mut second = first.clone();
    for (k, q) in second.iter_mut().enumerate() {
        q.id = u32::MAX - k as u32;
        q.p = mirror(q.p);
        q.curve.iter_mut().for_each(|c| *c = mirror(*c));
    }
    let names: Vec<(Id, Id)> = first.iter().zip(&second).map(|(a, b)| (a.id, b.id)).collect();
    reverse(&mut second, false);
    // The ends of the fold belong to both halves.
    let mut out = p.clone();
    out.points = first[..n - 1].to_vec();
    out.points.extend_from_slice(&second[..n - 1]);
    // What lay on an edge lies on its image, which starts at the image of its end.
    let image = |edge: Id| {
        let k = names.iter().position(|x| x.0 == edge)?;
        Some(names.get(k + 1)?.1)
    };
    let widths = p.cutting.allowances.clone();
    for w in widths {
        out.cutting.allowances.extend(image(w.point).map(|point| Allowance { point, ..w.clone() }));
    }
    for x in p.cutting.notches.iter() {
        let Some(point) = image(x.point) else { continue };
        out.cutting.notches.push(Notch { point, at: 1.0 - x.at, angle: -x.angle, ..x.clone() });
    }
    for x in p.cutting.symbols.iter() {
        let Some(point) = image(x.point) else { continue };
        out.cutting.symbols.push(Symbol { point, at: 1.0 - x.at, ..x.clone() });
    }
    let copies: Vec<_> = p
        .inner
        .iter()
        .map(|l| {
            let mut l = l.clone();
            for q in l.points.iter_mut() {
                q.p = mirror(q.p);
                q.curve.iter_mut().for_each(|c| *c = mirror(*c));
            }
            l.make_counter_clockwise();
            l
        })
        .collect();
    out.inner.extend(copies);
    let gone = p.points[i].id;
    out.cutting.allowances.retain(|a| a.point != gone);
    out
}

impl Session {
    /// Whether the piece lies on the fold of its fabric, as the fabric is laid now.
    pub(super) fn lies_on_fold(&self, pattern: Id) -> bool {
        let p = &self.doc.production;
        p.piece(pattern).on_fold != OnFold::No
            && self.doc.pattern(pattern).is_some_and(|q| p.roll(q.fabric).doubled())
    }

    /// A piece as the scissors take it: its half on the fold, or the whole of a half.
    pub(super) fn as_cut(&self, piece: Pattern) -> Pattern {
        let info = self.doc.production.piece(piece.id);
        let folded = self.doc.production.roll(piece.fabric).doubled();
        let edge = piece.point_index(info.fold_edge);
        match (info.on_fold, edge) {
            (OnFold::Middle, _) if folded => half(&piece).unwrap_or(piece),
            (OnFold::Edge, Some(i)) if folded => on_edge(&piece, i),
            (OnFold::Edge, Some(i)) => whole(&piece, i),
            _ => piece,
        }
    }

    /// Whether a piece is the same on both sides of its middle, along its grain.
    pub(super) fn is_symmetric(&self, piece: &Pattern) -> bool {
        let line = upright(piece);
        mirrored(&line, &line)
    }

    /// The pieces of a fabric that are each other's other hand, two by two: one of each comes out of a
    /// cut of doubled fabric. Every piece is in one pair at most.
    pub(super) fn hands(&self, fabric: Id) -> Vec<(Id, Id)> {
        let info = |p: &Pattern| self.doc.production.piece(p.id);
        let alone: Vec<(&Pattern, Vec<Vec2>, f32)> = self
            .doc
            .patterns
            .iter()
            .filter(|q| q.fabric == fabric && q.cutting.role != Role::Template)
            .filter(|q| info(q).on_fold == OnFold::No && info(q).mirror == MirrorCut::None)
            .map(|q| (q, upright(q), q.area()))
            .collect();
        let size = |p: &Pattern| self.doc.production.graded(p.id).map(|g| g.group);
        let mut out: Vec<(Id, Id)> = Vec::new();
        for (i, (p, line, area)) in alone.iter().enumerate() {
            let taken = |id: Id| out.iter().any(|x| x.0 == id || x.1 == id);
            if taken(p.id) {
                continue;
            }
            let rule = |p: &Pattern| (info(p).lay, info(p).lay_turn, info(p).motif, p.cutting.count, size(p));
            let other = alone[i + 1..].iter().find(|(q, there, a)| {
                !taken(q.id) && rule(p) == rule(q) && (a - area).abs() < 0.01 * area && mirrored(line, there)
            });
            out.extend(other.map(|(q, ..)| (p.id, q.id)));
        }
        out
    }

    /// On doubled fabric every cut comes out twice, one the mirror of the other. Whether both are
    /// wanted: of a piece that is alike on both sides, or whose second is the other hand.
    pub(super) fn comes_in_pairs(&self, piece: &Pattern) -> bool {
        self.doc.production.piece(piece.id).mirror != MirrorCut::None || self.is_symmetric(piece)
    }
}
