//! Lacing: a cord through holes of the pieces, in the order they were picked. The cord is cut as a piece
//! of its own, a strip as long as the way it goes, and starts laid along that way: through each hole,
//! from the back up or from the face down in turn, and arcing off the cloth between two holes as far as
//! its curvature says. From there it is cloth like any other, kept in the holes by the cloth round them.

use super::super::Session;
use super::done;
use crate::command::{Args, CommandError, CommandResult};
use crate::trims::skin::{Now, Skin};
use cc_core::json::Json;
use cc_core::lacing::{ranges, Hole, Lacing, MAX_HOLES};
use cc_core::math::{v2, Vec2, Vec3};
use cc_core::project::clean_name;

/// Millimetres between the points the way is drawn by.
const STEP: f32 = 4.0;

/// A hole as it hangs: its middle, which way its cloth faces, and the way the lacing goes on there.
#[derive(Clone, Copy)]
struct Ring {
    middle: Vec3,
    face: Vec3,
    along: Vec3,
}

impl Session {
    pub(super) fn edit_lacings(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "lacing.add" => self.lacing_add(a),
            "lacing.update" => self.lacing_update(a),
            "lacing.reverse" => self.lacing_reverse(a),
            "lacing.delete" => self.lacing_delete(a),
            _ => return None,
        })
    }

    fn lacing_index(&self, a: &Args<'_>) -> Result<usize, CommandError> {
        let id = a.need_id("lacing")?;
        self.doc
            .trims
            .lacings
            .iter()
            .position(|l| l.id == id)
            .ok_or_else(|| CommandError::not_found("lacing", id))
    }

    fn lacing_add(&mut self, a: &Args<'_>) -> CommandResult {
        let lines = a.ids("holes", MAX_HOLES)?;
        if lines.len() < 2 {
            return Err(CommandError::bad("a cord goes through two holes at least"));
        }
        let mut holes = Vec::new();
        for (k, &line) in lines.iter().enumerate() {
            if lines[..k].contains(&line) {
                return Err(CommandError::bad("a hole is picked once"));
            }
            let found = self.doc.patterns.iter().find_map(|p| {
                let hole = Hole { pattern: p.id, line, reversed: false, at: 0.0 };
                hole.on(p).then_some(hole)
            });
            holes.push(found.ok_or_else(|| CommandError::bad(format!("{line} is not a hole of any piece")))?);
        }
        let lacing = Lacing {
            id: 0,
            name: String::new(),
            piece: 0,
            holes,
            curvature: a.number("curvature", ranges::CURVATURE.0, ranges::CURVATURE.1)?.unwrap_or(30.0),
            width: a.number("width", ranges::WIDTH.0, ranges::WIDTH.1)?.unwrap_or(5.0),
            tail: a.number("tail", ranges::TAIL.0, ranges::TAIL.1)?.unwrap_or(150.0),
        };
        let way = self.way(&lacing)?;
        let long: f32 = way.windows(2).map(|w| w[0].distance(w[1])).sum();
        // The cord, cut as a strip as long as its way and as wide as it is, beside the other pieces.
        let word = self.language.name("Lacing");
        let taken = |n: &String| self.doc.patterns.iter().any(|p| &p.name == n);
        let name = match a.text("name")? {
            Some(name) => clean_name(name),
            None => (1..).map(|n| format!("{word} {n}")).find(|n| !taken(n)).unwrap_or_default(),
        };
        let c = v2(self.next_free_x() + long * 0.5, 0.0);
        let (w, h) = (long * 0.5, lacing.width * 0.5);
        let corners = [v2(-w, -h), v2(w, -h), v2(w, h), v2(-w, h)].map(|p| (c + p, Vec::new())).to_vec();
        self.add_path(Some(&name), word, corners, false)?;
        let piece = self.doc.patterns.last().expect("the cord was just cut").id;
        // Fine enough to be round the holes and to bend between them.
        let fine = (lacing.width * 0.8).clamp(cc_core::doc::limits::PARTICLE_DISTANCE.0, 10.0);
        if let Ok(p) = self.pattern_mut(piece) {
            p.particle_distance = Some(fine);
        }
        let id = self.doc.new_id();
        self.doc.trims.lacings.push(Lacing { id, name, piece, ..lacing });
        self.lay_cord(self.doc.trims.lacings.len() - 1, &way)?;
        Ok(Json::obj().with("lacing", id.into()).with("pattern", piece.into()).with("length", long.into()))
    }

    fn lacing_update(&mut self, a: &Args<'_>) -> CommandResult {
        let i = self.lacing_index(a)?;
        let curvature = a.number("curvature", ranges::CURVATURE.0, ranges::CURVATURE.1)?;
        let tail = a.number("tail", ranges::TAIL.0, ranges::TAIL.1)?;
        let name = a.text("name")?;
        let l = &mut self.doc.trims.lacings[i];
        if let Some(name) = name {
            l.name = clean_name(name);
        }
        let again = curvature.is_some_and(|c| c != l.curvature) || tail.is_some_and(|t| t != l.tail);
        l.curvature = curvature.unwrap_or(l.curvature);
        l.tail = tail.unwrap_or(l.tail);
        if again {
            self.relay(i)?;
        }
        done()
    }

    fn lacing_reverse(&mut self, a: &Args<'_>) -> CommandResult {
        let i = self.lacing_index(a)?;
        let line = a.need_id("hole")?;
        let l = &mut self.doc.trims.lacings[i];
        let hole = l
            .holes
            .iter_mut()
            .find(|h| h.line == line)
            .ok_or_else(|| CommandError::not_found("hole", line))?;
        hole.reversed = !hole.reversed;
        self.relay(i)?;
        done()
    }

    /// The lacing goes, and its cord with it.
    fn lacing_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let i = self.lacing_index(a)?;
        let l = self.doc.trims.lacings.remove(i);
        self.doc.patterns.retain(|p| p.id != l.piece);
        self.doc.design.set_form(l.piece, None);
        let (patterns, fabrics) = (self.doc.patterns.clone(), self.doc.fabrics.clone());
        self.doc.trims.settle(&patterns, &fabrics);
        self.doc.seams.retain(|s| s.a.pattern != l.piece && s.b.pattern != l.piece);
        done()
    }

    /// Lays a lacing's cord again along the way it now goes.
    fn relay(&mut self, i: usize) -> Result<(), CommandError> {
        let way = self.way(&self.doc.trims.lacings[i].clone())?;
        self.lay_cord(i, &way)
    }

    /// The cord starts along the way: its length along it, its width across, lying in the cloth.
    fn lay_cord(&mut self, i: usize, way: &[Vec3]) -> Result<(), CommandError> {
        let l = self.doc.trims.lacings[i].clone();
        let rings = self.rings(&l)?;
        let piece = self.pattern(l.piece)?.clone();
        let (lo, hi) = cc_core::geom::bounds(&piece.outline());
        // How far along the way each of its points is.
        let mut at = vec![0.0f32];
        for w in way.windows(2) {
            at.push(at.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
        }
        let total = at.last().copied().unwrap_or(0.0).max(1e-3);
        // Where along the cord it passes through each hole: there the hole holds it.
        for (h, r) in self.doc.trims.lacings[i].holes.iter_mut().zip(&rings) {
            h.at = (way_near(way, &at, r.middle) / total).clamp(0.0, 1.0);
        }
        // Across the cord: in the cloth, square to the way the lacing goes on at the hole nearest.
        let passes: Vec<(f32, Vec3)> = rings
            .iter()
            .map(|r| (way_near(way, &at, r.middle), r.along.cross(r.face).normalized()))
            .collect();
        let across = |d: f32| {
            passes.iter().min_by(|a, b| (a.0 - d).abs().total_cmp(&(b.0 - d).abs())).map_or(Vec3::X, |x| x.1)
        };
        let place = |q: Vec2| {
            let d = (q.x - lo.x) / (hi.x - lo.x).max(1e-3) * total;
            let j = at.partition_point(|&s| s < d).clamp(1, way.len() - 1);
            let t = ((d - at[j - 1]) / (at[j] - at[j - 1]).max(1e-6)).clamp(0.0, 1.0);
            let p = way[j - 1].lerp(way[j], t);
            let tangent = (way[j] - way[j - 1]).normalized();
            let side = across(d);
            let side = (side - tangent * side.dot(tangent)).normalized();
            p + side * (q.y - (lo.y + hi.y) * 0.5)
        };
        self.start_in(l.piece, &place)
    }

    /// The holes of a lacing as they hang now.
    fn rings(&mut self, l: &Lacing) -> Result<Vec<Ring>, CommandError> {
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let (skin, now) = (Skin::new(cloth), Now::of(cloth));
        let mut rings = Vec::new();
        for h in &l.holes {
            let p =
                self.doc.pattern(h.pattern).ok_or_else(|| CommandError::not_found("pattern", h.pattern))?;
            let line = p
                .inner
                .iter()
                .find(|x| x.id == h.line)
                .ok_or_else(|| CommandError::not_found("hole", h.line))?;
            let spots: Vec<_> =
                line.polyline().iter().filter_map(|&q| skin.find(h.pattern, q)).map(|a| now.at(&a)).collect();
            if spots.is_empty() {
                return Err(super::refused("a hole of the lacing is not in the cloth"));
            }
            let n = spots.len() as f32;
            let middle = spots.iter().fold(Vec3::ZERO, |s, x| s + x.p) * (1.0 / n);
            let face = spots.iter().fold(Vec3::ZERO, |s, x| s + x.n).normalized();
            rings.push(Ring { middle, face, along: Vec3::ZERO });
        }
        // The way the lacing goes on at each hole: towards the next, or from the one before at the last.
        for k in 0..rings.len() {
            let (a, b) = if k + 1 < rings.len() { (k, k + 1) } else { (k.saturating_sub(1), k) };
            let d = rings[b].middle - rings[a].middle;
            let f = rings[k].face;
            rings[k].along = (d - f * d.dot(f)).normalized();
        }
        Ok(rings)
    }

    /// Where the cord goes, millimetres: out of the first hole's tail, through every hole, and on into the
    /// last one's tail.
    fn way(&mut self, l: &Lacing) -> Result<Vec<Vec3>, CommandError> {
        let rings = self.rings(l)?;
        // Off the cloth by half the cord and a little, either side.
        let off = l.width * 0.5 + 2.0;
        let side = |k: usize, before: bool| if l.up(k) == before { -1.0 } else { 1.0 };
        let mut way: Vec<Vec3> = Vec::new();
        let line = |from: Vec3, to: Vec3, way: &mut Vec<Vec3>| {
            let n = ((from.distance(to) / STEP).ceil() as usize).max(1);
            way.extend((usize::from(!way.is_empty())..=n).map(|i| from.lerp(to, i as f32 / n as f32)));
        };
        let first = rings[0];
        let s0 = side(0, true);
        line(
            first.middle + first.face * (s0 * (off + l.tail)),
            first.middle + first.face * (s0 * off),
            &mut way,
        );
        for k in 0..rings.len() {
            let r = rings[k];
            // Through the hole, from the side it comes from to the side it goes on.
            line(r.middle + r.face * (side(k, true) * off), r.middle, &mut way);
            let out = r.middle + r.face * (side(k, false) * off);
            line(r.middle, out, &mut way);
            let Some(&next) = rings.get(k + 1) else {
                line(out, r.middle + r.face * (side(k, false) * (off + l.tail)), &mut way);
                break;
            };
            // On to the next, arcing off the cloth on the side it is on, as far as the curvature says.
            let into = next.middle + next.face * (side(k + 1, true) * off);
            let lift = (r.face * side(k, false) + next.face * side(k + 1, true)) * 0.5;
            let bow = (into - out).length() * 0.5 * l.curvature / 100.0;
            let top = (out + into) * 0.5 + lift * bow;
            let n = (((out.distance(top) + top.distance(into)) / STEP).ceil() as usize).max(2);
            for i in 1..=n {
                let t = i as f32 / n as f32;
                way.push(out * ((1.0 - t) * (1.0 - t)) + top * (2.0 * t * (1.0 - t)) + into * (t * t));
            }
        }
        way.dedup_by(|a, b| a.distance(*b) < 1e-3);
        Ok(way)
    }
}

