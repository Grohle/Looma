//! Placing cloth by hand before it is draped: folding part of a piece about a line or an edge, laying a
//! piece over, under or beside the one it is sewn to, and swapping the face and the back of pieces.

use super::super::{mirror_pattern, Session};
use super::hang::Lie;
use super::{refused, triple};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::design::{turn_over, Bend, Form, MAX_DEEP};
use cc_core::doc::{limits, EdgeRef, Id, Pattern, Placement, Twin};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, v3, Frame, Vec2, Vec3};
use cc_sim::mesh::{mesh_pattern, PatternMesh};

/// Between the points a piece's starting shape is kept by.
const FORM: f32 = 22.0;
/// Between a piece and the one it is laid on, besides their thickness.
const APART: f32 = 2.5;

pub const SIDES: &[&str] = &["auto", "left", "right"];
pub const HOW: &[&str] = &["over", "under", "side"];

/// A move of the plane, turned over or not.
#[derive(Clone, Copy)]
struct Lay {
    from: Vec2,
    to: Vec2,
    turn: Vec2,
    over: bool,
}

impl Lay {
    fn at(&self, q: Vec2) -> Vec2 {
        let d = q - self.from;
        let d = if self.over { v2(-d.x, d.y) } else { d };
        self.to + v2(d.x * self.turn.x - d.y * self.turn.y, d.x * self.turn.y + d.y * self.turn.x)
    }

    /// The one that takes the first of each pair nearest to the second, and how far it leaves them.
    fn best(pairs: &[(Vec2, Vec2)], over: bool) -> (Lay, f32) {
        let n = pairs.len().max(1) as f32;
        let (a, b) = pairs.iter().fold((Vec2::ZERO, Vec2::ZERO), |s, p| (s.0 + p.0, s.1 + p.1));
        let mut lay = Lay { from: a / n, to: b / n, turn: v2(1.0, 0.0), over };
        let mut sum = Vec2::ZERO;
        for (p, q) in pairs {
            let d = *p - lay.from;
            let d = if over { v2(-d.x, d.y) } else { d };
            let e = *q - lay.to;
            sum += v2(d.dot(e), d.cross(e));
        }
        if sum.length() > 1e-6 {
            lay.turn = sum.normalized();
        }
        let off = pairs.iter().map(|(p, q)| lay.at(*p).distance(*q)).sum::<f32>() / n;
        (lay, off)
    }
}

