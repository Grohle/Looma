//! What is designed in three dimensions and on the table besides the pieces: lines drawn on the mannequin,
//! the shape pieces start in round it, the folds they start with, garment lines tied to tapes of the body,
//! shapes drafted on the table that belong to no piece, and which pieces were drafted from measurements.
//!
//! Everything names its piece by id; `Document::settle` runs after every edit and drops what hangs from
//! something gone.

use crate::doc::{limits, words, Document, EdgeRef, Id, Pattern, Placement, Point};
use crate::geom;
use crate::json::Json;
use crate::math::{Vec2, Vec3};
use crate::project::{clean_name, damaged, points_json, read_points, Obj, ProjectError};
use std::collections::BTreeSet;
use std::sync::Arc;

pub const MAX_LINES: usize = 2_000;
pub const MAX_STOPS: usize = 4_000;
/// Points and triangles of one starting shape.
pub const MAX_FORM: usize = 20_000;
pub const MAX_BENDS: usize = 5_000;
/// Folds a piece starts with, one on another.
pub const MAX_DEEP: usize = 5;
pub const MAX_DRAFTS: usize = 5_000;
pub const MAX_BLOCKS: usize = 500;

words!(
    /// What a line on the mannequin is: the outline of pieces, a sketch to be made into one, or a tape that
    /// garment lines are tied to.
    Stroke { Pen = "pen", Sketch = "sketch", Tape = "tape" }
);

/// A place on the mannequin's skin, by its mesh: it stays there whatever the pose and the size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub triangle: u32,
    pub weights: [f32; 3],
}

/// A point of a line on the mannequin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub id: Id,
    pub at: Place,
    /// The line turns round there instead of at a corner.
    pub curve: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkinLine {
    pub id: Id,
    pub name: String,
    pub kind: Stroke,
    pub stops: Vec<Stop>,
    pub closed: bool,
    /// Laid flat, it comes out straight.
    pub straight: bool,
    /// Its length is shown.
    pub length: bool,
}

/// The shape a piece starts in, when it is not flat or bent round a cylinder: places for points of it,
/// joined by triangles, in the frame of its placement.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub flat: Vec<Vec2>,
    pub places: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

impl Form {
    /// Where a point of the piece is; outside the triangles, where the nearest of them goes on to.
    pub fn at(&self, q: Vec2) -> Vec3 {
        let mut best = (f32::INFINITY, [0u32; 3], [1.0f32, 0.0, 0.0]);
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| self.flat[i as usize]);
            let all = (b - a).cross(c - a);
            if all.abs() < 1e-4 {
                continue;
            }
            let w = [(b - q).cross(c - q) / all, (c - q).cross(a - q) / all, (a - q).cross(b - q) / all];
            let out = if w.iter().all(|w| *w >= -1e-5) {
                0.0
            } else {
                let side = |p: Vec2, r: Vec2| geom::closest_on_segment(q, p, r).0.distance(q);
                side(a, b).min(side(b, c)).min(side(c, a))
            };
            if out < best.0 {
                best = (out, *t, w);
                if out == 0.0 {
                    break;
                }
            }
        }
        (0..3).fold(Vec3::ZERO, |p, c| {
            p + self.places.get(best.1[c] as usize).copied().unwrap_or(Vec3::ZERO) * best.2[c]
        })
    }
}

/// A fold a piece starts with, about a line inside it or about an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    pub pattern: Id,
    /// The line inside, by its id, or the edge of the outline, by the point it starts at.
    pub along: Id,
    /// What lies to the left of the line, the way it runs, is what turns.
    pub left: bool,
    /// As the fold of a line: at the back of the cloth, 180 is flat.
    pub angle: f32,
}

/// A line of the garment held on a tape of the mannequin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tie {
    pub id: Id,
    pub edge: EdgeRef,
    pub tape: Id,
}

/// A shape on the table that belongs to no piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub id: Id,
    pub name: String,
    /// On the table.
    pub points: Vec<Point>,
    pub closed: bool,
}

impl Draft {
    pub fn edge_count(&self) -> usize {
        if self.closed {
            self.points.len()
        } else {
            self.points.len().saturating_sub(1)
        }
    }
}