/// How far along the way the point of it nearest a place is.
fn way_near(way: &[Vec3], at: &[f32], p: Vec3) -> f32 {
    way.iter().zip(at).min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p))).map_or(0.0, |x| *x.1)
}

#[cfg(test)]
mod tests {
    use crate::session::Session;
    use cc_core::json::Json;
    use cc_core::math::Vec3;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        assert_eq!(&cc_core::project::read(&s.project_text()).unwrap(), s.doc(), "after {id}");
        out
    }

    fn fails(s: &mut Session, id: &str, args: &str) {
        let before = s.doc().clone();
        assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args} was accepted");
        assert_eq!(s.doc(), &before, "{id} changed something");
    }

    /// Two frozen panels side by side, three holes down each inner edge: their middles in the room.
    fn panels(s: &mut Session) -> Vec<(u32, Vec3)> {
        run(s, "sim.settings", r#"{"particle_distance":8}"#);
        run(s, "avatar.set", r#"{"visible":false}"#);
        let mut holes = Vec::new();
        for (k, x) in [-70.0f32, 70.0].into_iter().enumerate() {
            run(s, "pattern.add-rectangle", r#"{"width":120,"height":300}"#);
            let p = s.doc().patterns[k].id;
            run(s, "pattern.place", &format!(r#"{{"pattern":{p},"x":{x},"y":1000,"z":200}}"#));
            run(s, "pattern.freeze", &format!(r#"{{"pattern":{p}}}"#));
            // Near the edge that faces the other panel, which is its right on the table for the first.
            let side = if k == 0 { 40.0 } else { -40.0 };
            for y in [-90.0f32, 0.0, 90.0] {
                let made = run(
                    s,
                    "line.add-ellipse",
                    &format!(r#"{{"pattern":{p},"width":18,"height":18,"x":{side},"y":{y},"hole":true}}"#),
                );
                holes.push(made.get("line").and_then(Json::as_u32).unwrap());
            }
        }
        // Where each hole is now, as the cloth hangs.
        s.ensure_cloth().unwrap();
        let mut out = Vec::new();
        for &line in &holes {
            let p = s.doc().patterns.iter().find(|p| p.inner.iter().any(|l| l.id == line)).unwrap();
            let ring = p.inner.iter().find(|l| l.id == line).unwrap().polyline();
            let middle =
                ring.iter().fold(cc_core::math::Vec2::ZERO, |a, &q| a + q) * (1.0 / ring.len() as f32);
            out.push((line, s.doc().start(p).at(middle)));
        }
        out
    }

    /// The cord's points, as they are now.
    fn cord_points(s: &mut Session, cord: u32) -> Vec<Vec3> {
        let i = s.doc().patterns.iter().position(|p| p.id == cord).unwrap();
        let cloth = s.ensure_cloth().unwrap();
        let piece = &cloth.pieces[i];
        cloth.positions_mm()[piece.first_point as usize..(piece.first_point + piece.point_count) as usize]
            .to_vec()
    }

    /// Whether the cord is still through every hole and nowhere else: each hole has a point of it within
    /// its rim, and no point of it that was on one side of a panel, away from the holes and the panel's
    /// edges, is now through to the other.
    fn threaded(s: &mut Session, cord: u32, laid: &[Vec3], holes: &[(u32, Vec3)], what: &str) {
        let now = cord_points(s, cord);
        let z = holes[0].1.z;
        let away =
            |p: Vec3| holes.iter().all(|h| cc_core::math::v2(p.x - h.1.x, p.y - h.1.y).length() > 12.0);
        // On a panel, and not at its edge, which the cord may go round.
        let on_panel = |p: Vec3| (14.0..126.0).contains(&p.x.abs()) && (854.0..1146.0).contains(&p.y);
        let through = laid
            .iter()
            .zip(&now)
            .filter(|(a, b)| away(**a) && away(**b) && on_panel(**b))
            .filter(|(a, b)| (a.z - z).signum() != (b.z - z).signum() && (b.z - z).abs() > 1.0)
            .count();
        assert_eq!(through, 0, "{what}: points of the cord went through the cloth");
        for (k, h) in holes.iter().enumerate() {
            let near = now.iter().map(|p| p.distance(h.1)).fold(f32::INFINITY, f32::min);
            assert!(near < 9.0, "{what}: the cord is {near} mm from the middle of hole {k}");
        }
    }

    #[test]
    fn a_cord_laced_through_holes_is_cloth_and_stays_in_them() {
        let mut s = Session::new();
        let holes = panels(&mut s);
        // Across and back, left and right in turn, from the bottom.
        let order: Vec<u32> = [0, 3, 1, 4, 2, 5].iter().map(|&k| holes[k].0).collect();
        let ids = |v: &[u32]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let made = run(&mut s, "lacing.add", &format!(r#"{{"holes":[{}],"width":4}}"#, ids(&order)));
        let cord = made.get("pattern").and_then(Json::as_u32).unwrap();
        let long = made.get("length").and_then(Json::as_f32).unwrap();
        // The cord is a piece of the garment: a strip as long as its way, two tails of 150 mm and the
        // way through and across, arcing a little, and as wide as it was asked.
        let piece = s.doc().pattern(cord).unwrap().clone();
        let (lo, hi) = cc_core::geom::bounds(&piece.outline());
        assert!((hi.x - lo.x - long).abs() < 0.5 && (hi.y - lo.y - 4.0).abs() < 0.01, "{lo:?} {hi:?}");
        // Across is 60 mm, and across and up 108; through each hole the cord's width and a little more.
        let straight = 300.0 + 3.0 * 60.0 + 2.0 * 60.0f32.hypot(90.0) + 6.0 * 8.0;
        assert!(long > straight && long < straight * 1.1, "{long} against {straight}");
        assert_eq!(piece.name, "Lacing 1");
        assert_eq!(s.doc().trims.lacings[0].piece, cord);
        let laid = cord_points(&mut s, cord);
        threaded(&mut s, cord, &laid, &holes, "laid");
        // Draped, it falls and hangs from the holes: it moves as cloth, and stays in every one.
        run(&mut s, "sim.step", r#"{"frames":90}"#);
        let now = cord_points(&mut s, cord);
        let fell = now.iter().zip(&laid).map(|(p, q)| q.y - p.y).fold(0.0, f32::max);
        assert!(fell > 20.0, "the cord fell {fell} mm");
        threaded(&mut s, cord, &laid, &holes, "draped");

        // Through the second hole the other way round: from the face down instead of from the back up.
        let id = s.doc().trims.lacings[0].id;
        run(&mut s, "lacing.reverse", &format!(r#"{{"lacing":{id},"hole":{}}}"#, order[1]));
        assert!(s.doc().trims.lacings[0].holes[1].reversed);
        assert!(s.doc().trims.lacings[0].up(1));
        let laid = cord_points(&mut s, cord);
        threaded(&mut s, cord, &laid, &holes, "reversed");
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        threaded(&mut s, cord, &laid, &holes, "reversed and draped");
        // Arcing further off the cloth between holes: the way is longer, the cord is laid along it.
        run(&mut s, "lacing.update", &format!(r#"{{"lacing":{id},"curvature":90,"name":"Front lacing"}}"#));
        assert_eq!(s.doc().trims.lacings[0].curvature, 90.0);
        let laid = cord_points(&mut s, cord);
        threaded(&mut s, cord, &laid, &holes, "curved");
        fails(&mut s, "lacing.update", &format!(r#"{{"lacing":{id},"curvature":200}}"#));
        fails(&mut s, "lacing.reverse", &format!(r#"{{"lacing":{id},"hole":{cord}}}"#));
        fails(&mut s, "lacing.add", &format!(r#"{{"holes":[{}]}}"#, order[0]));
        fails(&mut s, "lacing.add", &format!(r#"{{"holes":[{0},{0}]}}"#, order[0]));
        fails(&mut s, "lacing.add", &format!(r#"{{"holes":[{},{}]}}"#, order[0], piece.points[0].id));
        // A hole that goes takes the cord out of it; with fewer than two, the lacing goes and the cord
        // stays a piece.
        run(&mut s, "lacing.delete", &format!(r#"{{"lacing":{id}}}"#));
        assert!(s.doc().pattern(cord).is_none() && s.doc().trims.lacings.is_empty());
        fails(&mut s, "lacing.delete", &format!(r#"{{"lacing":{id}}}"#));
        let made = run(&mut s, "lacing.add", &format!(r#"{{"holes":[{},{}]}}"#, order[0], order[1]));
        let cord = made.get("pattern").and_then(Json::as_u32).unwrap();
        run(&mut s, "line.delete", &format!(r#"{{"line":{}}}"#, order[0]));
        assert!(s.doc().trims.lacings.is_empty() && s.doc().pattern(cord).is_some());
    }

    #[test]
    fn the_other_simulator_keeps_the_cord_in_its_holes_too() {
        let mut s = Session::new();
        run(&mut s, "sim.settings", r#"{"solver":"repackshot"}"#);
        let holes = panels(&mut s);
        let order: Vec<String> = [0, 3, 1, 4, 2, 5].iter().map(|&k| holes[k].0.to_string()).collect();
        let made = run(&mut s, "lacing.add", &format!(r#"{{"holes":[{}],"width":4}}"#, order.join(",")));
        let cord = made.get("pattern").and_then(Json::as_u32).unwrap();
        let laid = cord_points(&mut s, cord);
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        let now = cord_points(&mut s, cord);
        assert!(now.iter().zip(&laid).any(|(p, q)| q.y - p.y > 20.0), "the cord did not fall");
        threaded(&mut s, cord, &laid, &holes, "draped by the other");
    }
}
