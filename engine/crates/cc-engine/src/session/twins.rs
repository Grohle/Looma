//! Pieces edited as one: a left and a right sleeve, a piece and its copies. Whatever an edit does to
//! one of two twins is done to the other before the edit is committed, so it is one step to undo.

use super::{mirror_pattern, Session};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{Cutting, Document, EdgeRef, Id, Pattern, Seam, Twin};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use std::collections::BTreeMap;

/// How far apart (millimetres) the points of two pieces may be for them to be taken as the same.
const ALIKE: f32 = 1.0;

/// The name an edge has on a piece's twin, and whether it runs the other way there.
pub(super) fn edge_image(doc: &Document, t: &Twin, e: EdgeRef) -> Option<(EdgeRef, bool)> {
    let (p, q) = (doc.pattern(e.pattern)?, doc.pattern(t.other(e.pattern)?)?);
    let on = |from: &[cc_core::doc::Point], to: &[cc_core::doc::Point], closed: bool| {
        let i = from.iter().position(|x| x.id == e.point)?;
        let n = from.len();
        let turned = t.mirrored && closed;
        let k = t.image(if turned { (i + 1) % n } else { i }, n, closed);
        Some((EdgeRef { pattern: q.id, point: to.get(k)?.id }, turned))
    };
    on(&p.points, &q.points, true)
        .or_else(|| p.inner.iter().zip(&q.inner).find_map(|(l, m)| on(&l.points, &m.points, l.closed)))
}

impl Session {
    /// The pieces a way of choosing picks, from those already picked.
    pub(super) fn choose(&self, a: &Args<'_>) -> CommandResult {
        let picked = a.ids("patterns", cc_core::doc::limits::MAX_PATTERNS)?;
        let first = match picked.first() {
            Some(&id) => Some(self.pattern(id)?),
            None => None,
        };
        let how = a.choice("how")?.unwrap_or("all");
        let mut chosen: Vec<Id> = picked.clone();
        let mut near = |doc: &Document| {
            let mut k = 0;
            while k < chosen.len() {
                for s in &doc.seams {
                    for (x, y) in [(s.a.pattern, s.b.pattern), (s.b.pattern, s.a.pattern)] {
                        if x == chosen[k] && !chosen.contains(&y) {
                            chosen.push(y);
                        }
                    }
                }
                k += 1;
            }
        };
        if how == "sewn" {
            near(&self.doc);
        }
        if first.is_none() && !matches!(how, "all" | "others") {
            return Err(CommandError::bad("say which pattern to start from"));
        }
        let distance = |p: &Pattern| p.particle_distance.unwrap_or(self.doc.sim.particle_distance);
        let wanted = |p: &&Pattern| match (how, first) {
            ("others", _) => !picked.contains(&p.id),
            ("sewn", _) => chosen.contains(&p.id),
            ("fabric", Some(f)) => p.fabric == f.fabric,
            ("layer", Some(f)) => p.layer == f.layer,
            ("particle-distance", Some(f)) => distance(p) == distance(f),
            ("linked", Some(f)) => p.id == f.id || self.twins_of(f.id).contains(&p.id),
            _ => true,
        };
        let ids = self.doc.patterns.iter().filter(wanted).map(|p| p.id.into()).collect();
        Ok(Json::obj().with("patterns", Json::Arr(ids)))
    }