/// Pieces drafted from measurements, with what they were drafted to.
#[derive(Clone, Debug, PartialEq)]
pub struct Drafted {
    pub id: Id,
    /// The key of the block.
    pub block: String,
    /// Measurements in millimetres and options, by key.
    pub values: Vec<(String, f32)>,
    pub patterns: Vec<Id>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Design {
    pub lines: Vec<SkinLine>,
    /// Triangles of the imported mannequin the lines are on; 0 on the built-in one.
    pub mesh: u32,
    pub forms: Vec<(Id, Arc<Form>)>,
    pub bends: Vec<Bend>,
    pub ties: Vec<Tie>,
    pub drafts: Vec<Draft>,
    pub blocks: Vec<Drafted>,
}

/// Where the points of a piece start in the room.
pub struct Start<'a> {
    placement: Placement,
    form: Option<&'a Form>,
    /// The line, which side of it turns, and to what angle.
    folds: Vec<(Vec<Vec2>, bool, f32)>,
}

impl Start<'_> {
    pub fn at(&self, q: Vec2) -> Vec3 {
        self.after(self.folds.len(), q)
    }

    fn after(&self, folds: usize, q: Vec2) -> Vec3 {
        match folds.checked_sub(1) {
            None => match self.form {
                Some(form) => self.placement.frame().apply(form.at(q)),
                None => self.placement.apply(q),
            },
            Some(k) => {
                let (line, left, angle) = &self.folds[k];
                turn_over(&|p| self.after(k, p), line, *left, *angle, q)
            }
        }
    }
}

/// How far a doubled fold is kept from what it lies on.
const FOLD_GAP: f32 = 1.5;

/// Where a point of a piece goes when what lies on one side of a line is turned about it. `base` says where
/// everything is without the turn: the side that stays does not move, and the other leaves it square to
/// the line, at the angle.
pub fn turn_over(base: &dyn Fn(Vec2) -> Vec3, line: &[Vec2], left: bool, angle: f32, q: Vec2) -> Vec3 {
    let Some((foot, along, off)) = foot_on(line, q) else { return base(q) };
    let away = if left { off } else { -off };
    if away <= 0.0 {
        return base(q);
    }
    let out = if left { along.perp() } else { -along.perp() };
    const STEP: f32 = 2.0;
    let p = base(foot);
    let t = (base(foot + along * STEP) - base(foot - along * STEP)).normalized();
    let b = p - base(foot - out * STEP);
    let b = (b - t * b.dot(t)).normalized();
    // The face of the cloth: the piece's x, its y and its face make a right-handed frame.
    let n = if left { t.cross(b) } else { b.cross(t) };
    let turn = (180.0 - angle).to_radians();
    let (s, c) = turn.sin_cos();
    let lift = -n * (FOLD_GAP * (1.0 - c) * turn.signum());
    p + (b * c - n * s) * away + lift
}

/// The point of a line, gone on straight at its ends, nearest to a place: where it is, the way the line
/// runs there, and how far to its left the place is.
fn foot_on(line: &[Vec2], q: Vec2) -> Option<(Vec2, Vec2, f32)> {
    let last = line.len().checked_sub(2)?;
    let mut best: Option<(f32, Vec2, Vec2, f32)> = None;
    for (k, w) in line.windows(2).enumerate() {
        let d = w[1] - w[0];
        let long = d.length();
        if long < 1e-6 {
            continue;
        }
        let d = d / long;
        let s = (q - w[0]).dot(d);
        let s = s.clamp(
            if k == 0 { f32::NEG_INFINITY } else { 0.0 },
            if k == last { f32::INFINITY } else { long },
        );
        let foot = w[0] + d * s;
        let far = q.distance(foot);
        if best.is_none_or(|b| far < b.0 - 1e-5) {
            best = Some((far, foot, d, d.cross(q - foot)));
        }
    }
    best.map(|(far, foot, d, side)| (foot, d, if side < 0.0 { -far } else { far }))
}

