//! Tacks along lines; tacks pasted, mirrored and copied to the symmetric piece; pins put in, or taken
//! out, by an area drawn over the fitting room, and copied to the symmetric piece.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::{limits, EdgeRef, Id, Pin, Tack, TackEnd, TackLine};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, v3, Vec2, Vec3};

/// How far behind the first cloth a ray meets a point may be and still be seen, in millimetres.
const SEEN: f32 = 6.0;

/// A mirror image across the middle: a pattern's x, and the room's x (the mannequin is symmetric).
fn flip2(p: Vec2) -> Vec2 {
    v2(-p.x, p.y)
}

fn flip3(p: Vec3) -> Vec3 {
    v3(-p.x, p.y, p.z)
}

impl Session {
    pub(super) fn edit_tacks(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "tack.add-line" => self.tack_add_line(a),
            "tack.reverse" => self.tack_reverse(a),
            "tack.paste" => self.tack_paste(a),
            "tack.mirror" => self.tack_mirror(a),
            "pin.mirror" => self.pin_mirror(a),
            "pin.area" => self.pin_area(a),
            _ => return None,
        })
    }

    pub(super) fn query_tacks(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "cloth.tacks" => self.cloth_tacks(a),
            "cloth.flat" => self.cloth_flat(),
            _ => return None,
        })
    }

    /// The mesh of each piece on its pattern: points as x, y pairs, and triangles by those points.
    fn cloth_flat(&mut self) -> CommandResult {
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let pieces = cloth.pieces.iter().map(|p| {
            let points = (p.first_point..p.first_point + p.point_count)
                .flat_map(|i| [cloth.flat[i as usize].x, cloth.flat[i as usize].y])
                .map(Json::f32);
            let triangles = cloth.triangles
                [p.first_triangle as usize..(p.first_triangle + p.triangle_count) as usize]
                .iter()
                .flat_map(|t| t.map(|i| i - p.first_point))
                .map(Json::from);
            Json::obj()
                .with("pattern", p.pattern.into())
                .with("points", Json::Arr(points.collect()))
                .with("triangles", Json::Arr(triangles.collect()))
        });
        Ok(Json::obj().with("pieces", Json::Arr(pieces.collect())))
    }

    /// Where each tack is in the room: its first line (one place for a point tack) and its second.
    fn cloth_tacks(&mut self, _: &Args<'_>) -> CommandResult {
        let tacks = self.doc.tacks.clone();
        let room = |p: Vec3| Json::Arr(vec![Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)]);
        let mut out = Vec::new();
        for t in tacks {
            let along = |s: &Session,
                         pattern: Id,
                         line: Option<Vec<Vec2>>,
                         at: Vec2|
             -> Result<Vec<Vec3>, CommandError> {
                match line {
                    None => Ok(vec![s.cloth_now(pattern, at)?]),
                    Some(l) => {
                        (0..=16).map(|k| s.cloth_now(pattern, geom::point_at(&l, k as f32 / 16.0))).collect()
                    }
                }
            };
            let part =
                |e: EdgeRef, s: [f32; 2]| self.doc.edge_polyline(e).map(|l| geom::part(&l, s[0], s[1]));
            let first = along(self, t.pattern, t.line.and_then(|l| part(l.edge, l.span)), t.at)?;
            let second = match (t.to, t.line) {
                (TackEnd::Cloth { pattern, at }, line) => {
                    let mut l =
                        along(self, pattern, line.and_then(|l| l.to_edge).and_then(|(e, s)| part(e, s)), at)?;
                    if t.line.is_some_and(|l| l.reversed) {
                        l.reverse();
                    }
                    l
                }
                (TackEnd::Room(p), Some(line)) => {
                    let (from, to) = if line.reversed { (line.end, p) } else { (p, line.end) };
                    (0..=16).map(|k| from + (to - from) * (k as f32 / 16.0)).collect()
                }
                (TackEnd::Room(p), None) => vec![p],
            };
            out.push(
                Json::obj()
                    .with("tack", t.id.into())
                    .with("from", Json::Arr(first.into_iter().map(room).collect()))
                    .with("to", Json::Arr(second.into_iter().map(room).collect())),
            );
        }
        Ok(Json::obj().with("tacks", Json::Arr(out)))
    }

    fn room_for_more(&self) -> Result<(), CommandError> {
        if self.doc.tacks.len() >= limits::MAX_PINS {
            return Err(CommandError::refused("the garment already has as many tacks as it can hold"));
        }
        Ok(())
    }

    fn tack(&self, a: &Args<'_>) -> Result<Tack, CommandError> {
        let id = a.need_id("tack")?;
        self.doc.tacks.iter().find(|t| t.id == id).copied().ok_or_else(|| CommandError::not_found("tack", id))
    }

    /// A line tack: a stretch of an edge tied along to a stretch of another, or to the skin under it.
    fn tack_add_line(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for_more()?;
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        self.known_edge(edge)?;
        let span = Self::span(a, "from", "to")?;
        let start = |s: &Session, e: EdgeRef, t: f32| -> Result<Vec2, CommandError> {
            let line = s.doc.edge_polyline(e).ok_or_else(|| CommandError::not_found("point", e.point))?;
            Ok(geom::point_at(&line, t))
        };
        let at = start(self, edge, span[0])?;
        let (to, to_edge, end) = match a.id("to_pattern")? {
            Some(pattern) => {
                let e = EdgeRef { pattern, point: a.need_id("to_point")? };
                self.known_edge(e)?;
                let s = Self::span(a, "to_from", "to_to")?;
                if e == edge && s[0] < span[1] && span[0] < s[1] {
                    return Err(CommandError::refused("a stretch cannot be tacked to itself"));
                }
                (TackEnd::Cloth { pattern, at: start(self, e, s[0])? }, Some((e, s)), Vec3::ZERO)
            }
            None => {
                // Along the skin under the stretch, from under its start to under its end.
                let (first, last) = (
                    self.cloth_now(edge.pattern, at)?,
                    self.cloth_now(edge.pattern, start(self, edge, span[1])?)?,
                );
                (TackEnd::Room(self.skin_near(first)?), None, self.skin_near(last)?)
            }
        };
        let id = self.doc.new_id();
        let line = TackLine { edge, span, to_edge, end, reversed: a.flag("reversed")?.unwrap_or(false) };
        let thread = a.number("thread", 0.0, 1000.0)?.unwrap_or(0.0);
        self.doc.tacks.push(Tack { id, pattern: edge.pattern, at, to, thread, line: Some(line) });
        Ok(Json::obj().with("tack", id.into()))
    }

    fn tack_reverse(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.tack(a)?.id;
        let tack = self.doc.tacks.iter_mut().find(|t| t.id == id).expect("it was just found");
        let line =
            tack.line.as_mut().ok_or_else(|| CommandError::refused("only a line tack has a way round"))?;
        line.reversed = !line.reversed;
        Ok(Json::obj().with("reversed", line.reversed.into()))
    }

    /// A copy of a tack with its first end at another place, the rest as it was round it: its other end
    /// on the same piece at the same offset (mirrored, if asked), on another piece moved as much, or on
    /// the skin as far off as it was.
    fn tack_paste(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for_more()?;
        let source = self.tack(a)?;
        if source.line.is_some() {
            return Err(CommandError::refused("a line tack follows its edges: draw it again where it goes"));
        }
        let pattern = a.need_id("pattern")?;
        self.pattern(pattern)?;
        let c = limits::COORD;
        let at = v2(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?);
        let mirror = a.flag("mirror")?.unwrap_or(false);
        let shape = |v: Vec2| if mirror { flip2(v) } else { v };
        let to = match source.to {
            TackEnd::Cloth { pattern: p, at: there } if p == source.pattern => {
                TackEnd::Cloth { pattern, at: at + shape(there - source.at) }
            }
            TackEnd::Cloth { pattern: p, at: there } => {
                TackEnd::Cloth { pattern: p, at: there + (at - source.at) }
            }
            TackEnd::Room(skin) => {
                let off = skin - self.cloth_now(source.pattern, source.at)?;
                let off = if mirror { flip3(off) } else { off };
                TackEnd::Room(self.skin_near(self.cloth_now(pattern, at)? + off)?)
            }
        };
        let id = self.doc.new_id();
        self.doc.tacks.push(Tack { id, pattern, at, to, ..source });
        Ok(Json::obj().with("tack", id.into()))
    }

    /// The piece that is a piece's mirror image, kept alike with it.
    fn mirrored_twin(&self, id: Id) -> Result<Id, CommandError> {
        self.pattern(id)?;
        self.doc.twins.iter().filter(|t| t.mirrored).find_map(|t| t.other(id)).ok_or_else(|| {
            CommandError::refused("the piece has no mirrored twin: make one with a mirrored linked copy")
        })
    }

    /// The same tack on the symmetric pieces: each end on the mirrored twin of its piece, or on the
    /// other side of the mannequin.
    fn tack_mirror(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for_more()?;
        let source = self.tack(a)?;
        if source.line.is_some() {
            return Err(CommandError::refused(
                "a line tack follows its edges: draw it again on the other side",
            ));
        }
        let pattern = self.mirrored_twin(source.pattern)?;
        let to = match source.to {
            TackEnd::Cloth { pattern: p, at } => {
                TackEnd::Cloth { pattern: self.mirrored_twin(p)?, at: flip2(at) }
            }
            TackEnd::Room(skin) => TackEnd::Room(flip3(skin)),
        };
        let id = self.doc.new_id();
        self.doc.tacks.push(Tack { id, pattern, at: flip2(source.at), to, ..source });
        Ok(Json::obj().with("tack", id.into()))
    }

    /// The same pins on the mirrored twins of their pieces, held at the mirrored places.
    fn pin_mirror(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = a.ids("pins", limits::MAX_PINS)?;
        if ids.is_empty() {
            return Err(CommandError::bad("name the pins to copy"));
        }
        if self.doc.pins.len() + ids.len() > limits::MAX_PINS {
            return Err(CommandError::refused("the garment already has as many pins as it can hold"));
        }
        let mut made = Vec::new();
        for pin in ids {
            let p = *self
                .doc
                .pins
                .iter()
                .find(|p| p.id == pin)
                .ok_or_else(|| CommandError::not_found("pin", pin))?;
            let id = self.doc.new_id();
            let copy = Pin { id, pattern: self.mirrored_twin(p.pattern)?, at: flip2(p.at), to: flip3(p.to) };
            self.doc.pins.push(copy);
            made.push(Json::from(id));
        }
        Ok(Json::obj().with("pins", Json::Arr(made)))
    }

    /// Pins in every point of the cloth that an area drawn over the room covers, or takes out those
    /// there. The area is seen from `o` along `d`, with `u` up: its corners are given as slopes across
    /// and up from the eye, or, seen without perspective (`parallel`), as millimetres across and up.
    fn pin_area(&mut self, a: &Args<'_>) -> CommandResult {
        let c = limits::COORD;
        let read = |x: &str, y: &str, z: &str| -> Result<Vec3, CommandError> {
            Ok(v3(a.need_number(x, -c, c)?, a.need_number(y, -c, c)?, a.need_number(z, -c, c)?))
        };
        let (o, d, up) =
            (read("ox", "oy", "oz")?, read("dx", "dy", "dz")?.normalized(), read("ux", "uy", "uz")?);
        let right = d.cross(up).normalized();
        let up = right.cross(d);
        let parallel = a.flag("parallel")?.unwrap_or(false);
        let area = a.points("area", 2_000)?.unwrap_or_default();
        if area.len() < 3 || right.length_sq() < 0.5 {
            return Err(CommandError::bad("an area needs three corners or more, and a way it is seen"));
        }
        let inside = |p: Vec3| {
            let w = p - o;
            let far = w.dot(d);
            if !parallel && far <= 1.0 {
                return false;
            }
            let k = if parallel { 1.0 } else { 1.0 / far };
            geom::point_in_polygon(v2(w.dot(right) * k, w.dot(up) * k), &area)
        };
        if a.flag("remove")?.unwrap_or(false) {
            let before = self.doc.pins.len();
            self.doc.pins.retain(|p| !inside(p.to));
            return Ok(Json::obj().with("removed", (before - self.doc.pins.len()).into()));
        }
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let mut found: Vec<(Id, Vec2, Vec3)> = Vec::new();
        for piece in &cloth.pieces {
            for i in piece.first_point..piece.first_point + piece.point_count {
                let (flat, now) = (cloth.flat[i as usize], cloth.point_mm(i));
                let pinned =
                    self.doc.pins.iter().any(|p| p.pattern == piece.pattern && p.at.distance(flat) < 1.0);
                if inside(now) && !pinned {
                    found.push((piece.pattern, flat, now));
                }
            }
        }
        // Only the cloth that is seen: what lies behind other cloth is left as it is.
        let seen = |s: &Session, p: Vec3| {
            let (from, way) = if parallel { (p - d * 5_000.0, d) } else { (o, (p - o).normalized()) };
            s.pick_shown(from, way)
                .is_none_or(|(_, hit, _)| (hit - from).dot(way) >= (p - from).dot(way) - SEEN)
        };
        found.retain(|f| seen(self, f.2));
        if found.is_empty() {
            return Err(CommandError::refused(
                "the area covers no cloth in sight that is not pinned already",
            ));
        }
        if self.doc.pins.len() + found.len() > limits::MAX_PINS {
            return Err(CommandError::refused(
                "so many pins are more than the garment can hold: draw a smaller area",
            ));
        }
        for (pattern, at, to) in &found {
            let id = self.doc.new_id();
            self.doc.pins.push(Pin { id, pattern: *pattern, at: *at, to: *to });
        }
        Ok(Json::obj().with("added", found.len().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        assert_eq!(&cc_core::project::read(&s.project_text()).unwrap(), s.doc(), "after {id}");
        out
    }

    fn fails(s: &mut Session, id: &str, args: &str) {
        let before = s.doc().clone();
        assert!(s.execute(id, &Json::parse(args).unwrap()).is_err(), "{id} {args} should fail");
        assert_eq!(*s.doc(), before);
    }

    /// Panels of 200 by 300 facing the front at x, 60 mm apart in depth, held still; ids and corners.
    fn panels(xs: &[f32]) -> (Session, Vec<(Id, Vec<Id>)>) {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":20,"gravity":0}"#);
        let mut out = Vec::new();
        for (k, x) in xs.iter().enumerate() {
            run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#);
            let p = s.doc().patterns.last().unwrap();
            let (id, points) = (p.id, p.points.iter().map(|q| q.id).collect());
            run(
                &mut s,
                "pattern.place",
                &format!(r#"{{"pattern":{id},"x":{x},"y":1100,"z":{}}}"#, 700 + 60 * k),
            );
            out.push((id, points));
        }
        (s, out)
    }

    fn id(j: &Json, key: &str) -> Id {
        j.get(key).and_then(Json::as_u32).unwrap()
    }

    #[test]
    fn a_line_tack_ties_two_edges_point_by_point_and_turns_round() {
        let (mut s, p) = panels(&[0.0, 300.0]);
        // The right edge of the first, lower half, to the left edge of the second, upper half.
        let args = format!(
            r#"{{"pattern":{},"point":{},"from":0,"to":0.5,"to_pattern":{},"to_point":{},"to_from":0.5,"to_to":1,"thread":5}}"#,
            p[0].0, p[0].1[1], p[1].0, p[1].1[3]
        );
        let tack = id(&run(&mut s, "tack.add-line", &args), "tack");
        // Its lines start at the right lower corner of the first and halfway up the second.
        let t = s.doc().tacks[0];
        assert!((t.at - v2(100.0, -150.0)).length() < 0.01, "{:?}", t.at);
        assert!(matches!(t.to, TackEnd::Cloth { at, .. } if (at - v2(-100.0, 0.0)).length() < 0.01));
        s.ensure_cloth().unwrap();
        // 150 mm at a point every 20: 9 threads.
        let places = run(&mut s, "cloth.tacks", "{}");
        let one = &places.get("tacks").and_then(Json::as_array).unwrap()[0];
        let (from, to) = (
            one.get("from").and_then(Json::as_array).unwrap(),
            one.get("to").and_then(Json::as_array).unwrap(),
        );
        assert_eq!((from.len(), to.len()), (17, 17));
        let at = |v: &Json| {
            v3(v.as_array().unwrap()[0].as_f32().unwrap(), v.as_array().unwrap()[1].as_f32().unwrap(), 0.0)
        };
        // Not crossed: the bottom of one goes to the middle of the other, the middle to the bottom. The
        // places are the cloth's points nearest to them, 20 mm apart.
        assert!(
            (at(&from[0]).y - 950.0).abs() < 11.0 && (at(&to[0]).y - 1100.0).abs() < 11.0,
            "{:?} {:?}",
            at(&from[0]),
            at(&to[0])
        );
        assert!((at(&to[16]).y - 950.0).abs() < 11.0, "{:?}", at(&to[16]));
        run(&mut s, "sim.step", r#"{"frames":200}"#);
        let cloth = s.cloth().unwrap();
        let (a, b) = (
            cloth.point_at(p[0].0, v2(100.0, -150.0)).unwrap(),
            cloth.point_at(p[1].0, v2(-100.0, 0.0)).unwrap(),
        );
        assert!(a.distance(b) < 12.0, "{}", a.distance(b));
        // Turned round, each thread goes to the place the opposite one went to, wherever the cloth hangs.
        let ends = |s: &mut Session| -> Vec<Vec3> {
            let places = run(s, "cloth.tacks", "{}");
            let to = places.get("tacks").and_then(Json::as_array).unwrap()[0].get("to").cloned().unwrap();
            to.as_array().unwrap().iter().map(at).collect()
        };
        let straight = ends(&mut s);
        run(&mut s, "tack.reverse", &format!(r#"{{"tack":{tack}}}"#));
        let crossed = ends(&mut s);
        assert_eq!(crossed.len(), straight.len());
        for (k, q) in crossed.iter().enumerate() {
            assert!(q.distance(straight[straight.len() - 1 - k]) < 0.01, "{k}: {q:?}");
        }
        // A stretch to itself, an edge that is not there, a point tack turned round: refused.
        fails(
            &mut s,
            "tack.add-line",
            &format!(
                r#"{{"pattern":{},"point":{},"to_pattern":{},"to_point":{}}}"#,
                p[0].0, p[0].1[1], p[0].0, p[0].1[1]
            ),
        );
        fails(&mut s, "tack.add-line", &format!(r#"{{"pattern":{},"point":99999}}"#, p[0].0));
        let point = id(
            &run(
                &mut s,
                "tack.add",
                &format!(r#"{{"pattern":{},"x":0,"y":0,"to_pattern":{},"to_x":0,"to_y":0}}"#, p[0].0, p[1].0),
            ),
            "tack",
        );
        fails(&mut s, "tack.reverse", &format!(r#"{{"tack":{point}}}"#));
        // Without the second piece the line tack goes, as the point one does.
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{}}}"#, p[1].0));
        assert!(s.doc().tacks.is_empty());
    }

    #[test]
    fn a_line_tack_to_the_mannequin_follows_the_skin_under_it() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
        let front = s.doc().patterns[0].clone();
        let edge = front.points[1].id;
        let tack = id(
            &run(&mut s, "tack.add-line", &format!(r#"{{"pattern":{},"point":{edge}}}"#, front.id)),
            "tack",
        );
        let t = *s.doc().tacks.iter().find(|t| t.id == tack).unwrap();
        let (TackEnd::Room(start), Some(line)) = (t.to, t.line) else { panic!("to the mannequin") };
        // Both ends on the skin, about as far apart as the edge is long.
        let body = s.ensure_body();
        assert!(body.grid.distance(start).abs() < 10.0 && body.grid.distance(line.end).abs() < 10.0);
        let length = s.doc().edge_length(EdgeRef { pattern: front.id, point: edge }).unwrap();
        assert!(
            (start.distance(line.end) - length).abs() < 0.3 * length,
            "{} {length}",
            start.distance(line.end)
        );
        s.ensure_cloth().unwrap();
        run(&mut s, "sim.step", r#"{"frames":1}"#);
    }

    #[test]
    fn tacks_are_pasted_mirrored_and_copied_to_the_symmetric_piece() {
        let (mut s, p) = panels(&[0.0]);
        let piece = p[0].0;
        let tack = id(
            &run(
                &mut s,
                "tack.add",
                &format!(
                    r#"{{"pattern":{piece},"x":10,"y":20,"to_pattern":{piece},"to_x":40,"to_y":60,"thread":7}}"#
                ),
            ),
            "tack",
        );
        let paste = |s: &mut Session, mirror: bool| {
            let out = run(
                s,
                "tack.paste",
                &format!(r#"{{"tack":{tack},"pattern":{piece},"x":-50,"y":-50,"mirror":{mirror}}}"#),
            );
            *s.doc().tacks.iter().find(|t| t.id == id(&out, "tack")).unwrap()
        };
        let copy = paste(&mut s, false);
        assert_eq!(
            (copy.at, copy.to, copy.thread),
            (v2(-50.0, -50.0), TackEnd::Cloth { pattern: piece, at: v2(-20.0, -10.0) }, 7.0)
        );
        let mirrored = paste(&mut s, true);
        assert_eq!(mirrored.to, TackEnd::Cloth { pattern: piece, at: v2(-80.0, -10.0) });
        // To the symmetric piece: a mirrored linked copy first.
        fails(&mut s, "tack.mirror", &format!(r#"{{"tack":{tack}}}"#));
        let twin = id(&run(&mut s, "pattern.clone-linked", &format!(r#"{{"pattern":{piece}}}"#)), "pattern");
        let out = run(&mut s, "tack.mirror", &format!(r#"{{"tack":{tack}}}"#));
        let other = *s.doc().tacks.iter().find(|t| t.id == id(&out, "tack")).unwrap();
        assert_eq!(
            (other.pattern, other.at, other.to),
            (twin, v2(-10.0, 20.0), TackEnd::Cloth { pattern: twin, at: v2(-40.0, 60.0) })
        );
        // Pins as well, held at the mirrored place of the room.
        let pin = id(&run(&mut s, "pin.add", &format!(r#"{{"pattern":{piece},"x":30,"y":0}}"#)), "pin");
        let held = s.doc().pins[0].to;
        let out = run(&mut s, "pin.mirror", &format!(r#"{{"pins":[{pin}]}}"#));
        let copy = *s
            .doc()
            .pins
            .iter()
            .find(|p| p.id == out.get("pins").and_then(Json::as_array).unwrap()[0].as_u32().unwrap())
            .unwrap();
        assert_eq!((copy.pattern, copy.at, copy.to), (twin, v2(-30.0, 0.0), v3(-held.x, held.y, held.z)));
        fails(&mut s, "pin.mirror", r#"{"pins":[99999]}"#);
        fails(&mut s, "tack.paste", &format!(r#"{{"tack":{tack},"pattern":99999,"x":0,"y":0}}"#));
    }

    #[test]
    fn the_mesh_of_each_piece_is_given_on_its_pattern_and_shown_on_the_table() {
        let (mut s, p) = panels(&[0.0, 300.0]);
        let out = run(&mut s, "cloth.flat", "{}");
        let pieces = out.get("pieces").and_then(Json::as_array).unwrap();
        assert_eq!(pieces.len(), 2);
        let cloth = s.cloth().unwrap();
        for (k, piece) in pieces.iter().enumerate() {
            let points = piece.get("points").and_then(Json::as_array).unwrap();
            let triangles = piece.get("triangles").and_then(Json::as_array).unwrap();
            let c = &cloth.pieces[k];
            assert_eq!(piece.get("pattern").and_then(Json::as_u32), Some(p[k].0));
            assert_eq!(
                (points.len(), triangles.len()),
                (2 * c.point_count as usize, 3 * c.triangle_count as usize)
            );
            // Every point on the panel of 200 by 300, every triangle by points of its own piece.
            assert!(points
                .chunks(2)
                .all(|q| q[0].as_f32().unwrap().abs() <= 100.01 && q[1].as_f32().unwrap().abs() <= 150.01));
            assert!(triangles.iter().all(|i| i.as_u32().unwrap() < c.point_count));
        }
        let shown = |s: &mut Session| {
            s.state()
                .get("view")
                .and_then(|v| v.get("show"))
                .and_then(|v| v.get("table_mesh"))
                .and_then(Json::as_bool)
        };
        assert_eq!(shown(&mut s), Some(false));
        run(&mut s, "view.show", r#"{"table_mesh":true}"#);
        assert_eq!(shown(&mut s), Some(true));
    }

    #[test]
    fn pins_go_in_and_come_out_by_an_area_seen_from_the_front() {
        // Two panels, one in front of the other: only the one in sight is pinned.
        let (mut s, p) = panels(&[0.0, 0.0]);
        s.ensure_cloth().unwrap();
        let cloth = s.cloth().unwrap();
        let near = cloth.pieces.iter().find(|q| q.pattern == p[1].0).unwrap();
        let points = near.first_point..near.first_point + near.point_count;
        let right = points.filter(|&i| cloth.flat[i as usize].x > 5.0).count();
        // From 2 m in front, the right half of the panel and a little more: slopes of x / 1300.
        let (o, k) = (
            "\"ox\":0,\"oy\":1100,\"oz\":2000,\"dx\":0,\"dy\":0,\"dz\":-1,\"ux\":0,\"uy\":1,\"uz\":0",
            1.0 / 1300.0,
        );
        let area = format!(
            "[[{},{}],[{},{}],[{},{}],[{},{}]]",
            5.0 * k,
            -200.0 * k,
            150.0 * k,
            -200.0 * k,
            150.0 * k,
            200.0 * k,
            5.0 * k,
            200.0 * k
        );
        let out = run(&mut s, "pin.area", &format!(r#"{{{o},"area":{area}}}"#));
        assert_eq!(id(&out, "added") as usize, right);
        assert!(s.doc().pins.iter().all(|q| q.pattern == p[1].0 && q.at.x > 5.0));
        // Again: nothing new to pin. Then the left half of that, taken out.
        fails(&mut s, "pin.area", &format!(r#"{{{o},"area":{area}}}"#));
        let left = format!("[[0,-1],[{},-1],[{},1],[0,1]]", 60.0 * k, 60.0 * k);
        let out = run(&mut s, "pin.area", &format!(r#"{{{o},"area":{left},"remove":true}}"#));
        let removed = id(&out, "removed") as usize;
        assert!(
            removed > 0
                && s.doc().pins.len() == right - removed
                && s.doc().pins.iter().all(|q| q.at.x > 55.0)
        );
        // Seen without perspective the corners are millimetres.
        let flat = "[[-200,-200],[-5,-200],[-5,200],[-200,200]]";
        let out = run(&mut s, "pin.area", &format!(r#"{{{o},"area":{flat},"parallel":true}}"#));
        assert!(
            id(&out, "added") > 0
                && s.doc().pins.iter().filter(|q| q.at.x < -5.0).count() == id(&out, "added") as usize
        );
        fails(&mut s, "pin.area", &format!(r#"{{{o},"area":[[0,0],[1,1]]}}"#));
    }
}
