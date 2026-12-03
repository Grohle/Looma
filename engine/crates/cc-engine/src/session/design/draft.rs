//! Shapes on the table that belong to no piece: construction lines, drawn and changed like the lines of a
//! pattern, and the pieces made of what they enclose.

use super::super::drafting::split_path;
use super::super::{ellipse_quarter, follow_corner, Session};
use super::refused;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::design::{Draft, MAX_DRAFTS};
use cc_core::doc::{limits, rectangle_points, Id, Point};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::region::{Ring, Stroke, Web};

const C: f32 = limits::COORD;

impl Session {
    pub(super) fn edit_drafts(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "draft.add" => self.draft_add(a),
            "draft.add-rectangle" | "draft.add-ellipse" => self.draft_shape(id == "draft.add-ellipse", a),
            "draft.from-pattern" => self.draft_from_pattern(a),
            "draft.rename" => self.draft_rename(a),
            "draft.delete" => self.draft_delete(a),
            "draft.move" => self.draft_move(a),
            "draft.mirror" => self.draft_mirror(a),
            "draft.move-point" => self.draft_move_point(a),
            "draft.add-point" => self.draft_add_point(a),
            "draft.delete-point" => self.draft_delete_point(a),
            "draft.set-handles" => self.draft_set_handles(a),
            "draft.cut" => self.draft_cut(a),
            "draft.join" => self.draft_join(a),
            "draft.extend" => self.draft_extend(a),
            "draft.square" => self.draft_square(a),
            "draft.to-pattern" => self.draft_to_pattern(a),
            _ => return None,
        })
    }

    fn put_draft(&mut self, corners: Vec<(Vec2, Vec<Vec2>)>, closed: bool) -> Result<Id, CommandError> {
        if self.doc.design.drafts.len() >= MAX_DRAFTS {
            return Err(refused("the table already has as many drafts as it can hold"));
        }
        if corners.len() < if closed { 3 } else { 2 } {
            return Err(CommandError::bad("a line takes two points at least, and a shape three"));
        }
        if corners
            .iter()
            .flat_map(|c| std::iter::once(&c.0).chain(&c.1))
            .any(|p| p.x.abs().max(p.y.abs()) > C)
        {
            return Err(refused("that is too far away"));
        }
        let point = |s: &mut Session, (p, curve): (Vec2, Vec<Vec2>)| Point {
            id: s.doc.new_id(),
            p,
            bezier: !curve.is_empty(),
            curve,
        };
        let points: Vec<Point> = corners.into_iter().map(|c| point(self, c)).collect();
        let word = self.language.name("Draft").to_string();
        let taken = |n: &String| self.doc.design.drafts.iter().any(|d| d.name == *n);
        let name = (1..).map(|k| format!("{word} {k}")).find(|n| !taken(n)).expect("numbers do not run out");
        let id = self.doc.new_id();
        self.doc.design.drafts.push(Draft { id, name, points, closed });
        Ok(id)
    }

    fn draft_json(&self, id: Id) -> CommandResult {
        let d = self.doc.design.drafts.iter().find(|d| d.id == id);
        let d = d.ok_or_else(|| CommandError::not_found("draft", id))?;
        let points = d.points.iter().map(|p| p.id.into()).collect();
        Ok(Json::obj().with("draft", id.into()).with("points", Json::Arr(points)))
    }

    fn draft_mut(&mut self, id: Id) -> Result<&mut Draft, CommandError> {
        let found = self.doc.design.drafts.iter_mut().find(|d| d.id == id);
        found.ok_or_else(|| CommandError::not_found("draft", id))
    }

    /// The draft a point is on, and its place there.
    fn draft_point(&mut self, point: Id) -> Result<(&mut Draft, usize), CommandError> {
        let mut all = self.doc.design.drafts.iter_mut();
        let found = all.find_map(|d| d.points.iter().position(|p| p.id == point).map(|i| (d, i)));
        found.ok_or_else(|| CommandError::not_found("point of a draft", point))
    }

    // ---- drawing -----------------------------------------------------------------------------

    fn draft_add(&mut self, a: &Args<'_>) -> CommandResult {
        let anchors = a.points("points", limits::MAX_POINTS)?.unwrap_or_default();
        let handles = a.points("handles", 2 * limits::MAX_POINTS)?.unwrap_or_default();
        let closed = a.flag("closed")?.unwrap_or(false);
        let n = anchors.len();
        if !handles.is_empty() && handles.len() != 2 * n.saturating_sub(usize::from(!closed)) {
            return Err(CommandError::bad("every edge needs its two handles"));
        }
        let corner = |i: usize| {
            let h = handles.get(2 * i..2 * i + 2).unwrap_or(&[]);
            let end = anchors[(i + 1) % n];
            let flat = h.is_empty() || (h[0].distance(anchors[i]) < 1e-3 && h[1].distance(end) < 1e-3);
            (anchors[i], if flat { Vec::new() } else { h.to_vec() })
        };
        let id = self.put_draft((0..n).map(corner).collect(), closed)?;
        self.draft_json(id)
    }

    fn draft_shape(&mut self, ellipse: bool, a: &Args<'_>) -> CommandResult {
        let (w, h) = (a.need_number("width", 1.0, 5000.0)?, a.need_number("height", 1.0, 5000.0)?);
        let at = v2(a.number("x", -C, C)?.unwrap_or(0.0), a.number("y", -C, C)?.unwrap_or(0.0));
        let corners = if ellipse {
            let quarter = |q| {
                let (from, handles, _) = ellipse_quarter(w, h, q);
                (at + from, handles.iter().map(|&p| at + p).collect())
            };
            (0..4).map(quarter).collect()
        } else {
            rectangle_points(w, h).into_iter().map(|p| (at + p, Vec::new())).collect()
        };
        let id = self.put_draft(corners, true)?;
        self.draft_json(id)
    }

    /// The outline of a piece as it lies on the table, and the lines inside it if asked.
    fn draft_from_pattern(&mut self, a: &Args<'_>) -> CommandResult {
        let p = self.pattern(a.need_id("pattern")?)?.clone();
        let lines = a.flag("lines")?.unwrap_or(false);
        let path = |points: &[Point], closed: bool| -> Vec<(Vec2, Vec<Vec2>)> {
            let n = points.len();
            (0..n)
                .map(|i| {
                    let more = closed || i + 1 < n;
                    let end = points[(i + 1) % n].p;
                    let curve = if more { points[i].controls_to(end) } else { Vec::new() };
                    (p.to_table(points[i].p), curve.into_iter().map(|q| p.to_table(q)).collect())
                })
                .collect()
        };
        let mut made = vec![self.put_draft(path(&p.points, true), true)?.into()];
        for l in p.inner.iter().filter(|_| lines) {
            made.push(self.put_draft(path(&l.points, l.closed), l.closed)?.into());
        }
        Ok(Json::obj().with("drafts", Json::Arr(made)))
    }

    // ---- changing ----------------------------------------------------------------------------

    fn draft_rename(&mut self, a: &Args<'_>) -> CommandResult {
        let name = cc_core::project::clean_name(a.text("name")?.unwrap_or(""));
        self.draft_mut(a.need_id("draft")?)?.name = name;
        Ok(Json::obj())
    }

    fn draft_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = a.ids("drafts", MAX_DRAFTS)?;
        for &id in &ids {
            self.draft_mut(id)?;
        }
        let before = self.doc.design.drafts.len();
        self.doc.design.drafts.retain(|d| !(ids.is_empty() || ids.contains(&d.id)));
        Ok(Json::obj().with("removed", (before - self.doc.design.drafts.len()).into()))
    }

    fn draft_move(&mut self, a: &Args<'_>) -> CommandResult {
        let by = v2(a.number("dx", -C, C)?.unwrap_or(0.0), a.number("dy", -C, C)?.unwrap_or(0.0));
        let turn = a.number("angle", -3600.0, 3600.0)?.unwrap_or(0.0).to_radians();
        let scale = a.number("scale", 0.01, 100.0)?.unwrap_or(1.0);
        let d = self.draft_mut(a.need_id("draft")?)?;
        let (lo, hi) = geom::bounds(&d.points.iter().map(|p| p.p).collect::<Vec<_>>());
        let mid = (lo + hi) * 0.5;
        let place = |q: Vec2| mid + ((q - mid) * scale).rotated(turn) + by;
        for p in &mut d.points {
            p.p = place(p.p);
            p.curve.iter_mut().for_each(|q| *q = place(*q));
        }
        if d.points.iter().any(|p| p.p.x.abs().max(p.p.y.abs()) > C) {
            return Err(refused("that is too far away"));
        }
        Ok(Json::obj())
    }

    /// A copy turned over, beside the draft.
    fn draft_mirror(&mut self, a: &Args<'_>) -> CommandResult {
        let d = self.draft_mut(a.need_id("draft")?)?.clone();
        let all: Vec<Vec2> =
            d.points.iter().flat_map(|p| std::iter::once(p.p).chain(p.curve.clone())).collect();
        let (_, hi) = geom::bounds(&all);
        let over = |q: Vec2| v2(2.0 * (hi.x + 10.0) - q.x, q.y);
        let n = d.points.len();
        let corner = |i: usize| {
            let p = &d.points[i];
            let more = d.closed || i + 1 < n;
            let curve = if more { p.controls_to(d.points[(i + 1) % n].p) } else { Vec::new() };
            (over(p.p), curve.into_iter().map(over).collect())
        };
        let id = self.put_draft((0..n).map(corner).collect(), d.closed)?;
        self.draft_json(id)
    }

    fn draft_move_point(&mut self, a: &Args<'_>) -> CommandResult {
        let (x, y) = (a.number("x", -C, C)?, a.number("y", -C, C)?);
        let (dx, dy) = (a.number("dx", -C, C)?.unwrap_or(0.0), a.number("dy", -C, C)?.unwrap_or(0.0));
        let (d, i) = self.draft_point(a.need_id("point")?)?;
        let old = d.points[i].p;
        let new = v2((x.unwrap_or(old.x) + dx).clamp(-C, C), (y.unwrap_or(old.y) + dy).clamp(-C, C));
        let closed = d.closed;
        follow_corner(&mut d.points, closed, i, new - old);
        d.points[i].p = new;
        Ok(Json::obj())
    }

    fn draft_edge(&mut self, point: Id) -> Result<(&mut Draft, usize), CommandError> {
        let (d, i) = self.draft_point(point)?;
        if i >= d.edge_count() {
            return Err(refused("a line ends at that point: no edge starts there"));
        }
        Ok((d, i))
    }

    fn draft_add_point(&mut self, a: &Args<'_>) -> CommandResult {
        let at = a.number("at", 0.01, 0.99)?.unwrap_or(0.5);
        let new = self.doc.new_id();
        let (d, i) = self.draft_edge(a.need_id("point")?)?;
        if d.points.len() >= limits::MAX_POINTS {
            return Err(refused("the draft already has as many points as it can hold"));
        }
        split_path(&mut d.points, i, at, new);
        Ok(Json::obj().with("point", new.into()))
    }

    fn draft_delete_point(&mut self, a: &Args<'_>) -> CommandResult {
        let (d, i) = self.draft_point(a.need_id("point")?)?;
        let n = d.points.len();
        if n <= if d.closed { 3 } else { 2 } {
            return Err(refused("a line needs at least two points, and a shape three: delete all of it"));
        }
        let before = (i + n - 1) % n;
        if d.closed || i > 0 {
            d.points[before].curve.clear();
            d.points[before].bezier = false;
        }
        d.points.remove(i);
        Ok(Json::obj())
    }

    fn draft_set_handles(&mut self, a: &Args<'_>) -> CommandResult {
        let handles = a.points("handles", limits::MAX_CURVE_POINTS)?.unwrap_or_default();
        if !handles.is_empty() && !geom::are_controls(&handles) {
            return Err(CommandError::bad(
                "a curve needs two handles, and a point and two more for each further span",
            ));
        }
        let (d, i) = self.draft_edge(a.need_id("point")?)?;
        d.points[i].bezier = !handles.is_empty();
        d.points[i].curve = handles;
        Ok(Json::obj())
    }

    /// Two lines of one, or a shape opened, at a point.
    fn draft_cut(&mut self, a: &Args<'_>) -> CommandResult {
        let end = self.doc.new_id();
        let (d, i) = self.draft_point(a.need_id("point")?)?;
        let last = |p: &Point| Point { id: end, p: p.p, curve: Vec::new(), bezier: false };
        let id = d.id;
        if d.closed {
            d.points.rotate_left(i);
            let first = last(&d.points[0]);
            d.points.push(first);
            d.closed = false;
            return Ok(Json::obj().with("drafts", Json::Arr(vec![id.into()])));
        }
        if i == 0 || i + 1 == d.points.len() {
            return Err(refused("the line already ends there"));
        }
        let tail = d.points.split_off(i);
        let stop = last(&tail[0]);
        d.points.push(stop);
        let corners = tail.into_iter().map(|p| (p.p, p.curve)).collect();
        let curved = self.put_draft(corners, false)?;
        Ok(Json::obj().with("drafts", Json::Arr(vec![id.into(), curved.into()])))
    }

    /// Brings ends together: of two lines, which become one, or of one, which closes.
    fn draft_join(&mut self, a: &Args<'_>) -> CommandResult {
        let (point, to) = (a.need_id("point")?, a.need_id("to")?);
        let at_end = |s: &mut Session, p: Id| -> Result<(Id, bool, Vec2), CommandError> {
            let (d, i) = s.draft_point(p)?;
            if d.closed || (i != 0 && i + 1 != d.points.len()) {
                return Err(refused("only the ends of open lines are joined"));
            }
            Ok((d.id, i == 0, d.points[i].p))
        };
        let (one, one_start, p) = at_end(self, point)?;
        let (two, two_start, q) = at_end(self, to)?;
        let meet = match a.choice("at")?.unwrap_or("middle") {
            "first" => p,
            "second" => q,
            _ => (p + q) * 0.5,
        };
        if one == two {
            let d = self.draft_mut(one)?;
            let n = d.points.len();
            if n < 4 || one_start == two_start {
                return Err(refused("a line of three edges or more can be closed, by its two ends"));
            }
            let by = meet - d.points[0].p;
            follow_corner(&mut d.points, false, 0, by);
            d.points[0].p = meet;
            let by = meet - d.points[n - 1].p;
            follow_corner(&mut d.points, false, n - 1, by);
            d.points.pop();
            d.closed = true;
            return self.draft_json(one);
        }
        let mut second = self.draft_mut(two)?.clone();
        let d = self.draft_mut(one)?;
        // The first ends where the second begins.
        if one_start {
            cc_core::doc::reverse(&mut d.points, false);
        }
        if !two_start {
            cc_core::doc::reverse(&mut second.points, false);
        }
        let n = d.points.len();
        let by = meet - d.points[n - 1].p;
        follow_corner(&mut d.points, false, n - 1, by);
        let by = meet - second.points[0].p;
        follow_corner(&mut second.points, false, 0, by);
        second.points[0].p = meet;
        second.points[0].id = d.points[n - 1].id;
        d.points.pop();
        d.points.extend(second.points);
        self.doc.design.drafts.retain(|d| d.id != two);
        self.draft_json(one)
    }

    /// Lengthens a line at one of its ends, by a length or up to another draft.
    fn draft_extend(&mut self, a: &Args<'_>) -> CommandResult {
        let point = a.need_id("point")?;
        let length = a.number("length", -5000.0, 5000.0)?;
        let target = match a.id("to")? {
            Some(id) => Some(draft_line(self.draft_mut(id)?)),
            None => None,
        };
        let (d, i) = self.draft_point(point)?;
        let n = d.points.len();
        if d.closed || (i != 0 && i + 1 != n) {
            return Err(refused("only the end of an open line is lengthened"));
        }
        let start = i == 0;
        let edge = if start { (1, 0) } else { (n - 2, n - 1) };
        let k = edge.0.min(edge.1);
        let line = {
            let p = &d.points[k];
            let controls = p.controls_to(d.points[k + 1].p);
            if controls.is_empty() {
                vec![p.p, d.points[k + 1].p]
            } else {
                geom::bezier_polyline(p.p, &controls, d.points[k + 1].p)
            }
        };
        let m = line.len();
        let way = if start { line[0] - line[1] } else { line[m - 1] - line[m - 2] }.normalized();
        let from = d.points[i].p;
        let to = match (length, target) {
            (Some(l), _) => from + way * l,
            (None, Some(t)) => {
                let hits =
                    t.windows(2).filter_map(|w| geom::crossing(from, from + way * 20_000.0, w[0], w[1]));
                let far = hits.map(|h| h.0 * 20_000.0).filter(|f| *f > 0.01).min_by(f32::total_cmp);
                from + way * far.ok_or_else(|| refused("the line does not point at that draft"))?
            }
            _ => return Err(CommandError::bad("give a length, or the draft it is to reach")),
        };
        if d.points[k].curve.is_empty() {
            if to.distance(d.points[edge.0].p) < 1.0 || (to - d.points[edge.0].p).dot(way) < 0.0 {
                return Err(refused("the line is not that long"));
            }
            d.points[i].p = to;
        } else {
            let new = self.doc.new_id();
            let (d, i) = self.draft_point(point)?;
            let p = Point { id: new, p: to, curve: Vec::new(), bezier: false };
            if start {
                d.points.insert(0, p);
            } else {
                d.points.insert(i + 1, p);
            }
        }
        Ok(Json::obj())
    }

    /// A line square to an edge of a draft.
    fn draft_square(&mut self, a: &Args<'_>) -> CommandResult {
        let at = a.number("at", 0.0, 1.0)?.unwrap_or(0.5);
        let length = a.need_number("length", -5000.0, 5000.0)?;
        let (d, i) = self.draft_edge(a.need_id("point")?)?;
        let n = d.points.len();
        let end = d.points[(i + 1) % n].p;
        let controls = d.points[i].controls_to(end);
        let line = if controls.is_empty() {
            vec![d.points[i].p, end]
        } else {
            geom::bezier_polyline(d.points[i].p, &controls, end)
        };
        let from = geom::point_at(&line, at);
        let along = geom::point_at(&line, (at + 0.01).min(1.0)) - geom::point_at(&line, (at - 0.01).max(0.0));
        let to = from + along.normalized().perp() * length;
        let id = self.put_draft(vec![(from, Vec::new()), (to, Vec::new())], false)?;
        self.draft_json(id)
    }

    // ---- pieces ------------------------------------------------------------------------------

    /// A piece of what drafts enclose together, or of the area round a place; the drafts stay as they are.
    fn draft_to_pattern(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("drafts", MAX_DRAFTS)?;
        for &id in &chosen {
            self.draft_mut(id)?;
        }
        let gap = a.number("gap", 0.0, 50.0)?.unwrap_or(5.0);
        let drafts: Vec<&Draft> =
            self.doc.design.drafts.iter().filter(|d| chosen.is_empty() || chosen.contains(&d.id)).collect();
        let mut lines: Vec<Stroke> = Vec::new();
        for d in &drafts {
            let n = d.points.len();
            for i in 0..d.edge_count() {
                let end = d.points[(i + 1) % n].p;
                lines.push(Stroke { start: d.points[i].p, controls: d.points[i].controls_to(end), end });
            }
        }
        if lines.is_empty() {
            return Err(refused("there is no draft on the table"));
        }
        close_gaps(&mut lines, gap);
        let ring: Ring = match (a.number("x", -C, C)?, a.number("y", -C, C)?) {
            (Some(x), Some(y)) => {
                let face = face_round(&lines, v2(x, y)).ok_or_else(|| {
                    refused("the drafts do not enclose that place: their lines have to meet")
                })?;
                let web = Web::new(lines);
                let rings = web.areas(|q| geom::point_in_polygon(q, &face), |inside| *inside);
                let long = |r: &Ring| geom::signed_area(&cc_core::region::polygon(r));
                rings.into_iter().max_by(|r, s| long(r).total_cmp(&long(s)))
            }
            _ => Web::new(lines).enclosed(),
        }
        .ok_or_else(|| refused("the drafts enclose nothing: their lines have to meet"))?;
        let corners = ring.iter().map(|c| (c.p, c.controls.clone())).collect();
        let name = a.text("name")?.map(str::to_string);
        let word = self.language.name("Pattern").to_string();
        self.add_path(name.as_deref(), &word, corners, true)
    }
}