impl Document {
    /// Where the points of a piece start in the room.
    pub fn start<'a>(&'a self, p: &Pattern) -> Start<'a> {
        let folds = self.design.bends.iter().filter(|b| b.pattern == p.id);
        Start {
            placement: p.placement,
            form: self.design.form(p.id),
            folds: folds.filter_map(|b| Some((p.drawn(b.along)?, b.left, b.angle))).collect(),
        }
    }
}

impl Pattern {
    /// A line inside, by its id, or an edge of the outline, by the point it starts at.
    pub fn drawn(&self, along: Id) -> Option<Vec<Vec2>> {
        match self.inner.iter().find(|l| l.id == along) {
            Some(l) => Some(l.polyline()),
            None => self.point_index(along).map(|i| self.edge_polyline(i)),
        }
    }
}

impl Design {
    pub fn line(&self, id: Id) -> Option<&SkinLine> {
        self.lines.iter().find(|l| l.id == id)
    }

    pub fn form(&self, pattern: Id) -> Option<&Form> {
        self.forms.iter().find(|f| f.0 == pattern).map(|f| f.1.as_ref())
    }

    pub fn set_form(&mut self, pattern: Id, form: Option<Form>) {
        self.forms.retain(|f| f.0 != pattern);
        if let Some(form) = form {
            self.forms.push((pattern, Arc::new(form)));
        }
    }

    /// Whether the pieces start in the same shapes: those two garments hang the same cloth.
    pub fn same_start(&self, o: &Design) -> bool {
        self.bends == o.bends
            && self.forms.len() == o.forms.len()
            && self
                .forms
                .iter()
                .zip(&o.forms)
                .all(|(a, b)| a.0 == b.0 && (Arc::ptr_eq(&a.1, &b.1) || a.1 == b.1))
    }

    /// A copy of a piece starts as the piece does. `edges` and `lines` say what each thing is called in it.
    pub fn copied(&mut self, from: Id, to: Id, names: &[(Id, Id)]) {
        if let Some(form) = self.forms.iter().find(|f| f.0 == from).map(|f| f.1.clone()) {
            self.forms.push((to, form));
        }
        let now = |id: Id| names.iter().find(|n| n.0 == id).map(|n| n.1);
        let more: Vec<Bend> = self
            .bends
            .iter()
            .filter(|b| b.pattern == from)
            .filter_map(|b| Some(Bend { pattern: to, along: now(b.along)?, ..*b }))
            .collect();
        self.bends.extend(more);
    }

    /// Part of a piece became another, its coordinates the same.
    pub fn hand_over(&mut self, from: Id, to: Id, edges: &BTreeSet<Id>, lines: &BTreeSet<Id>) {
        if let Some(form) = self.forms.iter().find(|f| f.0 == from).map(|f| f.1.clone()) {
            self.set_form(to, None);
            self.forms.push((to, form));
        }
        for b in self.bends.iter_mut().filter(|b| b.pattern == from) {
            if edges.contains(&b.along) || lines.contains(&b.along) {
                b.pattern = to;
            }
        }
        for t in self.ties.iter_mut().filter(|t| t.edge.pattern == from && edges.contains(&t.edge.point)) {
            t.edge.pattern = to;
        }
    }

    /// The points of a piece are elsewhere on the table's plane, and perhaps start elsewhere in the frame
    /// of its placement.
    pub fn redrawn(&mut self, pattern: Id, flat: impl Fn(Vec2) -> Vec2, place: impl Fn(Vec3) -> Vec3) {
        for f in self.forms.iter_mut().filter(|f| f.0 == pattern) {
            let mut form = f.1.as_ref().clone();
            form.flat.iter_mut().for_each(|p| *p = flat(*p));
            form.places.iter_mut().for_each(|p| *p = place(*p));
            f.1 = Arc::new(form);
        }
    }

    /// A piece was drawn anew as its mirror image: what was to the left is to the right. Lines inside keep
    /// the way they run; edges run the other way and are called otherwise.
    pub fn mirrored(&mut self, pattern: Id, renamed: &[(Id, Id)]) {
        for b in self.bends.iter_mut().filter(|b| b.pattern == pattern) {
            match renamed.iter().find(|r| r.0 == b.along) {
                Some(r) => b.along = r.1,
                None => b.left = !b.left,
            }
        }
        for t in self.ties.iter_mut().filter(|t| t.edge.pattern == pattern) {
            if let Some(r) = renamed.iter().find(|r| r.0 == t.edge.point) {
                t.edge.point = r.1;
            }
        }
    }

