//! A piece in another size, and measures taken on flat pieces.
//!
//! A corner with a rule moves by what the rule says for the size. The corners between two of those
//! go along with them, in proportion to how far along the outline they are; so do the curves, in
//! proportion to where along their edge each of their points is. A curve whose two ends move alike
//! moves without changing.

use crate::doc::{Document, Id, Pattern, TackEnd};
use crate::geom;
use crate::math::{v2, Vec2};
use crate::production::{Anchor, Axes, Graded, NotchMode, Pom, Rule, Spot, Stack, StackOn, Taken};
use std::borrow::Cow;

/// How far each corner of the outline moves in a size.
pub fn corner_moves(p: &Pattern, g: &Graded, size: Id) -> Vec<Vec2> {
    let n = p.points.len();
    let own: Vec<Option<Vec2>> =
        p.points.iter().map(|pt| g.rules.iter().find(|r| r.point == pt.id).map(|r| r.at(size))).collect();
    let mut out: Vec<Vec2> = own.iter().map(|m| m.unwrap_or(Vec2::ZERO)).collect();
    // With a single rule there is nothing to go between: the rest of the piece stays.
    if own.iter().flatten().count() < 2 {
        return out;
    }
    let lengths: Vec<f32> = (0..n).map(|i| geom::polyline_length(&p.edge_polyline(i))).collect();
    for i in 0..n {
        if own[i].is_some() {
            continue;
        }
        let (mut before, mut walked) = (i, 0.0);
        while own[before].is_none() {
            before = (before + n - 1) % n;
            walked += lengths[before];
        }
        let (mut after, mut left) = (i, 0.0);
        while own[after].is_none() {
            left += lengths[after];
            after = (after + 1) % n;
        }
        let t = if walked + left > 0.0 { walked / (walked + left) } else { 0.0 };
        let (a, b) = (own[before].unwrap_or(Vec2::ZERO), own[after].unwrap_or(Vec2::ZERO));
        out[i] = a.lerp(b, t);
    }
    out
}

/// The piece in a size: the same points, seams and marks, another shape.
pub fn in_size(p: &Pattern, g: &Graded, size: Id) -> Pattern {
    let moves = corner_moves(p, g, size);
    let n = p.points.len();
    let mut out = p.clone();
    for i in 0..n {
        let (a, b) = (moves[i], moves[(i + 1) % n]);
        let (start, end) = (p.points[i].p, p.points[(i + 1) % n].p);
        out.points[i].p = start + a;
        let curve = &p.points[i].curve;
        if curve.is_empty() {
            continue;
        }
        let along = |t: f32| a.lerp(b, t);
        if p.points[i].bezier {
            // Anchors by their distance along the edge, and their handles a third of a span away:
            // a Bézier curve with its handles moved so moves in proportion all along.
            let spans = curve.len().div_ceil(3);
            let mut at = vec![0.0f32];
            let mut from = start;
            for k in 0..spans {
                let to = curve.get(3 * k + 2).copied().unwrap_or(end);
                let span = geom::bezier_polyline(from, &curve[3 * k..3 * k + 2], to);
                at.push(at[k] + geom::polyline_length(&span));
                from = to;
            }
            let total = at[spans].max(1e-6);
            for (k, q) in curve.iter().enumerate() {
                let (span, third) = (k / 3, (k % 3 + 1) as f32 / 3.0);
                let t = at[span] + (at[span + 1] - at[span]) * third;
                out.points[i].curve[k] = *q + along(t / total);
            }
        } else {
            let line = p.edge_polyline(i);
            for (k, q) in curve.iter().enumerate() {
                out.points[i].curve[k] = *q + along(geom::distance_to_polyline(*q, &line).1);
            }
        }
    }
    let shape = out.clone();
    for notch in &mut out.cutting.notches {
        let Some(rule) = g.notches.iter().find(|r| r.notch == notch.id) else { continue };
        let Some(i) = p.point_index(notch.point) else { continue };
        let (was, now) =
            (geom::polyline_length(&p.edge_polyline(i)), geom::polyline_length(&shape.edge_polyline(i)));
        if rule.mode == NotchMode::Ratio || now <= 0.0 {
            continue;
        }
        let mut along = notch.at * was;
        if rule.mode == NotchMode::FixedStart {
            let by = rule.moves.iter().find(|(s, _)| *s == size).map_or(0.0, |m| m.1);
            along += if rule.reverse { -by } else { by };
        }
        notch.at = (along / now).clamp(0.0, 1.0);
    }
    // Lines inside and notes go where the cloth under them goes.
    out.move_inner(carrier(p, &shape));
    out
}