impl Session {
    pub(super) fn edit_folds(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "arrange.fold" => self.fold(a),
            "arrange.unfold" => self.unfold_start(a),
            "arrange.superimpose" => self.superimpose(a),
            "pattern.swap-faces" => self.swap_faces(a),
            "arrange.flip" => self.flip(a),
            _ => return None,
        })
    }

    pub(super) fn query_folds(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "arrange.fold-at" => self.fold_at(a),
            _ => return None,
        })
    }

    /// The piece and what it is folded about: a line inside, or an edge of its outline.
    fn fold_line(&self, a: &Args<'_>) -> Result<(Id, Id, Vec<Vec2>), CommandError> {
        let (pattern, along) = match (a.id("line")?, a.id("pattern")?, a.id("point")?) {
            (Some(line), _, _) => (self.line_at(line)?.0, line),
            (None, Some(pattern), Some(point)) => (pattern, point),
            _ => {
                return Err(CommandError::bad(
                    "give a line inside a piece, or a pattern and the point an edge starts at",
                ))
            }
        };
        let p = self.pattern(pattern)?;
        let found = p.inner.iter().find(|l| l.id == along || l.points.iter().any(|q| q.id == along));
        let along = found.map_or(along, |l| l.id);
        let mut line = p.drawn(along).ok_or_else(|| CommandError::not_found("point", along))?;
        if found.is_some_and(|l| l.closed) {
            line.extend(line.first().copied());
        }
        Ok((pattern, along, line))
    }

    /// Which side of a line of a piece is the smaller: what a hand would turn.
    fn smaller_side(p: &Pattern, line: &[Vec2]) -> bool {
        let outline = p.outline();
        let (lo, hi) = geom::bounds(&outline);
        let (mut left, mut right) = (0u32, 0u32);
        for k in 0..2500 {
            let at = v2((k % 50) as f32 + 0.5, (k / 50) as f32 + 0.5) / 50.0;
            let q = v2(lo.x + (hi.x - lo.x) * at.x, lo.y + (hi.y - lo.y) * at.y);
            if !geom::point_in_polygon(q, &outline) {
                continue;
            }
            let near = line.windows(2).min_by(|a, b| {
                let far = |w: &[Vec2]| geom::closest_on_segment(q, w[0], w[1]).0.distance(q);
                far(a).total_cmp(&far(b))
            });
            match near.map(|w| (w[1] - w[0]).cross(q - w[0]) > 0.0) {
                Some(true) => left += 1,
                Some(false) => right += 1,
                None => {}
            }
        }
        left <= right
    }

    fn fold(&mut self, a: &Args<'_>) -> CommandResult {
        let (pattern, along, line) = self.fold_line(a)?;
        let angle = a.need_number("angle", 0.0, 360.0)?;
        // Not given: whatever the person prefers, as the fold tool of the room leaves it.
        let keep = a.flag("sync")?.unwrap_or(self.seeing.preferences.sync_fold);
        let before = self.doc.design.bends.iter().find(|b| b.pattern == pattern && b.along == along).copied();
        let edge = self.pattern(pattern)?.point_index(along).is_some();
        let left = match a.choice("side")?.unwrap_or("auto") {
            // All of a piece is on the one side of its edges.
            _ if edge => true,
            "left" => true,
            "right" => false,
            _ => match before {
                Some(b) => b.left,
                None => Session::smaller_side(self.pattern(pattern)?, &line),
            },
        };
        // The linked piece is folded alike about its own line.
        let mut folds = vec![Bend { pattern, along, left, angle }];
        let twin = self.doc.twins.iter().find_map(|t| Some((*t, t.other(pattern)?)));
        if let Some((t, other)) = twin {
            folds.extend(self.fold_image(&t, other, folds[0]));
        }
        for b in &folds {
            let list = &mut self.doc.design.bends;
            match list.iter().position(|x| x.pattern == b.pattern && x.along == b.along) {
                Some(k) => list[k] = *b,
                None if list.iter().filter(|x| x.pattern == b.pattern).count() >= MAX_DEEP => {
                    return Err(refused("the piece already starts with as many folds as it can"));
                }
                None => list.push(*b),
            }
        }
        if keep && !edge {
            let l = self.line_mut(along)?;
            l.fold = angle;
            l.guide = false;
        }
        // A garment that hangs is folded where it hangs; seams the fold takes apart draw it back together.
        if self.hangs() {
            for b in &folds {
                let Some(line) = self.pattern(b.pattern)?.drawn(b.along) else { continue };
                let put: Option<Vec<Vec3>> = self.cloth.as_ref().and_then(|cloth| {
                    let lie = Lie::of(cloth, &[b.pattern])?;
                    let piece = cloth.pieces.iter().find(|p| p.pattern == b.pattern)?;
                    let points = piece.first_point as usize..(piece.first_point + piece.point_count) as usize;
                    Some(
                        points
                            .map(|i| turn_over(&|q| lie.at(q).0, &line, b.left, b.angle, cloth.flat[i]))
                            .collect(),
                    )
                });
                if let (Some(put), Some(cloth)) = (put, self.cloth.as_mut()) {
                    let next = std::cell::Cell::new(0);
                    cloth.put(b.pattern, |_, _| {
                        next.set(next.get() + 1);
                        put[next.get() - 1]
                    });
                }
            }
        }
        Ok(Json::obj().with("left", left.into()).with("folds", self.doc.design.bends.len().into()))
    }

    fn fold_image(&self, t: &Twin, other: Id, b: Bend) -> Option<Bend> {
        let (p, q) = (self.doc.pattern(b.pattern)?, self.doc.pattern(other)?);
        if let Some(i) = p.inner.iter().position(|l| l.id == b.along) {
            let l = q.inner.get(i)?;
            return Some(Bend {
                pattern: other,
                along: l.id,
                left: b.left != (t.mirrored && !l.closed),
                ..b
            });
        }
        let edge = EdgeRef { pattern: b.pattern, point: b.along };
        let (image, _) = super::super::twins::edge_image(&self.doc, t, edge)?;
        Some(Bend { pattern: other, along: image.point, ..b })
    }

    fn unfold_start(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("patterns", limits::MAX_PATTERNS)?;
        let before = self.doc.design.bends.len();
        self.doc.design.bends.retain(|b| !(chosen.is_empty() || chosen.contains(&b.pattern)));
        Ok(Json::obj().with("removed", (before - self.doc.design.bends.len()).into()))
    }

    /// Where a fold is in the room, for the handle that turns it.
    fn fold_at(&mut self, a: &Args<'_>) -> CommandResult {
        let (pattern, along, line) = self.fold_line(a)?;
        self.ensure_cloth()?;
        let p = self.pattern(pattern)?.clone();
        let bend = self.doc.design.bends.iter().find(|b| b.pattern == pattern && b.along == along).copied();
        let left = match (bend, p.point_index(along)) {
            (_, Some(_)) => true,
            (Some(b), _) => b.left,
            _ => Session::smaller_side(&p, &line),
        };
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let lie = Lie::of(cloth, &[pattern]).ok_or_else(|| refused("the piece has no cloth"))?;
        let mid = geom::point_at(&line, 0.5);
        let d = (geom::point_at(&line, 0.53) - geom::point_at(&line, 0.47)).normalized();
        let out = if left { d.perp() } else { -d.perp() };
        let at = lie.at(mid).0;
        let t = (lie.at(mid + d * 4.0).0 - lie.at(mid - d * 4.0).0).normalized();
        let b = at - lie.at(mid - out * 8.0).0;
        let b = (b - t * b.dot(t)).normalized();
        let n = if left { t.cross(b) } else { b.cross(t) };
        let path = geom::resample(&line, 40).into_iter().map(|q| lie.at(q).0);
        Ok(Json::obj()
            .with("pattern", pattern.into())
            .with("along", along.into())
            .with("at", triple(at))
            .with("line", triple(t))
            // The way the flap goes when it is flat, and the face of the cloth that stays.
            .with("flat", triple(b))
            .with("face", triple(n))
            .with("left", left.into())
            .with("angle", bend.map_or(180.0, |b| b.angle).into())
            .with("folded", bend.is_some().into())
            .with(
                "path",
                Json::Arr(path.flat_map(|p| [Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)]).collect()),
            ))
    }

    /// Makes a piece start with its points where a function says: its placement becomes the frame it lies
    /// in on average, and its shape is kept in it.
    pub(in crate::session) fn start_in(
        &mut self,
        id: Id,
        place: &dyn Fn(Vec2) -> Vec3,
    ) -> Result<(), CommandError> {
        let places = self.form_mesh(self.pattern(id)?)?.points.into_iter().map(place).collect();
        self.start_at(id, places)
    }

    /// The same, given the place of each point of the piece's `form_mesh`.
    fn start_at(&mut self, id: Id, places: Vec<Vec3>) -> Result<(), CommandError> {
        let mesh = self.form_mesh(self.pattern(id)?)?;
        if places.iter().any(|p| !p.is_finite() || p.length() > limits::COORD) {
            return Err(refused("that is too far away"));
        }
        let (mut x, mut y, mut mid, mut all) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0f32);
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|i| mesh.points[i as usize]);
            let [p, q, r] = t.map(|i| places[i as usize]);
            let (e, f) = (b - a, c - a);
            let area = e.cross(f);
            if area > 1e-6 {
                x += (q - p) * f.y - (r - p) * e.y;
                y += (r - p) * e.x - (q - p) * f.x;
                mid += (p + q + r) * (area / 3.0);
                all += area;
            }
        }
        let origin = mid / all.max(1e-6);
        let z = x.cross(y).normalized();
        let z = if z == Vec3::ZERO { Vec3::Z } else { z };
        let up = (y - z * y.dot(z)).normalized();
        let y = if up == Vec3::ZERO { z.cross(Vec3::X).normalized() } else { up };
        let (yaw, pitch, roll) = Frame { origin, x: y.cross(z), y, z }.euler_deg();
        let placement = Placement { origin, yaw, pitch, roll, radius: 0.0 };
        let frame = placement.frame();
        let local = |p: Vec3| {
            let d = p - frame.origin;
            v3(d.dot(frame.x), d.dot(frame.y), d.dot(frame.z))
        };
        let form = Form {
            places: places.into_iter().map(local).collect(),
            flat: mesh.points,
            triangles: mesh.triangles,
        };
        self.pattern_mut(id)?.placement = placement;
        self.doc.design.set_form(id, Some(form));
        Ok(())
    }

    /// Lays a piece on the one it is sewn to, or beside it, where that one is now.
    fn superimpose(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        let how = a.choice("how")?.unwrap_or("over");
        let piece = self.pattern(id)?.clone();
        let sewn = |s: &cc_core::doc::Seam, other: Id| {
            (s.a.pattern == id && s.b.pattern == other) || (s.b.pattern == id && s.a.pattern == other)
        };
        // The one it shares most seam with, unless another is named.
        let mut partners: Vec<(f32, Id)> = Vec::new();
        for s in self.doc.seams.iter().filter(|s| (s.a.pattern == id) != (s.b.pattern == id)) {
            let other = if s.a.pattern == id { s.b.pattern } else { s.a.pattern };
            let long = self.doc.seam_lengths(s).0;
            match partners.iter_mut().find(|p| p.1 == other) {
                Some(p) => p.0 += long,
                None => partners.push((long, other)),
            }
        }
        let on = match a.id("on")? {
            Some(on) if partners.iter().any(|p| p.1 == on) => on,
            Some(_) => return Err(refused("the piece is not sewn to that one")),
            None => {
                let most = partners.iter().max_by(|a, b| a.0.total_cmp(&b.0));
                most.ok_or_else(|| refused("the piece is not sewn to another: sew it first"))?.1
            }
        };
        let partner = self.pattern(on)?.clone();
        let mut pairs: Vec<(Vec2, Vec2)> = Vec::new();
        for s in self.doc.seams.iter().filter(|s| sewn(s, on)) {
            let (mine, theirs) = if s.a.pattern == id {
                ((s.a, s.span_a), (s.b, s.span_b))
            } else {
                ((s.b, s.span_b), (s.a, s.span_a))
            };
            let (Some(x), Some(y)) = (piece.line_of(mine.0.point), partner.line_of(theirs.0.point)) else {
                continue;
            };
            let (x, y) = (geom::part(&x, mine.1[0], mine.1[1]), geom::part(&y, theirs.1[0], theirs.1[1]));
            let long = geom::polyline_length(&x);
            let n = ((long / 10.0) as usize).clamp(2, 60);
            let (x, mut y) = (geom::resample(&x, n), geom::resample(&y, n));
            if !s.flip {
                y.reverse();
            }
            pairs.extend(x.into_iter().zip(y));
        }
        if pairs.len() < 2 {
            return Err(refused("the seam between the two is not on cloth"));
        }
        let outline = partner.outline();
        let own = piece.outline();
        // Turned over or not, whichever keeps the seam together with the piece on the side it is wanted.
        let score = |over: bool| {
            let (lay, off) = Lay::best(&pairs, over);
            let (mut on, mut all) = (0.0f32, 0.0f32);
            for &q in &own {
                // A little towards its middle, so that what lies edge on edge tells nothing.
                let mid = own.iter().fold(Vec2::ZERO, |s, &p| s + p) / own.len() as f32;
                let q = lay.at(q.lerp(mid, 0.3));
                on += f32::from(u8::from(geom::point_in_polygon(q, &outline)));
                all += 1.0;
            }
            let share = on / all;
            (lay, off + 200.0 * if how == "side" { share } else { 1.0 - share })
        };
        let (plain, turned) = (score(false), score(true));
        let lay = if plain.1 <= turned.1 { plain.0 } else { turned.0 };
        let thick = |p: &Pattern| self.doc.fabric(p.fabric).map_or(0.4, |f| f.thickness);
        let gap = 0.5 * (thick(&piece) + thick(&partner)) + APART;
        let lift = match how {
            "over" => gap,
            "under" => -gap,
            _ => 0.0,
        };
        self.ensure_cloth()?;
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let lie = Lie::of(cloth, &[on]).ok_or_else(|| refused("the piece it is sewn to has no cloth"))?;
        let laid = |q: Vec2| {
            let q = lay.at(q);
            let at = lie.at(q).0;
            let (x, y) = (
                lie.at(q + v2(6.0, 0.0)).0 - lie.at(q - v2(6.0, 0.0)).0,
                lie.at(q + v2(0.0, 6.0)).0 - lie.at(q - v2(0.0, 6.0)).0,
            );
            at + x.cross(y).normalized() * lift
        };
        // Worked out while the cloth is at hand; the piece then starts there.
        let places: Vec<Vec3> = self.form_mesh(&piece)?.points.into_iter().map(laid).collect();
        self.start_at(id, places)?;
        Ok(Json::obj().with("on", on.into()).with("turned", lay.over.into()))
    }

    /// The mesh a piece's starting shape is kept by.
    fn form_mesh(&self, p: &Pattern) -> Result<PatternMesh, CommandError> {
        // A laced cord bends through its holes more tightly than a piece is shaped: it is kept as finely as
        // its cloth is cut.
        let cord = self.doc.trims.lacings.iter().any(|l| l.piece == p.id);
        let step = if cord { p.particle_distance.unwrap_or(FORM).min(FORM) } else { FORM };
        let cuts: Vec<Vec<(f32, f32, usize)>> = (0..p.points.len())
            .map(|i| {
                let long = geom::polyline_length(&p.edge_polyline(i));
                vec![(0.0, 1.0, ((long / step).ceil() as usize).max(1))]
            })
            .collect();
        let plain = Pattern { inner: Vec::new(), ..p.clone() };
        mesh_pattern(&plain, step, &cuts).map_err(|e| refused(&e.to_string()))
    }

    /// The face of the cloth becomes its back, and the piece stays where it is.
    fn swap_faces(&mut self, a: &Args<'_>) -> CommandResult {
        let mut ids = a.ids("patterns", limits::MAX_PATTERNS)?;
        if ids.is_empty() {
            ids = self.doc.patterns.iter().map(|p| p.id).collect();
        }
        for &id in &ids {
            self.pattern(id)?;
        }
        // Linked pieces are turned over together: they go on being alike.
        for t in &self.doc.twins {
            if let (true, false) | (false, true) = (ids.contains(&t.a), ids.contains(&t.b)) {
                ids.push(if ids.contains(&t.a) { t.b } else { t.a });
            }
        }
        for &id in &ids {
            let p = self.pattern_mut(id)?;
            let renamed = mirror_pattern(p, true);
            let f = p.placement.frame();
            // Half a turn about its own height, and bent the other way: where it was, facing the other way.
            let (yaw, pitch, roll) = Frame { x: -f.x, z: -f.z, ..f }.euler_deg();
            p.placement = Placement { yaw, pitch, roll, radius: -p.placement.radius, ..p.placement };
            p.inner.iter_mut().for_each(|l| l.fold = 360.0 - l.fold);
            self.edges_flipped(id, true, &renamed);
            self.doc.design.redrawn(id, |q| v2(-q.x, q.y), |p| v3(-p.x, p.y, -p.z));
            for b in self.doc.design.bends.iter_mut().filter(|b| b.pattern == id) {
                b.angle = 360.0 - b.angle;
            }
        }
        for s in &mut self.doc.seams {
            if ids.contains(&s.a.pattern) && ids.contains(&s.b.pattern) {
                s.fold = 360.0 - s.fold;
            }
        }
        // A garment that hangs goes on hanging, inside out.
        self.design.turned = ids.clone();
        Ok(Json::obj().with("pieces", ids.len().into()))
    }

    /// Turns pieces over by half a turn about their own up or across, as a rigid thing about their middle;
    /// one that hangs keeps its drape, turned with it.
    fn flip(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = a.ids("patterns", limits::MAX_PATTERNS)?;
        if ids.is_empty() {
            return Err(CommandError::bad("give the pieces to turn over"));
        }
        let across = a.choice("axis")?.unwrap_or("horizontal") == "vertical";
        let hangs = self.hangs();
        for &id in &ids {
            let p = self.pattern(id)?.clone();
            let f = p.placement.frame();
            let axis = if across { f.x } else { f.y };
            // Half a turn about a unit axis through a point.
            let half = |v: Vec3| axis * (2.0 * v.dot(axis)) - v;
            let (lo, hi) = p.bounds();
            let middle = self.doc.start(&p).at((lo + hi) * 0.5);
            let (yaw, pitch, roll) =
                Frame { origin: f.origin, x: half(f.x), y: half(f.y), z: half(f.z) }.euler_deg();
            let origin = middle + half(f.origin - middle);
            self.pattern_mut(id)?.placement = Placement { origin, yaw, pitch, roll, ..p.placement };
            if !hangs {
                continue;
            }
            // The cloth as it hangs, about its own middle.
            if let Some(cloth) = self.cloth.as_mut() {
                let Some(piece) = cloth.pieces.iter().find(|q| q.pattern == id) else { continue };
                let all = piece.first_point..piece.first_point + piece.point_count;
                let at = cloth.positions_mm();
                let centre =
                    all.clone().fold(Vec3::ZERO, |s, i| s + at[i as usize]) / piece.point_count.max(1) as f32;
                cloth.put(id, |_, now| centre + half(now - centre));
                self.design.kept.push(id);
            }
        }
        Ok(Json::obj().with("pieces", ids.len().into()))
    }
}