    /// Drops what hangs from something gone. Runs after every edit.
    pub fn settle(&mut self, patterns: &[Pattern], imported: u32) {
        if *self == Design::default() {
            return;
        }
        if self.mesh != imported {
            // Another body: places of the old one's skin are nowhere on it.
            self.lines.clear();
            self.mesh = imported;
        }
        let of = |id: Id| patterns.iter().find(|p| p.id == id);
        self.forms.retain(|f| of(f.0).is_some());
        self.bends.retain(|b| of(b.pattern).is_some_and(|p| p.drawn(b.along).is_some()));
        let lines = &self.lines;
        self.ties.retain(|t| {
            of(t.edge.pattern).is_some_and(|p| p.edge_slot(t.edge.point).is_some())
                && lines.iter().any(|l| l.id == t.tape && l.kind == Stroke::Tape)
        });
        self.blocks.retain(|b| b.patterns.iter().all(|p| of(*p).is_some()));
    }

    /// What the interface and `inspect` see; with `whole`, also the shapes pieces start in.
    pub fn to_json(&self, whole: bool) -> Json {
        let stop = |s: &Stop| {
            let w = s.at.weights;
            Json::obj()
                .with("id", s.id.into())
                .with("triangle", s.at.triangle.into())
                .with("weights", Json::Arr(w.iter().map(|&w| Json::f32(w)).collect()))
                .with("curve", s.curve.into())
        };
        let line = |l: &SkinLine| {
            Json::obj()
                .with("id", l.id.into())
                .with("name", Json::str(&l.name))
                .with("kind", l.kind.key().into())
                .with("stops", Json::Arr(l.stops.iter().map(stop).collect()))
                .with("closed", l.closed.into())
                .with("straight", l.straight.into())
                .with("length", l.length.into())
        };
        let bend = |b: &Bend| {
            Json::obj()
                .with("pattern", b.pattern.into())
                .with("along", b.along.into())
                .with("left", b.left.into())
                .with("angle", b.angle.into())
        };
        let tie = |t: &Tie| {
            Json::obj()
                .with("id", t.id.into())
                .with("pattern", t.edge.pattern.into())
                .with("point", t.edge.point.into())
                .with("tape", t.tape.into())
        };
        let draft = |d: &Draft| {
            Json::obj()
                .with("id", d.id.into())
                .with("name", Json::str(&d.name))
                .with("points", points_json(&d.points))
                .with("closed", d.closed.into())
        };
        let block = |b: &Drafted| {
            let values = b.values.iter().fold(Json::obj(), |o, (k, v)| o.with(k, Json::f32(*v)));
            Json::obj()
                .with("id", b.id.into())
                .with("block", Json::str(&b.block))
                .with("values", values)
                .with("patterns", Json::Arr(b.patterns.iter().map(|&p| p.into()).collect()))
        };
        let form = |(id, f): &(Id, Arc<Form>)| {
            let o = Json::obj().with("pattern", (*id).into());
            if !whole {
                return o;
            }
            let bytes = |list: Vec<f32>| {
                let raw: Vec<u8> = list.into_iter().flat_map(f32::to_le_bytes).collect();
                Json::str(crate::base64::encode(&raw))
            };
            let triangles: Vec<u8> = f.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
            o.with("flat", bytes(f.flat.iter().flat_map(|p| [p.x, p.y]).collect()))
                .with("places", bytes(f.places.iter().flat_map(|p| [p.x, p.y, p.z]).collect()))
                .with("triangles", Json::str(crate::base64::encode(&triangles)))
        };
        Json::obj()
            .with("lines", Json::Arr(self.lines.iter().map(line).collect()))
            .with("mesh", self.mesh.into())
            .with("forms", Json::Arr(self.forms.iter().map(form).collect()))
            .with("bends", Json::Arr(self.bends.iter().map(bend).collect()))
            .with("ties", Json::Arr(self.ties.iter().map(tie).collect()))
            .with("drafts", Json::Arr(self.drafts.iter().map(draft).collect()))
            .with("blocks", Json::Arr(self.blocks.iter().map(block).collect()))
    }