/// Where a point of a piece goes when the piece takes another shape.
pub fn carry(from: &Pattern, to: &Pattern, at: Vec2) -> Vec2 {
    carrier(from, to)(at)
}

/// Says where each point of a piece goes when the piece takes another shape: by its mean value
/// coordinates among the corners and the points between them, which follow any stretching exactly.
pub fn carrier(from: &Pattern, to: &Pattern) -> impl Fn(Vec2) -> Vec2 {
    let dense = |p: &Pattern| -> Vec<Vec2> {
        (0..p.points.len())
            .flat_map(|i| {
                let line = geom::resample(&p.edge_polyline(i), 8);
                line[..8].to_vec()
            })
            .collect()
    };
    let (a, b) = (dense(from), dense(to));
    move |at| {
        let n = a.len();
        if n != b.len() || n < 3 {
            return at;
        }
        // On the outline the coordinates are those of the two points beside it.
        let side = (0..n)
            .map(|i| (i, geom::closest_on_segment(at, a[i], a[(i + 1) % n])))
            .min_by(|p, q| p.1 .0.distance(at).total_cmp(&q.1 .0.distance(at)));
        if let Some((i, (q, t))) = side.filter(|s| s.1 .0.distance(at) < 0.05) {
            let by = (b[i] - a[i]).lerp(b[(i + 1) % n] - a[(i + 1) % n], t);
            return q + by + (at - q);
        }
        let half = |p: Vec2, q: Vec2| {
            let (u, v) = (p - at, q - at);
            // tan(angle / 2), with the sign of the turn.
            let (c, d) = (u.cross(v), u.dot(v));
            let len = u.length() * v.length();
            if len + d > 1e-6 * len {
                c / (len + d)
            } else {
                1.0e6f32.copysign(c)
            }
        };
        let (mut sum, mut moved) = (0.0, Vec2::ZERO);
        for i in 0..n {
            let (before, after) = (a[(i + n - 1) % n], a[(i + 1) % n]);
            let w = (half(before, a[i]) + half(a[i], after)) / a[i].distance(at);
            sum += w;
            moved += (b[i] - a[i]) * w;
        }
        if sum.abs() > 1e-9 && moved.is_finite() {
            at + moved * (1.0 / sum)
        } else {
            at
        }
    }
}

/// How the outline of a size is moved, and turned about a point, to line it up with the base: for
/// looking at sizes on top of each other.
pub fn stacked(base: &Pattern, size: &Pattern, stack: &Stack) -> impl Fn(Vec2) -> Vec2 {
    let corner = |p: &Pattern, id: Id| p.point_index(id).map_or(Vec2::ZERO, |i| p.points[i].p);
    let box_of = |p: &Pattern| p.bounds();
    let ((lo, hi), (slo, shi)) = (box_of(base), box_of(size));
    let (here, there) = match stack.on {
        StackOn::Point | StackOn::Segment => (corner(base, stack.point), corner(size, stack.point)),
        StackOn::Left => (v2(lo.x, 0.0), v2(slo.x, 0.0)),
        StackOn::Right => (v2(hi.x, 0.0), v2(shi.x, 0.0)),
        StackOn::Top => (v2(0.0, hi.y), v2(0.0, shi.y)),
        StackOn::Bottom => (v2(0.0, lo.y), v2(0.0, slo.y)),
        StackOn::Center => ((lo + hi) * 0.5, (slo + shi) * 0.5),
    };
    let mut by = here - there;
    match stack.axes {
        Axes::X => by.y = 0.0,
        Axes::Y => by.x = 0.0,
        Axes::Both => {}
    }
    // On a line, with both axes, the line itself falls on the base's.
    let turn = if stack.on == StackOn::Segment && stack.axes == Axes::Both {
        let (u, v) = (corner(base, stack.to) - here, corner(size, stack.to) - there);
        v.cross(u).atan2(v.dot(u))
    } else {
        0.0
    };
    move |q| (q - there).rotated(turn) + there + by
}