fn draft_line(d: &Draft) -> Vec<Vec2> {
    let n = d.points.len();
    let mut out = vec![d.points[0].p];
    for i in 0..d.edge_count() {
        let end = d.points[(i + 1) % n].p;
        let controls = d.points[i].controls_to(end);
        if controls.is_empty() {
            out.push(end);
        } else {
            out.extend_from_slice(&geom::bezier_polyline(d.points[i].p, &controls, end)[1..]);
        }
    }
    out
}

/// Brings ends that nearly meet another line onto it.
fn close_gaps(lines: &mut [Stroke], gap: f32) {
    for i in 0..lines.len() {
        for at_start in [true, false] {
            let end = if at_start { lines[i].start } else { lines[i].end };
            let near = |j: usize| {
                let line = lines[j].line();
                let tip = [lines[j].start, lines[j].end].into_iter().find(|e| e.distance(end) <= gap);
                let (far, share) = geom::distance_to_polyline(end, &line);
                (far <= gap).then(|| (far, tip.unwrap_or_else(|| geom::point_at(&line, share))))
            };
            let nearest = (0..lines.len()).filter(|j| *j != i).filter_map(near);
            if let Some((_, to)) = nearest.min_by(|x, y| x.0.total_cmp(&y.0)) {
                if at_start {
                    lines[i].start = to;
                } else {
                    lines[i].end = to;
                }
            }
        }
    }
}

