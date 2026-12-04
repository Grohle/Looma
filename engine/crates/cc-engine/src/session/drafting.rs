//! Commands of the cutting table: arranging pieces, measured changes to outlines, darts, notches,
//! seam allowances and what is written on a piece.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{
    limits, Allowance, AllowanceCorner, EdgeRef, Id, Notch, NotchShape, Note, Pattern, Point, Role, Seam,
    Stage,
};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

/// The box round a piece on the table.
fn table_bounds(p: &Pattern) -> (Vec2, Vec2) {
    let outline: Vec<Vec2> = p.outline().iter().map(|&q| p.to_table(q)).collect();
    geom::bounds(&outline)
}

/// Puts a point on the edge that starts at `i`, at a share of its length; the shape stays.
pub(super) fn split_path(path: &mut Vec<Point>, i: usize, at: f32, new_id: Id) {
    let end = path[(i + 1) % path.len()].p;
    let a = &path[i];
    let (first, position, second) = if a.curve.is_empty() {
        (Vec::new(), a.p.lerp(end, at), Vec::new())
    } else {
        geom::split_bezier(a.p, &a.controls_to(end), end, at)
    };
    let bezier = !first.is_empty();
    path[i].curve = first;
    path[i].bezier = bezier;
    path.insert(i + 1, Point { id: new_id, p: position, curve: second, bezier });
}