impl Document {
    /// The garment as it is made on the mannequin: in the sizes worn, or as it is drawn.
    pub fn as_worn(&self) -> Cow<'_, Document> {
        if self.production.worn.is_empty() {
            Cow::Borrowed(self)
        } else {
            Cow::Owned(self.in_sizes(&self.production.worn))
        }
    }

    /// The garment with each piece in the size of its group that is given, if one is. Points keep
    /// their ids, so seams and marks hold.
    pub fn in_sizes(&self, sizes: &[Id]) -> Document {
        let mut out = self.clone();
        for g in &self.production.graded {
            let Some(group) = self.production.group(g.group) else { continue };
            let Some(&size) = sizes.iter().find(|s| group.index(**s).is_some()) else { continue };
            let (Some(from), Some(to)) = (self.pattern(g.pattern), out.pattern_mut(g.pattern)) else {
                continue;
            };
            if size == group.base {
                continue;
            }
            *to = in_size(from, g, size);
            let to = to.clone();
            for pin in out.pins.iter_mut().filter(|p| p.pattern == from.id) {
                pin.at = carry(from, &to, pin.at);
            }
            for tack in out.tacks.iter_mut() {
                if tack.pattern == from.id {
                    tack.at = carry(from, &to, tack.at);
                }
                if let TackEnd::Cloth { pattern, at } = &mut tack.to {
                    if *pattern == from.id {
                        *at = carry(from, &to, *at);
                    }
                }
            }
        }
        out
    }

    /// After a piece was cut in parts: their corners that have no rule get the one that makes each
    /// part, in every size, what the whole would have been cut into. `whole` is the piece before, with
    /// its sizes.
    pub fn grade_parts(&mut self, whole: &Pattern, g: &Graded, parts: &[Id]) {
        let Some(group) = self.production.group(g.group).cloned() else { return };
        let onto: Vec<_> = group
            .sizes
            .iter()
            .filter(|s| s.id != group.base)
            .map(|s| (s.id, carrier(whole, &in_size(whole, g, s.id))))
            .collect();
        for &id in parts {
            let Some(points) = self.pattern(id).map(|p| p.points.clone()) else { continue };
            let Some(part) = self.production.graded_mut(id) else { continue };
            for point in points {
                if part.rules.iter().any(|r| r.point == point.id) {
                    continue;
                }
                let mut rule = Rule { point: point.id, moves: Vec::new() };
                onto.iter().for_each(|(s, to)| rule.set(*s, to(point.p) - point.p));
                part.rules.push(rule);
            }
        }
    }

    /// A place of a measure on the piece `shown`, which is the piece of this document in some size.
    pub fn spot(&self, anchor: &Anchor, shown: &Pattern) -> Option<Vec2> {
        Some(match anchor.at {
            Spot::Edge { point, at } => geom::point_at(&shown.line_of(point)?, at),
            Spot::Free(p) => {
                let own = self.pattern(anchor.pattern)?;
                if own.points == shown.points {
                    p
                } else {
                    carry(own, shown, p)
                }
            }
        })
    }

    /// The lines a measure follows on the pieces of `shown` (this garment in some sizes), each with
    /// its piece. Steps from one piece to another are left out: they are not measured.
    pub fn tape(&self, pom: &Pom, shown: &Document) -> Vec<(Id, Vec<Vec2>)> {
        let mut out = Vec::new();
        for run in &pom.runs {
            for pair in run.windows(2) {
                let [a, b] = pair else { continue };
                let Some(piece) = shown.pattern(a.pattern).filter(|_| a.pattern == b.pattern) else {
                    continue;
                };
                let (Some(p), Some(q)) = (self.spot(a, piece), self.spot(b, piece)) else { continue };
                let line = match (pom.taken, a.at, b.at) {
                    (Taken::Along, Spot::Edge { point: i, at: u }, Spot::Edge { point: j, at: v }) => {
                        along_outline(piece, (i, u), (j, v)).unwrap_or(vec![p, q])
                    }
                    (Taken::Xy, ..) => vec![p, v2(q.x, p.y), q],
                    _ => vec![p, q],
                };
                out.push((piece.id, line));
            }
        }
        out
    }

    /// What the tape reads on the flat pieces of `shown`.
    pub fn flat_measure(&self, pom: &Pom, shown: &Document) -> f32 {
        let of = |line: &Vec<Vec2>| match pom.taken {
            Taken::Xy => line[0].distance(line[line.len() - 1]),
            _ => geom::polyline_length(line),
        };
        self.tape(pom, shown).iter().map(|(_, line)| of(line)).sum()
    }
}