    pub(super) fn edit_twins(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "pattern.clone-linked" => self.clone_linked(a),
            "pattern.link" => self.link(a),
            "pattern.unlink" => self.unlink(a),
            _ => return None,
        })
    }

    fn clone_linked(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        let mirrored = a.flag("mirror")?.unwrap_or(true);
        let sewing = a.flag("sewing")?.unwrap_or(false);
        let copy = self.duplicate(id, mirrored)?;
        let twin = Twin { a: id, b: copy, mirrored, sewing };
        self.doc.twins.push(twin);
        if sewing {
            self.copy_seams(&twin, id);
        }
        Ok(Json::obj().with("pattern", copy.into()).with("seams", self.seams_of(copy).into()))
    }

    fn seams_of(&self, id: Id) -> usize {
        self.doc.seams.iter().filter(|s| s.a.pattern == id || s.b.pattern == id).count()
    }

    /// Ties two pieces that are already alike.
    fn link(&mut self, a: &Args<'_>) -> CommandResult {
        let (id, to) = (a.need_id("pattern")?, a.need_id("to")?);
        let mirrored = a.flag("mirror")?.unwrap_or(false);
        let sewing = a.flag("sewing")?.unwrap_or(false);
        self.link_pieces(id, to, mirrored, sewing)
    }

    pub(super) fn link_pieces(&mut self, id: Id, to: Id, mirrored: bool, sewing: bool) -> CommandResult {
        self.link_near(id, to, mirrored, sewing, ALIKE)
    }

    /// Links two pieces whose points are no further than `near` from each other's: the second becomes the
    /// image of the first.
    pub(super) fn link_near(
        &mut self,
        id: Id,
        to: Id,
        mirrored: bool,
        sewing: bool,
        near: f32,
    ) -> CommandResult {
        if id == to || self.twins_of(id).contains(&to) {
            return Err(CommandError::refused("two different pieces are linked, once"));
        }
        let twin = Twin { a: id, b: to, mirrored, sewing };
        let (p, q) = (self.pattern(id)?.clone(), self.pattern(to)?.clone());
        let refused = || CommandError::refused("the two pieces are not alike: link a copy instead");
        let n = p.points.len();
        if q.points.len() != n || p.inner.len() != q.inner.len() {
            return Err(refused());
        }
        let m = |v: Vec2| if mirrored { v2(-v.x, v.y) } else { v };
        let centre = |p: &Pattern| p.points.iter().fold(Vec2::ZERO, |s, v| s + v.p) / n as f32;
        let by = m(centre(&p)) - centre(&q);
        // Which point of the other answers to the first of this one.
        let first = (0..n)
            .find(|&k| {
                (0..n).all(|i| {
                    let j = (k + twin.image(i, n, true)) % n;
                    (q.points[j].p + by).distance(m(p.points[i].p)) < near
                })
            })
            .ok_or_else(refused)?;
        for (l, r) in p.inner.iter().zip(&q.inner) {
            let count = l.points.len();
            let same = l.closed == r.closed
                && r.points.len() == count
                && (0..count).all(|i| {
                    let j = twin.image(i, count, l.closed);
                    (r.points[j].p + by).distance(m(l.points[i].p)) < near
                });
            if !same {
                return Err(refused());
            }
        }
        // The other piece's own coordinates become those of the first, and it stays where it was.
        let q = self.pattern_mut(to)?;
        q.points.rotate_left(first);
        for x in q.points.iter_mut() {
            x.p += by;
            x.curve.iter_mut().for_each(|c| *c += by);
        }
        q.move_inner(|v| v + by);
        q.position -= by.rotated(q.rotation.to_radians());
        // A shape of its own moves with the drawing; bent round a cylinder, the place it starts does.
        if self.doc.design.form(to).is_none() {
            let q = self.pattern_mut(to)?;
            q.placement.origin = q.placement.apply(-by);
        }
        self.doc.design.redrawn(to, |v| v + by, |p| p);
        self.doc.pins.iter_mut().filter(|x| x.pattern == to).for_each(|x| x.at += by);
        self.doc.twins.push(twin);
        let before = self.doc.clone();
        self.follow(&before, &twin, id)?;
        if sewing {
            self.copy_seams(&twin, id);
        }
        Ok(Json::obj().with("linked", self.twins_of(id).len().into()))
    }

    fn unlink(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        self.pattern(id)?;
        let before = self.doc.twins.len();
        self.doc.twins.retain(|t| t.other(id).is_none());
        Ok(Json::obj().with("removed", (before - self.doc.twins.len()).into()))
    }

    fn twins_of(&self, id: Id) -> Vec<Id> {
        self.doc.twins.iter().filter_map(|t| t.other(id)).collect()
    }

    /// After an edit: the twins of every piece it changed become like it again.
    pub(super) fn follow_twins(&mut self, before: &Document) -> Result<(), CommandError> {
        if self.doc.twins.is_empty() {
            return Ok(());
        }
        let same = |p: &Pattern, q: &Pattern| {
            let marks = |c: &Cutting| Cutting { locked: false, ..c.clone() };
            p.points == q.points && p.inner == q.inner && marks(&p.cutting) == marks(&q.cutting)
        };
        let mut waiting: Vec<Id> = self
            .doc
            .patterns
            .iter()
            .filter(|p| before.pattern(p.id).is_some_and(|q| !same(p, q)))
            .map(|p| p.id)
            .collect();
        // What the edit itself did to both is not done again.
        let mut done = waiting.clone();
        let mut k = 0;
        while k < waiting.len() {
            let id = waiting[k];
            k += 1;
            for twin in self.doc.twins.clone() {
                let Some(other) = twin.other(id) else { continue };
                if before.twins.contains(&twin) && !done.contains(&other) {
                    self.follow(before, &twin, id)?;
                    done.push(other);
                    waiting.push(other);
                }
            }
        }
        for twin in self.doc.twins.clone() {
            let alike = |doc: &Document| {
                let shape = |id| {
                    let p = doc.pattern(id)?;
                    Some((p.points.len(), p.inner.iter().map(|l| l.points.len()).collect::<Vec<_>>()))
                };
                shape(twin.a) == shape(twin.b)
            };
            if !alike(&self.doc) {
                return Err(CommandError::refused(
                    "that would leave two linked pieces unlike: unlink them first",
                ));
            }
        }
        self.follow_seams(before);
        self.follow_trims(before);
        self.follow_details(before);
        Ok(())
    }

    /// Makes a piece's twin the image of it, keeping its name, fabric and place, and the names of its
    /// points: what is sewn to it stays sewn.
    fn follow(&mut self, before: &Document, twin: &Twin, from: Id) -> Result<(), CommandError> {
        let to = twin.other(from).ok_or_else(|| CommandError::not_found("pattern", from))?;
        let new = self.pattern(from)?.clone();
        let kept = self.pattern(to)?.clone();
        let (Some(old), Some(q)) = (before.pattern(from), before.pattern(to)) else { return Ok(()) };
        // What each thing of the piece is called on the twin.
        let mut names: BTreeMap<Id, Id> = BTreeMap::new();
        let n = old.points.len();
        for i in 0..n {
            names.insert(old.points[i].id, q.points[twin.image(i, n, true)].id);
        }
        for (l, m) in old.inner.iter().zip(&q.inner) {
            names.insert(l.id, m.id);
            let n = l.points.len();
            for i in 0..n {
                names.insert(l.points[i].id, m.points[twin.image(i, n, l.closed)].id);
            }
        }
        names.extend(old.cutting.notches.iter().zip(&q.cutting.notches).map(|(a, b)| (a.id, b.id)));
        names.extend(old.cutting.notes.iter().zip(&q.cutting.notes).map(|(a, b)| (a.id, b.id)));
        names.extend(old.cutting.symbols.iter().zip(&q.cutting.symbols).map(|(a, b)| (a.id, b.id)));
        let mut image = new.clone();
        let mut name = |doc: &mut Document, id: &mut Id| {
            *id = *names.entry(*id).or_insert_with(|| doc.new_id());
        };
        for p in image.points.iter_mut() {
            name(&mut self.doc, &mut p.id);
        }
        for l in image.inner.iter_mut() {
            name(&mut self.doc, &mut l.id);
            for p in l.points.iter_mut() {
                name(&mut self.doc, &mut p.id);
            }
        }
        for x in image.cutting.notches.iter_mut() {
            name(&mut self.doc, &mut x.id);
            name(&mut self.doc, &mut x.point);
        }
        image.cutting.notes.iter_mut().for_each(|x| name(&mut self.doc, &mut x.id));
        for x in image.cutting.symbols.iter_mut() {
            name(&mut self.doc, &mut x.id);
            name(&mut self.doc, &mut x.point);
        }
        image.cutting.allowances.iter_mut().for_each(|x| name(&mut self.doc, &mut x.point));
        // Points put on an edge cut the seams the twin has there.
        self.split_like(old, &new, twin, to, &names);
        if twin.mirrored {
            mirror_pattern(&mut image, true);
        }
        image.cutting.locked = kept.cutting.locked;
        let image = Pattern {
            id: to,
            name: kept.name,
            fabric: kept.fabric,
            position: kept.position,
            rotation: kept.rotation,
            placement: kept.placement,
            particle_distance: kept.particle_distance,
            layer: kept.layer,
            frozen: kept.frozen,
            ..image
        };
        *self.pattern_mut(to)? = image;
        self.check_pattern(to)?;
        self.doc.drop_dangling_seams();
        Ok(())
    }

    fn split_like(&mut self, old: &Pattern, new: &Pattern, twin: &Twin, to: Id, names: &BTreeMap<Id, Id>) {
        let mut paths = vec![(&old.points, &new.points, true)];
        for l in &new.inner {
            if let Some(m) = old.inner.iter().find(|m| m.id == l.id && m.closed == l.closed) {
                paths.push((&m.points, &l.points, l.closed));
            }
        }
        for (was, is, closed) in paths {
            let (n, m) = (was.len(), is.len());
            for i in 0..if closed { n } else { n - 1 } {
                let (start, end) = (was[i].id, was[(i + 1) % n].id);
                let Some(k) = is.iter().position(|p| p.id == start) else { continue };
                // The points between them now, if the edge only got new ones.
                let between: Vec<usize> =
                    (1..m).map(|j| (k + j) % m).take_while(|&j| is[j].id != end).collect();
                let known = |j: &usize| was.iter().any(|p| p.id == is[*j].id);
                if between.is_empty() || between.len() == m - 1 || between.iter().any(known) {
                    continue;
                }
                let length =
                    |j: usize| geom::polyline_length(&new.line_of(is[j].id).unwrap_or_default()).max(1e-6);
                let mut walked = length(k);
                let mut cuts: Vec<(f32, Id)> = Vec::new();
                for &j in &between {
                    cuts.push((walked, names[&is[j].id]));
                    walked += length(j);
                }
                let turned = twin.mirrored && closed;
                for c in cuts.iter_mut() {
                    c.0 = if turned { 1.0 - c.0 / walked } else { c.0 / walked };
                }
                if turned {
                    cuts.reverse();
                }
                let mut edge = EdgeRef { pattern: to, point: names[if turned { &end } else { &start }] };
                let mut from = 0.0;
                for (at, id) in cuts {
                    self.doc.split_seams(edge, (at - from) / (1.0 - from), id);
                    self.doc.production.split_edge(to, edge.point, (at - from) / (1.0 - from), id);
                    (edge.point, from) = (id, at);
                }
            }
        }
    }

    // ---- seams -------------------------------------------------------------------------------

    /// The seam that answers to another on the pieces' twins: both its sides have to have one that
    /// keeps its seams alike.
    fn seam_image(&self, twins: &[Twin], s: &Seam) -> Option<Seam> {
        let of = |e: EdgeRef| {
            let t = twins.iter().find(|t| t.sewing && t.other(e.pattern).is_some())?;
            edge_image(&self.doc, t, e)
        };
        let ((a, turned_a), (b, turned_b)) = (of(s.a)?, of(s.b)?);
        let span = |s: [f32; 2], turned: bool| if turned { [1.0 - s[1], 1.0 - s[0]] } else { s };
        Some(Seam {
            a,
            b,
            span_a: span(s.span_a, turned_a),
            span_b: span(s.span_b, turned_b),
            flip: s.flip != (turned_a != turned_b),
            group: None,
            ..s.clone()
        })
    }

    fn copy_seams(&mut self, twin: &Twin, from: Id) {
        let twins = self.doc.twins.clone();
        let own: Vec<Seam> =
            self.doc.seams.iter().filter(|s| [s.a.pattern, s.b.pattern].contains(&from)).cloned().collect();
        for s in own {
            if let Some(image) = self.seam_image(&twins, &s) {
                self.put_seam(image);
            }
        }
        debug_assert!(twin.sewing);
    }

    fn put_seam(&mut self, seam: Seam) {
        if self.doc.seam_on(seam.a, seam.span_a).is_none() && self.doc.seam_on(seam.b, seam.span_b).is_none()
        {
            let id = self.doc.new_id();
            self.doc.seams.push(Seam { id, ..seam });
        }
    }

    /// Seams that were made, changed or unpicked on a piece are so on its twin.
    fn follow_seams(&mut self, before: &Document) {
        let twins: Vec<Twin> = self.doc.twins.iter().filter(|t| t.sewing).copied().collect();
        if twins.is_empty() || self.doc.seams == before.seams {
            return;
        }
        let same_sides = |s: &Seam, t: &Seam| {
            let key = |e: EdgeRef, v: [f32; 2]| (e, v.map(|x| (x * 1000.0).round() as i32));
            let (a, b) = (key(s.a, s.span_a), key(s.b, s.span_b));
            let (c, d) = (key(t.a, t.span_a), key(t.b, t.span_b));
            (a, b) == (c, d) || (a, b) == (d, c)
        };
        let gone: Vec<Seam> =
            before.seams.iter().filter(|s| !self.doc.seams.iter().any(|t| t.id == s.id)).cloned().collect();
        for s in gone {
            if let Some(image) = self.seam_image(&twins, &s) {
                self.doc.seams.retain(|t| !same_sides(t, &image));
            }
        }
        let changed: Vec<Seam> = self
            .doc
            .seams
            .iter()
            .filter(|s| before.seams.iter().find(|t| t.id == s.id) != Some(s))
            .cloned()
            .collect();
        for s in changed {
            let Some(image) = self.seam_image(&twins, &s) else { continue };
            // A seam of a piece with itself can be its own image.
            if same_sides(&s, &image) {
                continue;
            }
            // Where it was before, its image was too.
            if let Some(old) = before.seams.iter().find(|t| t.id == s.id) {
                if let Some(was) = self.seam_image(&twins, old) {
                    if let Some(t) = self.doc.seams.iter_mut().find(|t| t.id != s.id && same_sides(t, &was)) {
                        (t.active, t.tension, t.tension_strength) = (s.active, s.tension, s.tension_strength);
                        (t.fold, t.fold_strength, t.flip) = (s.fold, s.fold_strength, image.flip);
                        (t.a, t.b, t.span_a, t.span_b) = (image.a, image.b, image.span_a, image.span_b);
                        continue;
                    }
                }
            }
            self.put_seam(image);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::drafting::tests::Table;
    use super::*;

    fn id(j: &Json, key: &str) -> Id {
        j.get(key).and_then(Json::as_u32).unwrap()
    }

    /// Whether two pieces are what their link says.
    fn alike(t: &Table, a: Id, b: Id, mirrored: bool) {
        let (p, q) = (t.at(a), t.at(b));
        let twin = Twin { a, b, mirrored, sewing: false };
        let m = |v: Vec2| if mirrored { v2(-v.x, v.y) } else { v };
        let path = |x: &[cc_core::doc::Point], y: &[cc_core::doc::Point], closed: bool| {
            assert_eq!(x.len(), y.len());
            for i in 0..x.len() {
                let j = twin.image(i, x.len(), closed);
                assert!(m(x[i].p).distance(y[j].p) < 0.01, "{:?} {:?}", x[i].p, y[j].p);
            }
        };
        path(&p.points, &q.points, true);
        for (l, r) in p.inner.iter().zip(&q.inner) {
            path(&l.points, &r.points, l.closed);
        }
        assert!((p.area() - q.area()).abs() < 0.5);
    }

    #[test]
    fn a_mirrored_twin_follows_every_edit_and_its_seams() {
        let mut t = Table::new();
        let (p, c) = t.piece(200.0, 300.0, 0.0, 0.0);
        t.run("line.add-ellipse", &format!(r#"{{"pattern":{p},"width":40,"height":60,"x":40,"y":30}}"#));
        t.run("line.add", &format!(r#"{{"pattern":{p},"points":[[-50,-80],[20,-60]]}}"#));
        // A tube: its two sides sewn to each other.
        t.run(
            "seam.add",
            &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{p},"point_b":{}}}"#, c[1], c[3]),
        );
        let q = t.run("pattern.clone-linked", &format!(r#"{{"pattern":{p},"sewing":true}}"#));
        let q = id(&q, "pattern");
        alike(&t, p, q, true);
        assert_eq!(t.0.doc().seams.len(), 2);
        // From either side: a point moved, added on a sewn edge and curved, a notch, a line folded.
        t.run("point.move", &format!(r#"{{"pattern":{p},"point":{},"dx":25,"dy":-10}}"#, c[2]));
        alike(&t, p, q, true);
        t.run(
            "edge.set-handles",
            &format!(r#"{{"pattern":{p},"point":{},"handles":[[130,-50],[130,50]]}}"#, c[1]),
        );
        t.run("point.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.3}}"#, c[1]));
        alike(&t, p, q, true);
        assert_eq!(t.0.doc().seams.len(), 4, "{:?}", t.0.doc().seams);
        for s in &t.0.doc().seams {
            let (a, b) = t.0.doc().seam_lengths(s);
            assert!((a - b).abs() < 0.08 * a, "{a} {b}");
        }
        let other = t.at(q).points[0].id;
        t.run("point.move", &format!(r#"{{"pattern":{q},"point":{other},"dx":-12}}"#));
        alike(&t, p, q, true);
        t.run("notch.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.25}}"#, c[0]));
        let spot = |t: &Table, id| {
            let p = t.at(id);
            let n = &p.cutting.notches[0];
            geom::point_at(&p.line_of(n.point).unwrap(), n.at)
        };
        let (x, y) = (spot(&t, p), spot(&t, q));
        assert!((x.x + y.x).abs() < 0.1 && (x.y - y.y).abs() < 0.1, "{x:?} {y:?}");
        let line = t.at(q).inner[1].id;
        t.run("line.update", &format!(r#"{{"line":{line},"fold":90}}"#));
        assert_eq!(t.at(p).inner[1].fold, 90.0);
        // Seams: one edited, one unpicked.
        let seam = t.0.doc().seams[0].id;
        t.run("seam.update", &format!(r#"{{"seam":{seam},"tension":0.8}}"#));
        assert_eq!(t.0.doc().seams.iter().filter(|s| s.tension == 0.8).count() % 2, 0);
        t.run("seam.delete", &format!(r#"{{"seam":{seam}}}"#));
        assert!(t.0.doc().seams.is_empty(), "{:?}", t.0.doc().seams);
        // One undo takes both back.
        t.run("pattern.scale", &format!(r#"{{"pattern":{p},"factor":1.2}}"#));
        alike(&t, p, q, true);
        t.run("edit.undo", "{}");
        alike(&t, p, q, true);
        t.run("pattern.flip", &format!(r#"{{"pattern":{p},"axis":"vertical"}}"#));
        alike(&t, p, q, true);
        t.run("pattern.unlink", &format!(r#"{{"pattern":{q}}}"#));
        let there = t.at(q).clone();
        t.run("pattern.scale", &format!(r#"{{"pattern":{p},"factor":1.2}}"#));
        assert_eq!(t.at(q), &there);
    }

    #[test]
    fn instances_and_existing_pieces_are_linked() {
        let mut t = Table::new();
        let (p, c) = t.piece(200.0, 300.0, 0.0, 0.0);
        let q =
            id(&t.run("pattern.clone-linked", &format!(r#"{{"pattern":{p},"mirror":false}}"#)), "pattern");
        let r = id(&t.run("pattern.clone-linked", &format!(r#"{{"pattern":{q},"mirror":true}}"#)), "pattern");
        t.run("point.move", &format!(r#"{{"pattern":{p},"point":{},"dx":25}}"#, c[2]));
        alike(&t, p, q, false);
        alike(&t, q, r, true);
        // A piece drawn apart, starting at another corner and off its centre.
        t.run("pattern.add-polygon", r#"{"points":[[1200,0],[1200,300],[1000,300],[1000,0]]}"#);
        let s = t.0.doc().patterns.last().unwrap().id;
        let (u, d) = t.piece(200.0, 300.0, 1500.0, 0.0);
        let box_of = |t: &Table, id| {
            let p = t.at(id);
            let table: Vec<Vec2> = p.outline().iter().map(|&q| p.to_table(q)).collect();
            geom::bounds(&table)
        };
        let before = box_of(&t, s);
        t.run("pattern.link", &format!(r#"{{"pattern":{u},"to":{s},"mirror":true}}"#));
        let after = box_of(&t, s);
        assert!(before.0.distance(after.0) < 0.01 && before.1.distance(after.1) < 0.01);
        t.run("point.move", &format!(r#"{{"pattern":{u},"point":{},"dx":30}}"#, d[0]));
        alike(&t, u, s, true);
        t.fails("pattern.link", &format!(r#"{{"pattern":{u},"to":{p}}}"#));
        let pick = |t: &mut Table, args: &str| {
            let out = t.run("pattern.select", args);
            out.get("patterns").and_then(Json::as_array).unwrap().len()
        };
        assert_eq!(pick(&mut t, r#"{"how":"all"}"#), 5);
        assert_eq!(pick(&mut t, &format!(r#"{{"how":"others","patterns":[{p}]}}"#)), 4);
        assert_eq!(pick(&mut t, &format!(r#"{{"how":"linked","patterns":[{q}]}}"#)), 3);
        t.run("pattern.set-layer", &format!(r#"{{"pattern":{p},"layer":2}}"#));
        assert_eq!(pick(&mut t, &format!(r#"{{"how":"layer","patterns":[{p}]}}"#)), 1);
        t.run(
            "seam.add",
            &format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{u},"point_b":{}}}"#, c[1], d[3]),
        );
        assert_eq!(pick(&mut t, &format!(r#"{{"how":"sewn","patterns":[{u}]}}"#)), 2);
        // Cutting one of two unlinks them; deleting one too.
        let line =
            id(&t.run("line.add", &format!(r#"{{"pattern":{u},"points":[[-120,0],[100,0]]}}"#)), "line");
        t.run("line.cut", &format!(r#"{{"line":{line}}}"#));
        t.run("pattern.delete", &format!(r#"{{"pattern":{q}}}"#));
        assert!(t.0.doc().twins.is_empty());
    }
}