impl Session {
    pub(super) fn edit_drafting(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pattern.align" => self.align(a),
            "pattern.distribute" => self.distribute(a),
            "pattern.order" => self.order(a),
            "pattern.turn" => self.turn(a),
            "pattern.level" => self.level(a),
            "pattern.match-edge" => self.match_edge(a),
            "pattern.lock" => self.lock(a),
            "pattern.merge" => self.merge(a),
            "pattern.unfold" => self.unfold(a),
            "pattern.offset" => self.offset(a),
            "pattern.spread" => self.spread(a),
            "pattern.add-spiral" => self.add_spiral(a),
            "pattern.set-cutting" => self.set_cutting(a),
            "edge.set-length" => self.set_length(a),
            "edge.divide" => self.divide(a),
            "edge.add-dart" => self.add_dart(a),
            "edge.set-allowance" => self.set_allowance(a),
            "point.round" => self.round(a),
            "point.square" => self.square(a),
            "points.align" => self.align_points(a),
            "points.tidy" => self.tidy(a),
            "notch.add" => self.notch_add(a),
            "notch.add-by-value" => self.notch_by_value(a),
            "notch.update" => self.notch_update(a),
            "notch.delete" => self.notch_delete(a),
            "note.add" => self.note_add(a),
            "note.update" => self.note_update(a),
            "note.delete" => self.note_delete(a),
            _ => return None,
        })
    }

    // ---- helpers -----------------------------------------------------------------------------

    pub(super) fn edge_arg(&self, a: &Args<'_>) -> Result<(EdgeRef, usize), CommandError> {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        let i = self
            .pattern(edge.pattern)?
            .point_index(edge.point)
            .ok_or_else(|| CommandError::not_found("point", edge.point))?;
        Ok((edge, i))
    }

    pub(super) fn several(&self, a: &Args<'_>, least: usize) -> Result<Vec<Id>, CommandError> {
        let mut ids = a.ids("patterns", limits::MAX_PATTERNS)?;
        let mut seen = std::collections::BTreeSet::new();
        ids.retain(|id| seen.insert(*id));
        for &id in &ids {
            self.pattern(id)?;
        }
        if ids.len() < least {
            return Err(CommandError::bad(format!("at least {least} patterns are needed")));
        }
        Ok(ids)
    }

    /// Cuts an edge in two at a share of its length, with everything that lies on it: its seams, its
    /// notches and its allowance stay where they are. Returns the new corner.
    pub(super) fn split_edge(&mut self, edge: EdgeRef, at: f32) -> Result<Id, CommandError> {
        let new_id = self.doc.new_id();
        let (path, i) = self.edge_path_mut(edge.pattern, edge.point)?;
        if path.len() >= limits::MAX_POINTS {
            return Err(refused("the outline already has as many points as it can hold"));
        }
        split_path(path, i, at, new_id);
        let p = self.pattern_mut(edge.pattern)?;
        p.split_marks(edge.point, at, new_id);
        self.doc.split_seams(edge, at, new_id);
        self.doc.production.split_edge(edge.pattern, edge.point, at, new_id);
        Ok(new_id)
    }

    /// Turns a piece on the table so that the middle of its box stays.
    fn turn_piece(p: &mut Pattern, degrees: f32) {
        let (lo, hi) = table_bounds(p);
        let centre = (lo + hi) * 0.5;
        p.position = centre + (p.position - centre).rotated(degrees.to_radians());
        p.rotation = (p.rotation + degrees).rem_euclid(360.0);
    }

    // ---- arranging ---------------------------------------------------------------------------

    fn align(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.several(a, 2)?;
        let side = a.choice("to")?.unwrap_or("left");
        // The last one named is the one that stays.
        let (lo, hi) = table_bounds(self.pattern(ids[ids.len() - 1])?);
        for &id in &ids[..ids.len() - 1] {
            let p = self.pattern_mut(id)?;
            let (l, h) = table_bounds(p);
            p.position += match side {
                "left" => v2(lo.x - l.x, 0.0),
                "center" => v2((lo.x + hi.x - l.x - h.x) * 0.5, 0.0),
                "right" => v2(hi.x - h.x, 0.0),
                "top" => v2(0.0, hi.y - h.y),
                "middle" => v2(0.0, (lo.y + hi.y - l.y - h.y) * 0.5),
                _ => v2(0.0, lo.y - l.y),
            };
        }
        Ok(Json::obj())
    }

    fn distribute(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.several(a, 2)?;
        let across = a.choice("axis")?.unwrap_or("horizontal") == "horizontal";
        let gap = a.number("gap", 0.0, limits::COORD)?.unwrap_or(20.0);
        let of = |v: Vec2| if across { v.x } else { v.y };
        let mut boxes: Vec<(Id, f32, f32)> = Vec::new();
        for id in ids {
            let (lo, hi) = table_bounds(self.pattern(id)?);
            boxes.push((id, of(lo), of(hi)));
        }
        boxes.sort_by(|x, y| x.1.total_cmp(&y.1));
        let mut at = boxes[0].1;
        for (id, lo, hi) in boxes {
            let d = at - lo;
            self.pattern_mut(id)?.position += if across { v2(d, 0.0) } else { v2(0.0, d) };
            at += hi - lo + gap;
        }
        Ok(Json::obj())
    }

    fn order(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        self.pattern(id)?;
        let list = &mut self.doc.patterns;
        let i = list.iter().position(|p| p.id == id).expect("the pattern is there");
        let last = list.len() - 1;
        let to = match a.choice("to")?.unwrap_or("front") {
            "back" => 0,
            "backward" => i.saturating_sub(1),
            "forward" => (i + 1).min(last),
            _ => last,
        };
        let p = list.remove(i);
        list.insert(to, p);
        Ok(Json::obj())
    }

    fn turn(&mut self, a: &Args<'_>) -> CommandResult {
        let by = match a.choice("by")?.unwrap_or("ccw-90") {
            "cw-45" => -45.0,
            "cw-90" => -90.0,
            "ccw-45" => 45.0,
            _ => 90.0,
        };
        for id in self.several(a, 1)? {
            Self::turn_piece(self.pattern_mut(id)?, by);
        }
        Ok(Json::obj())
    }

    /// The direction of an edge on the table, from its start to its end.
    fn edge_direction(&self, e: EdgeRef) -> Result<Vec2, CommandError> {
        let p = self.pattern(e.pattern)?;
        let i = p.point_index(e.point).ok_or_else(|| CommandError::not_found("point", e.point))?;
        let d = p.to_table(p.points[(i + 1) % p.points.len()].p) - p.to_table(p.points[i].p);
        if d.length() < 1e-3 {
            return Err(refused("the edge has no direction: it starts and ends at the same place"));
        }
        Ok(d)
    }

    fn level(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, _) = self.edge_arg(a)?;
        let d = self.edge_direction(edge)?;
        let angle = d.y.atan2(d.x).to_degrees();
        let want = match (a.choice("to")?.unwrap_or("x"), a.id("to_pattern")?, a.id("to_point")?) {
            ("edge", Some(pattern), Some(point)) => {
                let e = self.edge_direction(EdgeRef { pattern, point })?;
                e.y.atan2(e.x).to_degrees()
            }
            ("edge", _, _) => {
                return Err(CommandError::bad("to_pattern and to_point name the edge to follow"))
            }
            ("y", _, _) => 90.0,
            _ => 0.0,
        };
        // The nearer of the two ways round: a line has no front.
        let turn = (want - angle + 90.0).rem_euclid(180.0) - 90.0;
        Self::turn_piece(self.pattern_mut(edge.pattern)?, turn);
        Ok(Json::obj().with("turned", turn.into()))
    }

    fn match_edge(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, i) = self.edge_arg(a)?;
        let to = EdgeRef { pattern: a.need_id("to_pattern")?, point: a.need_id("to_point")? };
        let at = a.choice("at")?.unwrap_or("start");
        if at == "length" {
            let want = self.doc.edge_length(to).ok_or_else(|| CommandError::not_found("point", to.point))?;
            self.stretch_edge(edge, want, "both")?;
            return Ok(Json::obj().with("length", want.into()));
        }
        if edge.pattern == to.pattern {
            return Err(refused("the two edges must be of different patterns"));
        }
        let (d, e) = (self.edge_direction(edge)?, self.edge_direction(to)?);
        // Laid side by side as they are sewn: outlines run the same way round, so the edges run
        // against each other, and the start of one meets the end of the other.
        let turn = (-e).y.atan2((-e).x) - d.y.atan2(d.x);
        let other = self.pattern(to.pattern)?;
        let j = other.point_index(to.point).expect("its direction was just taken");
        let m = other.points.len();
        let (s, f) = (other.to_table(other.points[j].p), other.to_table(other.points[(j + 1) % m].p));
        let target = match at {
            "end" => s,
            "center" => (s + f) * 0.5,
            _ => f,
        };
        let p = self.pattern_mut(edge.pattern)?;
        p.rotation = (p.rotation + turn.to_degrees()).rem_euclid(360.0);
        let n = p.points.len();
        let (s, f) = (p.to_table(p.points[i].p), p.to_table(p.points[(i + 1) % n].p));
        let here = match at {
            "end" => f,
            "center" => (s + f) * 0.5,
            _ => s,
        };
        p.position += target - here;
        Ok(Json::obj())
    }

    fn lock(&mut self, a: &Args<'_>) -> CommandResult {
        let locked = a.flag("locked")?.unwrap_or(true);
        match a.id("pattern")? {
            Some(id) => self.pattern_mut(id)?.cutting.locked = locked,
            None => self.doc.patterns.iter_mut().for_each(|p| p.cutting.locked = locked),
        }
        Ok(Json::obj())
    }

    // ---- outlines ----------------------------------------------------------------------------

    /// Lengthens or shortens an edge by moving its ends apart along it; its curve is scaled with it.
    fn stretch_edge(&mut self, edge: EdgeRef, want: f32, ends: &str) -> Result<(), CommandError> {
        let length =
            self.doc.edge_length(edge).ok_or_else(|| CommandError::not_found("point", edge.point))?;
        let p = self.pattern_mut(edge.pattern)?;
        let i = p.point_index(edge.point).ok_or_else(|| CommandError::not_found("point", edge.point))?;
        let j = (i + 1) % p.points.len();
        let (s, f) = (p.points[i].p, p.points[j].p);
        if length < 1e-3 || s.distance(f) < 1e-3 {
            return Err(refused(
                "the edge starts and ends at the same place: there is no way to lengthen it",
            ));
        }
        let k = want / length;
        let pivot = match ends {
            "start" => f,
            "end" => s,
            _ => (s + f) * 0.5,
        };
        let moved = |q: Vec2| pivot + (q - pivot) * k;
        p.points[i].curve.iter_mut().for_each(|q| *q = moved(*q));
        let curve = p.points[i].curve.clone();
        let next = p.points[j].curve.clone();
        for (corner, to) in [(i, moved(s)), (j, moved(f))] {
            let delta = to - p.points[corner].p;
            super::follow_corner(&mut p.points, true, corner, delta);
            p.points[corner].p = to;
        }
        // The edge's own curve was scaled already; its neighbours' follow their corner.
        p.points[i].curve = curve;
        if p.points.len() < 3 {
            p.points[j].curve = next;
        }
        self.check_pattern(edge.pattern)
    }

    fn set_length(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, _) = self.edge_arg(a)?;
        let want = a.need_number("length", 1.0, limits::COORD)?;
        self.stretch_edge(edge, want, a.choice("move")?.unwrap_or("both"))?;
        Ok(Json::obj().with("length", self.doc.edge_length(edge).unwrap_or(0.0).into()))
    }

    /// The places (shares of the edge) that a way of dividing asks for.
    fn division(a: &Args<'_>, length: f32) -> Result<Vec<f32>, CommandError> {
        let back = a.flag("from_end")?.unwrap_or(false);
        let mut at: Vec<f32> = if let Some(parts) = a.integer("parts", 2, 200)? {
            (1..parts).map(|k| k as f32 / parts as f32).collect()
        } else if let Some(every) = a.number("every", 1.0, limits::COORD)? {
            (1..).map(|k| k as f32 * every / length).take_while(|t| *t < 0.999).take(1000).collect()
        } else if let Some(first) = a.number("first", 0.1, limits::COORD)? {
            vec![first / length]
        } else if let Some(ratio) = a.number("ratio", 0.001, 0.999)? {
            vec![ratio]
        } else {
            return Err(CommandError::bad("say how: parts, every, first or ratio"));
        };
        at.retain(|t| (0.001..=0.999).contains(t));
        if at.is_empty() {
            return Err(refused("the edge is shorter than that"));
        }
        if back {
            at = at.iter().rev().map(|t| 1.0 - t).collect();
        }
        Ok(at)
    }

    fn divide(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, _) = self.edge_arg(a)?;
        let length = self.doc.edge_length(edge).unwrap_or(0.0).max(1e-3);
        let mut made = Vec::new();
        // From the far end, so that the shares of what is left are those of the part before the cut.
        let at = Self::division(a, length)?;
        let mut rest = 1.0;
        for t in at.into_iter().rev() {
            made.push(self.split_edge(edge, t / rest)?);
            rest = t;
        }
        made.reverse();
        Ok(Json::obj().with("points", Json::Arr(made.into_iter().map(Json::from).collect())))
    }

    fn round(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, i) = self.edge_arg(a)?;
        let length = a.need_number("length", 1.0, 2000.0)?;
        let (n, corner) = {
            let p = self.pattern(edge.pattern)?;
            (p.points.len(), p.points[i].p)
        };
        let before =
            EdgeRef { pattern: edge.pattern, point: self.pattern(edge.pattern)?.points[(i + n - 1) % n].id };
        let (l0, l1) =
            (self.doc.edge_length(before).unwrap_or(0.0), self.doc.edge_length(edge).unwrap_or(0.0));
        if length > l0 * 0.95 || length > l1 * 0.95 {
            return Err(refused("the edges that meet at this corner are shorter than that"));
        }
        // Two new corners, one on each side, and the old one out: what joins them is the round.
        let end = self.split_edge(edge, length / l1)?;
        let start = self.split_edge(before, 1.0 - length / l0)?;
        let p = self.pattern_mut(edge.pattern)?;
        let at = |p: &Pattern, id| p.point_index(id).expect("the point was just made");
        let (s, e) = (at(p, start), at(p, end));
        let (from, to) = (p.points[s].p, p.points[e].p);
        // The handles of a circle's arc when the corner is square, and a like curve when it is not.
        const ARC: f32 = 0.552_284_8;
        p.points[s].curve = vec![from + (corner - from) * ARC, to + (corner - to) * ARC];
        p.points[s].bezier = true;
        let old = at(p, edge.point);
        p.points.remove(old);
        self.check_pattern(edge.pattern)?;
        let seams = self.doc.drop_dangling_seams();
        Ok(Json::obj().with("from", start.into()).with("to", end.into()).with("seamsRemoved", seams.into()))
    }

    fn square(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, i) = self.edge_arg(a)?;
        let length = a.number("length", 1.0, 500.0)?.unwrap_or(20.0);
        let p = self.pattern_mut(edge.pattern)?;
        let n = p.points.len();
        let prev = (i + n - 1) % n;
        let corner = p.points[i].p;
        // The curved edge of the two is the one bent to meet the other squarely.
        let (bent, straight) = if p.points[i].curve.is_empty() { (prev, i) } else { (i, prev) };
        if p.points[bent].curve.is_empty() {
            return Err(refused("one of the two edges at this corner has to be a curve"));
        }
        let line = p.edge_polyline(straight);
        let along =
            if straight == i { line[1] - line[0] } else { line[line.len() - 2] - line[line.len() - 1] };
        let mut controls = p.edge_controls(bent);
        let k = if bent == i { 0 } else { controls.len() - 1 };
        let handle = controls[k] - corner;
        let side = v2(-along.y, along.x).normalized();
        let side = if side.dot(handle) < 0.0 { -side } else { side };
        controls[k] = corner + side * length;
        p.points[bent].curve = controls;
        p.points[bent].bezier = true;
        self.check_pattern(edge.pattern)?;
        Ok(Json::obj())
    }

    fn align_points(&mut self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let ids = a.ids("points", limits::MAX_POINTS)?;
        let to = a.choice("to")?.unwrap_or("left");
        let p = self.pattern_mut(pid)?;
        let mut at = Vec::new();
        for id in ids {
            at.push(p.point_index(id).ok_or_else(|| CommandError::not_found("point", id))?);
        }
        if at.len() < 2 {
            return Err(CommandError::bad("at least two points are needed"));
        }
        // On the table, where they are seen, not in the piece's own turned coordinates.
        let places: Vec<Vec2> = at.iter().map(|&i| p.to_table(p.points[i].p)).collect();
        let (lo, hi) = geom::bounds(&places);
        let last = places[places.len() - 1];
        for (&i, &q) in at.iter().zip(&places) {
            let new = match to {
                "left" => v2(lo.x, q.y),
                "right" => v2(hi.x, q.y),
                "center" => v2((lo.x + hi.x) * 0.5, q.y),
                "top" => v2(q.x, hi.y),
                "bottom" => v2(q.x, lo.y),
                "middle" => v2(q.x, (lo.y + hi.y) * 0.5),
                "point-x" => v2(last.x, q.y),
                _ => v2(q.x, last.y),
            };
            let new = p.from_table(new);
            let delta = new - p.points[i].p;
            super::follow_corner(&mut p.points, true, i, delta);
            p.points[i].p = new;
        }
        self.check_pattern(pid)?;
        Ok(Json::obj())
    }

    fn tidy(&mut self, a: &Args<'_>) -> CommandResult {
        let within = a.number("within", 0.01, 10.0)?.unwrap_or(0.5);
        let mut removed = 0usize;
        for k in 0..self.doc.patterns.len() {
            loop {
                let p = &self.doc.patterns[k];
                let n = p.points.len();
                let short = (0..n).find(|&i| n > 3 && geom::polyline_length(&p.edge_polyline(i)) < within);
                let Some(i) = short else { break };
                // The short edge goes, and the one before it reaches to where it ended.
                let p = &mut self.doc.patterns[k];
                let end = p.points[(i + 1) % n].p;
                let prev = (i + n - 1) % n;
                let delta = end - p.points[i].p;
                if p.points[prev].bezier {
                    let m = p.points[prev].curve.len();
                    p.points[prev].curve[m - 1] += delta;
                }
                p.points.remove(i);
                removed += 1;
            }
        }
        for id in self.doc.patterns.iter().map(|p| p.id).collect::<Vec<_>>() {
            self.check_pattern(id)?;
        }
        let seams = self.doc.drop_dangling_seams();
        Ok(Json::obj().with("removed", removed.into()).with("seamsRemoved", seams.into()))
    }

    /// Moves the outline (or one edge of it) out by a distance, in when negative.
    fn offset(&mut self, a: &Args<'_>) -> CommandResult {
        let (pid, distance) = (a.need_id("pattern")?, a.need_number("distance", -1000.0, 1000.0)?);
        let only = a.id("point")?;
        let p = self.pattern_mut(pid)?;
        let n = p.points.len();
        if let Some(point) = only {
            p.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?;
        }
        let by: Vec<f32> =
            p.points.iter().map(|q| if only.is_none_or(|o| o == q.id) { distance } else { 0.0 }).collect();
        let lines: Vec<Vec<Vec2>> = (0..n).map(|i| p.edge_polyline(i)).collect();
        let out = |d: Vec2| v2(d.y, -d.x);
        let mut corners = Vec::with_capacity(n);
        for i in 0..n {
            let (before, here) = (&lines[(i + n - 1) % n], &lines[i]);
            let u = (before[before.len() - 1] - before[before.len() - 2]).normalized();
            let v = (here[1] - here[0]).normalized();
            // Where the two edges, each moved its own distance, cross again.
            let (a0, b0) = (p.points[i].p + out(u) * by[(i + n - 1) % n], p.points[i].p + out(v) * by[i]);
            let cross = u.cross(v);
            corners.push(if cross.abs() > 0.05 {
                a0 + u * ((b0 - a0).cross(v) / cross)
            } else {
                (a0 + b0) * 0.5
            });
        }
        for i in 0..n {
            let j = (i + 1) % n;
            if !p.points[i].curve.is_empty() {
                // Span by span: the ends go out square to the curve (the outer ones to where the
                // corners are now), the handles keep their directions and grow with the span, which
                // is exact for an arc.
                let controls = p.edge_controls(i);
                let mut knots = vec![p.points[i].p];
                knots.extend(controls.chunks(3).filter_map(|c| c.get(2).copied()));
                knots.push(p.points[j].p);
                let spans = knots.len() - 1;
                let handle = |k: usize, second: bool| controls[3 * k + usize::from(second)];
                let tangent = |k: usize, at_end: bool| {
                    let (from, to) =
                        if at_end { (handle(k, true), knots[k + 1]) } else { (knots[k], handle(k, false)) };
                    let d = if from.distance(to) > 1e-3 { to - from } else { knots[k + 1] - knots[k] };
                    d.normalized()
                };
                let moved: Vec<Vec2> = (0..=spans)
                    .map(|k| match k {
                        0 => corners[i],
                        k if k == spans => corners[j],
                        // Between two spans that meet smoothly their tangents are one.
                        k => knots[k] + out((tangent(k - 1, true) + tangent(k, false)).normalized()) * by[i],
                    })
                    .collect();
                let mut curve = Vec::with_capacity(controls.len());
                for k in 0..spans {
                    let grow = moved[k].distance(moved[k + 1]) / knots[k].distance(knots[k + 1]).max(1e-3);
                    curve.push(moved[k] + (handle(k, false) - knots[k]) * grow);
                    curve.push(moved[k + 1] + (handle(k, true) - knots[k + 1]) * grow);
                    if k + 1 < spans {
                        curve.push(moved[k + 1]);
                    }
                }
                p.points[i].curve = curve;
                p.points[i].bezier = true;
            }
        }
        // An edge that comes out running the other way has been moved past the one across: the piece
        // would be inside out, even when it is so in both directions and its area comes out positive.
        let turned = (0..n).any(|i| {
            let j = (i + 1) % n;
            (corners[j] - corners[i]).dot(p.points[j].p - p.points[i].p) < 0.0
        });
        if turned {
            return Err(refused("the piece is too small to move its outline in that far"));
        }
        for (q, c) in p.points.iter_mut().zip(corners) {
            q.p = c;
        }
        self.check_pattern(pid)?;
        Ok(Json::obj().with("area", self.pattern(pid)?.area().into()))
    }

    /// Mirrors a half piece about one of its edges, which goes: the piece is whole.
    fn unfold(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, i) = self.edge_arg(a)?;
        let (p, n) = (self.pattern(edge.pattern)?, self.pattern(edge.pattern)?.points.len());
        if !p.points[i].curve.is_empty() {
            return Err(refused("a piece unfolds about a straight edge"));
        }
        if self.doc.seam_on(edge, [0.0, 1.0]).is_some() {
            return Err(refused("the edge it unfolds about is sewn; unpick it first"));
        }
        let (s, f) = (p.points[i].p, p.points[(i + 1) % n].p);
        let u = (f - s).normalized();
        let mirror = |q: Vec2| s + u * (2.0 * (q - s).dot(u)) - (q - s);
        // From the end of the fold edge round to its start, then back over the mirrored side.
        let mut round: Vec<Point> = (1..n).map(|k| p.points[(i + k) % n].clone()).collect();
        let back: Vec<(Vec2, Vec<Vec2>, bool)> = (1..n)
            .rev()
            .map(|k| {
                let q = &p.points[(i + k) % n];
                let end = p.points[(i + k + 1) % n].p;
                let mut curve: Vec<Vec2> = q.curve.iter().map(|&c| mirror(c)).collect();
                curve.reverse();
                (mirror(end), curve, q.bezier)
            })
            .collect();
        for (at, curve, bezier) in back {
            let id = if at.distance(s) < 1e-3 { edge.point } else { self.doc.new_id() };
            round.push(Point { id, p: at, curve, bezier });
        }
        // What is drawn inside is unfolded too, unless only the outline is asked for.
        let mut inner = Vec::new();
        if !a.flag("outline_only")?.unwrap_or(false) {
            for mut l in self.pattern(edge.pattern)?.inner.clone() {
                l.id = self.doc.new_id();
                for q in l.points.iter_mut() {
                    q.id = self.doc.new_id();
                    q.p = mirror(q.p);
                    q.curve.iter_mut().for_each(|c| *c = mirror(*c));
                }
                l.make_counter_clockwise();
                inner.push(l);
            }
        }
        let p = self.pattern_mut(edge.pattern)?;
        p.points = round;
        p.inner.extend(inner);
        self.check_pattern(edge.pattern)?;
        self.doc.drop_dangling_seams();
        Ok(Json::obj().with("area", self.pattern(edge.pattern)?.area().into()))
    }

    /// Joins two pieces into one along an edge of each, or along a seam.
    fn merge(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, to, flip) = match a.id("seam")? {
            Some(id) => {
                let s = self.doc.seam(id).ok_or_else(|| CommandError::not_found("seam", id))?;
                if s.span_a != [0.0, 1.0] || s.span_b != [0.0, 1.0] {
                    return Err(refused("only a seam of two whole edges can become one piece"));
                }
                (s.a, s.b, s.flip)
            }
            None => (
                EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? },
                EdgeRef { pattern: a.need_id("to_pattern")?, point: a.need_id("to_point")? },
                false,
            ),
        };
        if edge.pattern == to.pattern || flip {
            return Err(refused("two different pieces are joined, along edges that face each other"));
        }
        let (d, e) = (self.edge_direction(edge)?, self.edge_direction(to)?);
        let (p, q) = (self.pattern(edge.pattern)?.clone(), self.pattern(to.pattern)?.clone());
        let i = p.point_index(edge.point).expect("its direction was taken");
        let j = q.point_index(to.point).expect("its direction was taken");
        let (n, m) = (p.points.len(), q.points.len());
        let (la, lb) = (self.doc.edge_length(edge).unwrap_or(0.0), self.doc.edge_length(to).unwrap_or(0.0));
        if (la - lb).abs() > 0.02 * la.max(lb) {
            return Err(CommandError::refused(format!(
                "the two edges measure {la:.1} and {lb:.1} mm: pieces are joined along edges that match"
            )));
        }
        // The second piece is brought against the first, as it would be sewn.
        let turn = (-d).y.atan2((-d).x) - e.y.atan2(e.x);
        let from = q.to_table(q.points[j].p);
        let onto = p.to_table(p.points[(i + 1) % n].p);
        let place = |c: Vec2| p.from_table(onto + (q.to_table(c) - from).rotated(turn));
        let mut points: Vec<Point> = Vec::with_capacity(n + m - 2);
        points.extend_from_slice(&p.points[..i]);
        // The joint's first corner leaves along the second piece, and back along the first.
        let next = &q.points[(j + 1) % m];
        points.push(Point {
            id: p.points[i].id,
            p: p.points[i].p,
            curve: next.curve.iter().map(|&c| place(c)).collect(),
            bezier: next.bezier,
        });
        for k in 2..m {
            let c = &q.points[(j + k) % m];
            points.push(Point {
                id: c.id,
                p: place(c.p),
                curve: c.curve.iter().map(|&c| place(c)).collect(),
                bezier: c.bezier,
            });
        }
        // Rotated so the first piece's later corners follow.
        points.extend_from_slice(&p.points[i + 1..]);
        // Seams of the second piece's first edge after the joint now start at the first's corner.
        let renamed =
            (EdgeRef { pattern: q.id, point: next.id }, EdgeRef { pattern: p.id, point: p.points[i].id });
        self.doc.seams.retain(|s| !s.sides().iter().any(|(x, _)| *x == edge || *x == to));
        for s in self.doc.seams.iter_mut() {
            for x in [&mut s.a, &mut s.b] {
                if *x == renamed.0 {
                    *x = renamed.1;
                } else if x.pattern == q.id {
                    x.pattern = p.id;
                }
            }
        }
        let mut other = q.clone();
        other.move_inner(place);
        let mut cutting = other.cutting;
        let whole = self.pattern_mut(p.id)?;
        whole.inner.extend(other.inner);
        whole.points = points;
        whole.cutting.notes.append(&mut cutting.notes);
        // The marks of the edges that met go with them; the second piece's others come along.
        whole.cutting.notches.retain(|n| n.point != edge.point);
        whole.cutting.allowances.retain(|a| a.point != edge.point);
        let now = |id: Id| if id == next.id { edge.point } else { id };
        let others = cutting.notches.drain(..).filter(|n| n.point != to.point);
        whole.cutting.notches.extend(others.map(|n| Notch { point: now(n.point), ..n }));
        let others = cutting.allowances.drain(..).filter(|a| a.point != to.point);
        whole.cutting.allowances.extend(others.map(|a| Allowance { point: now(a.point), ..a }));
        self.doc.trims.join(
            (edge, to),
            next.id,
            &place,
            (turn + (q.rotation - p.rotation).to_radians()).to_degrees(),
        );
        self.doc.details.join(edge, to, next.id);
        let turned = (turn + (q.rotation - p.rotation).to_radians()).to_degrees();
        self.doc.artwork.join(q.id, p.id, &place, turned);
        self.doc.patterns.retain(|x| x.id != q.id);
        self.doc.twins.retain(|t| t.other(p.id).is_none());
        self.check_pattern(p.id)?;
        self.doc.drop_dangling_seams();
        Ok(Json::obj().with("pattern", p.id.into()))
    }

    /// Slash and spread: cuts from a place on one edge to the pivot on another and turns the part
    /// after the cut open by an angle.
    fn spread(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, _) = self.edge_arg(a)?;
        let at = a.number("at", 0.01, 0.99)?.unwrap_or(0.5);
        let pivot = EdgeRef { pattern: edge.pattern, point: a.need_id("pivot_point")? };
        let pivot_at = a.number("pivot_at", 0.01, 0.99)?.unwrap_or(0.5);
        if pivot == edge {
            return Err(refused("the pivot has to be on another edge"));
        }
        let open = a.need_number("open", 1.0, 1000.0)?;
        let cut = self.split_edge(edge, at)?;
        let hinge = self.split_edge(pivot, pivot_at)?;
        let new_id = self.doc.new_id();
        let p = self.pattern_mut(edge.pattern)?;
        let n = p.points.len();
        let (i, j) = (p.point_index(cut).expect("just made"), p.point_index(hinge).expect("just made"));
        let (from, centre) = (p.points[i].p, p.points[j].p);
        let radius = from.distance(centre);
        if radius < open * 0.6 {
            return Err(refused("the slash is too short to open that far"));
        }
        let angle = 2.0 * (open / (2.0 * radius)).asin();
        let turn = |q: Vec2| centre + (q - centre).rotated(angle);
        // Everything from the cut round to the hinge turns about it; the gap is a new straight edge.
        let mut k = (i + 1) % n;
        let mut part = Vec::new();
        for step in 0..(j + n - i) % n {
            part.extend(p.edge_polyline((i + step) % n));
        }
        p.move_inner(|q| if geom::point_in_polygon(q, &part) { turn(q) } else { q });
        let curve: Vec<Vec2> = p.points[i].curve.iter().map(|&c| turn(c)).collect();
        let bezier = p.points[i].bezier;
        while k != j {
            let q = &mut p.points[k];
            q.p = turn(q.p);
            q.curve.iter_mut().for_each(|c| *c = turn(*c));
            k = (k + 1) % n;
        }
        // What lay on the edge after the cut is on the edge that starts at the new corner.
        p.points[i].curve.clear();
        p.points[i].bezier = false;
        p.points.insert(i + 1, Point { id: new_id, p: turn(from), curve, bezier });
        p.cutting.notches.iter_mut().filter(|x| x.point == cut).for_each(|x| x.point = new_id);
        let (old, new) =
            (EdgeRef { pattern: edge.pattern, point: cut }, EdgeRef { pattern: edge.pattern, point: new_id });
        for s in self.doc.seams.iter_mut() {
            for x in [&mut s.a, &mut s.b] {
                if *x == old {
                    *x = new;
                }
            }
        }
        self.check_pattern(edge.pattern)?;
        Ok(Json::obj().with("angle", angle.to_degrees().into()))
    }

    /// A dart taken out of an edge: two legs to a tip inside the piece, sewn to each other.
    fn add_dart(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, _) = self.edge_arg(a)?;
        let at = a.number("at", 0.01, 0.99)?.unwrap_or(0.5);
        let width = a.need_number("width", 2.0, 500.0)?;
        let depth = a.need_number("depth", 5.0, 2000.0)?;
        let lean = a.number("lean", -80.0, 80.0)?.unwrap_or(0.0);
        let length = self.doc.edge_length(edge).unwrap_or(0.0);
        let half = width * 0.5 / length.max(1e-3);
        if at - half < 0.005 || at + half > 0.995 {
            return Err(refused("the dart does not fit on the edge there"));
        }
        let line = self.doc.edge_polyline(edge).expect("the edge is there");
        let middle = geom::point_at(&line, at);
        let d = (geom::point_at(&line, (at + 0.01).min(1.0)) - geom::point_at(&line, (at - 0.01).max(0.0)))
            .normalized();
        // Outlines run counter-clockwise: inside is to the left.
        let tip = middle + v2(-d.y, d.x).rotated(lean.to_radians()) * depth;
        if !geom::point_in_polygon(tip, &self.pattern(edge.pattern)?.outline()) {
            return Err(refused("the dart's tip would be outside the piece"));
        }
        let far = self.split_edge(edge, at + half)?;
        let near = self.split_edge(edge, (at - half) / (at + half))?;
        let tip_id = self.doc.new_id();
        // Whatever was sewn in the mouth of the dart no longer is.
        let mouth = EdgeRef { pattern: edge.pattern, point: near };
        self.doc.seams.retain(|s| !s.uses(mouth, [0.0, 1.0]));
        let p = self.pattern_mut(edge.pattern)?;
        let i = p.point_index(near).expect("just made");
        p.points[i].curve.clear();
        p.points[i].bezier = false;
        p.points.insert(i + 1, Point { id: tip_id, p: tip, curve: Vec::new(), bezier: false });
        p.cutting.notches.retain(|n| n.point != near);
        self.check_pattern(edge.pattern)?;
        let mut out = Json::obj().with("tip", tip_id.into()).with("from", near.into()).with("to", far.into());
        if a.flag("sew")?.unwrap_or(true) {
            let id = self.doc.new_id();
            let leg = |point| EdgeRef { pattern: edge.pattern, point };
            self.doc.seams.push(Seam::whole(id, leg(near), leg(tip_id), false));
            out.set("seam", id.into());
        }
        Ok(out)
    }

    fn add_spiral(&mut self, a: &Args<'_>) -> CommandResult {
        let inner = a.need_number("inner", 5.0, 2000.0)?;
        let width = a.need_number("width", 5.0, 1000.0)?;
        let turns = a.number("turns", 0.1, 10.0)?.unwrap_or(0.9);
        let gap = a.number("gap", 0.0, 500.0)?.unwrap_or(2.0);
        let steps = ((turns * 16.0).ceil() as usize).max(2);
        // The inner edge winds out by a width and a gap each turn; the outer is a width beyond it.
        let at = |t: f32, beyond: f32| {
            let angle = t * turns * std::f32::consts::TAU;
            v2(angle.cos(), angle.sin()) * (inner + t * turns * (width + gap) + beyond)
        };
        let run = |beyond: f32| (1..steps).map(move |k| at(k as f32 / steps as f32, beyond));
        let mut back: Vec<Vec2> = run(0.0).collect();
        back.reverse();
        let corners = vec![
            (at(0.0, width), run(width).collect()),
            (at(1.0, width), Vec::new()),
            (at(1.0, 0.0), back),
            (at(0.0, 0.0), Vec::new()),
        ];
        self.add_pattern(a.text("name")?, self.language.name("Spiral"), corners)
    }

    // ---- what is marked on a piece -----------------------------------------------------------

    fn set_cutting(&mut self, a: &Args<'_>) -> CommandResult {
        let grain = a.number("grain", -360.0, 360.0)?;
        let count = a.integer("count", 0, 1000)?;
        let role = a.choice("role")?.and_then(Role::from_key);
        let stage = a.choice("stage")?.and_then(Stage::from_key);
        let c = &mut self.pattern_mut(a.need_id("pattern")?)?.cutting;
        c.grain = grain.unwrap_or(c.grain);
        c.count = count.map_or(c.count, |n| n as u32);
        c.role = role.unwrap_or(c.role);
        c.stage = stage.unwrap_or(c.stage);
        Ok(Json::obj())
    }

    fn set_allowance(&mut self, a: &Args<'_>) -> CommandResult {
        let pid = a.need_id("pattern")?;
        let width = a.number("width", 0.0, 200.0)?.unwrap_or(10.0);
        let only = a.id("point")?;
        let p = self.pattern_mut(pid)?;
        if let Some(point) = only {
            p.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?;
        }
        let edges: Vec<Id> =
            p.points.iter().map(|q| q.id).filter(|id| only.is_none_or(|o| o == *id)).collect();
        p.cutting.allowances.retain(|a| !edges.contains(&a.point));
        if width > 0.0 {
            p.cutting.allowances.extend(edges.iter().map(|&point| Allowance {
                point,
                width,
                corner: AllowanceCorner::Extension,
            }));
        }
        Ok(Json::obj())
    }

    fn push_notches(&mut self, edge: EdgeRef, at: &[f32], a: &Args<'_>) -> CommandResult {
        let shape = a.choice("shape")?.and_then(NotchShape::from_key).unwrap_or(NotchShape::Slit);
        let length = a.number("length", 0.5, 100.0)?.unwrap_or(5.0);
        let mut made = Vec::new();
        for &at in at {
            let id = self.doc.new_id();
            let p = self.pattern_mut(edge.pattern)?;
            if p.cutting.notches.len() >= limits::MAX_POINTS {
                return Err(refused("the piece already has as many notches as it can hold"));
            }
            p.cutting.notches.push(Notch::new(id, edge.point, at, shape, length));
            made.push(Json::from(id));
        }
        Ok(Json::obj().with("notch", made[0].clone()).with("notches", Json::Arr(made)))
    }

    fn notch_add(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, _) = self.edge_arg(a)?;
        let at = a.number("at", 0.0, 1.0)?.unwrap_or(0.5);
        self.push_notches(edge, &[at], a)
    }

    fn notch_by_value(&mut self, a: &Args<'_>) -> CommandResult {
        let (edge, _) = self.edge_arg(a)?;
        let length = self.doc.edge_length(edge).unwrap_or(0.0).max(1e-3);
        let at = Self::division(a, length)?;
        self.push_notches(edge, &at, a)
    }

    fn notch_mut(&mut self, id: Id) -> Result<&mut Notch, CommandError> {
        self.doc
            .patterns
            .iter_mut()
            .flat_map(|p| p.cutting.notches.iter_mut())
            .find(|n| n.id == id)
            .ok_or_else(|| CommandError::not_found("notch", id))
    }

    fn notch_update(&mut self, a: &Args<'_>) -> CommandResult {
        let at = a.number("at", 0.0, 1.0)?;
        let shape = a.choice("shape")?.and_then(NotchShape::from_key);
        let length = a.number("length", 0.5, 100.0)?;
        let angle = a.number("angle", -80.0, 80.0)?;
        let flip = a.flag("flip")?;
        let direction = a.choice("direction")?.and_then(cc_core::doc::NotchDirection::from_key);
        let placement = a.choice("placement")?.and_then(cc_core::doc::NotchPlacement::from_key);
        let name = a.text("name")?.map(|t| t.chars().take(120).collect::<String>());
        let n = self.notch_mut(a.need_id("notch")?)?;
        n.at = at.unwrap_or(n.at);
        n.shape = shape.unwrap_or(n.shape);
        n.length = length.unwrap_or(n.length);
        n.angle = angle.unwrap_or(n.angle);
        n.flip = flip.unwrap_or(n.flip);
        n.direction = direction.unwrap_or(n.direction);
        n.placement = placement.unwrap_or(n.placement);
        if let Some(name) = name {
            n.name = name;
        }
        Ok(Json::obj())
    }

    fn notch_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("notch")?;
        self.notch_mut(id)?;
        self.doc.patterns.iter_mut().for_each(|p| p.cutting.notches.retain(|n| n.id != id));
        Ok(Json::obj())
    }

    fn note_add(&mut self, a: &Args<'_>) -> CommandResult {
        let (pid, c) = (a.need_id("pattern")?, limits::COORD);
        let text: String = a.text("text")?.unwrap_or("").chars().take(2000).collect();
        if text.trim().is_empty() {
            return Err(CommandError::bad("there is nothing to write"));
        }
        let at = v2(a.number("x", -c, c)?.unwrap_or(0.0), a.number("y", -c, c)?.unwrap_or(0.0));
        let angle = a.number("angle", -360.0, 360.0)?.unwrap_or(0.0);
        let id = self.doc.new_id();
        self.pattern_mut(pid)?.cutting.notes.push(Note { id, text, at, angle });
        Ok(Json::obj().with("note", id.into()))
    }

    fn note_mut(&mut self, id: Id) -> Result<&mut Note, CommandError> {
        self.doc
            .patterns
            .iter_mut()
            .flat_map(|p| p.cutting.notes.iter_mut())
            .find(|n| n.id == id)
            .ok_or_else(|| CommandError::not_found("note", id))
    }

    fn note_update(&mut self, a: &Args<'_>) -> CommandResult {
        let c = limits::COORD;
        let text = a.text("text")?.map(|t| t.chars().take(2000).collect::<String>());
        let (x, y, angle) = (a.number("x", -c, c)?, a.number("y", -c, c)?, a.number("angle", -360.0, 360.0)?);
        let n = self.note_mut(a.need_id("note")?)?;
        if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
            n.text = text;
        }
        n.at = v2(x.unwrap_or(n.at.x), y.unwrap_or(n.at.y));
        n.angle = angle.unwrap_or(n.angle);
        Ok(Json::obj())
    }

    fn note_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("note")?;
        self.note_mut(id)?;
        self.doc.patterns.iter_mut().for_each(|p| p.cutting.notes.retain(|n| n.id != id));
        Ok(Json::obj())
    }

    /// The table of pieces as CSV: what is cut, from what, how many times.
    pub(super) fn pattern_table(&self) -> String {
        let quote = |t: &str| {
            // A cell that starts like a formula is one to a spreadsheet: a quote keeps it text.
            let t = if t.starts_with(['=', '+', '-', '@']) { format!("'{t}") } else { t.to_string() };
            format!("\"{}\"", t.replace('"', "\"\""))
        };
        let mut out =
            "name,fabric,count,type,stage,width_mm,height_mm,area_cm2,perimeter_mm,grain_deg\r\n".to_string();
        for p in &self.doc.patterns {
            let (lo, hi) = p.bounds();
            let fabric = self.doc.fabric(p.fabric).map_or("", |f| f.name.as_str());
            let c = &p.cutting;
            out.push_str(&format!(
                "{},{},{},{},{},{:.1},{:.1},{:.1},{:.1},{:.1}\r\n",
                quote(&p.name),
                quote(fabric),
                c.count,
                c.role.key(),
                c.stage.key(),
                hi.x - lo.x,
                hi.y - lo.y,
                p.area() / 100.0,
                p.perimeter(),
                c.grain
            ));
        }
        out
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub struct Table(pub Session);

    impl Table {
        pub fn new() -> Table {
            let mut s = Session::new();
            s.body_cell = 30.0;
            Table(s)
        }

        pub fn run(&mut self, id: &str, args: &str) -> Json {
            let args = Json::parse(args).unwrap();
            let out = self.0.execute(id, &args).unwrap_or_else(|e| panic!("{id} {args:?}: {e}"));
            // Whatever a command leaves can be saved and read back the same.
            let text = self.0.project_text();
            assert_eq!(&cc_core::project::read(&text).unwrap(), self.0.doc(), "after {id}");
            out
        }

        pub fn fails(&mut self, id: &str, args: &str) {
            let before = self.0.doc().clone();
            assert!(self.0.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} should fail");
            assert_eq!(self.0.doc(), &before, "{id} failed and left something");
        }

        /// A rectangle; its id and its points: bottom left, bottom right, top right, top left.
        pub fn piece(&mut self, w: f32, h: f32, x: f32, y: f32) -> (Id, Vec<Id>) {
            self.run("pattern.add-rectangle", &format!(r#"{{"width":{w},"height":{h},"x":{x},"y":{y}}}"#));
            let p = self.0.doc().patterns.last().unwrap();
            (p.id, p.points.iter().map(|q| q.id).collect())
        }

        pub fn at(&self, id: Id) -> &Pattern {
            self.0.doc().pattern(id).unwrap()
        }

        fn length(&self, pattern: Id, point: Id) -> f32 {
            self.0.doc().edge_length(EdgeRef { pattern, point }).unwrap()
        }
    }

    #[test]
    fn pieces_are_aligned_spaced_ordered_and_turned() {
        let mut t = Table::new();
        let (a, _) = t.piece(100.0, 200.0, 0.0, 0.0);
        let (b, _) = t.piece(300.0, 50.0, 500.0, 90.0);
        t.run("pattern.align", &format!(r#"{{"patterns":[{a},{b}],"to":"left"}}"#));
        assert!((table_bounds(t.at(a)).0.x - 350.0).abs() < 1e-3);
        t.run("pattern.align", &format!(r#"{{"patterns":[{a},{b}],"to":"top"}}"#));
        assert!((table_bounds(t.at(a)).1.y - 115.0).abs() < 1e-3);
        t.run("pattern.align", &format!(r#"{{"patterns":[{a},{b}],"to":"center"}}"#));
        assert!((t.at(a).position.x - 500.0).abs() < 1e-3);
        t.run("pattern.distribute", &format!(r#"{{"patterns":[{b},{a}],"axis":"horizontal","gap":30}}"#));
        let (ba, bb) = (table_bounds(t.at(a)), table_bounds(t.at(b)));
        let gap = (bb.0.x - ba.1.x).max(ba.0.x - bb.1.x);
        assert!((gap - 30.0).abs() < 1e-3, "the gap is {gap}");
        t.run("pattern.order", &format!(r#"{{"pattern":{a},"to":"front"}}"#));
        assert_eq!(t.0.doc().patterns[1].id, a);
        t.run("pattern.order", &format!(r#"{{"pattern":{a},"to":"backward"}}"#));
        assert_eq!(t.0.doc().patterns[0].id, a);
        let centre = t.at(a).position;
        t.run("pattern.turn", &format!(r#"{{"patterns":[{a}],"by":"cw-90"}}"#));
        assert!((t.at(a).rotation - 270.0).abs() < 1e-3 && t.at(a).position.distance(centre) < 1e-3);
        t.fails("pattern.align", &format!(r#"{{"patterns":[{a}],"to":"left"}}"#));
    }

    #[test]
    fn an_edge_is_levelled_and_matched_to_another() {
        let mut t = Table::new();
        let (a, pa) = t.piece(100.0, 200.0, 0.0, 0.0);
        let (b, pb) = t.piece(300.0, 200.0, 600.0, 0.0);
        t.run("pattern.rotate", &format!(r#"{{"pattern":{a},"angle":25}}"#));
        t.run("pattern.level", &format!(r#"{{"pattern":{a},"point":{},"to":"x"}}"#, pa[1]));
        let d = t.0.edge_direction(EdgeRef { pattern: a, point: pa[1] }).unwrap();
        assert!(d.y.abs() < 0.01, "{d:?}");
        // The right edge of A against the left edge of B: both start and end points meet.
        let args = |at: &str| {
            format!(
                r#"{{"pattern":{a},"point":{},"to_pattern":{b},"to_point":{},"at":"{at}"}}"#,
                pa[1], pb[3]
            )
        };
        for at in ["start", "center", "end"] {
            t.run("pattern.match-edge", &args(at));
            let (p, q) = (t.at(a), t.at(b));
            let gap = p.to_table(p.points[1].p).distance(q.to_table(q.points[0].p));
            assert!(gap < 0.02, "{at}: {gap} mm apart");
            assert!(table_bounds(p).1.x < 450.1, "{at}: A lies beside B, not on it");
        }
        t.run(
            "edge.set-length",
            &format!(r#"{{"pattern":{b},"point":{},"length":260,"move":"end"}}"#, pb[3]),
        );
        assert!((t.length(b, pb[3]) - 260.0).abs() < 0.01);
        assert_eq!(t.at(b).points[3].p, v2(-150.0, 100.0), "the start stays");
        t.run("pattern.match-edge", &args("length"));
        assert!((t.length(a, pa[1]) - 260.0).abs() < 0.01);
    }

    #[test]
    fn dividing_an_edge_keeps_what_lies_on_it() {
        let mut t = Table::new();
        let (a, pa) = t.piece(100.0, 300.0, 0.0, 0.0);
        let (b, pb) = t.piece(100.0, 300.0, 300.0, 0.0);
        let seam = format!(r#"{{"pattern_a":{a},"point_a":{},"pattern_b":{b},"point_b":{}}}"#, pa[1], pb[3]);
        t.run("seam.add", &seam);
        t.run("edge.set-allowance", &format!(r#"{{"pattern":{a},"width":10}}"#));
        t.run("notch.add", &format!(r#"{{"pattern":{a},"point":{},"at":0.8}}"#, pa[1]));
        let made = t.run("edge.divide", &format!(r#"{{"pattern":{a},"point":{},"parts":3}}"#, pa[1]));
        assert_eq!(made.get("points").and_then(Json::as_array).map(<[Json]>::len), Some(2));
        let p = t.at(a);
        assert_eq!((p.points.len(), p.cutting.allowances.len()), (6, 6));
        for (i, y) in [(1, -150.0), (2, -50.0), (3, 50.0), (4, 150.0)] {
            assert!((p.points[i].p.y - y).abs() < 0.01, "{:?}", p.points[i].p);
        }
        // The notch is where it was, 240 mm up: on the third part, at 0.4.
        let n = &p.cutting.notches[0];
        assert!(n.point == p.points[3].id && (n.at - 0.4).abs() < 1e-3, "{n:?}");
        // One seam became three, each joining a third to the third it faces.
        let doc = t.0.doc();
        assert_eq!(doc.seams.len(), 3);
        for s in &doc.seams {
            let (la, lb) = doc.seam_lengths(s);
            assert!((la - 100.0).abs() < 0.1 && (lb - 100.0).abs() < 0.1, "{la} {lb}");
            let y = |(e, span): (EdgeRef, [f32; 2]), k: usize| {
                doc.pattern(e.pattern)
                    .unwrap()
                    .to_table(geom::point_at(&doc.edge_polyline(e).unwrap(), span[k]))
                    .y
            };
            let [x, z] = s.sides();
            assert!((y(x, 0) - y(z, 1)).abs() < 0.1, "a stretch is sewn to the one in front of it");
        }
        assert!(t.0.doc().seams.iter().all(|s| s.group == t.0.doc().seams[0].group && s.group.is_some()));
        t.run("edge.divide", &format!(r#"{{"pattern":{b},"point":{},"first":40,"from_end":true}}"#, pb[0]));
        assert!((t.length(b, pb[0]) - 60.0).abs() < 0.01);
        t.fails("edge.divide", &format!(r#"{{"pattern":{b},"point":{},"every":900}}"#, pb[1]));
    }

    #[test]
    fn corners_are_rounded_and_squared_and_points_aligned() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 200.0, 0.0, 0.0);
        t.run("point.round", &format!(r#"{{"pattern":{a},"point":{},"length":50}}"#, pa[2]));
        // A square less a corner and plus a quarter of a circle.
        let want = 40_000.0 - 2500.0 * (1.0 - std::f32::consts::FRAC_PI_4);
        assert!((t.at(a).area() - want).abs() < 5.0, "{} against {want}", t.at(a).area());
        t.fails("point.round", &format!(r#"{{"pattern":{a},"point":{},"length":199}}"#, pa[0]));
        let (b, pb) = t.piece(200.0, 200.0, 400.0, 0.0);
        let curve = format!(r#"{{"pattern":{b},"point":{},"handles":[[-40,-140],[40,-140]]}}"#, pb[0]);
        t.run("edge.set-handles", &curve);
        t.run("point.square", &format!(r#"{{"pattern":{b},"point":{},"length":25}}"#, pb[1]));
        let c = t.at(b).points[0].curve[1];
        assert!((c - v2(75.0, -100.0)).length() < 0.01, "{c:?}");
        t.run("points.align", &format!(r#"{{"pattern":{b},"points":[{},{}],"to":"top"}}"#, pb[2], pb[3]));
        t.run("point.move", &format!(r#"{{"pattern":{b},"point":{},"dy":30}}"#, pb[2]));
        t.run("points.align", &format!(r#"{{"pattern":{b},"points":[{},{}],"to":"middle"}}"#, pb[2], pb[3]));
        assert!((t.at(b).points[2].p.y - 115.0).abs() < 0.01 && (t.at(b).points[3].p.y - 115.0).abs() < 0.01);
    }

    #[test]
    fn overlapping_points_go() {
        let mut t = Table::new();
        let (a, _) = t.piece(200.0, 200.0, 0.0, 0.0);
        let made =
            t.run("pattern.add-polygon", r#"{"points":[[0,0],[100,0],[100.1,0.1],[100,100],[0,100]]}"#);
        let b = made.get("pattern").and_then(Json::as_u32).unwrap();
        let done = t.run("points.tidy", "{}");
        assert_eq!(done.get("removed").and_then(Json::as_u32), Some(1));
        assert_eq!((t.at(a).points.len(), t.at(b).points.len()), (4, 4));
    }

    #[test]
    fn an_outline_grows_by_the_distance_asked() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 100.0, 0.0, 0.0);
        t.run("pattern.offset", &format!(r#"{{"pattern":{a},"distance":10}}"#));
        assert!((t.at(a).area() - 220.0 * 120.0).abs() < 1.0);
        t.run("pattern.offset", &format!(r#"{{"pattern":{a},"distance":-10,"point":{}}}"#, pa[1]));
        assert!((t.at(a).area() - 210.0 * 120.0).abs() < 1.0);
        t.fails("pattern.offset", &format!(r#"{{"pattern":{a},"distance":-300}}"#));
        let made = t.run("pattern.add-ellipse", r#"{"width":200,"height":200,"x":600,"y":0}"#);
        let c = made.get("pattern").and_then(Json::as_u32).unwrap();
        t.run("pattern.offset", &format!(r#"{{"pattern":{c},"distance":15}}"#));
        let radius = (t.at(c).area() / std::f32::consts::PI).sqrt();
        assert!((radius - 115.0).abs() < 0.3, "a circle of 100 grown by 15 has radius {radius}");
    }

    #[test]
    fn a_half_is_unfolded_and_two_pieces_become_one() {
        let mut t = Table::new();
        let (a, pa) = t.piece(100.0, 200.0, 0.0, 0.0);
        let curve = format!(r#"{{"pattern":{a},"point":{},"handles":[[80,-40],[80,40]]}}"#, pa[1]);
        t.run("edge.set-handles", &curve);
        let half = t.at(a).area();
        t.run("pattern.unfold", &format!(r#"{{"pattern":{a},"point":{}}}"#, pa[3]));
        assert!((t.at(a).area() - 2.0 * half).abs() < 1.0);
        let (lo, hi) = t.at(a).bounds();
        assert!((hi.x - lo.x) > 200.0 && (t.at(a).points.iter().filter(|p| p.bezier).count()) == 2);

        let (b, pb) = t.piece(100.0, 200.0, 800.0, 0.0);
        let (c, pc) = t.piece(150.0, 200.0, 1200.0, 300.0);
        let (d, pd) = t.piece(50.0, 100.0, 1600.0, 0.0);
        t.run("pattern.rotate", &format!(r#"{{"pattern":{c},"angle":40}}"#));
        t.run("notch.add", &format!(r#"{{"pattern":{c},"point":{},"at":0.25}}"#, pc[0]));
        let seam = |x: Id, i: Id, y: Id, j: Id| {
            format!(r#"{{"pattern_a":{x},"point_a":{i},"pattern_b":{y},"point_b":{j}}}"#)
        };
        // B's right side to C's left one; C's bottom (the edge after the joint) to D.
        let joint = t.run("seam.add", &seam(b, pb[1], c, pc[3]));
        t.run("seam.add", &seam(c, pc[0], d, pd[0]));
        let joint = joint.get("seam").and_then(Json::as_u32).unwrap();
        t.run("pattern.merge", &format!(r#"{{"seam":{joint}}}"#));
        assert!(t.0.doc().pattern(c).is_none());
        let whole = t.at(b);
        assert!((whole.area() - 50_000.0).abs() < 1.0);
        let (lo, hi) = whole.bounds();
        assert!((hi.x - lo.x - 250.0).abs() < 0.1 && (hi.y - lo.y - 200.0).abs() < 0.1);
        let doc = t.0.doc();
        assert_eq!(doc.seams.len(), 1);
        let (bottom, _) = doc.seams[0].sides()[0];
        assert!(
            (doc.edge_length(bottom).unwrap() - 150.0).abs() < 0.1,
            "the seam of C's bottom is still on it"
        );
        assert_eq!(whole.cutting.notches[0].point, bottom.point);
        t.fails(
            "pattern.merge",
            &format!(r#"{{"pattern":{b},"point":{},"to_pattern":{d},"to_point":{}}}"#, pb[0], pd[0]),
        );
    }

    #[test]
    fn a_dart_is_cut_and_sewn_and_a_slash_opens() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 300.0, 0.0, 0.0);
        t.run(
            "edge.add-dart",
            &format!(r#"{{"pattern":{a},"point":{},"at":0.5,"width":30,"depth":90}}"#, pa[2]),
        );
        assert!((t.at(a).area() - (60_000.0 - 0.5 * 30.0 * 90.0)).abs() < 1.0);
        let doc = t.0.doc();
        let (la, lb) = doc.seam_lengths(&doc.seams[0]);
        assert!((la - lb).abs() < 0.01 && (la - (90.0f32 * 90.0 + 15.0 * 15.0).sqrt()).abs() < 0.1);
        t.fails("edge.add-dart", &format!(r#"{{"pattern":{a},"point":{},"width":30,"depth":900}}"#, pa[0]));
        t.run("sim.settings", r#"{"particle_distance":20,"gravity":0}"#);
        t.run("sim.step", r#"{"frames":240}"#);
        assert!(
            t.0.cloth().unwrap().seam_gap().1 < 1.5,
            "the dart closes: {:?}",
            t.0.cloth().unwrap().seam_gap()
        );

        let (b, pb) = t.piece(200.0, 300.0, 600.0, 0.0);
        // From the middle of the hem to a pivot in the middle of the top, opened 60 mm.
        let spread = format!(r#"{{"pattern":{b},"point":{},"pivot_point":{},"open":60}}"#, pb[0], pb[2]);
        t.run("pattern.spread", &spread);
        let p = t.at(b);
        let hem: f32 = (0..3).map(|i| t.length(b, p.points[i].id)).sum();
        assert!((hem - 260.0).abs() < 0.1, "the hem measures {hem}");
        assert!((p.area() - 60_000.0 - 0.5 * 60.0 * 298.5).abs() < 30.0, "{}", p.area());
    }

    #[test]
    fn a_spiral_and_rows_of_shapes() {
        let mut t = Table::new();
        t.run("pattern.add-spiral", r#"{"inner":60,"width":40,"turns":1.5,"gap":5}"#);
        // The band's length is that of its middle line: (inner + width / 2 + growth / 2) x angle.
        let middle = (60.0 + 20.0 + 0.5 * 1.5 * 45.0) * 1.5 * std::f32::consts::TAU;
        let area = t.0.doc().patterns[0].area();
        assert!((area / 40.0 / middle - 1.0).abs() < 0.03, "{} against {middle}", area / 40.0);
        t.run("pattern.add-rectangle", r#"{"width":50,"height":20,"copies":4,"gap":10}"#);
        let p = &t.0.doc().patterns;
        assert_eq!(p.len(), 5);
        assert!((p[2].position.x - p[1].position.x - 60.0).abs() < 1e-3);
        let made = t.run("pattern.add-ellipse", r#"{"width":10,"height":10,"circumference":628.3}"#);
        let id = made.get("pattern").and_then(Json::as_u32).unwrap();
        assert!((t.at(id).perimeter() - 628.3).abs() < 0.1, "{}", t.at(id).perimeter());
    }

    #[test]
    fn marks_are_made_changed_and_removed() {
        let mut t = Table::new();
        let (a, pa) = t.piece(200.0, 100.0, 0.0, 0.0);
        t.run("edge.set-allowance", &format!(r#"{{"pattern":{a},"width":10}}"#));
        assert!((geom::signed_area(&t.at(a).cut_line()) - 220.0 * 120.0).abs() < 0.5);
        t.run("edge.set-allowance", &format!(r#"{{"pattern":{a},"point":{},"width":0}}"#, pa[0]));
        assert!((geom::signed_area(&t.at(a).cut_line()) - 220.0 * 110.0).abs() < 0.5);
        let made = t.run("notch.add-by-value", &format!(r#"{{"pattern":{a},"point":{},"every":60}}"#, pa[0]));
        let ids: Vec<u32> =
            made.get("notches").and_then(Json::as_array).unwrap().iter().filter_map(Json::as_u32).collect();
        assert_eq!(ids.len(), 3);
        let change =
            format!(r#"{{"notch":{},"at":0.5,"shape":"wedge","length":8,"angle":20,"name":"CF"}}"#, ids[0]);
        t.run("notch.update", &change);
        let n = t.at(a).cutting.notches[0].clone();
        assert_eq!(
            (n.at, n.shape, n.length, n.angle, n.name.as_str()),
            (0.5, NotchShape::Wedge, 8.0, 20.0, "CF")
        );
        // Mirrored, a notch is as far from the same corner as before.
        t.run("notch.update", &format!(r#"{{"notch":{},"at":0.25}}"#, ids[1]));
        t.run("pattern.flip", &format!(r#"{{"pattern":{a},"axis":"horizontal"}}"#));
        let p = t.at(a);
        let n = p.cutting.notches.iter().find(|n| n.id == ids[1]).unwrap();
        let line = p.edge_polyline(p.point_index(n.point).unwrap());
        assert!(geom::point_at(&line, n.at).distance(v2(50.0, -50.0)) < 0.01);
        t.run("notch.delete", &format!(r#"{{"notch":{}}}"#, ids[2]));
        let note = t.run("note.add", &format!(r#"{{"pattern":{a},"text":"=Cortar doble","x":5}}"#));
        let note = note.get("note").and_then(Json::as_u32).unwrap();
        t.run("note.update", &format!(r#"{{"note":{note},"angle":90}}"#));
        assert_eq!(t.at(a).cutting.notes[0].angle, 90.0);
        t.run(
            "pattern.set-cutting",
            &format!(r#"{{"pattern":{a},"grain":45,"count":2,"role":"lining","stage":"final"}}"#),
        );
        t.run("pattern.rename", &format!(r#"{{"pattern":{a},"name":"=1+1"}}"#));
        let csv = t.run("export.pattern-table", "{}");
        let csv = csv.get("text").and_then(Json::as_str).unwrap();
        assert!(csv.contains("\"'=1+1\",") && csv.contains(",2,lining,final,200.0,100.0,200.0,"), "{csv}");
        t.run("note.delete", &format!(r#"{{"note":{note}}}"#));
        t.run("pattern.lock", r#"{}"#);
        assert!(t.at(a).cutting.locked);
        t.run("pattern.lock", &format!(r#"{{"pattern":{a},"locked":false}}"#));
        assert!(!t.at(a).cutting.locked);
    }
}