    pub fn read(
        json: &Json,
        patterns: &[Pattern],
        imported: u32,
        ids: &mut Vec<Id>,
    ) -> Result<Design, ProjectError> {
        let g = Obj::new(json, "garment.design")?;
        let items = |key: &str, max: usize| -> Result<Vec<Obj<'_>>, ProjectError> {
            match g.json.get(key) {
                None => Ok(Vec::new()),
                Some(_) => g
                    .list(key, max)?
                    .iter()
                    .enumerate()
                    .map(|(i, x)| Obj::new(x, format!("{}[{i}]", g.at(key))))
                    .collect(),
            }
        };
        let whole = |o: &Obj<'_>, key: &str| -> Result<u32, ProjectError> {
            o.req(key)?.as_u32().ok_or_else(|| damaged(&o.at(key), "is not a whole number"))
        };
        let piece = |o: &Obj<'_>, key: &str| -> Result<&Pattern, ProjectError> {
            let id = o.id(key)?;
            let found = patterns.iter().find(|p| p.id == id);
            found.ok_or_else(|| damaged(&o.at(key), "names a pattern that does not exist"))
        };
        let mut out =
            Design { mesh: g.json.get("mesh").and_then(Json::as_u32).unwrap_or(0), ..Design::default() };
        let triangles = if imported > 0 { imported } else { 1_000_000 };
        for o in items("lines", MAX_LINES)? {
            let mut stops = Vec::new();
            for (i, s) in o.list("stops", MAX_STOPS)?.iter().enumerate() {
                let s = Obj::new(s, format!("{}[{i}]", o.at("stops")))?;
                let triangle = whole(&s, "triangle")?;
                if triangle >= triangles {
                    return Err(damaged(&s.at("triangle"), "is not on the mannequin"));
                }
                let mut weights = [0.0; 3];
                let list = s.list("weights", 3)?;
                for (w, x) in weights.iter_mut().zip(list) {
                    *w = x
                        .as_f32()
                        .filter(|w| (-0.1..=1.1).contains(w))
                        .ok_or_else(|| damaged(&s.at("weights"), "are not three shares"))?;
                }
                if list.len() != 3 || (weights.iter().sum::<f32>() - 1.0).abs() > 0.01 {
                    return Err(damaged(&s.at("weights"), "are not three shares"));
                }
                let stop = Stop {
                    id: s.id("id")?,
                    at: Place { triangle, weights },
                    curve: s.flag_or("curve", false)?,
                };
                ids.push(stop.id);
                stops.push(stop);
            }
            let kind = o.req("kind")?.as_str().and_then(Stroke::from_key);
            let line = SkinLine {
                id: o.id("id")?,
                name: o.text("name")?,
                kind: kind.ok_or_else(|| damaged(&o.at("kind"), "is not a kind of line"))?,
                closed: o.flag_or("closed", false)?,
                straight: o.flag_or("straight", false)?,
                length: o.flag_or("length", true)?,
                stops,
            };
            if line.stops.len() < if line.closed { 3 } else { 2 } {
                return Err(damaged(&o.at("stops"), "are too few"));
            }
            ids.push(line.id);
            out.lines.push(line);
        }
        // Lines are on the skin of one mannequin; none, and it does not matter which.
        if out.mesh != imported && !out.lines.is_empty() {
            return Err(damaged(&g.at("mesh"), "is of another mannequin"));
        }
        for o in items("forms", limits::MAX_PATTERNS)? {
            let id = piece(&o, "pattern")?.id;
            let bytes = |key: &str, each: usize| -> Result<Vec<u8>, ProjectError> {
                let text = o.req(key)?.as_str().unwrap_or("");
                let raw = crate::base64::decode(text).map_err(|_| damaged(&o.at(key), "is not readable"))?;
                if raw.is_empty() || raw.len() % each != 0 || raw.len() / each > MAX_FORM {
                    return Err(damaged(&o.at(key), "has a wrong size"));
                }
                Ok(raw)
            };
            let numbers = |key: &str, each: usize| -> Result<Vec<f32>, ProjectError> {
                let list: Vec<f32> = bytes(key, 4 * each)?
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                match list.iter().all(|v| v.is_finite() && v.abs() <= limits::COORD) {
                    true => Ok(list),
                    false => Err(damaged(&o.at(key), "has a point more than ten metres away")),
                }
            };
            let flat: Vec<Vec2> =
                numbers("flat", 2)?.chunks_exact(2).map(|c| Vec2 { x: c[0], y: c[1] }).collect();
            let places: Vec<Vec3> =
                numbers("places", 3)?.chunks_exact(3).map(|c| Vec3 { x: c[0], y: c[1], z: c[2] }).collect();
            let corner = |c: &[u8]| u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            let triangles: Vec<[u32; 3]> = bytes("triangles", 12)?
                .chunks_exact(12)
                .map(|c| [corner(c), corner(&c[4..]), corner(&c[8..])])
                .collect();
            if places.len() != flat.len() || triangles.iter().flatten().any(|&i| i as usize >= flat.len()) {
                return Err(damaged(&o.path, "has triangles without their points"));
            }
            if out.form(id).is_some() {
                return Err(damaged(&o.path, "is the second shape of one pattern"));
            }
            out.forms.push((id, Arc::new(Form { flat, places, triangles })));
        }
        for o in items("bends", MAX_BENDS)? {
            let p = piece(&o, "pattern")?;
            let bend = Bend {
                pattern: p.id,
                along: o.id("along")?,
                left: o.flag_or("left", false)?,
                angle: o.num("angle", 0.0, 360.0)?,
            };
            if p.drawn(bend.along).is_none() {
                return Err(damaged(&o.at("along"), "names a line that does not exist"));
            }
            if out.bends.iter().filter(|b| b.pattern == p.id).count() >= MAX_DEEP {
                return Err(damaged(&o.path, "is one fold too many"));
            }
            out.bends.push(bend);
        }
        for o in items("ties", MAX_LINES)? {
            let p = piece(&o, "pattern")?;
            let tie = Tie {
                id: o.id("id")?,
                edge: EdgeRef { pattern: p.id, point: o.id("point")? },
                tape: o.id("tape")?,
            };
            if p.edge_slot(tie.edge.point).is_none()
                || !out.lines.iter().any(|l| l.id == tie.tape && l.kind == Stroke::Tape)
            {
                return Err(damaged(&o.path, "ties something that does not exist"));
            }
            ids.push(tie.id);
            out.ties.push(tie);
        }
        for o in items("drafts", MAX_DRAFTS)? {
            let draft = Draft {
                id: o.id("id")?,
                name: o.text("name")?,
                points: read_points(&o)?,
                closed: o.flag_or("closed", false)?,
            };
            if draft.points.len() < 2 {
                return Err(damaged(&o.at("points"), "are too few"));
            }
            ids.push(draft.id);
            ids.extend(draft.points.iter().map(|p| p.id));
            out.drafts.push(draft);
        }
        for o in items("blocks", MAX_BLOCKS)? {
            let values =
                o.req("values")?.as_object().ok_or_else(|| damaged(&o.at("values"), "is not an object"))?;
            if values.len() > 100 {
                return Err(damaged(&o.at("values"), "has too many items"));
            }
            let values = values.iter().map(|(k, v)| match v.as_f32() {
                Some(x) if x.is_finite() && x.abs() <= limits::COORD => Ok((clean_name(k), x)),
                _ => Err(damaged(&o.at("values"), "has something that is not a number")),
            });
            let mut pieces = Vec::new();
            for p in o.list("patterns", 100)? {
                let id = p.as_u32().filter(|id| patterns.iter().any(|p| p.id == *id));
                pieces.push(
                    id.ok_or_else(|| damaged(&o.at("patterns"), "names a pattern that does not exist"))?,
                );
            }
            let block = Drafted {
                id: o.id("id")?,
                block: o.text("block")?,
                values: values.collect::<Result<_, _>>()?,
                patterns: pieces,
            };
            ids.push(block.id);
            out.blocks.push(block);
        }
        Ok(out)
    }
}
