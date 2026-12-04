//! Commands that make shapes from others: pieces joined or cut by one another, a piece traced from
//! lines, lines joined end to end, a piece given another's outline, darts moved and pleats opened.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{
    limits, reverse, Allowance, Cutting, EdgeRef, Id, Inner, Notch, Pattern, Point, Seam, Symbol,
};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::region::{polygon, Ring, Stroke, Web};

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

/// The edges of a path as strokes, each point put where `place` says.
fn strokes(points: &[Point], closed: bool, place: &impl Fn(Vec2) -> Vec2) -> Vec<Stroke> {
    let n = points.len();
    (0..if closed { n } else { n - 1 })
        .map(|i| {
            let end = points[(i + 1) % n].p;
            Stroke {
                start: place(points[i].p),
                controls: points[i].controls_to(end).into_iter().map(place).collect(),
                end: place(end),
            }
        })
        .collect()
}

impl Session {
    pub(super) fn edit_shapes(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pattern.combine" => self.combine(a),
            "pattern.replace" => self.replace_outline(a),
            "line.trace" => self.trace(a),
            "line.join" => self.join(a),
            "line.stamp" => self.stamp(a),
            "edge.add-crossings" => self.add_crossings(a),
            "points.intersect" => self.intersect(a),
            "dart.rotate" => self.rotate_dart(a),
            "pattern.add-pleats" => self.add_pleats(a),
            _ => return None,
        })
    }

    fn ring_points(&mut self, ring: &Ring, place: impl Fn(Vec2) -> Vec2) -> Vec<Point> {
        ring.iter()
            .map(|c| Point {
                id: self.doc.new_id(),
                p: place(c.p),
                curve: c.controls.iter().map(|&q| place(q)).collect(),
                bezier: !c.controls.is_empty(),
            })
            .collect()
    }

    // ---- several pieces ----------------------------------------------------------------------

    /// Joins pieces that lie over each other on the table, cuts some by the last, or takes them apart
    /// along every edge.
    fn combine(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.several(a, 2)?;
        let how = a.choice("how")?.unwrap_or("union");
        let keep = a.flag("keep")?.unwrap_or(true);
        let sources: Vec<Pattern> =
            ids.iter().map(|&id| self.pattern(id).cloned()).collect::<Result<_, _>>()?;
        let last = sources.len() - 1;
        // What the result takes its cloth from: the last piece or, when that one cuts, the one before.
        let model = if how == "trim" { last - 1 } else { last };
        let mut lines: Vec<Stroke> = Vec::new();
        // The piece and the point that each stroke comes from, for what is marked on it.
        let mut origin: Vec<(usize, Id)> = Vec::new();
        let mut shapes: Vec<(Vec<Vec2>, Vec<Vec<Vec2>>)> = Vec::new();
        for (k, p) in sources.iter().enumerate() {
            let table = |q: Vec2| p.to_table(q);
            lines.extend(strokes(&p.points, true, &table));
            origin.extend(p.points.iter().map(|q| (k, q.id)));
            let mut holes = Vec::new();
            for l in p.inner.iter().filter(|l| l.hole) {
                lines.extend(strokes(&l.points, true, &table));
                origin.extend(l.points.iter().map(|q| (k, q.id)));
                holes.push(l.polyline().into_iter().map(table).collect());
            }
            shapes.push((p.outline().into_iter().map(table).collect(), holes));
        }
        let covers = |k: usize, q: Vec2| {
            let (outline, holes) = &shapes[k];
            geom::point_in_polygon(q, outline) && !holes.iter().any(|h| geom::point_in_polygon(q, h))
        };
        let covering = |q: Vec2| -> Vec<bool> { (0..=last).map(|k| covers(k, q)).collect() };
        let web = Web::new(lines);
        let mut groups: Vec<(usize, Vec<Ring>)> = Vec::new();
        match how {
            "trim" => groups.push((model, web.areas(covering, |c| c[..last].contains(&true) && !c[last]))),
            "slice" => {
                // Every combination of pieces that lies somewhere over the others.
                let mut seen: Vec<Vec<bool>> = Vec::new();
                let mut note = |c: Vec<bool>| {
                    if c.contains(&true) && !seen.contains(&c) {
                        seen.push(c);
                    }
                };
                web.beside(|q| note(covering(q)));
                seen.sort();
                for c in seen {
                    let rings = web.areas(covering, |d| *d == c);
                    // The cloth is that of the piece with most of its own area there.
                    let most = |k: &usize| (c[*k], (1.0e9 - sources[*k].area()) as i64);
                    let model = (0..=last).max_by_key(most).unwrap_or(last);
                    groups.push((model, rings));
                }
            }
            _ => groups.push((model, web.areas(covering, |c| c.contains(&true)))),
        }
        let mut made: Vec<Id> = Vec::new();
        for (model, rings) in groups {
            let outlines: Vec<Vec<Vec2>> = rings.iter().map(polygon).collect();
            let (outer, holes): (Vec<usize>, Vec<usize>) =
                (0..rings.len()).partition(|&i| geom::signed_area(&outlines[i]) > 0.0);
            for &i in &outer {
                let base = sources[model].clone();
                let place = |q: Vec2| base.from_table(q);
                let points = self.ring_points(&rings[i], place);
                // Marks of edges that came through whole.
                let mut whole: Vec<(EdgeRef, Id)> = Vec::new();
                let mut cutting = Cutting { grain: base.cutting.grain, ..Cutting::default() };
                for (corner, point) in rings[i].iter().zip(&points) {
                    let Some((k, from)) = corner.whole.map(|s| origin[s]) else { continue };
                    whole.push((EdgeRef { pattern: sources[k].id, point: from }, point.id));
                    let marks = &sources[k].cutting;
                    for n in marks.notches.iter().filter(|n| n.point == from) {
                        cutting.notches.push(Notch { id: self.doc.new_id(), point: point.id, ..n.clone() });
                    }
                    for s in marks.symbols.iter().filter(|s| s.point == from) {
                        cutting.symbols.push(Symbol { id: self.doc.new_id(), point: point.id, ..s.clone() });
                    }
                    cutting.allowances.extend(
                        sources[k].allowance_at(from).map(|a| Allowance { point: point.id, ..a.clone() }),
                    );
                }
                let name = self.next_name(&base.name);
                let id = self.piece_from(base.id, points, name)?;
                let here = |q: Vec2| geom::point_in_polygon(q, &outlines[i]);
                let mut inner = Vec::new();
                if how != "fill" {
                    for &h in holes.iter().filter(|&&h| here(outlines[h][0])) {
                        let points = self.ring_points(&rings[h], place);
                        let mut l = Inner::new(self.doc.new_id(), points, true);
                        l.hole = true;
                        l.make_counter_clockwise();
                        inner.push(l);
                    }
                    for (k, p) in sources.iter().enumerate() {
                        if how == "trim" && k == last {
                            continue;
                        }
                        for l in p.inner.iter().filter(|l| !l.hole) {
                            let line = l.polyline();
                            if !here(p.to_table(geom::point_at(&line, 0.5))) {
                                continue;
                            }
                            let mut l = l.clone();
                            l.id = self.doc.new_id();
                            for q in l.points.iter_mut() {
                                q.id = self.doc.new_id();
                                q.p = place(p.to_table(q.p));
                                q.curve.iter_mut().for_each(|c| *c = place(p.to_table(*c)));
                            }
                            inner.push(l);
                        }
                        for n in p.cutting.notes.iter().filter(|n| here(p.to_table(n.at))) {
                            let mut n = n.clone();
                            n.id = self.doc.new_id();
                            n.at = place(p.to_table(n.at));
                            cutting.notes.push(n);
                        }
                    }
                }
                let p = self.pattern_mut(id)?;
                p.inner = inner;
                p.cutting = cutting;
                self.check_pattern(id)?;
                let from = if how == "trim" { &sources[..last] } else { &sources[..] };
                self.carry_trims(from, id, &whole, &here, keep)?;
                made.push(id);
            }
        }
        if made.is_empty() {
            return Err(refused("nothing would be left"));
        }
        if how != "slice" && how != "trim" && made.len() > 1 {
            return Err(refused("the pieces have to lie over each other, or touch, on the table"));
        }
        if keep {
            // Beside everything else, as they lay to each other.
            let boxes: Vec<(Vec2, Vec2)> = made
                .iter()
                .filter_map(|&id| self.doc.pattern(id))
                .map(|p| geom::bounds(&p.outline().iter().map(|&q| p.to_table(q)).collect::<Vec<_>>()))
                .collect();
            let left = boxes.iter().map(|b| b.0.x).fold(f32::INFINITY, f32::min);
            let others = self.doc.patterns.iter().filter(|p| !made.contains(&p.id));
            let free = others
                .flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q).x).collect::<Vec<_>>())
                .fold(f32::NEG_INFINITY, f32::max);
            for &id in &made {
                self.pattern_mut(id)?.position.x += free + 60.0 - left;
            }
        } else {
            self.doc.patterns.retain(|p| !ids.contains(&p.id));
            self.doc.drop_dangling_seams();
        }
        Ok(Json::obj().with("patterns", Json::Arr(made.into_iter().map(Json::from).collect())))
    }

    /// Gives a piece the outline of another with as many corners; what is sewn to it stays.
    fn replace_outline(&mut self, a: &Args<'_>) -> CommandResult {
        let (id, with) = (a.need_id("pattern")?, a.need_id("with")?);
        let start = a.id("from")?;
        let (p, q) = (self.pattern(id)?.clone(), self.pattern(with)?.clone());
        let n = p.points.len();
        if id == with || q.points.len() != n {
            return Err(refused("the other piece needs as many corners as this one"));
        }
        let centre = |p: &Pattern| p.points.iter().fold(Vec2::ZERO, |s, v| s + v.p) / n as f32;
        let by = centre(&p) - centre(&q);
        // The corner of the other that answers to the first of this one: the one named, or the turn
        // that moves the corners least.
        let turn = match start {
            Some(point) => q.point_index(point).ok_or_else(|| CommandError::not_found("point", point))?,
            None => {
                let far = |k: usize| -> f32 {
                    (0..n).map(|i| (q.points[(k + i) % n].p + by - p.points[i].p).length_sq()).sum()
                };
                (0..n).min_by(|&i, &j| far(i).total_cmp(&far(j))).unwrap_or(0)
            }
        };
        let target = self.pattern_mut(id)?;
        for i in 0..n {
            let from = &q.points[(turn + i) % n];
            target.points[i].p = from.p + by;
            target.points[i].curve = from.curve.iter().map(|&c| c + by).collect();
            target.points[i].bezier = from.bezier;
        }
        target.name = q.name.clone();
        let mut notches = q.cutting.notches.clone();
        for x in notches.iter_mut() {
            let k = q.point_index(x.point).unwrap_or(0);
            x.point = p.points[(k + n - turn) % n].id;
            x.id = self.doc.new_id();
        }
        self.pattern_mut(id)?.cutting.notches = notches;
        self.check_pattern(id)?;
        Ok(Json::obj().with("area", self.pattern(id)?.area().into()))
    }

    // ---- lines -------------------------------------------------------------------------------

    /// The shape that some edges and lines of a piece enclose, as a new piece or a line inside.
    fn trace(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        let p = self.pattern(id)?.clone();
        let mut lines = Vec::new();
        for point in a.ids("points", limits::MAX_POINTS)? {
            let edge = |points: &[Point], closed: bool| {
                let i = points.iter().position(|q| q.id == point)?;
                strokes(points, closed, &|q| q).into_iter().nth(i)
            };
            let found = edge(&p.points, true)
                .or_else(|| p.inner.iter().find_map(|l| edge(&l.points, l.closed)))
                .ok_or_else(|| CommandError::not_found("point", point))?;
            lines.push(found);
        }
        for line in a.ids("lines", limits::MAX_POINTS)? {
            let l = p.inner.iter().find(|l| l.id == line);
            let l = l.ok_or_else(|| CommandError::not_found("line", line))?;
            lines.extend(strokes(&l.points, l.closed, &|q| q));
        }
        // Ends that nearly meet are brought together, as far as was said.
        let gap = a.number("gap", 0.0, 50.0)?.unwrap_or(0.0);
        for i in 0..lines.len() {
            for at_start in [true, false] {
                let end = if at_start { lines[i].start } else { lines[i].end };
                let near = |j: &usize| {
                    let line = lines[*j].line();
                    let on = [lines[*j].start, lines[*j].end].into_iter().find(|e| e.distance(end) <= gap);
                    let (far, share) = geom::distance_to_polyline(end, &line);
                    (far <= gap).then(|| (far, on.unwrap_or_else(|| geom::point_at(&line, share))))
                };
                let nearest = (0..lines.len()).filter(|j| *j != i).filter_map(|j| near(&j));
                if let Some((_, to)) = nearest.min_by(|x, y| x.0.total_cmp(&y.0)) {
                    if at_start {
                        lines[i].start = to;
                    } else {
                        lines[i].end = to;
                    }
                }
            }
        }
        let ring = Web::new(lines)
            .enclosed()
            .ok_or_else(|| refused("the lines chosen enclose nothing: their ends have to meet"))?;
        let points = self.ring_points(&ring, |q| q);
        if a.choice("into")? == Some("shape") {
            let mut l = Inner::new(self.doc.new_id(), points, true);
            l.make_counter_clockwise();
            let line = l.id;
            self.pattern_mut(id)?.inner.push(l);
            return Ok(Json::obj().with("line", line.into()));
        }
        let name = self.next_name(&p.name);
        let made = self.piece_from(id, points, name)?;
        // What lies inside the outline comes along, unless it is the outline.
        let area = self.pattern(made)?.outline();
        let mut inner = Vec::new();
        for mut l in p.inner {
            let middle = geom::point_at(&l.polyline(), 0.5);
            if !geom::point_in_polygon(middle, &area) || geom::distance_to_polygon(middle, &area) < 0.5 {
                continue;
            }
            l.id = self.doc.new_id();
            l.points.iter_mut().for_each(|q| q.id = self.doc.new_id());
            inner.push(l);
        }
        let (lo, _) = self.pattern(made)?.bounds();
        let x = self.next_free_x();
        let q = self.pattern_mut(made)?;
        q.inner = inner;
        q.position.x = x - lo.x;
        self.check_pattern(made)?;
        Ok(Json::obj().with("pattern", made.into()))
    }

    /// Joins the ends of two open lines of a piece, or the two ends of one.
    fn join(&mut self, a: &Args<'_>) -> CommandResult {
        let (id, point, to) = (a.need_id("pattern")?, a.need_id("point")?, a.need_id("to")?);
        let p = self.pattern(id)?;
        let end = |point: Id| {
            let i = p
                .inner
                .iter()
                .position(|l| l.points.iter().any(|q| q.id == point))
                .ok_or_else(|| CommandError::not_found("point", point))?;
            let l = &p.inner[i];
            let last = l.points.len() - 1;
            match l.points.iter().position(|q| q.id == point) {
                _ if l.closed => Err(refused("a closed shape has no ends")),
                Some(0) => Ok((i, true)),
                Some(k) if k == last => Ok((i, false)),
                _ => Err(refused("only the ends of lines are joined")),
            }
        };
        let ((i, at_start), (j, to_start)) = (end(point)?, end(to)?);
        if point == to {
            return Err(refused("two different ends are joined"));
        }
        let place = |point: Id| {
            self.pattern(id).ok()?.inner.iter().flat_map(|l| &l.points).find(|q| q.id == point).map(|q| q.p)
        };
        let (here, there) = (place(point).unwrap_or_default(), place(to).unwrap_or_default());
        let meet = match a.choice("at")?.unwrap_or("middle") {
            "first" => here,
            "second" => there,
            _ => (here + there) * 0.5,
        };
        let p = self.pattern_mut(id)?;
        if i == j {
            let l = &mut p.inner[i];
            let n = l.points.len();
            if n < 4 {
                return Err(refused("the line is too short to close"));
            }
            super::follow_corner(&mut l.points, false, 0, meet - if at_start { here } else { there });
            super::follow_corner(&mut l.points, false, n - 1, meet - if at_start { there } else { here });
            l.points[0].p = meet;
            l.points.pop();
            l.closed = true;
            l.make_counter_clockwise();
            let line = l.id;
            self.check_pattern(id)?;
            self.doc.drop_dangling_seams();
            return Ok(Json::obj().with("line", line.into()));
        }
        // The first line ends where the second begins.
        let mut first = p.inner[i].clone();
        let mut second = p.inner[j].clone();
        if at_start {
            reverse(&mut first.points, false);
        }
        if !to_start {
            reverse(&mut second.points, false);
        }
        let n = first.points.len();
        super::follow_corner(&mut first.points, false, n - 1, meet - here);
        super::follow_corner(&mut second.points, false, 0, meet - there);
        second.points[0].p = meet;
        first.points.pop();
        first.points.append(&mut second.points);
        let line = first.id;
        p.inner[i] = first;
        p.inner.remove(j);
        // Edges of a line turned round are named by their other end: their seams no longer hold.
        self.doc.drop_dangling_seams();
        Ok(Json::obj().with("line", line.into()))
    }

    /// Copies a line onto every piece that lies under it on the table.
    fn stamp(&mut self, a: &Args<'_>) -> CommandResult {
        let (from, i) = self.line_at(a.need_id("line")?)?;
        let p = self.pattern(from)?.clone();
        let line: Vec<Vec2> = p.inner[i].polyline().iter().map(|&q| p.to_table(q)).collect();
        let under: Vec<Id> = self
            .doc
            .patterns
            .iter()
            .filter(|q| q.id != from)
            .filter(|q| {
                let outline = q.outline();
                line.iter().all(|&x| geom::point_in_polygon(q.from_table(x), &outline))
            })
            .map(|q| q.id)
            .collect();
        if under.is_empty() {
            return Err(refused("no other piece lies whole under the line"));
        }
        for &id in &under {
            let mut l = p.inner[i].clone();
            l.id = self.doc.new_id();
            let q = self.pattern(id)?.clone();
            for x in l.points.iter_mut() {
                x.id = self.doc.new_id();
                x.p = q.from_table(p.to_table(x.p));
                x.curve.iter_mut().for_each(|c| *c = q.from_table(p.to_table(*c)));
            }
            l.make_counter_clockwise();
            self.pattern_mut(id)?.inner.push(l);
            self.check_pattern(id)?;
        }
        Ok(Json::obj().with("patterns", Json::Arr(under.into_iter().map(Json::from).collect())))
    }

    /// Points on the chosen edges wherever another line, or only another chosen one, crosses them.
    fn add_crossings(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        let chosen = a.ids("points", limits::MAX_POINTS)?;
        let only = a.flag("only_chosen")?.unwrap_or(false);
        let all = self.pattern(id)?.all_edges();
        let mut made = Vec::new();
        for point in &chosen {
            let line =
                self.pattern(id)?.line_of(*point).ok_or_else(|| CommandError::not_found("point", *point))?;
            let length = geom::polyline_length(&line).max(1e-3);
            let mut at: Vec<f32> = all
                .iter()
                .filter(|(other, _)| other != point && (!only || chosen.contains(other)))
                .flat_map(|(_, other)| super::inner::meetings(&line, other))
                .filter(|t| t * length > 0.5 && (1.0 - t) * length > 0.5)
                .collect();
            at.sort_by(f32::total_cmp);
            at.dedup_by(|x, y| (*x - *y) * length < 0.5);
            let mut rest = 1.0;
            for t in at.into_iter().rev() {
                made.push(Json::from(self.split_edge(EdgeRef { pattern: id, point: *point }, t / rest)?));
                rest = t;
            }
        }
        Ok(Json::obj().with("points", Json::Arr(made)))
    }

    /// Lengthens or shortens the two straight edges on either side of what lies between two corners
    /// until they cross: one corner is left.
    fn intersect(&mut self, a: &Args<'_>) -> CommandResult {
        let (id, point, to) = (a.need_id("pattern")?, a.need_id("point")?, a.need_id("to")?);
        let (path, i, closed) = self.path_mut(id, point)?;
        let n = path.len();
        let j = path
            .iter()
            .position(|q| q.id == to)
            .ok_or_else(|| refused("the two points have to be on the same outline or line"))?;
        // The shorter way round is what goes.
        let (i, j) = if (j + n - i) % n <= (i + n - j) % n { (i, j) } else { (j, i) };
        let between = (j + n - i) % n;
        if between == 0 || (!closed && (i == 0 || j + 1 == n || j < i)) || n - between < 3 {
            return Err(refused("there is no edge before one and after the other to meet"));
        }
        let (before, after) = ((i + n - 1) % n, (j + 1) % n);
        if !path[before].curve.is_empty() || !path[j].curve.is_empty() {
            return Err(refused("the edges that are to meet have to be straight"));
        }
        let (p, r) = (path[before].p, path[i].p - path[before].p);
        let (q, s) = (path[after].p, path[j].p - path[after].p);
        let cross = r.cross(s);
        if cross.abs() < 1e-3 * r.length() * s.length() {
            return Err(refused("the two edges run parallel: they never meet"));
        }
        let t = (q - p).cross(s) / cross;
        let u = (q - p).cross(r) / cross;
        if t <= 0.0 || u <= 0.0 {
            return Err(refused("the two edges run apart from each other"));
        }
        let meet = p + r * t;
        let gone: Vec<Id> = (1..between).map(|k| path[(i + k) % n].id).chain([path[i].id]).collect();
        let kept = path[j].id;
        path[j].p = meet;
        path.retain(|x| !gone.contains(&x.id));
        self.check_pattern(id)?;
        self.doc.drop_dangling_seams();
        Ok(Json::obj().with("point", kept.into()).with("x", meet.x.into()).with("y", meet.y.into()))
    }

    // ---- darts and pleats --------------------------------------------------------------------

    /// Closes a dart, all of it or a share, and opens it at another place of the outline: the part
    /// between the two turns about the tip.
    fn rotate_dart(&mut self, a: &Args<'_>) -> CommandResult {
        let (id, tip) = (a.need_id("pattern")?, a.need_id("tip")?);
        let edge = EdgeRef { pattern: id, point: a.need_id("point")? };
        let at = a.number("at", 0.01, 0.99)?.unwrap_or(0.5);
        let share = a.number("share", 0.05, 1.0)?.unwrap_or(1.0);
        let p = self.pattern(id)?;
        let n = p.points.len();
        let k = p.point_index(tip).ok_or_else(|| CommandError::not_found("point", tip))?;
        let (near, far) = ((k + n - 1) % n, (k + 1) % n);
        let (l, t, r) = (&p.points[near], &p.points[k], &p.points[far]);
        let (u, v) = (l.p - t.p, r.p - t.p);
        let straight = l.curve.is_empty() && t.curve.is_empty();
        if !straight || (u.length() - v.length()).abs() > 0.5 || v.cross(u) >= 0.0 {
            return Err(refused("that is not the tip of a dart with two equal, straight legs"));
        }
        if edge.point == l.id || edge.point == t.id {
            return Err(refused("the new place has to be off the dart"));
        }
        // From the far leg to the near one, the way that closes the mouth.
        let angle = u.cross(v).atan2(u.dot(v)).abs();
        let leg = EdgeRef { pattern: id, point: l.id };
        let sewn = self.doc.seam_of(leg).is_some();
        let (near_id, far_id, centre) = (l.id, r.id, t.p);
        let cut = self.split_edge(edge, at)?;
        let (new_cut, new_tip) = (self.doc.new_id(), self.doc.new_id());
        let p = self.pattern_mut(id)?;
        let n = p.points.len();
        let index = |p: &Pattern, id| p.point_index(id).expect("it is on the outline");
        let (from, to) = (index(p, far_id), index(p, cut));
        // What lies between the far leg and the cut turns towards the near leg.
        let turn = |q: Vec2| {
            let close = (l_turn(u, v)) * share;
            centre + (q - centre).rotated(close)
        };
        debug_assert!(angle > 0.0);
        let mut part = vec![centre];
        let mut i = from;
        while i != to {
            part.extend(p.edge_polyline(i));
            i = (i + 1) % n;
        }
        p.move_inner(|q| if geom::point_in_polygon(q, &part) { turn(q) } else { q });
        let cut_point = p.points[to].clone();
        let mut i = from;
        while i != to {
            let q = &mut p.points[i];
            q.p = turn(q.p);
            q.curve.iter_mut().for_each(|c| *c = turn(*c));
            i = (i + 1) % n;
        }
        // The side of the cut that turned, the tip again, and the side that stayed.
        let length = a.number("length", 5.0, 5000.0)?;
        let turned = turn(cut_point.p);
        let mouth = (turned + cut_point.p) * 0.5;
        let full = mouth.distance(centre);
        let end = match length {
            Some(want) if want < full => mouth + (centre - mouth) * (want / full),
            _ => centre,
        };
        let straight = |id: Id, p: Vec2| Point { id, p, curve: vec![], bezier: false };
        let place = index(p, cut);
        p.points.splice(place..place, [straight(new_cut, turned), straight(new_tip, end)]);
        if share > 0.999 {
            // Closed: the two legs lie on each other, and the old dart goes.
            let k = index(p, tip);
            let m = p.points.len();
            let after = p.points[(k + 1) % m].clone();
            let near = index(p, near_id);
            (p.points[near].curve, p.points[near].bezier) = (after.curve, after.bezier);
            p.points.retain(|q| q.id != tip && q.id != far_id);
            let moved = |e: &mut EdgeRef| {
                if e.pattern == id && e.point == far_id {
                    e.point = near_id;
                }
            };
            self.doc.seams.retain(|s| s.a != leg && s.b != leg);
            self.doc.seams.iter_mut().for_each(|s| [&mut s.a, &mut s.b].into_iter().for_each(moved));
            self.doc.elastics.iter_mut().for_each(|e| moved(&mut e.edge));
            let p = self.pattern_mut(id)?;
            p.cutting.notches.iter_mut().filter(|x| x.point == far_id).for_each(|x| x.point = near_id);
            p.cutting.symbols.iter_mut().filter(|x| x.point == far_id).for_each(|x| x.point = near_id);
            p.cutting.allowances.iter_mut().filter(|x| x.point == far_id).for_each(|x| x.point = near_id);
        }
        if sewn {
            let id_seam = self.doc.new_id();
            let side = |point| EdgeRef { pattern: id, point };
            self.doc.seams.push(Seam::whole(id_seam, side(new_cut), side(new_tip), false));
        }
        // The dart's middle, to see and work by.
        let guide = Inner {
            guide: true,
            ..Inner::new(
                self.doc.new_id(),
                vec![straight(self.doc.new_id(), mouth), straight(self.doc.new_id(), centre)],
                false,
            )
        };
        self.pattern_mut(id)?.inner.push(guide);
        self.check_pattern(id)?;
        self.doc.drop_dangling_seams();
        let width = turned.distance(cut_point.p);
        Ok(Json::obj().with("tip", new_tip.into()).with("width", width.into()))
    }

    /// Opens a piece along a straight line from one edge to another and puts in the cloth of pleats,
    /// with their folds.
    fn add_pleats(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        let start = EdgeRef { pattern: id, point: a.need_id("point")? };
        let end = EdgeRef { pattern: id, point: a.need_id("to_point")? };
        let (at, to_at) =
            (a.number("at", 0.0, 1.0)?.unwrap_or(0.5), a.number("to_at", 0.0, 1.0)?.unwrap_or(0.5));
        let depth = a.need_number("depth", 2.0, 500.0)?;
        let count = a.integer("count", 1, 60)?.unwrap_or(1);
        let gap = a.number("gap", 1.0, 2000.0)?.unwrap_or(depth * 2.0);
        let boxed = a.choice("kind")? == Some("box");
        let outside = a.number("outside", 0.0, 360.0)?.unwrap_or(0.0);
        let inside = a.number("inside", 0.0, 360.0)?.unwrap_or(360.0);
        let place = |s: &Session, e: EdgeRef, t: f32| {
            let line = s.doc.edge_polyline(e).ok_or_else(|| CommandError::not_found("point", e.point))?;
            Ok::<Vec2, CommandError>(geom::point_at(&line, t))
        };
        let (s, e) = (place(self, start, at)?, place(self, end, to_at)?);
        if s.distance(e) < 10.0 || start == end {
            return Err(refused("the line has to cross the piece from one edge to another"));
        }
        let d = (e - s).normalized();
        // Outlines run counter-clockwise: what comes after the start lies to the right of the line.
        let n = v2(d.y, -d.x);
        let extra = if boxed { 4.0 * depth } else { 2.0 * depth };
        let mut folds = Vec::new();
        // From the farthest pleat to the nearest, so that each opening carries those already made.
        for k in (0..count).rev() {
            let shift = n * (k as f32 * gap);
            let p = self.pattern(id)?;
            let outline = p.outline();
            let mut ring = outline.clone();
            ring.push(outline[0]);
            let reach = d * 2.0 * limits::COORD;
            let middle = (s + e) * 0.5 + shift;
            if !geom::point_in_polygon(middle, &outline) {
                return Err(refused("the pleats do not all fit on the piece"));
            }
            let meet = |way: Vec2| {
                ring.windows(2)
                    .filter_map(|w| geom::crossing(middle, middle + way, w[0], w[1]))
                    .map(|(t, _)| t)
                    .min_by(f32::total_cmp)
                    .map(|t| middle + way * t)
                    .ok_or_else(|| refused("the pleats do not all fit on the piece"))
            };
            let (from, to) = (meet(-reach)?, meet(reach)?);
            let corners = self.pattern(id)?.points.clone();
            let a_id = self.corner_at(id, from, &corners)?;
            let corners = self.pattern(id)?.points.clone();
            let b_id = self.corner_at(id, to, &corners)?;
            if a_id == b_id {
                return Err(refused("the pleats do not all fit on the piece"));
            }
            let steps: &[f32] = if boxed { &[1.0, 3.0, 4.0] } else { &[1.0, 2.0] };
            let ids: Vec<Id> = (0..2 * steps.len()).map(|_| self.doc.new_id()).collect();
            let p = self.pattern_mut(id)?;
            let m = p.points.len();
            let index = |p: &Pattern, id| p.point_index(id).expect("a corner was made");
            let (i, j) = (index(p, a_id), index(p, b_id));
            let (a_at, b_at) = (p.points[i].p, p.points[j].p);
            let open = n * extra;
            // What lies beyond the line moves away; the rest, and the corner it starts from, stays.
            let side = |q: Vec2| (q - a_at).dot(n) > 0.0;
            p.move_inner(|q| if side(q) { q + open } else { q });
            let (leaving, bezier) =
                (p.points[i].curve.iter().map(|&c| c + open).collect::<Vec<_>>(), p.points[i].bezier);
            let mut k = (i + 1) % m;
            while k != j {
                p.points[k].p += open;
                p.points[k].curve.iter_mut().for_each(|c| *c += open);
                k = (k + 1) % m;
            }
            let straight = |id: Id, p: Vec2| Point { id, p, curve: vec![], bezier: false };
            (p.points[i].curve, p.points[i].bezier) = (vec![], false);
            // Out along the start's side, and back along the end's.
            let half = steps.len();
            let mut there: Vec<Point> =
                steps.iter().zip(&ids).map(|(t, &id)| straight(id, a_at + n * (t * depth))).collect();
            let last = there.last_mut().expect("there are steps");
            (last.curve, last.bezier) = (leaving, bezier);
            let after_cut = last.id;
            let back: Vec<Point> = steps
                .iter()
                .rev()
                .zip(&ids[half..])
                .map(|(t, &id)| straight(id, b_at + n * (t * depth)))
                .collect();
            p.points.splice(i + 1..i + 1, there);
            let j = index(p, b_id);
            p.points.splice(j..j, back);
            // The edge after the cut has a new name; what was on it goes along.
            p.cutting.notches.iter_mut().filter(|x| x.point == a_id).for_each(|x| x.point = after_cut);
            for s in self.doc.seams.iter_mut() {
                for x in [&mut s.a, &mut s.b] {
                    if x.pattern == id && x.point == a_id {
                        x.point = after_cut;
                    }
                }
            }
            let turns: &[(f32, f32)] = if boxed {
                &[(0.0, outside), (1.0, inside), (3.0, inside), (4.0, outside)]
            } else {
                &[(0.0, outside), (1.0, inside)]
            };
            for &(t, fold) in turns {
                let by = n * (t * depth);
                let ends =
                    vec![straight(self.doc.new_id(), a_at + by), straight(self.doc.new_id(), b_at + by)];
                let line = Inner { fold, ..Inner::new(self.doc.new_id(), ends, false) };
                folds.push(Json::from(line.id));
                self.pattern_mut(id)?.inner.push(line);
            }
        }
        self.check_pattern(id)?;
        Ok(Json::obj().with("folds", Json::Arr(folds)).with("added", (extra * count as f32).into()))
    }
}