/// The smallest face of the drawing that a place is in.
fn face_round(lines: &[Stroke], q: Vec2) -> Option<Vec<Vec2>> {
    // The lines as straight bits, cut wherever they cross.
    let bits: Vec<(Vec2, Vec2)> =
        lines.iter().flat_map(|l| l.line().windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()).collect();
    let mut nodes: Vec<Vec2> = Vec::new();
    let mut node = |p: Vec2| match nodes.iter().position(|n| n.distance(p) < 0.05) {
        Some(i) => i,
        None => {
            nodes.push(p);
            nodes.len() - 1
        }
    };
    let mut sides: Vec<(usize, usize)> = Vec::new();
    for (i, &(a, b)) in bits.iter().enumerate() {
        let mut cuts = vec![0.0f32, 1.0];
        for (j, &(c, d)) in bits.iter().enumerate() {
            if i == j {
                continue;
            }
            cuts.extend(geom::crossing(a, b, c, d).map(|t| t.0));
            for p in [c, d] {
                let (on, t) = geom::closest_on_segment(p, a, b);
                if on.distance(p) < 0.05 {
                    cuts.push(t);
                }
            }
        }
        cuts.sort_by(f32::total_cmp);
        for w in cuts.windows(2) {
            let (x, y) = (node(a.lerp(b, w[0])), node(a.lerp(b, w[1])));
            if x != y && !sides.contains(&(x, y)) && !sides.contains(&(y, x)) {
                sides.push((x, y));
            }
        }
    }
    let ways: Vec<(usize, usize)> = sides.iter().flat_map(|&(x, y)| [(x, y), (y, x)]).collect();
    let angle = |from: usize, to: usize| {
        let d = nodes[to] - nodes[from];
        d.y.atan2(d.x)
    };
    let mut used = vec![false; ways.len()];
    let mut best: Option<(f32, Vec<Vec2>)> = None;
    for start in 0..ways.len() {
        if used[start] {
            continue;
        }
        let (mut here, mut face) = (start, Vec::new());
        while !used[here] {
            used[here] = true;
            let (from, at) = ways[here];
            face.push(nodes[from]);
            // Of those that leave the point, the first to the right of the way back: the face to the left.
            let back = angle(at, from);
            let turn = |w: usize| {
                let t = (back - angle(ways[w].0, ways[w].1)).rem_euclid(std::f32::consts::TAU);
                if t < 1e-5 {
                    std::f32::consts::TAU
                } else {
                    t
                }
            };
            let next =
                (0..ways.len()).filter(|&w| ways[w].0 == at).min_by(|&x, &y| turn(x).total_cmp(&turn(y)));
            let Some(next) = next else { break };
            here = next;
        }
        let area = geom::signed_area(&face);
        if area > 1.0 && geom::point_in_polygon(q, &face) && best.as_ref().is_none_or(|b| area < b.0) {
            best = Some((area, face));
        }
    }
    best.map(|b| b.1)
}
