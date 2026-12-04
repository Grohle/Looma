//! Measures taken in the fitting room with a tape: straight, along the surface, round, and up from
//! the floor. Each is tied to the cloth or the skin it was taken on and is read again whenever it is
//! asked for, so it follows the cloth as it moves and the mannequin as it changes.

use super::{vec3_json, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::look::ROOM;
use cc_core::doc::Id;
use cc_core::json::Json;
use cc_core::math::{v2, v3, Frame, Vec2, Vec3};
use cc_core::project::clean_name;
use cc_sim::cloth::Cloth;
use cc_sim::surface::Landmarks;
use cc_sim::tape::{Skin, Spot};

pub const ON: &[&str] = &["garment", "mannequin"];
/// Straight through the air, along the surface, or a tape pulled taut over it.
pub const HOW: &[&str] = &["straight", "surface", "taut"];
const KINDS: &[&str] = &["line", "ring", "height"];
const MAX_MEASURES: usize = 500;
const MARKER: (f32, f32, f32) = (0.0, 60.0, 6.0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Anchor {
    /// A point of the garment, by its place on a pattern.
    Garment { pattern: Id, at: Vec2 },
    /// A point of the skin. `triangles` says which body it was: on another one the nearest point to
    /// where it was is taken.
    Mannequin { spot: Spot, triangles: u32, was: Vec3 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    id: Id,
    name: String,
    kind: usize,
    how: usize,
    shown: bool,
    from: Anchor,
    to: Option<Anchor>,
    /// Of a ring's plane: degrees from level, and which way it leans.
    tilt: f32,
    turn: f32,
    /// Width in pixels of the squares that mark its ends.
    marker: f32,
    /// Its length is written beside it.
    labelled: bool,
}

/// What a measure shows and the line it follows, while it can be taken.
pub(super) type Taped = Option<(f32, Vec<Vec3>)>;

/// The surfaces the measures are taken on, each made when one needs it.
#[derive(Default)]
struct Skins {
    garment: Option<Skin>,
    mannequin: Option<Skin>,
}

/// What a tape read.
#[derive(Default)]
struct Reading {
    value: Option<f32>,
    straight: Option<f32>,
    surface: Option<f32>,
    taut: Option<f32>,
    closed: Option<bool>,
    path: Vec<Vec3>,
}

/// The place of a point of a pattern on the cloth that was cut from it, and how far it was from it.
pub(in crate::session) fn cloth_spot(cloth: &Cloth, pattern: Id, at: Vec2) -> Option<(Spot, f32)> {
    let piece = cloth.pieces.iter().find(|p| p.pattern == pattern)?;
    let mut best: Option<(f32, Spot)> = None;
    for t in piece.first_triangle..piece.first_triangle + piece.triangle_count {
        let [a, b, c] = cloth.triangles[t as usize].map(|i| cloth.flat[i as usize]);
        let all = (b - a).cross(c - a);
        if all.abs() < 1e-6 {
            continue;
        }
        let weights =
            [(b - at).cross(c - at) / all, (c - at).cross(a - at) / all, (a - at).cross(b - at) / all];
        // How far outside the triangle the point is: none when it is in it.
        let out = weights.iter().map(|w| (-w).max(0.0)).sum::<f32>() * all.abs().sqrt();
        if best.is_none_or(|(b, _)| out < b) {
            let clamped = weights.map(|w| w.max(0.0));
            let sum: f32 = clamped.iter().sum();
            best = Some((out, Spot { triangle: t, weights: clamped.map(|w| w / sum) }));
        }
        if out == 0.0 {
            break;
        }
    }
    best.map(|(out, spot)| (spot, out))
}

/// The normal of a ring's plane.
fn plane(tilt: f32, turn: f32) -> Vec3 {
    Frame::from_euler_deg(Vec3::ZERO, turn, tilt, 0.0).y
}

fn place(a: &Args<'_>, names: [&str; 3]) -> Result<Vec3, CommandError> {
    let n = |name| a.need_number(name, -ROOM, ROOM);
    Ok(v3(n(names[0])?, n(names[1])?, n(names[2])?))
}

impl Session {
    fn body_skin(&mut self) -> Skin {
        Skin::of_body(&self.ensure_shape().mesh)
    }

    fn cloth_skin(&mut self) -> Result<Skin, CommandError> {
        Ok(Skin::of_cloth(self.ensure_cloth()?))
    }

    /// The nearest point of the garment or the mannequin to a place of the room.
    fn tape_anchor(&mut self, on: usize, p: Vec3) -> Result<Anchor, CommandError> {
        let none = || CommandError::refused("there is nothing there to measure");
        if on == 1 {
            let skin = self.body_skin();
            let spot = skin.nearest(p).ok_or_else(none)?;
            let was = skin.at(spot).ok_or_else(none)?;
            return Ok(Anchor::Mannequin { spot, triangles: skin.triangles.len() as u32, was });
        }
        let cloth = self.ensure_cloth()?;
        let skin = Skin { points: cloth.positions_mm(), triangles: cloth.triangles.clone() };
        let spot = skin.nearest(p).ok_or_else(none)?;
        let corners = cloth.triangles[spot.triangle as usize];
        let at = (0..3).fold(v2(0.0, 0.0), |q, c| q + cloth.flat[corners[c] as usize] * spot.weights[c]);
        let piece = cloth
            .pieces
            .iter()
            .find(|q| (q.first_triangle..q.first_triangle + q.triangle_count).contains(&spot.triangle));
        Ok(Anchor::Garment { pattern: piece.ok_or_else(none)?.pattern, at })
    }

    /// Which piece a place of a pattern is on now, after any cutting in two, and where on its cloth.
    fn garment_spot(&self, pattern: Id, at: Vec2) -> Option<(Id, Spot)> {
        let cloth = self.cloth.as_ref()?;
        let mut pieces = vec![pattern];
        for &(from, to) in &self.seeing.heirs {
            if pieces.contains(&from) && !pieces.contains(&to) {
                pieces.push(to);
            }
        }
        let found = pieces.into_iter().filter_map(|p| cloth_spot(cloth, p, at).map(|(s, out)| (p, s, out)));
        found.min_by(|a, b| a.2.total_cmp(&b.2)).map(|(p, s, _)| (p, s))
    }

    fn find_anchor(&mut self, skins: &mut Skins, anchor: Anchor) -> Option<(Spot, Vec3)> {
        match anchor {
            Anchor::Garment { pattern, at } => {
                if skins.garment.is_none() {
                    skins.garment = self.cloth_skin().ok();
                }
                let spot = self.garment_spot(pattern, at)?.1;
                Some((spot, skins.garment.as_ref()?.at(spot)?))
            }
            Anchor::Mannequin { spot, triangles, was } => {
                if skins.mannequin.is_none() {
                    skins.mannequin = Some(self.body_skin());
                }
                let skin = skins.mannequin.as_ref()?;
                let same = skin.triangles.len() as u32 == triangles;
                let spot = if same { spot } else { skin.nearest(was)? };
                Some((spot, skin.at(spot)?))
            }
        }
    }

    fn read_measure(&mut self, skins: &mut Skins, m: &Measure) -> Option<Reading> {
        let (spot, from) = self.find_anchor(skins, m.from)?;
        let other = match m.to {
            Some(to) => Some(self.find_anchor(skins, to)?),
            None => None,
        };
        let skin = match m.from {
            Anchor::Garment { .. } => skins.garment.as_ref()?,
            Anchor::Mannequin { .. } => skins.mannequin.as_ref()?,
        };
        let mut r = Reading::default();
        match (m.kind, other) {
            (0, Some((end, to))) => {
                r.straight = Some(from.distance(to));
                // A tape along the surface needs both ends on the same one.
                let same = std::mem::discriminant(&m.from) == m.to.as_ref().map(std::mem::discriminant)?;
                let path = if same { skin.path(spot, end) } else { None };
                if let Some(path) = path {
                    let facing = skin.normal(spot) + skin.normal(end);
                    r.surface = Some(path.windows(2).map(|w| w[0].distance(w[1])).sum());
                    r.taut = Some(skin.taut(&path, facing));
                    r.path = path;
                }
                r.value = [r.straight, r.surface, r.taut][m.how];
                if m.how == 0 || r.path.is_empty() {
                    r.path = vec![from, to];
                }
            }
            (1, _) => {
                let normal = plane(m.tilt, m.turn);
                let ring = skin.ring(from, normal)?;
                r.surface = Some(ring.length());
                r.taut = ring.taut(normal);
                r.closed = Some(ring.closed);
                r.value = if m.how == 2 { r.taut.or(r.surface) } else { r.surface };
                r.path = ring.points;
                if ring.closed {
                    r.path.push(r.path[0]);
                }
            }
            _ => {
                r.straight = Some(from.y);
                r.value = r.straight;
                r.path = vec![from, v3(from.x, 0.0, from.z)];
            }
        }
        Some(r)
    }

    /// Every measure as it reads now: name, value, the line it follows and where its label goes.
    pub(super) fn readings(&mut self) -> Vec<(Measure, Taped)> {
        let (mut skins, all) = (Skins::default(), self.seeing.measures.clone());
        all.into_iter()
            .map(|m| {
                let read = self.read_measure(&mut skins, &m).and_then(|r| Some((r.value?, r.path)));
                (m, read)
            })
            .collect()
    }

    fn measure_json(&mut self, skins: &mut Skins, m: &Measure) -> Json {
        let on = matches!(m.from, Anchor::Mannequin { .. }) as usize;
        let reading = self.read_measure(skins, m);
        let mut json = Json::obj()
            .with("measure", m.id.into())
            .with("name", Json::str(&m.name))
            .with("kind", Json::str(KINDS[m.kind]))
            .with("on", Json::str(ON[on]))
            .with("how", Json::str(HOW[m.how]))
            .with("shown", m.shown.into())
            .with("labelled", m.labelled.into())
            .with("tilt", Json::f32(m.tilt))
            .with("turn", Json::f32(m.turn))
            .with("marker", Json::f32(m.marker));
        let Some(r) = reading else {
            // The piece it was on is gone, or the plane meets nothing any more.
            return json.with("value", Json::Null);
        };
        let number = |v: Option<f32>| v.map_or(Json::Null, Json::f32);
        json.set("value", number(r.value));
        json.set("straight", number(r.straight));
        json.set("surface", number(r.surface));
        json.set("taut", number(r.taut));
        if let Some(closed) = r.closed {
            json.set("closed", closed.into());
            json.set("diameter", number(r.value.map(|v| v / std::f32::consts::PI)));
        }
        let middle = r.path[r.path.len() / 2];
        let label = if r.path.len() == 2 { r.path[0].lerp(r.path[1], 0.5) } else { middle };
        json.with("label", vec3_json(if m.kind == 1 { r.path[0] } else { label }))
            .with("path", Json::Arr(r.path.iter().flat_map(|p| [p.x, p.y, p.z]).map(Json::f32).collect()))
    }

    fn one_reading(&mut self, id: Id) -> CommandResult {
        let m = self.seeing.measures.iter().find(|m| m.id == id).cloned();
        let m = m.ok_or_else(|| CommandError::not_found("measure", id))?;
        Ok(self.measure_json(&mut Skins::default(), &m))
    }

    fn add_measure(&mut self, name: Option<&str>, mut m: Measure) -> CommandResult {
        if self.seeing.measures.len() >= MAX_MEASURES {
            return Err(CommandError::refused(format!("there are already {MAX_MEASURES} measures")));
        }
        m.id = self.seeing.measures.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        m.name = match name.filter(|n| !n.trim().is_empty()) {
            Some(n) => clean_name(n),
            None => format!("{} {}", self.language.pick("Measure", "Medida"), m.id),
        };
        if self.read_measure(&mut Skins::default(), &m).and_then(|r| r.value).is_none() {
            return Err(CommandError::refused(
                "there is no way along the surface between the two points: they are on parts that are not joined",
            ));
        }
        let id = m.id;
        self.seeing.measures.push(m);
        self.one_reading(id)
    }

    fn new_measure(&mut self, kind: usize, a: &Args<'_>) -> CommandResult {
        let on = super::word(a, "on", ON)?.unwrap_or(0);
        let from = place(a, ["x", "y", "z"])?;
        let how =
            if kind == 2 { 0 } else { super::word(a, "how", HOW)?.unwrap_or(if kind == 1 { 2 } else { 0 }) };
        if kind == 1 && how == 0 {
            return Err(CommandError::bad("a ring is measured along the surface or taut"));
        }
        let (mut tilt, mut turn) = (0.0, 0.0);
        let mut to = None;
        if kind == 0 {
            let end = place(a, ["to_x", "to_y", "to_z"])?;
            to = Some(self.tape_anchor(on, end)?);
        } else if kind == 1 {
            tilt = a.number("tilt", -90.0, 90.0)?.unwrap_or(0.0);
            turn = a.number("turn", -360.0, 360.0)?.unwrap_or(0.0);
        }
        let from = self.tape_anchor(on, from)?;
        let name = a.text("name")?;
        self.add_measure(
            name,
            Measure {
                id: 0,
                name: String::new(),
                kind,
                how,
                shown: true,
                from,
                to,
                tilt,
                turn,
                marker: MARKER.2,
                labelled: true,
            },
        )
    }

    fn update_measure(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("measure")?;
        let k = self.seeing.measures.iter().position(|m| m.id == id);
        let k = k.ok_or_else(|| CommandError::not_found("measure", id))?;
        let mut m = self.seeing.measures[k].clone();
        if let Some(name) = a.text("name")? {
            m.name = clean_name(name);
        }
        m.shown = a.flag("shown")?.unwrap_or(m.shown);
        m.labelled = a.flag("label")?.unwrap_or(m.labelled);
        m.how = super::word(a, "how", HOW)?.unwrap_or(m.how);
        m.marker = a.number("marker", MARKER.0, MARKER.1)?.unwrap_or(m.marker);
        m.tilt = a.number("tilt", -90.0, 90.0)?.unwrap_or(m.tilt);
        m.turn = a.number("turn", -360.0, 360.0)?.unwrap_or(m.turn);
        if m.kind == 1 && m.how == 0 {
            return Err(CommandError::bad("a ring is measured along the surface or taut"));
        }
        let on = |x: &Anchor| matches!(x, Anchor::Mannequin { .. }) as usize;
        if a.has("x") {
            m.from = self.tape_anchor(on(&m.from), place(a, ["x", "y", "z"])?)?;
        }
        if a.has("to_x") {
            let Some(to) = m.to else { return Err(CommandError::bad("this measure has only one point")) };
            m.to = Some(self.tape_anchor(on(&to), place(a, ["to_x", "to_y", "to_z"])?)?);
        }
        let moved = (m.from, m.to, m.how, m.tilt, m.turn);
        let old = &self.seeing.measures[k];
        if moved != (old.from, old.to, old.how, old.tilt, old.turn)
            && self.read_measure(&mut Skins::default(), &m).and_then(|r| r.value).is_none()
        {
            return Err(CommandError::refused("the tape cannot be laid there"));
        }
        self.seeing.measures[k] = m;
        self.one_reading(id)
    }

    /// The same measure on the other side of the body: each of its points mirrored and taken to the
    /// nearest place of the same surface.
    fn mirror_measure(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("measure")?;
        let m = self.seeing.measures.iter().find(|m| m.id == id).cloned();
        let mut m = m.ok_or_else(|| CommandError::not_found("measure", id))?;
        let mut skins = Skins::default();
        let mut other = |s: &mut Session, x: Anchor| -> Result<Anchor, CommandError> {
            let (_, p) = s
                .find_anchor(&mut skins, x)
                .ok_or_else(|| CommandError::refused("the measure has lost the piece it was on"))?;
            s.tape_anchor(matches!(x, Anchor::Mannequin { .. }) as usize, v3(-p.x, p.y, p.z))
        };
        m.from = other(self, m.from)?;
        if let Some(to) = m.to {
            m.to = Some(other(self, to)?);
        }
        m.turn = -m.turn;
        let name = m.name.clone();
        self.add_measure(Some(&self.language.copy_of(&name)), m)
    }

    fn measures_text(&self) -> String {
        let anchor = |x: &Anchor| match x {
            Anchor::Garment { pattern, at } => Json::obj()
                .with("pattern", self.garment_spot(*pattern, *at).map_or(*pattern, |s| s.0).into())
                .with("at", Json::Arr(vec![Json::f32(at.x), Json::f32(at.y)])),
            Anchor::Mannequin { spot, triangles, was } => Json::obj()
                .with("triangle", spot.triangle.into())
                .with("weights", Json::Arr(spot.weights.iter().map(|&w| Json::f32(w)).collect()))
                .with("of", (*triangles).into())
                .with("was", vec3_json(*was)),
        };
        let list = self
            .seeing
            .measures
            .iter()
            .map(|m| {
                let json = Json::obj()
                    .with("name", Json::str(&m.name))
                    .with("kind", Json::str(KINDS[m.kind]))
                    .with("how", Json::str(HOW[m.how]))
                    .with("shown", m.shown.into())
                    .with("labelled", m.labelled.into())
                    .with("tilt", Json::f32(m.tilt))
                    .with("turn", Json::f32(m.turn))
                    .with("marker", Json::f32(m.marker))
                    .with("from", anchor(&m.from));
                match &m.to {
                    Some(to) => json.with("to", anchor(to)),
                    None => json,
                }
            })
            .collect();
        Json::obj().with("loomaMeasures", 1u32.into()).with("measures", Json::Arr(list)).to_pretty()
    }

    fn read_anchor(&self, json: &Json, what: &str) -> Result<Anchor, String> {
        let numbers = |name: &str| -> Vec<f32> {
            let list = json.get(name).and_then(Json::as_array).unwrap_or(&[]);
            list.iter().filter_map(Json::as_f32).filter(|n| n.is_finite() && n.abs() <= ROOM).collect()
        };
        if let Some(pattern) = json.get("pattern") {
            let pattern = pattern.as_u32().ok_or(format!("{what}: 'pattern' is not an identifier"))?;
            self.doc.pattern(pattern).ok_or(format!("{what}: this garment has no piece {pattern}"))?;
            return match numbers("at")[..] {
                [x, y] => Ok(Anchor::Garment { pattern, at: v2(x, y) }),
                _ => Err(format!("{what}: 'at' is not a pair of numbers")),
            };
        }
        let whole = |name: &str| json.get(name).and_then(Json::as_u32);
        match (whole("triangle"), whole("of"), &numbers("weights")[..], &numbers("was")[..]) {
            (Some(t), Some(of), &[u, v, w], &[x, y, z])
                if t < of
                    && [u, v, w].iter().all(|w| (-0.01..=1.01).contains(w))
                    && (u + v + w - 1.0).abs() < 0.02 =>
            {
                let spot = Spot { triangle: t, weights: [u, v, w] };
                Ok(Anchor::Mannequin { spot, triangles: of, was: v3(x, y, z) })
            }
            _ => Err(format!("{what} is not a place on a piece or on the mannequin")),
        }
    }

    /// Adds the measures of a file to those there are; on an error none is added.
    fn load_measures(&mut self, text: &str) -> Result<usize, String> {
        let json = Json::parse(text).map_err(|e| format!("the file is not JSON: {e}"))?;
        if json.get("loomaMeasures").and_then(Json::as_u32) != Some(1) {
            return Err("this is not a file of measures this version can read".to_string());
        }
        let list = json.get("measures").and_then(Json::as_array).ok_or("'measures' is not a list")?;
        if self.seeing.measures.len() + list.len() > MAX_MEASURES {
            return Err(format!("there would be more than {MAX_MEASURES} measures"));
        }
        let mut next = self.seeing.measures.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        let mut fresh = Vec::new();
        for (k, m) in list.iter().enumerate() {
            let here = format!("measures[{k}]");
            let word = |name: &str, words: &[&str]| {
                let text = m.get(name).and_then(Json::as_str);
                let found = text.and_then(|t| words.iter().position(|w| *w == t));
                found.ok_or(format!("{here}.{name} must be one of: {}", words.join(", ")))
            };
            let angle = |name: &str, limit: f32| match m.get(name) {
                None => Ok(0.0),
                Some(v) => v
                    .as_f32()
                    .filter(|v| v.is_finite() && v.abs() <= limit)
                    .ok_or(format!("{here}.{name} must be a number within {limit}")),
            };
            let (kind, how) = (word("kind", KINDS)?, word("how", HOW)?);
            let from = m.get("from").ok_or(format!("{here} has no 'from'"))?;
            let from = self.read_anchor(from, &format!("{here}.from"))?;
            let to = match m.get("to") {
                Some(to) => Some(self.read_anchor(to, &format!("{here}.to"))?),
                None => None,
            };
            if (kind == 0) != to.is_some() || (kind == 1 && how == 0) {
                return Err(format!("{here} does not say how it is taken"));
            }
            fresh.push(Measure {
                id: next,
                name: clean_name(m.get("name").and_then(Json::as_str).unwrap_or("")),
                kind,
                how,
                shown: m.get("shown").and_then(Json::as_bool).unwrap_or(true),
                from,
                to,
                tilt: angle("tilt", 90.0)?,
                turn: angle("turn", 360.0)?,
                marker: if m.get("marker").is_some() {
                    angle("marker", MARKER.1)?.max(0.0)
                } else {
                    MARKER.2
                },
                labelled: match m.get("labelled") {
                    None => true,
                    Some(v) => v.as_bool().ok_or_else(|| format!("{here}.labelled is not true or false"))?,
                },
            });
            next += 1;
        }
        let count = fresh.len();
        self.seeing.measures.extend(fresh);
        Ok(count)
    }

    fn measure_table(&mut self) -> String {
        let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let mut out = String::from("name,on,kind,how,value_mm,straight_mm,surface_mm,taut_mm\n");
        let (mut skins, all) = (Skins::default(), self.seeing.measures.clone());
        for m in all {
            let r = self.read_measure(&mut skins, &m).unwrap_or_default();
            let on = matches!(m.from, Anchor::Mannequin { .. }) as usize;
            out += &quote(&m.name);
            out += &format!(",{},{},{}", ON[on], KINDS[m.kind], HOW[m.how]);
            for v in [r.value, r.straight, r.surface, r.taut] {
                out += &v.map_or(",".to_string(), |v| format!(",{v:.1}"));
            }
            out.push('\n');
        }
        out
    }

    /// The landmarks with the arm's length and direction to its real wrist, and what a tape reads on
    /// the fullest upper arm, the fullest forearm and the wrist. The scan takes the thinnest part of
    /// the arm for the wrist, and on a body with open hands that is a finger: here the arm is followed
    /// down from the shoulder until it widens into the hand. All of it is of the body standing by itself,
    /// whatever its pose: `volumes_here` takes the volumes to where it stands.
    pub(super) fn figure(&mut self) -> (Landmarks, [f32; 3]) {
        if let Some((avatar, l, girths)) = &self.seeing.body {
            if avatar.same_body(&self.doc.avatar) {
                return (*l, *girths);
            }
        }
        let (mut l, skin) = (self.standing_landmarks(), Skin::of_body(&self.ensure_shape().standing.surface));
        let (step, mut at) = (l.height / 170.0, l.shoulder + l.arm_dir * (l.arm_length * 0.18));
        let mut arm: Vec<(Vec3, f32)> = Vec::new();
        while let Some(ring) = skin.around(at, l.arm_dir).filter(|_| arm.len() < 90) {
            let girth = ring.taut(l.arm_dir).unwrap_or(0.0);
            let least = arm.iter().map(|a| a.1).fold(f32::INFINITY, f32::min);
            if arm.len() > 12 && girth > least * 1.15 {
                break;
            }
            let middle = ring.points.iter().fold(Vec3::ZERO, |s, &p| s + p) / ring.points.len() as f32;
            arm.push((middle, girth));
            at = middle + l.arm_dir * step;
        }
        let mut girths = [0.0; 3];
        if let Some(k) = (arm.len() / 2..arm.len()).min_by(|&a, &b| arm[a].1.total_cmp(&arm[b].1)) {
            let down = arm[k].0 - l.shoulder;
            (l.arm_length, l.arm_dir) = (down.length(), down.normalized());
            // Above the elbow, below it, and the wrist itself.
            let most = |part: &[(Vec3, f32)]| part.iter().map(|a| a.1).fold(0.0, f32::max);
            girths = [most(&arm[..k * 2 / 5 + 1]), most(&arm[k * 3 / 5..=k]), arm[k].1];
        }
        self.seeing.body = Some((self.doc.avatar.clone(), l, girths));
        (l, girths)
    }

    /// What a tape reads on every part of the mannequin. The girths are taut.
    fn body_measures(&mut self) -> Json {
        let (l, [upper_arm, forearm, wrist]) = self.figure();
        let skin = Skin::of_body(&self.ensure_shape().standing.surface);
        let girth = |p: Vec3, n: Vec3| skin.ring(p, n).and_then(|r| r.taut(n)).unwrap_or(0.0);
        // The leg at a height: its axis runs from the hip joint to the ankle.
        let on_leg = |y: f32| {
            let t = ((l.leg_top.y - y) / (l.leg_top.y - l.ankle.y).max(1.0)).clamp(0.0, 1.0);
            girth(l.leg_top.lerp(l.ankle, t), Vec3::Y)
        };
        let between = |t: f32| l.ankle.y + (l.crotch_y - l.ankle.y) * t;
        let calf = (0..=8).map(|k| on_leg(between(0.22 + 0.03 * k as f32))).fold(0.0, f32::max);
        let rows: [(&str, &str, &str, f32, bool); 19] = [
            ("height", "Height", "Altura", l.height, true),
            ("neck-height", "Side of the neck, height", "Lado del cuello, altura", l.neck_y, false),
            ("shoulder-height", "Shoulder, height", "Hombro, altura", l.shoulder_y, false),
            ("bust-height", "Bust, height", "Pecho, altura", l.bust_y, false),
            ("waist-height", "Waist, height", "Cintura, altura", l.waist_y, false),
            ("hip-height", "Hip, height", "Cadera, altura", l.hip_y, false),
            ("inseam", "Inseam", "Entrepierna", l.crotch_y, true),
            ("neck", "Neck", "Cuello", l.neck_radius * std::f32::consts::TAU, false),
            ("bust", "Bust", "Pecho", l.bust_girth, true),
            ("waist", "Waist", "Cintura", l.waist_girth, true),
            ("hip", "Hip", "Cadera", l.hip_girth, true),
            (
                "shoulders",
                "Between the middles of the shoulders",
                "Entre los centros de los hombros",
                l.shoulder.x * 2.0,
                false,
            ),
            (
                "arm",
                "Arm, middle of the shoulder to wrist",
                "Brazo, del centro del hombro a la muñeca",
                l.arm_length,
                false,
            ),
            ("upper-arm", "Upper arm", "Brazo, contorno", upper_arm, false),
            ("forearm", "Forearm", "Antebrazo, contorno", forearm, false),
            ("wrist", "Wrist", "Muñeca", wrist, false),
            (
                "thigh",
                "Thigh, below the crotch",
                "Muslo, bajo la entrepierna",
                on_leg(l.crotch_y - 25.0),
                false,
            ),
            ("calf", "Calf, at its fullest", "Pantorrilla, en lo más ancho", calf, false),
            ("ankle", "Ankle", "Tobillo", on_leg(l.ankle.y), false),
        ];
        let list = rows
            .into_iter()
            .map(|(key, en, es, value, editable)| {
                Json::obj()
                    .with("key", Json::str(key))
                    .with("name", Json::obj().with("en", Json::str(en)).with("es", Json::str(es)))
                    .with("value", Json::f32(value))
                    .with("editable", (editable && self.doc.avatar.custom.is_none()).into())
            })
            .collect();
        Json::obj().with("measures", Json::Arr(list))
    }

    /// The first thing a ray meets among what is shown: the garment or the mannequin.
    pub(super) fn room_pick(&mut self, a: &Args<'_>) -> CommandResult {
        let (origin, direction) = super::ray(a)?;
        let only = super::word(a, "on", ON)?;
        let except = a.id("except")?;
        let cloth = match only {
            Some(1) => None,
            _ => {
                let (look, cloth) = (&self.seeing.look, self.cloth.as_ref());
                let seen =
                    |p: &cc_sim::cloth::Piece| look.shows_piece(p.pattern) && Some(p.pattern) != except;
                cloth.and_then(|c| c.pick_among(origin, direction, seen))
            }
        };
        let body = if only == Some(0) || (only.is_none() && !self.body_shown()) {
            None
        } else {
            self.body_skin().hit(origin, direction).map(|(s, p, far)| (self.body_skin().normal(s), p, far))
        };
        let near = cloth.map_or(f32::INFINITY, |(_, p, _)| p.distance(origin));
        if let Some((n, p, _)) = body.filter(|b| b.2 < near) {
            return Ok(Json::obj()
                .with("hit", true.into())
                .with("on", Json::str(ON[1]))
                .with("x", p.x.into())
                .with("y", p.y.into())
                .with("z", p.z.into())
                .with("normal", vec3_json(n)));
        }
        let (Some((point, p, piece)), Some(c)) = (cloth, self.cloth.as_ref()) else {
            return Ok(Json::obj().with("hit", false.into()));
        };
        Ok(super::super::pick_json(point, c.flat[point as usize], p, c.pieces[piece].pattern)
            .with("on", Json::str(ON[0]))
            .with("normal", vec3_json(c.normals()[point as usize])))
    }

    pub(super) fn query_tape(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let _ = a;
        Some(match id {
            "measure.list" => {
                let (mut skins, all) = (Skins::default(), self.seeing.measures.clone());
                let list = all.iter().map(|m| self.measure_json(&mut skins, m)).collect();
                Ok(Json::obj().with("measures", Json::Arr(list)))
            }
            "measure.table" => Ok(Json::obj()
                .with("text", Json::str(self.measure_table()))
                .with("extension", Json::str("csv"))),
            "measure.save" => Ok(Json::obj()
                .with("text", Json::str(self.measures_text()))
                .with("extension", Json::str("ltape"))),
            "measure.body" => Ok(self.body_measures()),
            _ => return None,
        })
    }

    pub(super) fn session_tape(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "measure.line" => self.new_measure(0, a),
            "measure.ring" => self.new_measure(1, a),
            "measure.height" => self.new_measure(2, a),
            "measure.update" => self.update_measure(a),
            "measure.mirror" => self.mirror_measure(a),
            "measure.delete" => (|| {
                let id = a.need_id("measure")?;
                let before = self.seeing.measures.len();
                self.seeing.measures.retain(|m| m.id != id);
                if self.seeing.measures.len() == before {
                    return Err(CommandError::not_found("measure", id));
                }
                Ok(Json::obj())
            })(),
            "measure.clear" => {
                self.seeing.measures.clear();
                Ok(Json::obj())
            }
            "measure.load" => (|| {
                let text = a.text("text")?.unwrap_or("");
                let added = self.load_measures(text).map_err(CommandError::refused)?;
                Ok(Json::obj().with("added", added.into()))
            })(),
            _ => return None,
        })
    }
}

impl Measure {
    /// Whether its length is written beside it.
    pub(super) fn is_labelled(&self) -> bool {
        self.labelled
    }

    pub(super) fn is_shown(&self) -> bool {
        self.shown
    }

    /// A ring has no ends to mark.
    pub(super) fn has_ends(&self) -> bool {
        self.kind != 1
    }

    pub(super) fn marker(&self) -> f32 {
        self.marker
    }
}
