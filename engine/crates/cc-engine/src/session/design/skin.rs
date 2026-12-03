//! The pen on the mannequin: lines on its skin, the areas between them laid flat as sewn pieces that start
//! where they were drawn, freehand sketches made into lines, and tapes that garment lines are held on.
//!
//! Lines are kept by the body's mesh, so they go with its pose and its size. They are laid, and the areas
//! measured, on the body standing by itself; what is cut starts on the body as it stands now.

use super::super::{ray, Session};
use super::{refused, triple};
use crate::command::{Args, CommandError, CommandResult};
use cc_core::design::{Form, Place, SkinLine, Stop, Stroke, Tie, MAX_LINES, MAX_STOPS};
use cc_core::doc::{Avatar, Cutting, EdgeRef, Id, Pattern, Placement, Point, Seam};
use cc_core::json::Json;
use cc_core::math::{v3, Vec2, Vec3};
use cc_core::{fit, geom};
use cc_sim::flatten::{Area, Flat, Ground, Step, Table, Trouble};
use cc_sim::tape::{Skin, Spot};
use std::collections::BTreeMap;

/// How near (millimetres) a place has to be to a point of a line, or to a line, to be on it.
const SNAP: f32 = 7.0;
/// An end that stops this short of another line reaches it.
const REACH: f32 = 6.0;
/// How far the outline of a piece may be from the rim of its area.
const TRUE: f32 = 0.6;
/// How far apart (millimetres) the points of the two halves of a body laid flat may be to be linked.
const LIKE: f32 = 8.0;
/// Room between the skin and cloth that starts on it, besides what it is kept off.
const OFF: f32 = 2.5;

pub const DETAIL: &[&str] = &["detailed", "rough"];

/// The way of a line over the skin: its spans, if it could be laid.
type Course = Option<Vec<Vec<Step>>>;

#[derive(Default)]
pub(super) struct Cache {
    body: Option<(Avatar, Ground)>,
    courses: Vec<(SkinLine, Course)>,
    cut: Option<(Vec<SkinLine>, Cut)>,
}

/// The skin cut along the lines, and the areas between them.
#[derive(Clone)]
struct Cut {
    table: Table,
    areas: Vec<Area>,
}

fn spot_of(p: Place) -> Spot {
    Spot { triangle: p.triangle, weights: p.weights }
}

fn path_json(path: &[Vec3]) -> Json {
    Json::Arr(path.iter().flat_map(|p| [Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)]).collect())
}

fn length(course: &Course) -> f32 {
    course.iter().flatten().flatten().map(|s| s.from.distance(s.to)).sum()
}