/// The outline, or a line inside, from one place on it to another, the way it runs. An open line has
/// no way round: it is walked between the two whichever comes first.
fn along_outline(p: &Pattern, (i, u): (Id, f32), (j, v): (Id, f32)) -> Option<Vec<Vec2>> {
    let outline: Vec<(Id, Vec<Vec2>)> =
        (0..p.points.len()).map(|k| (p.points[k].id, p.edge_polyline(k))).collect();
    let inner = p.inner.iter().map(|l| {
        let edges = (0..l.edge_count()).map(|k| (l.points[k].id, l.edge_polyline(k)));
        (edges.collect::<Vec<_>>(), l.closed)
    });
    let of = |e: &[(Id, Vec<Vec2>)], id: Id| e.iter().position(|x| x.0 == id);
    let (edges, closed) = std::iter::once((outline, true))
        .chain(inner)
        .find(|(e, _)| of(e, i).is_some() && of(e, j).is_some())?;
    let (mut i, mut j, n) = (of(&edges, i)?, of(&edges, j)?, edges.len());
    let (mut u, mut v) = (u, v);
    if !closed && (j, v) < (i, u) {
        (i, u, j, v) = (j, v, i, u);
    }
    if i == j && v >= u {
        return Some(geom::part(&edges[i].1, u, v));
    }
    let mut line = geom::part(&edges[i].1, u, 1.0);
    let mut k = (i + 1) % n;
    while k != j {
        line.extend_from_slice(&edges[k].1[1..]);
        k = (k + 1) % n;
    }
    line.extend_from_slice(&geom::part(&edges[j].1, 0.0, v)[1..]);
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{rectangle_points, Cutting, Placement, Point};

    /// A 200 x 300 rectangle: points 1 to 4 from the bottom left.
    fn piece() -> Pattern {
        let points = rectangle_points(200.0, 300.0)
            .into_iter()
            .enumerate()
            .map(|(i, p)| Point { id: i as u32 + 1, p, curve: Vec::new(), bezier: false })
            .collect();
        Pattern {
            id: 9,
            name: "P".into(),
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric: 1,
            placement: Placement::default(),
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: Cutting::default(),
            inner: Vec::new(),
        }
    }

    fn graded(rules: &[(Id, Vec2)]) -> Graded {
        Graded {
            pattern: 9,
            group: 10,
            rules: rules.iter().map(|&(point, d)| Rule { point, moves: vec![(20, d)] }).collect(),
            notches: Vec::new(),
            stack: None,
        }
    }

    #[test]
    fn corners_with_rules_move_and_the_others_go_along() {
        let mut p = piece();
        // A point a quarter of the way up the right side, with no rule of its own.
        p.points.insert(2, Point { id: 5, p: v2(100.0, -75.0), curve: Vec::new(), bezier: false });
        let g = graded(&[(1, Vec2::ZERO), (2, v2(10.0, 0.0)), (3, v2(10.0, 20.0)), (4, v2(0.0, 20.0))]);
        let big = in_size(&p, &g, 20);
        let at = |id: Id| big.points[big.point_index(id).unwrap()].p;
        assert_eq!(at(2), v2(110.0, -150.0));
        assert_eq!(at(3), v2(110.0, 170.0));
        assert!((at(5) - v2(110.0, -70.0)).length() < 1e-3, "{:?}", at(5));
        assert!((big.area() - 210.0 * 320.0).abs() < 0.1);
        // A size without moves is the base.
        assert_eq!(in_size(&p, &g, 21), p);
        // One rule alone does not drag the rest of the piece along.
        assert_eq!(in_size(&p, &graded(&[(3, v2(5.0, 5.0))]), 20).points[0].p, p.points[0].p);
    }

    #[test]
    fn a_curve_moves_in_proportion_and_a_shifted_one_keeps_its_shape() {
        let mut p = piece();
        p.points[0].curve = vec![v2(-40.0, -190.0), v2(50.0, -180.0)];
        p.points[0].bezier = true;
        p.points[2].curve = vec![v2(30.0, 190.0), v2(-30.0, 185.0)];
        let before = p.edge_polyline(0);
        let shift = graded(&[(1, v2(7.0, -3.0)), (2, v2(7.0, -3.0)), (3, Vec2::ZERO), (4, Vec2::ZERO)]);
        let after = in_size(&p, &shift, 20).edge_polyline(0);
        let length = (geom::polyline_length(&before), geom::polyline_length(&after));
        assert!((length.0 - length.1).abs() < 0.01, "{length:?}");
        let mid = geom::point_at(&after, 0.5) - geom::point_at(&before, 0.5);
        assert!((mid - v2(7.0, -3.0)).length() < 0.05, "{mid:?}");
        // Widening by 12 at one end widens the middle of the curve by 6.
        let wide = graded(&[(1, Vec2::ZERO), (2, v2(12.0, 0.0)), (3, v2(12.0, 0.0)), (4, Vec2::ZERO)]);
        let big = in_size(&p, &wide, 20);
        assert!((big.points[2].curve[0].x - 30.0 - 8.0).abs() < 1.0, "{:?}", big.points[2].curve);
        // A point inside follows as well: a third of the way across, a third of the growth.
        let q = carry(&piece(), &in_size(&piece(), &wide, 20), v2(-50.0, 20.0));
        assert!((q - v2(-47.0, 20.0)).length() < 0.05, "{q:?}");
    }
}
