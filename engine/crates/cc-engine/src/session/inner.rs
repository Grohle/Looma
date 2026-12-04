//! Commands on the lines and shapes inside a piece: drawing them, folding along them, holes, and
//! cutting a piece along one.

use super::drafting::split_path;
use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, reverse, Cutting, EdgeRef, Id, Inner, Pattern, Point, Seam, Taper};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use std::collections::BTreeSet;

/// A line that stops this close to the outline (millimetres) is taken to reach it.
const REACH: f32 = 5.0;

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

fn closed_ring(poly: &[Vec2]) -> Vec<Vec2> {
    let mut ring = poly.to_vec();
    ring.extend(poly.first().copied());
    ring
}

/// Where a polyline meets another: shares of the length of the first, in order, without repeats.
pub(super) fn meetings(line: &[Vec2], other: &[Vec2]) -> Vec<f32> {
    let total = geom::polyline_length(line).max(1e-6);
    let mut walked = 0.0;
    let mut out: Vec<f32> = Vec::new();
    for w in line.windows(2) {
        let step = w[0].distance(w[1]);
        for o in other.windows(2) {
            if let Some((t, _)) = geom::crossing(w[0], w[1], o[0], o[1]) {
                out.push((walked + t * step) / total);
            }
        }
        walked += step;
    }
    out.sort_by(f32::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() * total < 0.01);
    out
}

/// How far along a ray (a unit direction) a polyline is first met, beyond `least`.
fn along_ray(from: Vec2, d: Vec2, line: &[Vec2], least: f32) -> Option<f32> {
    let reach = 2.0 * limits::COORD;
    line.windows(2)
        .filter_map(|w| geom::crossing(from, from + d * reach, w[0], w[1]))
        .map(|(t, _)| t * reach)
        .filter(|t| *t > least)
        .min_by(f32::total_cmp)
}