/// The angle that brings the direction of a dart's far leg onto its near one.
fn l_turn(near: Vec2, far: Vec2) -> f32 {
    far.cross(near).atan2(far.dot(near))
}

#[cfg(test)]
mod tests {
    use super::super::drafting::tests::Table;
    use super::*;

    fn id(j: &Json, key: &str) -> Id {
        j.get(key).and_then(Json::as_u32).unwrap()
    }

    fn ids(j: &Json, key: &str) -> Vec<Id> {
        j.get(key).and_then(Json::as_array).unwrap().iter().map(|p| p.as_u32().unwrap()).collect()
    }

    #[test]
    fn pieces_over_each_other_are_combined() {
        let mut t = Table::new();
        let (p, c) = t.piece(200.0, 200.0, 0.0, 0.0);
        let (q, _) = t.piece(200.0, 200.0, 150.0, 100.0);
        t.run("edge.set-allowance", &format!(r#"{{"pattern":{p},"point":{},"width":10}}"#, c[3]));
        t.run("notch.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.25}}"#, c[3]));
        t.run("line.add-ellipse", &format!(r#"{{"pattern":{p},"width":20,"height":20,"x":-50}}"#));
        let of = |t: &mut Table, how: &str, more: &str| {
            let out = t.run("pattern.combine", &format!(r#"{{"patterns":[{p},{q}],"how":"{how}"{more}}}"#));
            ids(&out, "patterns")
        };
        let joined = of(&mut t, "union", "");
        assert!((t.at(joined[0]).area() - 75_000.0).abs() < 1.0);
        assert_eq!((t.at(joined[0]).points.len(), t.at(joined[0]).inner.len()), (8, 1));
        // The side that came through whole keeps its notch and allowance.
        assert_eq!(t.at(joined[0]).cutting.notches.len(), 1);
        assert_eq!(t.at(joined[0]).cutting.allowances.len(), 1);
        let cut = of(&mut t, "trim", "");
        assert!((t.at(cut[0]).area() - 35_000.0).abs() < 1.0);
        let parts = of(&mut t, "slice", "");
        assert_eq!(parts.len(), 3);
        let total: f32 = parts.iter().map(|&x| t.at(x).area()).sum();
        assert!((total - 75_000.0).abs() < 2.0);
        // A cutter inside leaves a hole; filling leaves none.
        let (r, _) = t.piece(40.0, 40.0, 0.0, 0.0);
        let out = t.run("pattern.combine", &format!(r#"{{"patterns":[{p},{r}],"how":"trim"}}"#));
        let holed = ids(&out, "patterns")[0];
        assert!(t.at(holed).inner.iter().any(|l| l.hole));
        let out = t.run(
            "pattern.combine",
            &format!(r#"{{"patterns":[{holed},{holed}],"how":"fill"}}"#)
                .replace(&format!("{holed},{holed}"), &format!("{p},{q}")),
        );
        assert!(t.at(ids(&out, "patterns")[0]).inner.is_empty());
        let (far, _) = t.piece(50.0, 50.0, 5000.0, 0.0);
        t.fails("pattern.combine", &format!(r#"{{"patterns":[{p},{far}],"how":"union"}}"#));
        let gone =
            t.run("pattern.combine", &format!(r#"{{"patterns":[{p},{q}],"how":"union","keep":false}}"#));
        assert!(t.0.doc().pattern(p).is_none() && t.0.doc().pattern(ids(&gone, "patterns")[0]).is_some());
    }

    #[test]
    fn lines_are_traced_joined_stamped_and_crossed() {
        let mut t = Table::new();
        let (p, c) = t.piece(200.0, 300.0, 0.0, 0.0);
        let line = |t: &mut Table, pts: &str| {
            let l = t.run("line.add", &format!(r#"{{"pattern":{p},"points":{pts}}}"#));
            (id(&l, "line"), ids(&l, "points"))
        };
        let (a, _) = line(&mut t, "[[-90,-50],[90,-50]]");
        let (b, _) = line(&mut t, "[[-60,-140],[-60,140]]");
        let (d, _) = line(&mut t, "[[60,-140],[60,140]]");
        t.fails("line.trace", &format!(r#"{{"pattern":{p},"lines":[{a},{b},{d}]}}"#));
        let shape = t.run(
            "line.trace",
            &format!(
                r#"{{"pattern":{p},"lines":[{a},{b},{d}],"points":[{}],"gap":12,"into":"shape"}}"#,
                c[2]
            ),
        );
        let l = t.at(p).inner.iter().find(|l| l.id == id(&shape, "line")).unwrap().clone();
        assert!(
            l.closed && (geom::signed_area(&l.polyline()) - 120.0 * 195.0).abs() < 800.0,
            "{:?}",
            l.polyline()
        );
        t.run("line.delete", &format!(r#"{{"line":{}}}"#, l.id));
        // Points where the others cross: two on the first, none when only itself is chosen.
        let first = t.at(p).inner[0].points[0].id;
        let none = t.run(
            "edge.add-crossings",
            &format!(r#"{{"pattern":{p},"points":[{first}],"only_chosen":true}}"#),
        );
        assert!(ids(&none, "points").is_empty());
        let made = t.run("edge.add-crossings", &format!(r#"{{"pattern":{p},"points":[{first}]}}"#));
        assert_eq!(ids(&made, "points").len(), 2);
        assert!((t.at(p).inner[0].points[1].p - v2(-60.0, -50.0)).length() < 0.01);
        // Two open lines end to end, then closed on themselves.
        let (_, e) = line(&mut t, "[[0,0],[40,0]]");
        let (_, f) = line(&mut t, "[[40,44],[42,4]]");
        let joined =
            t.run("line.join", &format!(r#"{{"pattern":{p},"point":{},"to":{},"at":"first"}}"#, e[1], f[1]));
        let l = t.at(p).inner.iter().find(|l| l.id == id(&joined, "line")).unwrap().clone();
        assert_eq!(
            l.points.iter().map(|x| x.p).collect::<Vec<_>>(),
            [v2(0.0, 0.0), v2(40.0, 0.0), v2(40.0, 44.0)]
        );
        t.fails(
            "line.join",
            &format!(r#"{{"pattern":{p},"point":{},"to":{}}}"#, l.points[0].id, l.points[2].id),
        );
        // A copy on the piece under it.
        let (under, _) = t.piece(300.0, 400.0, 20.0, 0.0);
        let out = t.run("line.stamp", &format!(r#"{{"line":{}}}"#, l.id));
        assert_eq!(ids(&out, "patterns"), [under]);
        assert!(t.at(under).inner[0].points[0].p.distance(v2(-20.0, 0.0)) < 0.01);
        let (p_edge, _) = t.piece(30.0, 30.0, 3000.0, 0.0);
        let alone = t.run("line.add", &format!(r#"{{"pattern":{p_edge},"points":[[-9,0],[9,0]]}}"#));
        t.fails("line.stamp", &format!(r#"{{"line":{}}}"#, id(&alone, "line")));
    }

    #[test]
    fn corners_meet_and_outlines_are_replaced() {
        let mut t = Table::new();
        let (p, c) = t.piece(200.0, 300.0, 0.0, 0.0);
        let cut = t.run("point.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.8}}"#, c[1]));
        t.run("point.move", &format!(r#"{{"pattern":{p},"point":{},"x":50,"y":150}}"#, c[2]));
        // The corner cut off at the top right comes back.
        let back = t.run(
            "points.intersect",
            &format!(r#"{{"pattern":{p},"point":{},"to":{}}}"#, id(&cut, "point"), c[2]),
        );
        assert!((back.get("x").unwrap().as_f32().unwrap() - 100.0).abs() < 0.01);
        assert_eq!((t.at(p).points.len(), t.at(p).area().round()), (4, 60_000.0));
        let (q, d) = t.piece(250.0, 310.0, 600.0, 0.0);
        t.run(
            "seam.add",
            &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, c[1], d[3]),
        );
        t.run(
            "edge.set-handles",
            &format!(r#"{{"pattern":{q},"point":{},"handles":[[60,190],[-60,190]]}}"#, d[2]),
        );
        let area = t.at(q).area();
        t.run("pattern.replace", &format!(r#"{{"pattern":{p},"with":{q}}}"#));
        assert!((t.at(p).area() - area).abs() < 0.5 && t.0.doc().seams.len() == 1);
        assert_eq!(t.at(p).points.iter().find(|x| x.bezier).map(|x| x.p.y > 0.0), Some(true));
    }

    #[test]
    fn a_dart_moves_and_pleats_open() {
        let mut t = Table::new();
        let (p, c) = t.piece(300.0, 400.0, 0.0, 0.0);
        let area = t.at(p).area();
        // A dart in the waist (the top edge), moved to the side.
        let dart =
            t.run("edge.add-dart", &format!(r#"{{"pattern":{p},"point":{},"width":40,"depth":150}}"#, c[2]));
        let with = t.at(p).area();
        let (tip, side) = (id(&dart, "tip"), c[1]);
        let out = t.run("dart.rotate", &format!(r#"{{"pattern":{p},"tip":{tip},"point":{side},"at":0.6}}"#));
        assert!((t.at(p).area() - with).abs() < 0.02 * area, "{} {with}", t.at(p).area());
        assert!(t.at(p).point_index(tip).is_none() && t.0.doc().seams.len() == 1);
        let legs: Vec<f32> = {
            let s = &t.0.doc().seams[0];
            let (a, b) = t.0.doc().seam_lengths(s);
            vec![a, b]
        };
        assert!(
            (legs[0] - legs[1]).abs() < 0.5 && out.get("width").unwrap().as_f32().unwrap() > 20.0,
            "{legs:?}"
        );
        // Half of it back to where it was: two darts.
        let (q, d) = t.piece(300.0, 400.0, 600.0, 0.0);
        let dart =
            t.run("edge.add-dart", &format!(r#"{{"pattern":{q},"point":{},"width":40,"depth":150}}"#, d[2]));
        let before = t.at(q).points.len();
        t.run(
            "dart.rotate",
            &format!(r#"{{"pattern":{q},"tip":{},"point":{},"share":0.5}}"#, id(&dart, "tip"), d[3]),
        );
        assert_eq!(t.at(q).points.len(), before + 3);
        assert_eq!(t.0.doc().seams.len(), 3);
        t.fails("dart.rotate", &format!(r#"{{"pattern":{q},"tip":{},"point":{}}}"#, d[0], d[1]));
        // Three knife pleats of 20 mm, 60 apart, from the bottom edge to the top.
        let (r, e) = t.piece(300.0, 400.0, 1200.0, 0.0);
        let out = t.run("pattern.add-pleats", &format!(r#"{{"pattern":{r},"point":{},"at":0.3,"to_point":{},"to_at":0.7,"depth":20,"count":3,"gap":60}}"#, e[0], e[2]));
        assert_eq!(out.get("added").unwrap().as_f32(), Some(120.0));
        assert!((t.at(r).area() - 420.0 * 400.0).abs() < 2.0, "{}", t.at(r).area());
        let folds: Vec<f32> = t.at(r).inner.iter().map(|l| l.fold).collect();
        assert_eq!(folds, [0.0, 360.0, 0.0, 360.0, 0.0, 360.0]);
        // The opening goes to the right of the line, and the left side stays.
        let (lo, hi) = t.at(r).bounds();
        assert!((lo.x + 150.0).abs() < 0.01 && (hi.x - 270.0).abs() < 0.01, "{lo:?} {hi:?}");
        t.fails(
            "pattern.add-pleats",
            &format!(r#"{{"pattern":{r},"point":{},"to_point":{},"depth":20,"count":30}}"#, e[0], e[2]),
        );
    }
}