impl Session {
    pub(super) fn edit_skin(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "skin.draw" => self.skin_draw(a),
            "skin.ring" => self.skin_ring(a),
            "skin.update" => self.skin_update(a),
            "skin.delete" => self.skin_delete(a),
            "skin.add-point" => self.skin_add_point(a),
            "skin.move-point" => self.skin_move_point(a),
            "skin.delete-point" => self.skin_delete_point(a),
            "skin.erase" => self.skin_erase(a),
            "skin.convert" => self.skin_convert(a),
            "skin.flatten" => self.skin_flatten(a),
            "skin.tie" => self.skin_tie(a),
            "skin.untie" => self.skin_untie(a),
            _ => return None,
        })
    }

    pub(super) fn query_skin(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "skin.list" => self.skin_list(),
            "skin.pick" => self.skin_pick(a),
            "skin.preview" => self.skin_preview(a),
            "skin.areas" => self.skin_areas(),
            "skin.centre" => self.skin_centre(),
            _ => return None,
        })
    }

    // ---- the skin ----------------------------------------------------------------------------

    /// The body standing by itself, to walk on.
    fn ground(&mut self) -> &Ground {
        let avatar = self.doc.avatar.clone();
        if !self.design.skin.body.as_ref().is_some_and(|b| b.0.same_body(&avatar)) {
            let ground = Ground::new(Skin::of_body(&self.ensure_shape().standing.surface));
            self.design.skin = Cache { body: Some((avatar, ground)), ..Cache::default() };
        }
        &self.design.skin.body.as_ref().expect("it was just made").1
    }

    fn course_of(&mut self, line: &SkinLine) -> Course {
        self.ground();
        let cache = &mut self.design.skin;
        if let Some(c) = cache.courses.iter().find(|c| c.0.stops == line.stops && c.0.closed == line.closed) {
            return c.1.clone();
        }
        let ground = &cache.body.as_ref()?.1;
        let stops: Vec<(Spot, bool)> = line.stops.iter().map(|s| (spot_of(s.at), s.curve)).collect();
        let course = ground.course(&stops, line.closed);
        if cache.courses.len() > 400 {
            cache.courses.clear();
        }
        cache.courses.push((line.clone(), course.clone()));
        course
    }

    /// Places of the standing body where the skin is now, a little off it.
    fn on_posed(&mut self, steps: &[Step], lift: f32) -> Vec<Vec3> {
        let spots: Vec<Spot> = {
            let skin = &self.ground().skin;
            let spot = |t: u32, p: Vec3| skin.spot(t as usize, p);
            let first = steps.first().map(|s| spot(s.triangle, s.from));
            first.into_iter().chain(steps.iter().map(|s| spot(s.triangle, s.to))).collect()
        };
        let mesh = &self.ensure_shape().mesh;
        spots
            .into_iter()
            .filter_map(|s| {
                let t = mesh.triangles.get(s.triangle as usize)?;
                Some((0..3).fold(Vec3::ZERO, |p, c| {
                    let i = t[c] as usize;
                    p + (mesh.positions[i] + mesh.normals[i] * lift) * s.weights[c]
                }))
            })
            .collect()
    }

    fn path_of(&mut self, line: &SkinLine, lift: f32) -> Vec<Vec3> {
        let steps: Vec<Step> = self.course_of(line).into_iter().flatten().flatten().collect();
        self.on_posed(&steps, lift)
    }

    /// The lines of the skin as they are drawn in the room.
    pub(in crate::session) fn skin_lines(&mut self) -> Vec<(&'static str, Vec<Vec3>)> {
        if self.doc.design.lines.is_empty() || !self.doc.avatar.visible {
            return Vec::new();
        }
        let lines = self.doc.design.lines.clone();
        let mut out = vec![
            ("skin", Vec::new()),
            ("skin-straight", Vec::new()),
            ("tape", Vec::new()),
            ("sketch", Vec::new()),
        ];
        for l in &lines {
            let slot = match l.kind {
                Stroke::Pen => usize::from(l.straight),
                Stroke::Tape => 2,
                Stroke::Sketch => 3,
            };
            let path = self.path_of(l, 1.0);
            out[slot].1.extend(path.windows(2).flat_map(|w| [w[0], w[1]]));
        }
        out.retain(|o| !o.1.is_empty());
        out
    }

    /// The skin nearest to a place, on a line's point or on a line if it is as good as there.
    fn skin_place(&mut self, p: Vec3, snap: bool) -> Result<Place, CommandError> {
        let skin = Skin::of_body(&self.ensure_shape().mesh);
        let mut spot = skin.nearest(p).ok_or_else(|| refused("there is no mannequin to draw on"))?;
        if snap {
            let lines = self.doc.design.lines.clone();
            let near = lines
                .iter()
                .filter(|l| l.kind == Stroke::Pen)
                .flat_map(|l| &l.stops)
                .filter_map(|s| Some((skin.at(spot_of(s.at))?.distance(p), s.at)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, at)) = near.filter(|n| n.0 < SNAP) {
                return Ok(at);
            }
            let mut best: Option<(f32, Vec3)> = None;
            for l in lines.iter().filter(|l| l.kind == Stroke::Pen) {
                for w in self.path_of(l, 0.0).windows(2) {
                    let t =
                        ((p - w[0]).dot(w[1] - w[0]) / (w[1] - w[0]).length_sq().max(1e-9)).clamp(0.0, 1.0);
                    let q = w[0].lerp(w[1], t);
                    if q.distance(p) < best.map_or(0.7 * SNAP, |b| b.0) {
                        best = Some((q.distance(p), q));
                    }
                }
            }
            if let Some(on) = best.and_then(|b| skin.nearest(b.1)) {
                spot = on;
            }
        }
        Ok(Place { triangle: spot.triangle, weights: spot.weights })
    }

    /// The same place on the other side of the body.
    fn mirrored_place(&mut self, at: Place) -> Option<Place> {
        let skin = &self.ground().skin;
        let p = skin.at(spot_of(at))?;
        let spot = skin.nearest(v3(-p.x, p.y, p.z))?;
        Some(Place { triangle: spot.triangle, weights: spot.weights })
    }

    fn skin_room(&self, lines: usize, stops: usize) -> Result<(), CommandError> {
        if self.doc.design.lines.len() + lines > MAX_LINES || stops > MAX_STOPS {
            return Err(refused("the mannequin already has as many lines as it can hold"));
        }
        Ok(())
    }

    /// Marks which body the lines are on.
    fn lines_here(&mut self) {
        self.doc.design.mesh = self.doc.avatar.custom.as_ref().map_or(0, |m| m.triangles.len() as u32);
    }

    fn add_skin_line(&mut self, line: SkinLine) -> Result<Id, CommandError> {
        self.skin_room(1, line.stops.len())?;
        if length(&self.course_of(&line)) < 2.0 {
            return Err(refused(
                "the line is too short, or its points are on parts of the body that do not touch",
            ));
        }
        self.lines_here();
        let id = line.id;
        self.doc.design.lines.push(line);
        Ok(id)
    }

    fn line_name(&self, kind: Stroke) -> String {
        let word = self.language.name(match kind {
            Stroke::Pen => "Line",
            Stroke::Tape => "Tape",
            Stroke::Sketch => "Sketch",
        });
        let taken = |n: &String| self.doc.design.lines.iter().any(|l| l.name == *n);
        (1..).map(|k| format!("{word} {k}")).find(|n| !taken(n)).expect("there are more numbers than lines")
    }

    // ---- drawing -----------------------------------------------------------------------------

    fn line_asked(&mut self, a: &Args<'_>) -> Result<SkinLine, CommandError> {
        let places = a.places("places", MAX_STOPS)?;
        let curves = a.ids("curves", MAX_STOPS)?;
        let kind = a.choice("kind")?.and_then(Stroke::from_key).unwrap_or(Stroke::Pen);
        let mut closed = a.flag("closed")?.unwrap_or(false);
        let mut stops = Vec::new();
        for (k, p) in places.iter().enumerate() {
            let at = self.skin_place(*p, kind == Stroke::Pen)?;
            stops.push(Stop { id: 0, at, curve: curves.contains(&(k as u32)) });
        }
        stops.dedup_by(|a, b| a.at == b.at);
        // Back on its first point it is closed.
        if stops.len() > 3 && stops[0].at == stops[stops.len() - 1].at {
            stops.pop();
            closed = true;
        }
        if stops.len() < if closed { 3 } else { 2 } {
            return Err(CommandError::bad("a line takes two places at least, and a shape three"));
        }
        let straight = a.flag("straight")?.unwrap_or(false);
        Ok(SkinLine { id: 0, name: String::new(), kind, stops, closed, straight, length: true })
    }

    fn numbered(&mut self, mut line: SkinLine) -> SkinLine {
        line.id = self.doc.new_id();
        for s in &mut line.stops {
            s.id = self.doc.new_id();
        }
        line.name = self.line_name(line.kind);
        line
    }

    fn mirrored_line(&mut self, line: &SkinLine) -> Option<SkinLine> {
        let mut stops = Vec::with_capacity(line.stops.len());
        for s in &line.stops {
            stops.push(Stop { at: self.mirrored_place(s.at)?, ..*s });
        }
        // A line down the middle is its own other side.
        let skin = &self.ground().skin;
        let apart = line
            .stops
            .iter()
            .zip(&stops)
            .filter_map(|(a, b)| Some(skin.at(spot_of(a.at))?.distance(skin.at(spot_of(b.at))?)));
        let far = apart.fold(0.0, f32::max);
        (far > 6.0).then(|| SkinLine { stops, ..line.clone() })
    }

    fn skin_draw(&mut self, a: &Args<'_>) -> CommandResult {
        let line = self.line_asked(a)?;
        let both = a.flag("symmetric")?.unwrap_or(false);
        let mut line = line;
        if both {
            // What is drawn up to the middle ends on it, so that the two halves meet.
            for s in &mut line.stops {
                let skin = &self.ground().skin;
                let Some(p) = skin.at(spot_of(s.at)).filter(|p| p.x.abs() < SNAP && p.x != 0.0) else {
                    continue;
                };
                if let Some(on) = skin.nearest(v3(0.0, p.y, p.z)) {
                    s.at = Place { triangle: on.triangle, weights: on.weights };
                }
            }
        }
        let line = self.numbered(line);
        let mut made = vec![self.add_skin_line(line.clone())?.into()];
        if both {
            if let Some(other) = self.mirrored_line(&line) {
                let other = self.numbered(other);
                made.push(self.add_skin_line(other)?.into());
            }
        }
        Ok(Json::obj().with("lines", Json::Arr(made)).with("length", length(&self.course_of(&line)).into()))
    }

    /// A line all round a part of the body, where a plane cuts it.
    fn skin_ring(&mut self, a: &Args<'_>) -> CommandResult {
        const R: f32 = 10_000.0;
        let n = |name| a.need_number(name, -R, R);
        let at = v3(n("x")?, n("y")?, n("z")?);
        let way = match (a.number("to_x", -R, R)?, a.number("to_y", -R, R)?, a.number("to_z", -R, R)?) {
            (Some(x), Some(y), Some(z)) => v3(x, y, z) - at,
            _ => Vec3::ZERO,
        };
        let kind = a.choice("kind")?.and_then(Stroke::from_key).unwrap_or(Stroke::Tape);
        // On the body as it stands, as the person sees it.
        let skin = Skin::of_body(&self.ensure_shape().mesh);
        let spot = skin.nearest(at).ok_or_else(|| refused("there is no mannequin to draw on"))?;
        let on = skin.at(spot).expect("it was just found");
        let facing = skin.normal(spot);
        let across = if way.length() > 1.0 { way } else { Vec3::Y.cross(facing) };
        let normal = across.cross(facing).normalized();
        if normal == Vec3::ZERO {
            return Err(refused("the second place gives no direction along the skin"));
        }
        let ring = skin
            .ring(on, normal)
            .filter(|r| r.closed)
            .ok_or_else(|| refused("a tape there does not go round: take another place or direction"))?;
        let mut path = ring.points.clone();
        path.push(path[0]);
        let total = ring.length();
        let count = ((total / 45.0).round() as usize).clamp(8, 60);
        let mut stops = Vec::new();
        for k in 0..count {
            let p = along(&path, total * k as f32 / count as f32);
            let s = skin.nearest(p).ok_or_else(|| refused("there is no mannequin to draw on"))?;
            stops.push(Stop { id: 0, at: Place { triangle: s.triangle, weights: s.weights }, curve: true });
        }
        let line =
            SkinLine { id: 0, name: String::new(), kind, stops, closed: true, straight: false, length: true };
        let line = self.numbered(line);
        let id = self.add_skin_line(line.clone())?;
        Ok(Json::obj().with("line", id.into()).with("length", length(&self.course_of(&line)).into()))
    }

    // ---- changing ----------------------------------------------------------------------------

    fn skin_line_mut(&mut self, id: Id) -> Result<&mut SkinLine, CommandError> {
        let found = self.doc.design.lines.iter_mut().find(|l| l.id == id);
        found.ok_or_else(|| CommandError::not_found("line of the mannequin", id))
    }

    fn stop_at(&self, id: Id) -> Result<(usize, usize), CommandError> {
        let lines = self.doc.design.lines.iter().enumerate();
        let mut found = lines.filter_map(|(k, l)| Some((k, l.stops.iter().position(|s| s.id == id)?)));
        found.next().ok_or_else(|| CommandError::not_found("point of the mannequin", id))
    }

    fn skin_update(&mut self, a: &Args<'_>) -> CommandResult {
        let name = a.text("name")?.map(cc_core::project::clean_name);
        let kind = a.choice("kind")?.and_then(Stroke::from_key);
        let (straight, shown) = (a.flag("straight")?, a.flag("length")?);
        let curves = a.flag("curve")?;
        let l = self.skin_line_mut(a.need_id("line")?)?;
        l.name = name.unwrap_or_else(|| l.name.clone());
        l.kind = kind.unwrap_or(l.kind);
        l.straight = straight.unwrap_or(l.straight);
        l.length = shown.unwrap_or(l.length);
        if let Some(curve) = curves {
            l.stops.iter_mut().for_each(|s| s.curve = curve);
        }
        Ok(Json::obj())
    }

    fn skin_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = a.ids("lines", MAX_LINES)?;
        let kind = a.choice("kind")?.and_then(Stroke::from_key);
        if let Some(&id) = ids.iter().find(|id| self.doc.design.line(**id).is_none()) {
            return Err(CommandError::not_found("line of the mannequin", id));
        }
        let before = self.doc.design.lines.len();
        self.doc.design.lines.retain(|l| {
            let named = ids.is_empty() || ids.contains(&l.id);
            !(named && kind.is_none_or(|k| k == l.kind))
        });
        Ok(Json::obj().with("removed", (before - self.doc.design.lines.len()).into()))
    }

    fn given_place(a: &Args<'_>) -> Result<Vec3, CommandError> {
        let n = |name| a.need_number(name, -10_000.0, 10_000.0);
        Ok(v3(n("x")?, n("y")?, n("z")?))
    }

    fn skin_add_point(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("line")?;
        let at = Session::given_place(a)?;
        let line = self.skin_line_mut(id)?.clone();
        let course = self.course_of(&line).ok_or_else(|| refused("the line cannot be laid on this body"))?;
        let mut best = (f32::INFINITY, 0, Vec3::ZERO);
        for (k, span) in course.iter().enumerate() {
            for w in self.on_posed(span, 0.0).windows(2) {
                let t = ((at - w[0]).dot(w[1] - w[0]) / (w[1] - w[0]).length_sq().max(1e-9)).clamp(0.0, 1.0);
                let q = w[0].lerp(w[1], t);
                if q.distance(at) < best.0 {
                    best = (q.distance(at), k, q);
                }
            }
        }
        let at = self.skin_place(best.2, false)?;
        let stop = Stop { id: self.doc.new_id(), at, curve: a.flag("curve")?.unwrap_or(false) };
        self.skin_room(0, line.stops.len() + 1)?;
        self.skin_line_mut(id)?.stops.insert(best.1 + 1, stop);
        Ok(Json::obj().with("point", stop.id.into()))
    }

    fn skin_move_point(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("point")?;
        let (l, s) = self.stop_at(id)?;
        let was = self.doc.design.lines[l].stops[s].at;
        let curve = a.flag("curve")?;
        if a.has("x") || a.has("y") || a.has("z") {
            let at = self.skin_place(Session::given_place(a)?, false)?;
            // Lines that met there still do.
            for stop in self.doc.design.lines.iter_mut().flat_map(|l| &mut l.stops).filter(|s| s.at == was) {
                stop.at = at;
            }
            if a.flag("symmetric")?.unwrap_or(false) {
                let (from, to) = (self.mirrored_place(was), self.mirrored_place(at));
                self.ground();
                let skin = &self.design.skin.body.as_ref().expect("the skin was just made").1.skin;
                let near = |p: Place, q: Place| {
                    let (Some(p), Some(q)) = (skin.at(spot_of(p)), skin.at(spot_of(q))) else { return false };
                    p.distance(q) < 4.0
                };
                let others: Vec<Id> = from.map_or(Vec::new(), |from| {
                    let all = self.doc.design.lines.iter().flat_map(|l| &l.stops);
                    all.filter(|s| s.at != at && near(s.at, from)).map(|s| s.id).collect()
                });
                for stop in self.doc.design.lines.iter_mut().flat_map(|l| &mut l.stops) {
                    if let (true, Some(to)) = (others.contains(&stop.id), to) {
                        stop.at = to;
                    }
                }
            }
        }
        if let Some(curve) = curve {
            self.doc.design.lines[l].stops[s].curve = curve;
        }
        let line = self.doc.design.lines[l].clone();
        if self.course_of(&line).is_none() {
            return Err(refused("the line has no way over the skin from there"));
        }
        Ok(Json::obj())
    }

    fn skin_delete_point(&mut self, a: &Args<'_>) -> CommandResult {
        let (l, s) = self.stop_at(a.need_id("point")?)?;
        let line = &mut self.doc.design.lines[l];
        if line.stops.len() <= if line.closed { 3 } else { 2 } {
            self.doc.design.lines.remove(l);
        } else {
            line.stops.remove(s);
        }
        Ok(Json::obj())
    }

    // ---- sketches ----------------------------------------------------------------------------

    /// Rubs out the sketches inside a ball, or under it as it is seen.
    fn skin_erase(&mut self, a: &Args<'_>) -> CommandResult {
        let at = Session::given_place(a)?;
        let radius = a.number("radius", 1.0, 500.0)?.unwrap_or(15.0);
        let skin = Skin::of_body(&self.ensure_shape().mesh);
        let mut gone = 0usize;
        let mut left = Vec::new();
        for line in std::mem::take(&mut self.doc.design.lines) {
            if line.kind != Stroke::Sketch {
                left.push(line);
                continue;
            }
            let out = |s: &Stop| skin.at(spot_of(s.at)).is_none_or(|p| p.distance(at) > radius);
            let keep: Vec<bool> = line.stops.iter().map(out).collect();
            gone += keep.iter().filter(|k| !**k).count();
            if keep.iter().all(|k| *k) {
                left.push(line);
                continue;
            }
            let mut stops = line.stops.clone();
            let mut keep = keep;
            if line.closed {
                let k = keep.iter().position(|k| !*k).unwrap_or(0);
                stops.rotate_left(k);
                keep.rotate_left(k);
            }
            let mut run: Vec<Stop> = Vec::new();
            for (s, k) in stops.into_iter().zip(keep).chain([(line.stops[0], false)]) {
                if k {
                    run.push(s);
                } else if run.len() > 1 {
                    let first = !left.iter().any(|l: &SkinLine| l.id == line.id);
                    let id = if first { line.id } else { self.doc.new_id() };
                    left.push(SkinLine {
                        id,
                        stops: std::mem::take(&mut run),
                        closed: false,
                        ..line.clone()
                    });
                } else {
                    run.clear();
                }
            }
        }
        self.doc.design.lines = left;
        Ok(Json::obj().with("removed", gone.into()))
    }

    /// What sketches become: rows of places, with which of them are corners, and whether they close.
    fn sketched(&mut self, detail: &str) -> Vec<(Vec<(Vec3, bool)>, bool)> {
        let skin = Skin::of_body(&self.ensure_shape().mesh);
        let off = if detail == "rough" { 9.0 } else { 3.5 };
        let mut rows: Vec<Vec<Vec3>> = self
            .doc
            .design
            .lines
            .iter()
            .filter(|l| l.kind == Stroke::Sketch)
            .map(|l| l.stops.iter().filter_map(|s| skin.at(spot_of(s.at))).collect::<Vec<_>>())
            .filter(|r| r.len() > 1)
            .collect();
        // Strokes whose ends all but touch are one.
        let gap = if detail == "rough" { 25.0 } else { 12.0 };
        'again: loop {
            for i in 0..rows.len() {
                for j in 0..rows.len() {
                    let (a, b) = (&rows[i], &rows[j]);
                    let (end, start) = (a[a.len() - 1], b[0]);
                    let turned = b[b.len() - 1];
                    if i == j || end.distance(start).min(end.distance(turned)) > gap {
                        continue;
                    }
                    // Where a third one ends too, it is a meeting of lines and stays one.
                    let meets =
                        |r: &Vec<Vec3>| r[0].distance(end) < gap || r[r.len() - 1].distance(end) < gap;
                    if (0..rows.len()).filter(|&k| k != i && k != j).any(|k| meets(&rows[k])) {
                        continue;
                    }
                    let mut more = b.clone();
                    if turned.distance(end) < start.distance(end) {
                        more.reverse();
                    }
                    rows[i].extend(more);
                    rows.remove(j);
                    continue 'again;
                }
            }
            break;
        }
        rows.into_iter()
            .map(|row| {
                let long: f32 = row.windows(2).map(|w| w[0].distance(w[1])).sum();
                let closed = row.len() > 5 && row[0].distance(row[row.len() - 1]) < gap.max(0.03 * long);
                let even = resampled(&row, ((long / 6.0) as usize).clamp(4, 600));
                (simplified(&even, off, closed), closed)
            })
            .collect()
    }

    fn skin_convert(&mut self, a: &Args<'_>) -> CommandResult {
        let rows = self.sketched(a.choice("detail")?.unwrap_or("detailed"));
        if rows.is_empty() {
            return Err(refused("there is no sketch on the mannequin"));
        }
        if !a.flag("keep")?.unwrap_or(false) {
            self.doc.design.lines.retain(|l| l.kind != Stroke::Sketch);
        }
        let mut made = Vec::new();
        for (row, closed) in rows {
            let mut stops = Vec::new();
            for (p, corner) in &row {
                stops.push(Stop { id: 0, at: self.skin_place(*p, true)?, curve: !corner });
            }
            stops.dedup_by(|a, b| a.at == b.at);
            if closed && stops.len() > 3 && stops[0].at == stops[stops.len() - 1].at {
                stops.pop();
            }
            if stops.len() < if closed { 3 } else { 2 } {
                continue;
            }
            let line = SkinLine {
                id: 0,
                name: String::new(),
                kind: Stroke::Pen,
                stops,
                closed,
                straight: false,
                length: true,
            };
            let line = self.numbered(line);
            made.push(self.add_skin_line(line)?.into());
        }
        Ok(Json::obj().with("lines", Json::Arr(made)))
    }

    // ---- reading -----------------------------------------------------------------------------

    fn skin_list(&mut self) -> CommandResult {
        let lines = self.doc.design.lines.clone();
        let mesh = Skin::of_body(&self.ensure_shape().mesh);
        let mut out = Vec::new();
        for l in &lines {
            let course = self.course_of(l);
            let path = self.path_of(l, 1.0);
            let points = l.stops.iter().filter_map(|s| {
                let at = mesh.at(spot_of(s.at))?;
                Some(
                    Json::obj()
                        .with("point", s.id.into())
                        .with("at", triple(at))
                        .with("curve", s.curve.into()),
                )
            });
            out.push(
                Json::obj()
                    .with("line", l.id.into())
                    .with("name", Json::str(&l.name))
                    .with("kind", l.kind.key().into())
                    .with("closed", l.closed.into())
                    .with("straight", l.straight.into())
                    .with("shown", l.length.into())
                    .with("laid", course.is_some().into())
                    .with("length", length(&course).into())
                    .with("path", path_json(&path))
                    .with("points", Json::Arr(points.collect())),
            );
        }
        Ok(Json::obj().with("lines", Json::Arr(out)))
    }

    fn skin_preview(&mut self, a: &Args<'_>) -> CommandResult {
        if a.flag("sketch")?.unwrap_or(false) {
            let mut out = Vec::new();
            for (row, closed) in self.sketched(a.choice("detail")?.unwrap_or("detailed")) {
                let stops = row
                    .iter()
                    .map(|(p, corner)| Json::obj().with("at", triple(*p)).with("corner", (*corner).into()));
                let stops: Vec<Json> = stops.collect();
                let mut line = Vec::new();
                for (p, corner) in &row {
                    line.push(Stop { id: 0, at: self.skin_place(*p, false)?, curve: !corner });
                }
                let line = SkinLine {
                    id: 0,
                    name: String::new(),
                    kind: Stroke::Pen,
                    stops: line,
                    closed,
                    straight: false,
                    length: true,
                };
                out.push(
                    Json::obj()
                        .with("points", Json::Arr(stops))
                        .with("path", path_json(&self.path_of(&line, 1.5))),
                );
            }
            return Ok(Json::obj().with("paths", Json::Arr(out)));
        }
        let line = self.line_asked(a)?;
        let mut paths = vec![path_json(&self.path_of(&line, 1.0))];
        if a.flag("symmetric")?.unwrap_or(false) {
            if let Some(other) = self.mirrored_line(&line) {
                paths.push(path_json(&self.path_of(&other, 1.0)));
            }
        }
        Ok(Json::obj().with("length", length(&self.course_of(&line)).into()).with("paths", Json::Arr(paths)))
    }

    /// The middle of the body, all round.
    fn skin_centre(&mut self) -> CommandResult {
        let chains = self.ground().skin.cut(v3(0.013, 0.0, 0.0), Vec3::X);
        let longest = chains.into_iter().max_by(|a, b| a.length().total_cmp(&b.length()));
        let points = longest.map_or(Vec::new(), |c| c.points);
        let spots: Vec<Spot> = {
            let skin = &self.ground().skin;
            points.iter().step_by(2).filter_map(|p| skin.nearest(*p)).collect()
        };
        let mesh = Skin::of_body(&self.ensure_shape().mesh);
        let path: Vec<Vec3> = spots.into_iter().filter_map(|s| mesh.at(s)).collect();
        Ok(Json::obj().with("path", path_json(&path)))
    }

    fn cut_skin(&mut self) -> Result<&Cut, CommandError> {
        let lines: Vec<SkinLine> =
            self.doc.design.lines.iter().filter(|l| l.kind == Stroke::Pen).cloned().collect();
        self.ground();
        if !self.design.skin.cut.as_ref().is_some_and(|c| c.0 == lines) {
            let mut courses = Vec::new();
            for l in &lines {
                let course = self.course_of(l);
                courses
                    .push(course.ok_or_else(|| refused("a line cannot be laid on this body: take it out"))?);
            }
            let skin = &self.design.skin.body.as_ref().expect("the skin was just made").1.skin;
            let mut table = Table::new(skin, &skin.points, &skin.points);
            for (l, course) in lines.iter().zip(&courses) {
                let n = l.stops.len();
                let round: Vec<bool> = (0..course.len())
                    .map(|k| l.stops[k].curve && (l.closed || (k > 0 && k + 1 < n)))
                    .collect();
                table.cut(course, &round, l.closed, l.straight).map_err(|_| {
                    refused("the lines could not be put into the skin: move a point of the last one a little")
                })?;
            }
            table.tie_ends(REACH);
            let mut areas = table.areas();
            // The rest of the body went as the largest. What ends in the head, a hand or a foot is closed
            // off by lines round a neck, an arm or a leg, and is no area a person drew either.
            let ends = body_ends(&skin.points);
            areas.retain(|a| !ends.iter().any(|&i| table.has_corner(a, i)));
            self.design.skin.cut = Some((lines, Cut { table, areas }));
        }
        Ok(&self.design.skin.cut.as_ref().expect("it was just cut").1)
    }

    fn skin_areas(&mut self) -> CommandResult {
        let (rims, sizes): (Vec<Vec<Vec<Vec3>>>, Vec<f32>) = {
            let cut = self.cut_skin()?;
            let rims = cut.areas.iter().map(|a| cut.table.rim(a)).collect();
            (rims, cut.areas.iter().map(|a| a.size).collect())
        };
        let mut out = Vec::new();
        for (k, (rims, size)) in rims.into_iter().zip(sizes).enumerate() {
            let mut lines = Vec::new();
            for rim in &rims {
                let spots: Vec<Spot> = {
                    let skin = &self.ground().skin;
                    let step = (rim.len() / 160).max(1);
                    rim.iter().step_by(step).filter_map(|p| skin.nearest(*p)).collect()
                };
                let mesh = &self.ensure_shape().mesh;
                let path: Vec<Vec3> = spots
                    .iter()
                    .filter_map(|s| {
                        let t = mesh.triangles.get(s.triangle as usize)?;
                        Some((0..3).fold(Vec3::ZERO, |p, c| {
                            p + (mesh.positions[t[c] as usize] + mesh.normals[t[c] as usize] * 1.5)
                                * s.weights[c]
                        }))
                    })
                    .collect();
                lines.push(path_json(&path));
            }
            out.push(
                Json::obj()
                    .with("area", ((k + 1) as u32).into())
                    .with("size", size.into())
                    .with("round", (rims.len() > 1).into())
                    .with("rims", Json::Arr(lines)),
            );
        }
        Ok(Json::obj().with("areas", Json::Arr(out)))
    }

    /// What is on the mannequin under a ray: the place, the nearest point of a line and line, and the area.
    fn skin_pick(&mut self, a: &Args<'_>) -> CommandResult {
        let (origin, direction) = ray(a)?;
        let mesh = Skin::of_body(&self.ensure_shape().mesh);
        let Some((spot, hit, _)) = mesh.hit(origin, direction) else {
            return Ok(Json::obj().with("hit", false.into()));
        };
        let mut out = Json::obj()
            .with("hit", true.into())
            .with("x", hit.x.into())
            .with("y", hit.y.into())
            .with("z", hit.z.into())
            .with("normal", triple(mesh.normal(spot)));
        let lines = self.doc.design.lines.clone();
        let stops = lines.iter().flat_map(|l| l.stops.iter().map(move |s| (l, s)));
        let point = stops
            .filter_map(|(l, s)| Some((mesh.at(spot_of(s.at))?.distance(hit), l.id, s.id)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((off, line, id)) = point {
            out.set(
                "point",
                Json::obj().with("line", line.into()).with("point", id.into()).with("off", off.into()),
            );
        }
        let mut best: Option<(f32, Id)> = None;
        for l in &lines {
            for w in self.path_of(l, 0.0).windows(2) {
                let t = ((hit - w[0]).dot(w[1] - w[0]) / (w[1] - w[0]).length_sq().max(1e-9)).clamp(0.0, 1.0);
                let off = w[0].lerp(w[1], t).distance(hit);
                if best.is_none_or(|b| off < b.0) {
                    best = Some((off, l.id));
                }
            }
        }
        if let Some((off, line)) = best {
            out.set("line", Json::obj().with("line", line.into()).with("off", off.into()));
        }
        if a.flag("areas")?.unwrap_or(false) {
            let on = self.ground().skin.at(spot);
            let cut = self.cut_skin()?;
            let held = on.and_then(|on| cut.areas.iter().position(|x| cut.table.holds(x, spot, on)));
            if let Some(k) = held {
                out.set("area", ((k + 1) as u32).into());
            }
        }
        Ok(out)
    }

    // ---- laying flat -------------------------------------------------------------------------

    fn skin_flatten(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("areas", 500)?;
        let ease = a.number("ease", 0.0, 80.0)?.unwrap_or(0.0);
        let (merged, darts) = (a.flag("merged")?.unwrap_or(false), a.flag("darts")?.unwrap_or(true));
        let (sew, link) = (a.flag("sew")?.unwrap_or(true), a.flag("link")?.unwrap_or(true));
        let fabric = match a.id("fabric")? {
            Some(f) => self.doc.fabric(f).ok_or_else(|| CommandError::not_found("fabric", f))?.id,
            None => self.doc.fabrics.first().ok_or_else(|| refused("the garment has no fabric"))?.id,
        };
        let cut = self.cut_skin()?.clone();
        if cut.areas.is_empty() {
            return Err(refused("the lines on the mannequin enclose no area: close one"));
        }
        let mut numbers: Vec<usize> = chosen.iter().map(|&k| k as usize).collect();
        if numbers.is_empty() {
            numbers = (1..=cut.areas.len()).collect();
        }
        numbers.sort_unstable();
        numbers.dedup();
        if let Some(&k) = numbers.iter().find(|k| **k == 0 || **k > cut.areas.len()) {
            return Err(CommandError::not_found("area", k as u32));
        }
        // The same cuts, with where lengths are measured and where the cloth is to start.
        let gap = self.doc.sim.collision_gap + OFF;
        let mut table = cut.table;
        let standing = {
            let s = &self.ensure_shape().standing.surface;
            (0..s.positions.len()).map(|i| s.positions[i] + s.normals[i] * ease).collect::<Vec<_>>()
        };
        let posed = {
            let m = &self.ensure_shape().mesh;
            (0..m.positions.len()).map(|i| m.positions[i] + m.normals[i] * (gap + ease)).collect::<Vec<_>>()
        };
        table.dress(&self.ground().skin, &standing, &posed);
        let areas: Vec<Area> = if merged {
            let parts: Vec<&Area> = numbers.iter().map(|k| &cut.areas[k - 1]).collect();
            vec![table.join(&parts)]
        } else {
            numbers.iter().map(|k| cut.areas[k - 1].clone()).collect()
        };
        let mut flats = Vec::new();
        for flat in table.flatten(&areas, darts) {
            flats.push(flat.map_err(|e| {
                refused(match e {
                    Trouble::Round => "an area goes round the body like a sleeve: draw a line from one end of it to the other, where the seam is to be",
                    Trouble::Closed => "that is the whole body",
                    Trouble::Folded => "an area is too round to be laid flat without folding over: cut it with a line, or end a line inside it as a dart",
                    Trouble::Line => "the lines could not be put into the skin",
                })
            })?);
        }
        let mut made: Vec<(Id, Vec<Id>)> = Vec::new();
        let mut report = Vec::new();
        for (flat, area) in flats.iter().zip(&areas) {
            let (id, points) = self.piece_of(flat, fabric)?;
            let s = flat.stretch;
            report.push(
                Json::obj()
                    .with("pattern", id.into())
                    .with("size", area.size.into())
                    .with("stretchMean", (100.0 * s.mean).into())
                    .with("stretchMost", (100.0 * s.most).into())
                    .with("spareMost", (100.0 * s.spare).into())
                    .with("darts", darts_of(flat).into()),
            );
            made.push((id, points));
        }
        self.spread_on_table(&made.iter().map(|m| m.0).collect::<Vec<_>>());
        let (mut seams, mut apart) = (0usize, 0.0f32);
        if sew {
            // The two sides of a line have the same points of the skin, one backwards.
            let mut open: BTreeMap<Vec<u32>, EdgeRef> = BTreeMap::new();
            for (flat, (pattern, points)) in flats.iter().zip(&made) {
                for (edge, &point) in flat.along.iter().zip(points) {
                    let here = EdgeRef { pattern: *pattern, point };
                    let back: Vec<u32> = edge.iter().rev().copied().collect();
                    let Some(other) = open.remove(&back) else {
                        open.insert(edge.clone(), here);
                        continue;
                    };
                    let id = self.doc.new_id();
                    let lengths = (self.doc.edge_length(here), self.doc.edge_length(other));
                    apart = apart.max((lengths.0.unwrap_or(0.0) - lengths.1.unwrap_or(0.0)).abs());
                    self.doc.seams.push(Seam::whole(id, other, here, false));
                    seams += 1;
                }
            }
        }
        let mut linked = 0usize;
        if link {
            for i in 0..made.len() {
                for j in i + 1..made.len() {
                    let taken = |id: Id| self.doc.twins.iter().any(|t| t.other(id).is_some());
                    let (x, y) = (made[i].0, made[j].0);
                    if taken(x) || taken(y) || !self.faces_itself(x, y) {
                        continue;
                    }
                    // A link is only of pieces that are truly alike; what it changes is taken back if not.
                    let before = self.doc.clone();
                    // A body is not quite symmetric: halves a few millimetres unlike are made alike.
                    match self.link_near(x, y, true, true, LIKE) {
                        Ok(_) => linked += 1,
                        Err(_) => self.doc = before,
                    }
                }
            }
        }
        Ok(Json::obj()
            .with("patterns", Json::Arr(report))
            .with("seams", seams.into())
            .with("seamsApart", apart.into())
            .with("linked", linked.into()))
    }

    /// Whether two pieces start on the two sides of the body, each where the other's image is.
    fn faces_itself(&self, a: Id, b: Id) -> bool {
        let at = |id: Id| self.doc.pattern(id).map_or(Vec3::ZERO, |p| p.placement.origin);
        let (p, q) = (at(a), at(b));
        v3(-p.x, p.y, p.z).distance(q) < 12.0
    }

    /// A piece with the outline of a flat area, starting on the body.
    fn piece_of(&mut self, flat: &Flat, fabric: Id) -> Result<(Id, Vec<Id>), CommandError> {
        let (lo, hi) = geom::bounds(&flat.points);
        let centre = (lo + hi) * 0.5;
        let at = |i: u32| flat.points[i as usize] - centre;
        let mut points = Vec::new();
        for (edge, &straight) in flat.edges.iter().zip(&flat.straight) {
            let row: Vec<Vec2> = edge.iter().map(|&i| at(i)).collect();
            let curve = if straight { Vec::new() } else { fit::curve(&row, TRUE, 12) };
            points.push(Point { id: self.doc.new_id(), p: row[0], bezier: !curve.is_empty(), curve });
        }
        let ids: Vec<Id> = points.iter().map(|p| p.id).collect();
        // Where it is and which way it faces, for its name.
        let (mut z, mut mid, mut all) = (Vec3::ZERO, Vec3::ZERO, 0.0f32);
        for t in &flat.triangles {
            let [p, q, r] = t.map(|i| flat.places[i as usize]);
            let n = (q - p).cross(r - p);
            z += n;
            mid += (p + q + r) * (n.length() / 3.0);
            all += n.length();
        }
        let (z, origin) = (z.normalized(), mid / all.max(1e-6));
        let id = self.doc.new_id();
        let side = if origin.x > 40.0 {
            " left"
        } else if origin.x < -40.0 {
            " right"
        } else {
            ""
        };
        let face = match (z.z, side) {
            (f, _) if f > 0.35 => "Front",
            (f, _) if f < -0.35 => "Back",
            (_, "") => "Area",
            _ => "Side",
        };
        let name = self.language.name(&format!("{face}{side}")).to_string();
        let name =
            if self.doc.patterns.iter().any(|p| p.name == name) { self.next_name(&name) } else { name };
        let mut piece = Pattern {
            id,
            name,
            points,
            position: Vec2::ZERO,
            rotation: 0.0,
            fabric,
            placement: Placement::default(),
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: Cutting::default(),
            inner: Vec::new(),
        };
        if let Some(problem) = piece.problems().into_iter().next() {
            return Err(refused(&format!(
                "an area cannot be laid flat as one piece ({problem}): cut it with a line"
            )));
        }
        for chain in &flat.inside {
            let row: Vec<Vec2> = chain.iter().map(|&i| at(i)).collect();
            if row.len() < 2 || geom::polyline_length(&row) < 2.0 {
                continue;
            }
            let curve = fit::curve(&row, TRUE, 8);
            let bezier = !curve.is_empty();
            let first = Point { id: self.doc.new_id(), p: row[0], curve, bezier };
            let last =
                Point { id: self.doc.new_id(), p: row[row.len() - 1], curve: Vec::new(), bezier: false };
            let mut line = cc_core::doc::Inner::new(self.doc.new_id(), vec![first, last], false);
            line.guide = true;
            piece.inner.push(line);
        }
        // The shape it starts in, by fewer points than the skin has.
        let whole = Form {
            flat: flat.points.iter().map(|&p| p - centre).collect(),
            places: flat.places.clone(),
            triangles: flat.triangles.clone(),
        };
        if self.doc.patterns.len() >= cc_core::doc::limits::MAX_PATTERNS {
            return Err(refused("the garment already has as many patterns as it can hold"));
        }
        self.doc.patterns.push(piece);
        self.start_in(id, &|q| whole.at(q))?;
        Ok((id, ids))
    }

    /// Lays new pieces on the table as they are on the body: what is in front as seen from the front, and
    /// to its right what is behind, as seen from behind.
    fn spread_on_table(&mut self, pieces: &[Id]) {
        let start = self.doc.patterns.iter().filter(|p| !pieces.contains(&p.id));
        let start = start.map(|p| p.position.x + p.bounds().1.x + 80.0).fold(0.0f32, f32::max);
        let mut placed: Vec<(Vec2, Vec2)> = Vec::new();
        let mut order: Vec<(bool, Id)> = pieces
            .iter()
            .filter_map(|&id| Some((self.doc.pattern(id)?.placement.frame().z.z < -0.2, id)))
            .collect();
        order.sort_by_key(|o| o.0);
        let mut edge = start;
        let mut behind = false;
        for (back, id) in order {
            if back && !behind {
                edge = placed.iter().map(|b| b.1.x + 80.0).fold(start, f32::max);
                behind = true;
            }
            let Some(p) = self.doc.patterns.iter().find(|p| p.id == id) else { continue };
            let (lo, hi) = p.bounds();
            let at = p.placement.origin;
            let mut spot = Vec2 { x: if back { -at.x } else { at.x }, y: at.y - 1000.0 };
            // A little apart, so that neighbours do not touch; then to the right until nothing is under it.
            spot.x = edge + 350.0 + spot.x * 1.2;
            spot.x = spot.x.max(edge - lo.x);
            let over = |s: Vec2, b: &(Vec2, Vec2)| {
                s.x + lo.x < b.1.x + 15.0
                    && b.0.x < s.x + hi.x + 15.0
                    && s.y + lo.y < b.1.y + 15.0
                    && b.0.y < s.y + hi.y + 15.0
            };
            while let Some(b) = placed.iter().find(|b| over(spot, b)) {
                spot.x = b.1.x + 15.5 - lo.x;
            }
            placed.push((spot + lo, spot + hi));
            if let Some(p) = self.doc.pattern_mut(id) {
                p.position = spot;
            }
        }
    }

    // ---- tapes -------------------------------------------------------------------------------

    fn skin_tie(&mut self, a: &Args<'_>) -> CommandResult {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        let tape = a.need_id("tape")?;
        self.pattern(edge.pattern)?
            .edge_slot(edge.point)
            .ok_or_else(|| CommandError::not_found("point", edge.point))?;
        let line = self.doc.design.line(tape).ok_or_else(|| CommandError::not_found("tape", tape))?;
        if line.kind != Stroke::Tape {
            return Err(refused("that line is not a tape: make it one first"));
        }
        self.doc.design.ties.retain(|t| t.edge != edge);
        let id = self.doc.new_id();
        self.doc.design.ties.push(Tie { id, edge, tape });
        Ok(Json::obj().with("tie", id.into()))
    }

    fn skin_untie(&mut self, a: &Args<'_>) -> CommandResult {
        let (tie, tape) = (a.id("tie")?, a.id("tape")?);
        let edge = a.id("pattern")?.zip(a.id("point")?);
        let before = self.doc.design.ties.len();
        self.doc.design.ties.retain(|t| {
            !(tie == Some(t.id) || tape == Some(t.tape) || edge == Some((t.edge.pattern, t.edge.point)))
        });
        match before - self.doc.design.ties.len() {
            0 => Err(refused("nothing is tied there")),
            n => Ok(Json::obj().with("removed", n.into())),
        }
    }

    /// Holds the garment lines that are tied on their tapes, where the body has these now.
    pub(in crate::session) fn hold_ties(&mut self) {
        if self.doc.design.ties.is_empty() || self.cloth.is_none() {
            return;
        }
        let mut held: Vec<(u32, Vec3)> = Vec::new();
        for tie in self.doc.design.ties.clone() {
            let Some(line) = self.doc.design.line(tie.tape).cloned() else { continue };
            let gap = self.doc.sim.collision_gap + 0.5;
            let mut tape = self.path_of(&line, gap);
            let closed = line.closed && tape.len() > 2;
            if closed {
                tape.push(tape[0]);
            }
            let worn = self.doc.as_worn();
            let edge = worn.pattern(tie.edge.pattern).and_then(|p| p.line_of(tie.edge.point));
            let (Some(edge), Some(cloth)) = (edge, self.cloth.as_ref()) else { continue };
            let Some(piece) = cloth.pieces.iter().find(|p| p.pattern == tie.edge.pattern) else { continue };
            let on: Vec<(u32, f32)> = (piece.first_point..piece.first_point + piece.point_count)
                .filter_map(|i| {
                    let (off, share) = geom::distance_to_polyline(cloth.flat[i as usize], &edge);
                    (off < 0.4).then_some((i, share))
                })
                .collect();
            let long = geom::polyline_length(&edge);
            let total: f32 = tape.windows(2).map(|w| w[0].distance(w[1])).sum();
            if on.is_empty() || total < 1.0 {
                continue;
            }
            // As long as it is, wherever along the tape it has least to move, either way round.
            let scale = if closed { 1.0 } else { (total / long.max(1.0)).min(1.0) };
            let slack = if closed { total } else { (total - long * scale).max(0.0) };
            let pos = cloth.positions_mm();
            let place = |start: f32, back: bool, share: f32| {
                let s = start + if back { 1.0 - share } else { share } * long * scale;
                along(&tape, if closed { s % total } else { s })
            };
            let far = |start: f32, back: bool| -> f32 {
                let some = on.iter().step_by((on.len() / 12).max(1));
                some.map(|&(i, share)| place(start, back, share).distance(pos[i as usize]).powi(2)).sum()
            };
            let tries = (slack / 6.0).ceil().clamp(1.0, 400.0) as usize;
            let best = (0..=tries)
                .flat_map(|k| [false, true].map(|back| (slack * k as f32 / tries as f32, back)))
                .min_by(|a, b| far(a.0, a.1).total_cmp(&far(b.0, b.1)));
            let Some((start, back)) = best else { continue };
            held.extend(on.iter().map(|&(i, share)| (i, place(start, back, share))));
        }
        if let Some(cloth) = self.cloth.as_mut() {
            cloth.hold(&held);
        }
    }
}

/// The corners of the body that are furthest up, out to each side and down on each side: the top of the
/// head, the hands and the feet.
fn body_ends(points: &[Vec3]) -> Vec<u32> {
    let most = |key: &dyn Fn(Vec3) -> f32, keep: &dyn Fn(Vec3) -> bool| {
        let all = points.iter().enumerate().filter(|(_, p)| keep(**p));
        all.max_by(|a, b| key(*a.1).total_cmp(&key(*b.1))).map(|(i, _)| i as u32)
    };
    let any = |_: Vec3| true;
    let ends = [
        most(&|p| p.y, &any),
        most(&|p| p.x, &any),
        most(&|p| -p.x, &any),
        most(&|p| -p.y, &|p| p.x >= 0.0),
        most(&|p| -p.y, &|p| p.x < 0.0),
    ];
    ends.into_iter().flatten().collect()
}

fn darts_of(flat: &Flat) -> u32 {
    let twice = |e: &Vec<u32>| flat.along.iter().any(|f| f.len() == e.len() && f.iter().rev().eq(e.iter()));
    (flat.along.iter().filter(|e| twice(e)).count() / 2) as u32
}

/// The place this far along a path.
fn along(path: &[Vec3], at: f32) -> Vec3 {
    let mut left = at;
    for w in path.windows(2) {
        let long = w[0].distance(w[1]);
        if left <= long && long > 0.0 {
            return w[0].lerp(w[1], (left / long).max(0.0));
        }
        left -= long;
    }
    path.last().copied().unwrap_or(Vec3::ZERO)
}

fn resampled(row: &[Vec3], parts: usize) -> Vec<Vec3> {
    let total: f32 = row.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut out: Vec<Vec3> = (0..=parts).map(|k| along(row, total * k as f32 / parts as f32)).collect();
    // The hand trembles: each point half way to the middle of its neighbours, twice.
    for _ in 0..2 {
        let was = out.clone();
        for k in 1..out.len() - 1 {
            out[k] = was[k] * 0.5 + (was[k - 1] + was[k + 1]) * 0.25;
        }
    }
    out
}

/// A drawn row as few points that a line through them keeps within `off` of it, and which are corners:
/// where the direction turns by more than 45 degrees within a thumb's width.
fn simplified(row: &[Vec3], off: f32, closed: bool) -> Vec<(Vec3, bool)> {
    let n = row.len();
    let reach = 3usize;
    let turn = |k: usize| {
        if !closed && (k < reach || k + reach >= n) {
            return 0.0;
        }
        let m = if closed { n - 1 } else { n };
        let (a, b) = (row[(k + m - reach) % m], row[(k + reach) % m]);
        (row[k] - a).normalized().dot((b - row[k]).normalized()).clamp(-1.0, 1.0).acos().to_degrees()
    };
    let last = if closed { n - 1 } else { n };
    let turns: Vec<f32> = (0..last).map(turn).collect();
    let is_corner = |k: usize| {
        let near =
            |d: isize| turns.get((k as isize + d).rem_euclid(last as isize) as usize).copied().unwrap_or(0.0);
        let most = (-3..=3).map(near).fold(0.0, f32::max);
        turns[k] > 45.0 && turns[k] >= most && (1..=3).all(|d| near(-d) < turns[k])
    };
    let mut corners: Vec<usize> = (0..last).filter(|&k| is_corner(k)).collect();
    if closed {
        if corners.is_empty() {
            corners.push(0);
        }
        // Round from the first corner back to it.
        let first = corners[0];
        let mut ring: Vec<Vec3> = row[..last].to_vec();
        ring.rotate_left(first);
        ring.push(ring[0]);
        let any = turns[first] > 45.0;
        let mut out = Vec::new();
        let mut from = 0;
        let marks: Vec<usize> = corners[1..].iter().map(|c| c - first).chain([ring.len() - 1]).collect();
        for to in marks {
            bends(&ring, from, to, off, &mut out, any || from != 0);
            from = to;
        }
        return out;
    }
    corners.retain(|k| *k != 0);
    let mut out = Vec::new();
    let mut from = 0;
    for to in corners.into_iter().chain([n - 1]) {
        bends(row, from, to, off, &mut out, true);
        from = to;
    }
    out.push((row[n - 1], true));
    out
}

/// The first point of a stretch and as many between it and the last as a smooth line needs.
fn bends(row: &[Vec3], from: usize, to: usize, off: f32, out: &mut Vec<(Vec3, bool)>, corner: bool) {
    out.push((row[from], corner));
    let part = &row[from..=to];
    let long: f32 = part.windows(2).map(|w| w[0].distance(w[1])).sum();
    let flat = |count: usize| -> Vec<Vec3> {
        (0..=count).map(|k| along(part, long * k as f32 / count as f32)).collect()
    };
    // One point more at a time, until what passes through them keeps close.
    for count in 1..=24usize {
        let stops = flat(count);
        let mut line = Vec::new();
        for k in 0..count {
            let before = if k == 0 { stops[0] * 2.0 - stops[1] } else { stops[k - 1] };
            let after = if k + 2 > count { stops[count] * 2.0 - stops[count - 1] } else { stops[k + 2] };
            for i in 0..8 {
                let t = i as f32 / 8.0;
                let (t2, t3) = (t * t, t * t * t);
                let (b, c) = (stops[k], stops[k + 1]);
                let q = b * 2.0
                    + (c - before) * t
                    + (before * 2.0 - b * 5.0 + c * 4.0 - after) * t2
                    + (b * 3.0 - before - c * 3.0 + after) * t3;
                line.push(q * 0.5);
            }
        }
        line.push(stops[count]);
        let near = |p: &Vec3| line.iter().map(|q| q.distance(*p)).fold(f32::INFINITY, f32::min);
        // The line's own points are a few millimetres apart: what is between them counts as on it.
        let step = long / (8 * count) as f32;
        let worst = part.iter().map(near).fold(0.0, f32::max);
        if worst <= off.max(0.55 * step) && (count > 1 || worst <= off) || count == 24 {
            out.extend(stops[1..count].iter().map(|&p| (p, false)));
            return;
        }
    }
}