impl Session {
    pub(super) fn edit_inner(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "line.add" => self.line_add(a),
            "line.add-rectangle" | "line.add-ellipse" => self.line_shape(id == "line.add-ellipse", a),
            "line.add-square" => self.line_square(a),
            "line.add-parallel" => self.line_parallel(a),
            "line.mirror" => self.line_mirror(a),
            "line.update" => self.line_update(a),
            "line.lock" => self.line_lock(a),
            "line.delete" => self.line_delete(a),
            "line.move" => self.line_move(a),
            "line.extend" => self.line_extend(a),
            "line.divide" => self.line_divide(a),
            "line.clone-as-pattern" => self.line_clone(a),
            "line.cut" => self.line_cut(a),
            "line.add-dart" => self.inner_dart(a),
            "pattern.clone-inside" => self.clone_inside(a),
            "pattern.fold-pleats" => self.fold_pleats(a),
            _ => return None,
        })
    }

    // ---- helpers -----------------------------------------------------------------------------

    /// The piece a line is on and its place there.
    pub(super) fn line_at(&self, line: Id) -> Result<(Id, usize), CommandError> {
        self.doc
            .patterns
            .iter()
            .find_map(|p| Some((p.id, p.inner.iter().position(|l| l.id == line)?)))
            .ok_or_else(|| CommandError::not_found("line", line))
    }

    fn line(&self, line: Id) -> Result<&Inner, CommandError> {
        let (p, i) = self.line_at(line)?;
        Ok(&self.pattern(p)?.inner[i])
    }

    pub(super) fn line_mut(&mut self, line: Id) -> Result<&mut Inner, CommandError> {
        let (p, i) = self.line_at(line)?;
        Ok(&mut self.pattern_mut(p)?.inner[i])
    }

    /// Adds a line to a piece from its corners and the handles of each edge.
    pub(super) fn push_line(
        &mut self,
        pattern: Id,
        corners: Vec<(Vec2, Vec<Vec2>)>,
        closed: bool,
    ) -> Result<Id, CommandError> {
        let points: Vec<Point> = corners
            .into_iter()
            .map(|(p, curve)| Point { id: self.doc.new_id(), p, bezier: !curve.is_empty(), curve })
            .collect();
        let mut line = Inner::new(self.doc.new_id(), points, closed);
        line.make_counter_clockwise();
        let length = geom::polyline_length(&line.polyline());
        if length < 1.0 || line.points.len() < if closed { 3 } else { 2 } {
            return Err(refused("the line is too short"));
        }
        let p = self.pattern_mut(pattern)?;
        let outline = p.outline();
        let touches = line.polyline().iter().any(|&q| geom::point_in_polygon(q, &outline))
            || !meetings(&line.polyline(), &closed_ring(&outline)).is_empty();
        if !touches {
            return Err(refused("the line would be outside the piece"));
        }
        if p.inner.iter().map(|l| l.points.len()).sum::<usize>() + line.points.len() > limits::MAX_POINTS {
            return Err(refused("the piece already has as many lines as it can hold"));
        }
        let id = line.id;
        p.inner.push(line);
        Ok(id)
    }

    fn line_json(&self, id: Id) -> CommandResult {
        let points = self.line(id)?.points.iter().map(|p| p.id.into()).collect();
        Ok(Json::obj().with("line", id.into()).with("points", Json::Arr(points)))
    }

    // ---- drawing -----------------------------------------------------------------------------

    fn line_add(&mut self, a: &Args<'_>) -> CommandResult {
        let anchors = a.points("points", limits::MAX_POINTS)?.unwrap_or_default();
        let handles = a.points("handles", 2 * limits::MAX_POINTS)?.unwrap_or_default();
        let closed = a.flag("closed")?.unwrap_or(false);
        let edges = anchors.len().saturating_sub(!closed as usize);
        if !handles.is_empty() && handles.len() != 2 * edges {
            return Err(CommandError::bad("every edge needs its two handles"));
        }
        let n = anchors.len();
        let corners = (0..n)
            .map(|i| {
                let h = handles.get(2 * i..2 * i + 2).unwrap_or(&[]);
                // Handles on their own anchors make a straight edge.
                let straight = h.is_empty()
                    || (h[0].distance(anchors[i]) < 1e-3 && h[1].distance(anchors[(i + 1) % n]) < 1e-3);
                (anchors[i], if straight { Vec::new() } else { h.to_vec() })
            })
            .collect();
        let id = self.push_line(a.need_id("pattern")?, corners, closed)?;
        self.line_mut(id)?.guide = a.flag("guide")?.unwrap_or(false);
        self.line_json(id)
    }

    fn line_shape(&mut self, ellipse: bool, a: &Args<'_>) -> CommandResult {
        let c = limits::COORD;
        let pattern = a.need_id("pattern")?;
        let (mut w, mut h) = (a.need_number("width", 1.0, 5000.0)?, a.need_number("height", 1.0, 5000.0)?);
        let round = if ellipse { a.number("circumference", 3.0, 15_000.0)? } else { None };
        if let Some(round) = round {
            let k = round / geom::polyline_length(&closed_ring(&super::ellipse_outline(w, h)));
            (w, h) = (w * k, h * k);
        }
        let (lo, hi) = self.pattern(pattern)?.bounds();
        let centre = v2(
            a.number("x", -c, c)?.unwrap_or((lo.x + hi.x) * 0.5),
            a.number("y", -c, c)?.unwrap_or((lo.y + hi.y) * 0.5),
        );
        let turn = a.number("angle", -360.0, 360.0)?.unwrap_or(0.0).to_radians();
        let place = |q: Vec2| centre + q.rotated(turn);
        let corners = if ellipse {
            (0..4)
                .map(|q| {
                    let (from, handles, _) = super::ellipse_quarter(w, h, q);
                    (place(from), handles.iter().map(|&p| place(p)).collect())
                })
                .collect()
        } else {
            cc_core::doc::rectangle_points(w, h).into_iter().map(|p| (place(p), vec![])).collect()
        };
        let id = self.push_line(pattern, corners, true)?;
        self.line_mut(id)?.hole = a.flag("hole")?.unwrap_or(false);
        self.check_pattern(pattern)?;
        self.line_json(id)
    }

    /// A line that leaves an edge, or a point, at an angle.
    fn line_square(&mut self, a: &Args<'_>) -> CommandResult {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        let at = a.number("at", 0.0, 1.0)?.unwrap_or(0.5);
        let angle = a.number("angle", -360.0, 360.0)?.unwrap_or(90.0).to_radians();
        let line =
            self.doc.edge_polyline(edge).ok_or_else(|| CommandError::not_found("point", edge.point))?;
        let from = geom::point_at(&line, at);
        let along = (geom::point_at(&line, (at + 0.005).min(1.0))
            - geom::point_at(&line, (at - 0.005).max(0.0)))
        .normalized();
        // Outlines run counter-clockwise: inside is to the left of them.
        let d = match a.choice("against")? {
            Some("x") => v2(1.0, 0.0),
            Some("y") => v2(0.0, 1.0),
            _ => along,
        }
        .rotated(angle);
        let d = if a.flag("reverse")?.unwrap_or(false) { -d } else { d };
        let ring = closed_ring(&self.pattern(edge.pattern)?.outline());
        let length = match a.number("length", 1.0, limits::COORD)? {
            Some(l) => l,
            None => along_ray(from, d, &ring, 1.0)
                .ok_or_else(|| refused("from there the line would leave the piece: turn or reverse it"))?,
        };
        let id = self.push_line(edge.pattern, vec![(from, vec![]), (from + d * length, vec![])], false)?;
        self.line_json(id)
    }

    /// Lines parallel to an edge, inside, from side to side of the piece.
    fn line_parallel(&mut self, a: &Args<'_>) -> CommandResult {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        let distance = a.need_number("distance", -2000.0, 2000.0)?;
        let count = a.integer("count", 1, 50)?.unwrap_or(1);
        let line =
            self.doc.edge_polyline(edge).ok_or_else(|| CommandError::not_found("point", edge.point))?;
        let ring = closed_ring(&self.pattern(edge.pattern)?.outline());
        let mut made = Vec::new();
        for k in 1..=count {
            let mut moved = geom::offset_polyline(&line, -distance * k as f32);
            let n = moved.len();
            // Long enough to cross the sides, then cut where it does.
            let (first, last) =
                ((moved[0] - moved[1]).normalized(), (moved[n - 1] - moved[n - 2]).normalized());
            moved.insert(0, moved[0] + first * (distance.abs() * 4.0 * k as f32 + 10.0));
            moved.push(moved[n] + last * (distance.abs() * 4.0 * k as f32 + 10.0));
            let total = geom::polyline_length(&moved);
            let middle = 0.5;
            let hits = meetings(&moved, &ring);
            let from = hits.iter().copied().filter(|t| *t < middle).fold(0.0, f32::max);
            let to = hits.iter().copied().filter(|t| *t > middle).fold(1.0, f32::min);
            let part = geom::part(&moved, from, to);
            if total * (to - from) < 2.0 {
                return Err(refused("the piece has no room for the line there"));
            }
            let straight = part.windows(3).all(|w| (w[1] - w[0]).cross(w[2] - w[1]).abs() < 1e-2);
            let ends = (part[0], part[part.len() - 1]);
            let corners = if straight {
                vec![(ends.0, vec![]), (ends.1, vec![])]
            } else {
                // A curve through enough of its points, as the edges are.
                let steps = ((geom::polyline_length(&part) / 40.0).ceil() as usize).clamp(3, 24);
                let through = geom::resample(&part, steps);
                let controls = geom::spline_controls(ends.0, &through[1..steps], ends.1);
                vec![(ends.0, controls), (ends.1, vec![])]
            };
            made.push(Json::from(self.push_line(edge.pattern, corners, false)?));
        }
        Ok(Json::obj().with("lines", Json::Arr(made)))
    }

    /// A copy of a line, or of the whole outline, mirrored about an edge.
    fn line_mirror(&mut self, a: &Args<'_>) -> CommandResult {
        let about = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        let axis =
            self.doc.edge_polyline(about).ok_or_else(|| CommandError::not_found("point", about.point))?;
        let (s, e) = (axis[0], axis[axis.len() - 1]);
        let u = (e - s).normalized();
        let mirror = |q: Vec2| s + u * (2.0 * (q - s).dot(u)) - (q - s);
        let (points, closed) = match a.id("line")? {
            Some(id) => (self.line(id)?.points.clone(), self.line(id)?.closed),
            None => (self.pattern(about.pattern)?.points.clone(), true),
        };
        let mut line = Inner::new(self.doc.new_id(), points, closed);
        for p in line.points.iter_mut() {
            p.id = self.doc.new_id();
            p.p = mirror(p.p);
            p.curve.iter_mut().for_each(|c| *c = mirror(*c));
        }
        line.make_counter_clockwise();
        // A copy to compare with does not change the cloth.
        line.guide = a.flag("guide")?.unwrap_or(false);
        let id = line.id;
        self.pattern_mut(about.pattern)?.inner.push(line);
        self.line_json(id)
    }

    // ---- changing ----------------------------------------------------------------------------

    fn line_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("line")?;
        let (fold, strength) = (a.number("fold", 0.0, 360.0)?, a.number("strength", 0.0, 100.0)?);
        let taper = a.choice("taper")?.and_then(Taper::from_key);
        let (hole, guide) = (a.flag("hole")?, a.flag("guide")?);
        let (pattern, _) = self.line_at(id)?;
        let reverse = a.flag("reverse")?.unwrap_or(false);
        let l = self.line_mut(id)?;
        if hole == Some(true) && !l.closed {
            return Err(refused("only a closed shape can be a hole"));
        }
        if reverse && l.taper == Taper::Uniform {
            return Err(refused("the fold is the same all along: there is nothing to reverse"));
        }
        l.fold = fold.unwrap_or(l.fold);
        l.fold_strength = strength.unwrap_or(l.fold_strength);
        l.taper = taper.unwrap_or(l.taper);
        if reverse {
            l.taper = if l.taper == Taper::Start { Taper::End } else { Taper::Start };
        }
        l.hole = hole.unwrap_or(l.hole);
        l.guide = guide.unwrap_or(l.guide);
        if l.guide && hole != Some(true) {
            l.hole = false;
        }
        l.guide &= !l.hole;
        if l.guide {
            // The cloth no longer knows of it, so nothing can be sewn to it.
            let points: Vec<Id> = l.points.iter().map(|p| p.id).collect();
            self.doc.seams.retain(|s| !s.sides().iter().any(|(e, _)| points.contains(&e.point)));
            self.doc.elastics.retain(|e| !points.contains(&e.edge.point));
        }
        self.check_pattern(pattern)?;
        Ok(Json::obj())
    }

    fn line_lock(&mut self, a: &Args<'_>) -> CommandResult {
        let locked = a.flag("locked")?.unwrap_or(true);
        match a.id("line")? {
            Some(id) => self.line_mut(id)?.locked = locked,
            None => {
                self.doc.patterns.iter_mut().flat_map(|p| &mut p.inner).for_each(|l| l.locked = locked);
            }
        }
        Ok(Json::obj())
    }

    fn line_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let (pattern, i) = self.line_at(a.need_id("line")?)?;
        self.pattern_mut(pattern)?.inner.remove(i);
        let seams = self.doc.drop_dangling_seams();
        Ok(Json::obj().with("seamsRemoved", seams.into()))
    }

    fn line_move(&mut self, a: &Args<'_>) -> CommandResult {
        let c = limits::COORD;
        let id = a.need_id("line")?;
        let by = v2(a.number("dx", -c, c)?.unwrap_or(0.0), a.number("dy", -c, c)?.unwrap_or(0.0));
        let turn = a.number("angle", -360.0, 360.0)?.unwrap_or(0.0).to_radians();
        let (pattern, _) = self.line_at(id)?;
        let l = self.line_mut(id)?;
        let (lo, hi) = geom::bounds(&l.polyline());
        let centre = (lo + hi) * 0.5;
        for p in l.points.iter_mut() {
            let place = |q: Vec2| centre + (q - centre).rotated(turn) + by;
            p.p = place(p.p);
            p.curve.iter_mut().for_each(|q| *q = place(*q));
        }
        self.check_pattern(pattern)?;
        Ok(Json::obj())
    }

    /// Brings the last end of an open line onto the outline or another line: cut where it passes it,
    /// lengthened straight on where it falls short.
    fn reach(&mut self, id: Id, target: &[Vec2]) -> Result<Vec2, CommandError> {
        let new_id = self.doc.new_id();
        let l = self.line_mut(id)?;
        if l.closed {
            return Err(refused("a closed shape has no ends"));
        }
        let whole = l.polyline();
        let total = geom::polyline_length(&whole);
        let end = whole[whole.len() - 1];
        if geom::distance_to_polyline(end, target).0 < 0.01 {
            return Ok(end);
        }
        let edge_lengths: Vec<f32> =
            (0..l.edge_count()).map(|i| geom::polyline_length(&l.edge_polyline(i))).collect();
        // Short of it by little counts as short, not as having crossed somewhere before.
        let (far, share) = geom::distance_to_polyline(end, target);
        let hits = meetings(&whole, target);
        let last_hit = hits.iter().copied().rfind(|t| *t * total > 1.0);
        let d = {
            let last = l.edge_polyline(l.edge_count() - 1);
            (last[last.len() - 1] - last[last.len() - 2]).normalized()
        };
        let ahead = along_ray(end, d, target, 0.0);
        let trim = last_hit.filter(|t| ahead.is_none_or(|x| (1.0 - t) * total < x));
        if let Some(t) = trim {
            let mut walked = 0.0;
            for (i, len) in edge_lengths.iter().enumerate() {
                if walked + len >= t * total - 1e-3 {
                    let on = ((t * total - walked) / len.max(1e-6)).clamp(0.0, 1.0);
                    if on * len < 0.05 {
                        l.points.truncate(i + 1);
                    } else if on < 0.9999 {
                        split_path(&mut l.points, i, on, new_id);
                        l.points.truncate(i + 2);
                    } else {
                        l.points.truncate(i + 2);
                    }
                    break;
                }
                walked += len;
            }
        } else {
            let to = match ahead {
                Some(x) if x < far * 3.0 + 1.0 || far > REACH => end + d * x,
                _ if far <= REACH => geom::point_at(target, share),
                _ => return Err(refused("the line does not point at it: it cannot reach it")),
            };
            let n = l.points.len();
            if l.points[n - 2].curve.is_empty() || to.distance(end) <= REACH {
                super::follow_corner(&mut l.points, false, n - 1, to - end);
                l.points[n - 1].p = to;
            } else {
                l.points.push(Point { id: new_id, p: to, curve: vec![], bezier: false });
            }
        }
        let last = l.points.last_mut().expect("a line has points");
        last.curve.clear();
        last.bezier = false;
        Ok(last.p)
    }

    /// `reach` at either end, keeping which way the line runs and what its edges are called.
    fn reach_end(&mut self, id: Id, start: bool, target: &[Vec2]) -> Result<Vec2, CommandError> {
        if !start {
            return self.reach(id, target);
        }
        reverse(&mut self.line_mut(id)?.points, false);
        let reached = self.reach(id, target);
        reverse(&mut self.line_mut(id)?.points, false);
        reached
    }

    fn line_extend(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("line")?;
        let (pattern, _) = self.line_at(id)?;
        let target = match a.id("to")? {
            Some(other) if other == id => return Err(refused("a line cannot reach itself")),
            Some(other) => {
                let l = self.line(other)?;
                if l.closed {
                    closed_ring(&l.polyline())
                } else {
                    l.polyline()
                }
            }
            None => closed_ring(&self.pattern(pattern)?.outline()),
        };
        let ends: &[bool] = match a.choice("end")?.unwrap_or("both") {
            "start" => &[true],
            "end" => &[false],
            _ => &[true, false],
        };
        for &start in ends {
            let to = self.reach_end(id, start, &target)?;
            if a.flag("add_point")?.unwrap_or(false) {
                let points = match a.id("to")? {
                    Some(other) => self.line(other)?.points[..self.line(other)?.edge_count()].to_vec(),
                    None => self.pattern(pattern)?.points.clone(),
                };
                self.corner_at(pattern, to, &points)?;
            }
        }
        self.doc.drop_dangling_seams();
        self.line_json(id)
    }

    /// The corner at a place on one of the edges that start at `among`, made if there is none.
    pub(super) fn corner_at(&mut self, pattern: Id, at: Vec2, among: &[Point]) -> Result<Id, CommandError> {
        let p = self.pattern(pattern)?;
        let (edge, (_, share)) = among
            .iter()
            .filter_map(|q| Some((q.id, geom::distance_to_polyline(at, &p.line_of(q.id)?))))
            .min_by(|x, y| x.1 .0.total_cmp(&y.1 .0))
            .ok_or_else(|| refused("there is no edge there"))?;
        let edge = EdgeRef { pattern, point: edge };
        let length = self.doc.edge_length(edge).unwrap_or(0.0);
        if share * length < 0.5 {
            return Ok(edge.point);
        }
        if (1.0 - share) * length < 0.5 {
            let (path, i, _) = self.path_mut(pattern, edge.point)?;
            return Ok(path[(i + 1) % path.len()].id);
        }
        self.split_edge(edge, share)
    }

    /// Breaks a line open at a point, or takes one of its edges out as a line of its own.
    fn line_divide(&mut self, a: &Args<'_>) -> CommandResult {
        let (pattern, point) = (a.need_id("pattern")?, a.need_id("point")?);
        let alone = a.flag("edge")?.unwrap_or(false);
        let i = self
            .pattern(pattern)?
            .inner
            .iter()
            .position(|l| l.points.iter().any(|p| p.id == point))
            .ok_or_else(|| CommandError::not_found("point", point))?;
        let mut l = self.pattern(pattern)?.inner[i].clone();
        let k = l.points.iter().position(|p| p.id == point).expect("it was found there");
        let mut cuts = vec![k];
        if alone {
            if k >= l.edge_count() {
                return Err(refused("no edge starts at that point"));
            }
            cuts.push(k + 1);
        }
        if l.closed {
            l.points.rotate_left(k);
            let mut first = l.points[0].clone();
            first.id = self.doc.new_id();
            (first.curve, first.bezier) = (vec![], false);
            l.points.push(first);
            (l.closed, l.hole) = (false, false);
            cuts = if alone { vec![1] } else { vec![] };
        }
        let last = l.points.len() - 1;
        cuts.retain(|c| *c > 0 && *c < last);
        if cuts.is_empty() && !self.pattern(pattern)?.inner[i].closed {
            return Err(refused("the line already ends there"));
        }
        let mut parts = Vec::new();
        for c in cuts.into_iter().rev() {
            let tail = l.points.split_off(c);
            // The line before keeps an end there, of its own.
            l.points.push(Point { id: self.doc.new_id(), p: tail[0].p, curve: vec![], bezier: false });
            parts.push(Inner { id: self.doc.new_id(), points: tail, ..l.clone() });
        }
        parts.push(l);
        parts.reverse();
        let ids = parts.iter().map(|l| l.id.into()).collect();
        let p = self.pattern_mut(pattern)?;
        p.inner.splice(i..=i, parts);
        self.doc.drop_dangling_seams();
        Ok(Json::obj().with("lines", Json::Arr(ids)))
    }

    // ---- pieces from lines, lines from pieces ------------------------------------------------

    /// A new piece with the outline of a path, beside everything else; its edges in the same order.
    pub(super) fn piece_from(
        &mut self,
        from: Id,
        points: Vec<Point>,
        name: String,
    ) -> Result<Id, CommandError> {
        let mut p = self.pattern(from)?.clone();
        p.id = self.doc.new_id();
        p.name = name;
        p.points = points;
        p.inner = Vec::new();
        p.cutting = Cutting { grain: p.cutting.grain, ..Cutting::default() };
        let id = p.id;
        self.doc.patterns.push(p);
        self.check_pattern(id)?;
        Ok(id)
    }

    pub(super) fn next_name(&self, name: &str) -> String {
        (2..)
            .map(|k| format!("{name} {k}"))
            .find(|n| !self.doc.patterns.iter().any(|p| p.name == *n))
            .expect("there are more numbers than pieces")
    }

    fn line_clone(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("line")?;
        let (pattern, _) = self.line_at(id)?;
        let mut line = self.line(id)?.clone();
        if line.points.len() < 3 && line.points.iter().all(|p| p.curve.is_empty()) {
            return Err(refused("a straight line encloses no piece"));
        }
        let edges: Vec<Id> = line.points[..line.edge_count()].iter().map(|p| p.id).collect();
        for p in line.points.iter_mut() {
            p.id = self.doc.new_id();
        }
        if line.points.len() == 2 {
            // An arc and its chord: an outline has three corners.
            let new_id = self.doc.new_id();
            split_path(&mut line.points, 1, 0.5, new_id);
        }
        let turned = geom::signed_area(&line.polyline()) < 0.0;
        let n = line.points.len();
        let names: Vec<Id> = (0..n).map(|i| line.points[if turned { (i + 1) % n } else { i }].id).collect();
        if turned {
            reverse(&mut line.points, true);
        }
        let name = self.next_name(&self.pattern(pattern)?.name.clone());
        let made = self.piece_from(pattern, line.points, name)?;
        let (lo, _) = self.pattern(made)?.bounds();
        let x = self.next_free_x();
        let p = self.pattern_mut(made)?;
        p.position.x = x - lo.x;
        p.placement.origin.z += if p.placement.yaw.abs() > 90.0 { -20.0 } else { 20.0 };
        let mut out = Json::obj().with("pattern", made.into());
        if a.flag("sew")?.unwrap_or(false) {
            let seams = self.sew_edges(
                edges
                    .iter()
                    .zip(&names)
                    .map(|(&e, &f)| (EdgeRef { pattern, point: e }, EdgeRef { pattern: made, point: f })),
                !turned,
            )?;
            out.set("seams", seams.into());
        }
        Ok(out)
    }

    /// Sews pairs of whole edges as one seam of several parts; those already sewn are left as they are.
    fn sew_edges(
        &mut self,
        pairs: impl Iterator<Item = (EdgeRef, EdgeRef)>,
        flip: bool,
    ) -> Result<usize, CommandError> {
        let whole = [0.0, 1.0];
        let mut made: Vec<Id> = Vec::new();
        for (e, f) in pairs {
            if self.doc.seam_on(e, whole).is_some() || self.doc.seam_on(f, whole).is_some() {
                continue;
            }
            let id = self.doc.new_id();
            self.doc.seams.push(Seam::whole(id, e, f, flip));
            made.push(id);
        }
        if made.len() > 1 {
            let group = Some(made[0]);
            self.doc.seams.iter_mut().filter(|s| made.contains(&s.id)).for_each(|s| s.group = group);
        }
        Ok(made.len())
    }

    fn clone_inside(&mut self, a: &Args<'_>) -> CommandResult {
        let (from, into) = (a.need_id("pattern")?, a.need_id("into")?);
        let c = limits::COORD;
        let source = self.pattern(from)?;
        let (lo, hi) = source.bounds();
        let (to_lo, to_hi) = self.pattern(into)?.bounds();
        let centre = v2(
            a.number("x", -c, c)?.unwrap_or((to_lo.x + to_hi.x) * 0.5),
            a.number("y", -c, c)?.unwrap_or((to_lo.y + to_hi.y) * 0.5),
        );
        let by = centre - (lo + hi) * 0.5;
        let corners = (0..source.points.len())
            .map(|i| {
                let controls = source.edge_controls(i).iter().map(|&q| q + by).collect();
                (source.points[i].p + by, controls)
            })
            .collect();
        let id = self.push_line(into, corners, true)?;
        self.line_json(id)
    }

    // ---- cutting -----------------------------------------------------------------------------

    fn line_cut(&mut self, a: &Args<'_>) -> CommandResult {
        let (sew, both) = (a.flag("sew")?.unwrap_or(false), a.flag("both")?.unwrap_or(false));
        self.cut_along(a.need_id("line")?, sew, both)
    }

    /// Cuts one piece along one of its lines.
    pub(super) fn cut_line(&mut self, id: Id, sew: bool) -> CommandResult {
        let (pattern, i) = self.line_at(id)?;
        // Only one of two twins is cut: they are no longer alike.
        self.doc.twins.retain(|t| t.other(pattern).is_none());
        self.line_mut(id)?.guide = false;
        if self.line(id)?.closed {
            return self.cut_out(pattern, i, sew);
        }
        let outline = self.pattern(pattern)?.outline();
        let ring = closed_ring(&outline);
        for start in [true, false] {
            let l = self.line(id)?;
            let end = if start { l.points[0].p } else { l.points[l.points.len() - 1].p };
            let inside = geom::point_in_polygon(end, &outline);
            if inside && geom::distance_to_polygon(end, &outline) > REACH {
                return Err(refused("the line has to reach the outline at both ends"));
            }
            self.reach_end(id, start, &ring)?;
        }
        let line = self.line(id)?.polyline();
        let n = line.len();
        let within =
            |q: Vec2| geom::point_in_polygon(q, &outline) || geom::distance_to_polygon(q, &outline) < 0.2;
        let hits = meetings(&line, &ring);
        if !line.iter().all(|&q| within(q))
            || hits.iter().any(|t| (0.002..0.998).contains(t))
            || line[0].distance(line[n - 1]) < 1.0
        {
            return Err(refused("the line has to cross the piece once, from outline to outline"));
        }
        let corners = self.pattern(pattern)?.points.clone();
        let from = self.corner_at(pattern, line[0], &corners)?;
        let corners = self.pattern(pattern)?.points.clone();
        let to = self.corner_at(pattern, line[n - 1], &corners)?;
        if from == to {
            return Err(refused("the line has to cross the piece"));
        }
        let round = self.pattern(pattern)?.clone();
        let next = &mut self.doc.next_id;
        self.doc.trims.break_at(&round, &[from, to], &mut || {
            *next += 1;
            *next - 1
        });
        let whole = self.doc.production.graded(pattern).cloned().zip(self.doc.pattern(pattern).cloned());
        let mut cut = self.pattern_mut(pattern)?.inner.remove(i);
        let p = self.pattern(pattern)?;
        let m = p.points.len();
        let (s, e) =
            (p.point_index(from).expect("a corner was made"), p.point_index(to).expect("a corner was made"));
        let edges = cut.edge_count();
        cut.points[0].p = p.points[s].p;
        cut.points[edges].p = p.points[e].p;
        // One piece goes round from the start to the end and back along the line; the other, the rest.
        let walk = |from: usize, to: usize| (0..(to + m - from) % m).map(move |k| (from + k) % m);
        let mut first: Vec<Point> = walk(s, e).map(|k| p.points[k].clone()).collect();
        let mut second: Vec<Point> = walk(e, s).map(|k| p.points[k].clone()).collect();
        let mut back = cut.points.clone();
        reverse(&mut back, false);
        back.truncate(edges);
        back.iter_mut().for_each(|q| q.id = self.doc.new_id());
        let sides: Vec<(Id, Id)> = (0..edges).map(|k| (back[edges - 1 - k].id, cut.points[k].id)).collect();
        first.extend(back);
        second.extend_from_slice(&cut.points[..edges]);

        let name = self.next_name(&self.pattern(pattern)?.name.clone());
        let other = self.piece_from(pattern, second, name)?;
        let area = self.pattern(other)?.outline();
        self.split_contents(pattern, other, &cut.polyline(), &|q| geom::point_in_polygon(q, &area))?;
        self.pattern_mut(pattern)?.points = first;
        self.check_pattern(pattern)?;
        self.finish_split(pattern, other, &area);
        if let Some((g, whole)) = whole {
            self.doc.grade_parts(&whole, &g, &[pattern, other]);
        }
        // On the table the new piece stands a little apart.
        let middle = |p: &Pattern| {
            let (lo, hi) = p.bounds();
            (lo + hi) * 0.5
        };
        let apart = (middle(self.pattern(other)?) - middle(self.pattern(pattern)?)).normalized() * 30.0;
        let q = self.pattern_mut(other)?;
        q.position += apart.rotated(q.rotation.to_radians());
        if sew {
            let pairs: Vec<_> = sides
                .iter()
                .map(|&(x, y)| (EdgeRef { pattern, point: x }, EdgeRef { pattern: other, point: y }))
                .collect();
            self.sew_edges(pairs.into_iter(), false)?;
        }
        self.doc.drop_dangling_seams();
        Ok(Json::obj().with("pattern", pattern.into()).with("other", other.into()))
    }

    /// Cuts a closed shape out: what is inside becomes a piece, and the piece is left with a hole.
    fn cut_out(&mut self, pattern: Id, i: usize, sew: bool) -> CommandResult {
        let shape = {
            let l = &mut self.pattern_mut(pattern)?.inner[i];
            l.hole = true;
            l.clone()
        };
        self.check_pattern(pattern)?;
        let mut points = shape.points.clone();
        for p in points.iter_mut() {
            p.id = self.doc.new_id();
        }
        let turned = geom::signed_area(&shape.polyline()) < 0.0;
        let n = points.len();
        let names: Vec<Id> = (0..n).map(|k| points[if turned { (k + 1) % n } else { k }].id).collect();
        if turned {
            reverse(&mut points, true);
        }
        let name = self.next_name(&self.pattern(pattern)?.name.clone());
        let other = self.piece_from(pattern, points, name)?;
        let area = self.pattern(other)?.outline();
        let whole = self.doc.production.graded(pattern).cloned().zip(self.doc.pattern(pattern).cloned());
        let kept = self.pattern_mut(pattern)?.inner.remove(i);
        self.split_contents(pattern, other, &closed_ring(&shape.polyline()), &|q| {
            geom::point_in_polygon(q, &area)
        })?;
        self.pattern_mut(pattern)?.inner.push(kept);
        self.finish_split(pattern, other, &area);
        if let Some((g, whole)) = whole {
            self.doc.grade_parts(&whole, &g, &[other]);
        }
        let (lo, _) = self.pattern(other)?.bounds();
        let x = self.next_free_x();
        self.pattern_mut(other)?.position.x = x - lo.x;
        if sew {
            let pairs: Vec<_> = shape
                .points
                .iter()
                .zip(&names)
                .map(|(p, &f)| (EdgeRef { pattern, point: p.id }, EdgeRef { pattern: other, point: f }))
                .collect();
            self.sew_edges(pairs.into_iter(), !turned)?;
        }
        self.doc.drop_dangling_seams();
        Ok(Json::obj().with("pattern", pattern.into()).with("other", other.into()))
    }

    /// Shares out the lines drawn on a piece between it and the one being taken from it; those that
    /// cross the cut become a line on each side.
    fn split_contents(
        &mut self,
        from: Id,
        to: Id,
        cut: &[Vec2],
        there: &dyn Fn(Vec2) -> bool,
    ) -> Result<(), CommandError> {
        let (mut stay, mut go) = (Vec::new(), Vec::new());
        for mut l in std::mem::take(&mut self.pattern_mut(from)?.inner) {
            for k in (0..l.edge_count()).rev() {
                let mut rest = 1.0;
                for t in meetings(&l.edge_polyline(k), cut).into_iter().rev() {
                    let length = geom::polyline_length(&l.edge_polyline(k));
                    if t / rest * length < 0.5 || (1.0 - t / rest) * length < 0.5 {
                        continue;
                    }
                    let new_id = self.doc.new_id();
                    self.doc.split_seams(EdgeRef { pattern: from, point: l.points[k].id }, t / rest, new_id);
                    split_path(&mut l.points, k, t / rest, new_id);
                    rest = t;
                }
            }
            let n = l.edge_count();
            let mut side: Vec<bool> =
                (0..n).map(|k| there(geom::point_at(&l.edge_polyline(k), 0.5))).collect();
            if side.iter().all(|s| *s == side[0]) {
                if side[0] { &mut go } else { &mut stay }.push(l);
                continue;
            }
            if l.hole {
                return Err(refused("a hole lies across the cut"));
            }
            if l.closed {
                // Opened where it crosses.
                let k = (0..n).find(|&k| side[k] != side[(k + n - 1) % n]).expect("both sides are there");
                l.points.rotate_left(k);
                side.rotate_left(k);
                let mut first = l.points[0].clone();
                first.id = self.doc.new_id();
                (first.curve, first.bezier) = (vec![], false);
                l.points.push(first);
                l.closed = false;
            }
            let mut k = 0;
            while k < n {
                let end = (k..n).find(|&j| side[j] != side[k]).unwrap_or(n);
                let mut points = l.points[k..=end].to_vec();
                if end < n {
                    let last = points.last_mut().expect("a part has points");
                    *last = Point { id: self.doc.new_id(), p: last.p, curve: vec![], bezier: false };
                }
                let id = if k == 0 { l.id } else { self.doc.new_id() };
                if side[k] { &mut go } else { &mut stay }.push(Inner { id, points, ..l.clone() });
                k = end;
            }
        }
        self.pattern_mut(from)?.inner = stay;
        self.pattern_mut(to)?.inner = go;
        Ok(())
    }

    /// After a piece was taken from another: its marks, seams, pins and the rest go with it.
    fn finish_split(&mut self, from: Id, to: Id, area: &[Vec2]) {
        let there = |q: Vec2| geom::point_in_polygon(q, area);
        let edges: BTreeSet<Id> =
            self.doc.pattern(to).map_or(BTreeSet::new(), |p| p.all_edges().iter().map(|e| e.0).collect());
        let mut marks = Cutting::default();
        if let Some(p) = self.doc.pattern_mut(from) {
            let c = &mut p.cutting;
            let take = |n: &Id| edges.contains(n);
            marks.notches = c.notches.iter().filter(|n| take(&n.point)).cloned().collect();
            marks.allowances = c.allowances.iter().filter(|w| take(&w.point)).cloned().collect();
            marks.notes = c.notes.iter().filter(|n| there(n.at)).cloned().collect();
            c.notches.retain(|n| !take(&n.point));
            c.allowances.retain(|w| !take(&w.point));
            c.notes.retain(|n| !there(n.at));
        }
        if let Some(p) = self.doc.pattern_mut(to) {
            p.cutting = Cutting {
                notches: marks.notches,
                allowances: marks.allowances,
                notes: marks.notes,
                ..p.cutting.clone()
            };
        }
        self.doc.hand_over(from, to, &edges, there);
        self.seeing.heirs.push((from, to));
    }

    // ---- darts and pleats --------------------------------------------------------------------

    /// A dart inside the piece: a diamond cut away whose sides are sewn to each other.
    fn inner_dart(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        let c = limits::COORD;
        let (left, right) = (a.need_number("left", 0.5, 500.0)?, a.need_number("right", 0.5, 500.0)?);
        let (up, down) = (a.need_number("up", 1.0, 2000.0)?, a.need_number("down", 1.0, 2000.0)?);
        let at = v2(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?);
        let turn = a.number("angle", -360.0, 360.0)?.unwrap_or(0.0).to_radians();
        let corners = [v2(0.0, -down), v2(right, 0.0), v2(0.0, up), v2(-left, 0.0)];
        let corners = corners.iter().map(|&q| (at + q.rotated(turn), vec![])).collect();
        let id = self.push_line(pattern, corners, true)?;
        self.line_mut(id)?.hole = true;
        self.check_pattern(pattern)?;
        if a.flag("sew")?.unwrap_or(true) {
            let p: Vec<Id> = self.line(id)?.points.iter().map(|q| q.id).collect();
            let leg = |k: usize| EdgeRef { pattern, point: p[k] };
            self.sew_edges([(leg(0), leg(3)), (leg(1), leg(2))].into_iter(), false)?;
        }
        self.line_json(id)
    }

    /// Gives the lines that a direction crosses the folds of pleats, in order.
    fn fold_pleats(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        let way = a.points("along", 2)?.unwrap_or_default();
        let [from, to] = way[..] else {
            return Err(CommandError::bad("the direction needs its start and its end"));
        };
        let (outside, inside) = (
            a.number("outside", 0.0, 360.0)?.unwrap_or(0.0),
            a.number("inside", 0.0, 360.0)?.unwrap_or(360.0),
        );
        let turns: &[f32] = match a.choice("kind")?.unwrap_or("knife") {
            "box" => &[0.0, 1.0, 1.0, 0.0],
            "accordion" => &[0.0, 1.0],
            _ => &[0.0, 1.0, 0.5],
        };
        let p = self.pattern_mut(pattern)?;
        let mut crossed: Vec<(f32, usize)> = p
            .inner
            .iter()
            .enumerate()
            .filter(|(_, l)| !l.guide && !l.hole)
            .filter_map(|(i, l)| Some((*meetings(&[from, to], &l.polyline()).first()?, i)))
            .collect();
        if crossed.is_empty() {
            return Err(refused("the direction crosses no line of the piece"));
        }
        crossed.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (k, (_, i)) in crossed.iter().enumerate() {
            p.inner[*i].fold = match turns[k % turns.len()] {
                0.0 => outside,
                1.0 => inside,
                _ => 180.0,
            };
        }
        Ok(Json::obj().with("folds", crossed.len().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::super::drafting::tests::Table;
    use super::*;

    fn id(j: &Json, key: &str) -> Id {
        j.get(key).and_then(Json::as_u32).unwrap()
    }

    fn points(j: &Json) -> Vec<Id> {
        j.get("points").and_then(Json::as_array).unwrap().iter().map(|p| p.as_u32().unwrap()).collect()
    }

    fn line(t: &Table, id: Id) -> Inner {
        t.0.line(id).unwrap().clone()
    }

    #[test]
    fn lines_and_shapes_are_drawn_edited_and_sewn_to() {
        let mut t = Table::new();
        let (p, corners) = t.piece(200.0, 300.0, 0.0, 0.0);
        let (q, other) = t.piece(100.0, 60.0, 400.0, 0.0);
        let l = t.run("line.add", &format!(r#"{{"pattern":{p},"points":[[-50,0],[50,0]]}}"#));
        let ends = points(&l);
        // An edge of a line is sewn, gathered and bent like the outline's.
        t.run(
            "seam.add",
            &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, ends[0], other[0]),
        );
        t.run("elastic.set", &format!(r#"{{"pattern":{p},"point":{},"ratio":0.8}}"#, ends[0]));
        t.run(
            "edge.set-handles",
            &format!(r#"{{"pattern":{p},"point":{},"handles":[[-20,30],[20,30]]}}"#, ends[0]),
        );
        t.run("point.move", &format!(r#"{{"pattern":{p},"point":{},"dx":10}}"#, ends[1]));
        assert_eq!(line(&t, id(&l, "line")).points[0].curve, vec![v2(-20.0, 30.0), v2(30.0, 30.0)]);
        t.fails(
            "edge.set-handles",
            &format!(r#"{{"pattern":{p},"point":{},"handles":[[1,2],[3,4]]}}"#, ends[1]),
        );
        t.run("point.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, ends[0]));
        assert_eq!(line(&t, id(&l, "line")).points.len(), 3);
        assert_eq!(t.0.doc().seams.len(), 2, "the seam is cut with its edge");
        t.run("points.move", &format!(r#"{{"pattern":{p},"points":[{},{}],"dy":-20}}"#, ends[0], corners[0]));
        assert_eq!(line(&t, id(&l, "line")).points[0].p, v2(-50.0, -20.0));
        t.run("point.delete", &format!(r#"{{"pattern":{p},"point":{}}}"#, ends[1]));
        t.fails("point.delete", &format!(r#"{{"pattern":{p},"point":{}}}"#, ends[0]));
        // A guide is only drawn: nothing can be sewn to it.
        t.run("line.update", &format!(r#"{{"line":{},"guide":true}}"#, id(&l, "line")));
        assert!(t.0.doc().seams.is_empty() && t.0.doc().elastics.is_empty());
        t.fails(
            "seam.add",
            &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, ends[0], other[0]),
        );
        t.run("line.delete", &format!(r#"{{"line":{}}}"#, id(&l, "line")));
        let r =
            t.run("line.add-rectangle", &format!(r#"{{"pattern":{p},"width":60,"height":40,"hole":true}}"#));
        let e = t.run(
            "line.add-ellipse",
            &format!(r#"{{"pattern":{p},"width":40,"height":40,"y":90,"circumference":100}}"#),
        );
        let round = geom::polyline_length(&closed_ring(&line(&t, id(&e, "line")).polyline()));
        assert!((round - 100.0).abs() < 0.2, "{round}");
        t.fails("line.move", &format!(r#"{{"line":{},"dx":90}}"#, id(&r, "line")));
        t.run("line.move", &format!(r#"{{"line":{},"dx":20,"angle":90}}"#, id(&r, "line")));
        t.fails("line.add", &format!(r#"{{"pattern":{p},"points":[[500,0],[600,0]]}}"#));
        t.run("line.lock", "{}");
        assert!(line(&t, id(&e, "line")).locked);
        // Copies and mirror images have lines of their own, and the marks follow.
        t.run("notch.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.25}}"#, corners[1]));
        t.run("edge.set-allowance", &format!(r#"{{"pattern":{p},"point":{},"width":10}}"#, corners[1]));
        for mirror in [false, true] {
            let c = t.run("pattern.duplicate", &format!(r#"{{"pattern":{p},"mirror":{mirror}}}"#));
            let c = t.at(id(&c, "pattern")).clone();
            assert_eq!(c.inner.len(), 2);
            let n = &c.cutting.notches[0];
            let at = geom::point_at(&c.line_of(n.point).unwrap(), n.at);
            assert!(at.distance(v2(if mirror { -100.0 } else { 100.0 }, -75.0)) < 0.1, "{at:?}");
            assert!((c.inner[0].polyline()[0].x > 0.0) != mirror);
        }
        t.run("pattern.flip", &format!(r#"{{"pattern":{p},"axis":"horizontal"}}"#));
        t.run("pattern.scale", &format!(r#"{{"pattern":{p},"factor":0.5}}"#));
        assert!(geom::signed_area(&line(&t, id(&r, "line")).polyline()) > 0.0);
        assert!(t.at(p).problems().is_empty());
    }

    #[test]
    fn lines_leave_edges_run_parallel_and_reach_the_outline() {
        let mut t = Table::new();
        let (p, c) = t.piece(200.0, 300.0, 0.0, 0.0);
        let s = t.run("line.add-square", &format!(r#"{{"pattern":{p},"point":{},"at":0.25}}"#, c[0]));
        let upright = id(&s, "line");
        let l = line(&t, upright).polyline();
        assert!(l[0].distance(v2(-50.0, -150.0)) < 0.01 && l[1].distance(v2(-50.0, 150.0)) < 0.1, "{l:?}");
        let s = t.run(
            "line.add-square",
            &format!(r#"{{"pattern":{p},"point":{},"at":0,"against":"x","angle":45,"length":50}}"#, c[0]),
        );
        let l = line(&t, id(&s, "line")).polyline();
        assert!(l[1].distance(v2(-100.0 + 35.355, -150.0 + 35.355)) < 0.01, "{l:?}");
        t.fails("line.add-square", &format!(r#"{{"pattern":{p},"point":{},"reverse":true}}"#, c[0]));
        let made = t.run(
            "line.add-parallel",
            &format!(r#"{{"pattern":{p},"point":{},"distance":20,"count":2}}"#, c[0]),
        );
        let made = made.get("lines").and_then(Json::as_array).unwrap();
        let l = line(&t, made[1].as_u32().unwrap()).polyline();
        assert!(l[0].distance(v2(-100.0, -110.0)) < 0.1 && l[1].distance(v2(100.0, -110.0)) < 0.1, "{l:?}");
        // One end falls short, the other overshoots.
        let x = t.run("line.add", &format!(r#"{{"pattern":{p},"points":[[-60,50],[0,50],[140,50]]}}"#));
        let x = id(&x, "line");
        let before = t.at(p).points.len();
        t.run("line.extend", &format!(r#"{{"line":{x},"add_point":true}}"#));
        let l = line(&t, x).polyline();
        assert!(l[0].distance(v2(-100.0, 50.0)) < 0.1 && l[2].distance(v2(100.0, 50.0)) < 0.1, "{l:?}");
        assert_eq!(t.at(p).points.len(), before + 2);
        // Broken at its middle point, then mirrored about the bottom.
        let parts =
            t.run("line.divide", &format!(r#"{{"pattern":{p},"point":{}}}"#, line(&t, x).points[1].id));
        assert_eq!(parts.get("lines").and_then(Json::as_array).unwrap().len(), 2);
        t.run("line.extend", &format!(r#"{{"line":{x},"end":"end","to":{}}}"#, upright));
        let m =
            t.run("line.mirror", &format!(r#"{{"pattern":{p},"point":{},"line":{x},"guide":true}}"#, c[0]));
        assert!((line(&t, id(&m, "line")).points[0].p.y + 350.0).abs() < 0.1);
        let r = t.run("line.add-rectangle", &format!(r#"{{"pattern":{p},"width":60,"height":40}}"#));
        let corner = points(&r)[1];
        let parts = t.run("line.divide", &format!(r#"{{"pattern":{p},"point":{corner},"edge":true}}"#));
        assert_eq!(parts.get("lines").and_then(Json::as_array).unwrap().len(), 2);
    }

    #[test]
    fn a_piece_is_cut_in_two_with_everything_on_it() {
        let mut t = Table::new();
        let (p, c) = t.piece(200.0, 300.0, 0.0, 0.0);
        let (q, d) = t.piece(50.0, 300.0, 400.0, 0.0);
        let edge = |point| EdgeRef { pattern: p, point };
        t.run(
            "seam.add",
            &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, c[1], d[3]),
        );
        t.run("notch.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.9}}"#, c[1]));
        t.run("note.add", &format!(r#"{{"pattern":{p},"text":"up","x":0,"y":120}}"#));
        t.run("pin.add", &format!(r#"{{"pattern":{p},"x":0,"y":-140}}"#));
        let down = t.run("line.add", &format!(r#"{{"pattern":{p},"points":[[0,-100],[0,100]]}}"#));
        let ring =
            t.run("line.add-ellipse", &format!(r#"{{"pattern":{p},"width":60,"height":60,"x":50,"y":10}}"#));
        // It stops 3 mm short on one side and is curved.
        let cut = t.run(
            "line.add",
            &format!(r#"{{"pattern":{p},"points":[[-97,0],[100,20]],"handles":[[-30,30],[30,30]]}}"#),
        );
        let (area, cut) = (t.at(p).area(), id(&cut, "line"));
        assert_eq!(t.0.doc().seam_of(edge(c[1])).map(|s| s.a.pattern), Some(p));
        let out = t.run("line.cut", &format!(r#"{{"line":{cut},"sew":true}}"#));
        let other = id(&out, "other");
        assert_eq!(id(&out, "pattern"), p);
        let (a, b) = (t.at(p).clone(), t.at(other).clone());
        assert!((a.area() + b.area() - area).abs() < 2.0, "{} {} {area}", a.area(), b.area());
        let (low, high) = if a.points.iter().any(|x| x.id == c[0]) { (&a, &b) } else { (&b, &a) };
        assert!(high.points.iter().any(|x| x.id == c[2]) && low.points.iter().any(|x| x.id == c[1]));
        assert_eq!((low.cutting.notches.len(), high.cutting.notches.len()), (0, 1));
        assert_eq!((low.cutting.notes.len(), high.cutting.notes.len()), (0, 1));
        assert_eq!(t.0.doc().pins[0].pattern, low.id);
        // The line across it is one on each side, and so is the ring.
        assert_eq!((low.inner.len(), high.inner.len()), (2, 2));
        assert!(low.inner.iter().chain(&high.inner).all(|l| !l.closed));
        let _ = (down, ring);
        // Two seams where the side was sewn, one along the cut.
        let seams = &t.0.doc().seams;
        assert_eq!(seams.len(), 3, "{seams:?}");
        let along = seams.iter().find(|s| s.a.pattern != q && s.b.pattern != q).unwrap();
        let (x, y) = t.0.doc().seam_lengths(along);
        assert!((x - y).abs() < 0.1 && !along.flip);
        let side = |e: EdgeRef| t.0.doc().edge_polyline(e).unwrap();
        assert!(side(along.a)[0].distance(*side(along.b).last().unwrap()) < 0.01);
        t.run("edit.undo", "{}");
        let short = t.run("line.add", &format!(r#"{{"pattern":{p},"points":[[-50,-40],[50,-40]]}}"#));
        t.fails("line.cut", &format!(r#"{{"line":{}}}"#, id(&short, "line")));
    }

    #[test]
    fn a_shape_is_cut_out_or_copied_and_a_dart_is_sewn() {
        let mut t = Table::new();
        let (p, _) = t.piece(300.0, 300.0, 0.0, 0.0);
        let r = t.run("line.add-rectangle", &format!(r#"{{"pattern":{p},"width":100,"height":80,"x":-60}}"#));
        let copy = t.run("line.clone-as-pattern", &format!(r#"{{"line":{},"sew":true}}"#, id(&r, "line")));
        assert!((t.at(id(&copy, "pattern")).area() - 8000.0).abs() < 1.0);
        assert_eq!(t.0.doc().seams.len(), 4);
        // The copy lies over the shape it came from: sewn points are the same place of the two.
        for s in &t.0.doc().seams {
            let (a, b) = (t.0.doc().edge_polyline(s.a).unwrap(), t.0.doc().edge_polyline(s.b).unwrap());
            assert!(a[0].distance(b[if s.flip { 0 } else { b.len() - 1 }]) < 0.01);
        }
        t.run("edit.undo", "{}");
        let out = t.run("line.cut", &format!(r#"{{"line":{},"sew":true}}"#, id(&r, "line")));
        assert!(t.at(p).inner[0].hole && t.0.doc().seams.len() == 4);
        assert!((t.at(id(&out, "other")).area() - 8000.0).abs() < 1.0);
        t.run("line.update", &format!(r#"{{"line":{},"hole":false}}"#, id(&r, "line")));
        t.run(
            "pattern.clone-inside",
            &format!(r#"{{"pattern":{},"into":{p},"x":80,"y":90}}"#, id(&out, "other")),
        );
        assert_eq!(t.at(p).inner.len(), 2);
        let before = t.0.doc().seams.len();
        let dart = t.run(
            "line.add-dart",
            &format!(r#"{{"pattern":{p},"x":90,"y":-40,"left":8,"right":12,"up":60,"down":40}}"#),
        );
        assert_eq!(t.0.doc().seams.len(), before + 2);
        assert!(line(&t, id(&dart, "line")).hole);
        t.fails(
            "line.add-dart",
            &format!(r#"{{"pattern":{p},"x":149,"y":0,"left":8,"right":12,"up":60,"down":40}}"#),
        );
        t.run("sim.settings", r#"{"particle_distance":12}"#);
        t.run("sim.drape", r#"{"max_frames":60}"#);
        assert!(t.0.cloth().unwrap().seam_gap().0 < 10.0);
    }

    #[test]
    fn folds_are_set_turned_and_given_to_pleats() {
        let mut t = Table::new();
        let (p, c) = t.piece(300.0, 300.0, 0.0, 0.0);
        let made = t.run(
            "line.add-parallel",
            &format!(r#"{{"pattern":{p},"point":{},"distance":30,"count":6}}"#, c[3]),
        );
        let made: Vec<Id> =
            made.get("lines").and_then(Json::as_array).unwrap().iter().map(|l| l.as_u32().unwrap()).collect();
        t.run(
            "pattern.fold-pleats",
            &format!(r#"{{"pattern":{p},"along":[[-140,0],[140,0]],"kind":"knife"}}"#),
        );
        let folds: Vec<f32> = made.iter().map(|&l| line(&t, l).fold).collect();
        assert_eq!(folds, [0.0, 360.0, 180.0, 0.0, 360.0, 180.0]);
        t.fails("line.update", &format!(r#"{{"line":{},"reverse":true}}"#, made[0]));
        t.run("line.update", &format!(r#"{{"line":{},"fold":90,"strength":80,"taper":"start"}}"#, made[0]));
        t.run("line.update", &format!(r#"{{"line":{},"reverse":true}}"#, made[0]));
        assert_eq!(line(&t, made[0]).taper, Taper::End);
        t.fails("line.update", &format!(r#"{{"line":{},"hole":true}}"#, made[0]));
    }
}
