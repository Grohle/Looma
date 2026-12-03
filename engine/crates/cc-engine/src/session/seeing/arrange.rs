//! Placing pieces in the fitting room: volumes round the parts of the mannequin, the points on them
//! that a piece can be hung on, moving and turning, and arranging by the pieces' names.

use super::{vec3_json, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::look::ROOM;
use cc_core::doc::{limits, Id, Pattern, Placement};
use cc_core::json::Json;
use cc_core::math::{v2, v3, Frame, Vec2, Vec3};
use cc_sim::pose::after;
use cc_sim::surface::Landmarks;

/// How a piece is turned on its volume, degrees.
pub const ORIENTATIONS: &[&str] = &["0", "90", "180", "270"];
/// How far off a volume's surface a piece may be and still count as placed on it (millimetres).
const ON_IT: f32 = 2.5;

/// A shell round a part of the body, an upright tube in its own frame: y along it, z to the front.
#[derive(Clone, Copy, Debug)]
pub(super) struct Volume {
    key: &'static str,
    frame: Frame,
    /// Half of its width (along x) and of its depth (along z).
    half: Vec2,
    /// Half of its length.
    reach: f32,
}

/// A place on a volume where the middle of a piece goes.
#[derive(Clone, Debug)]
struct Spot {
    key: String,
    name: (String, String),
    volume: Volume,
    /// Degrees round the volume from the front towards the mannequin's left, and height on it.
    angle: f32,
    along: f32,
}

/// Where a piece stands on a volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stand {
    angle: f32,
    along: f32,
    offset: f32,
    turn: usize,
    flat: bool,
}

impl Volume {
    fn out(&self, angle: f32) -> Vec3 {
        let (s, c) = angle.to_radians().sin_cos();
        self.frame.x * s + self.frame.z * c
    }

    fn surface(&self, angle: f32, along: f32) -> Vec3 {
        let (s, c) = angle.to_radians().sin_cos();
        self.frame.apply(v3(self.half.x * s, along, self.half.y * c))
    }

    /// The placement that puts the middle of a piece there.
    fn place(&self, piece: &Pattern, s: Stand) -> Placement {
        let (lo, hi) = piece.bounds();
        let (middle, width) = ((lo + hi) * 0.5, hi.x - lo.x);
        // A cloth bends round the length of its volume; lying across it, it stays flat.
        let flat = s.flat || s.turn % 2 == 1;
        let round = 0.5 * (self.half.x + self.half.y) + s.offset;
        // Never so tight that the piece would run into itself.
        let radius = if flat { 0.0 } else { round.max(width / std::f32::consts::TAU * 1.06).max(20.0) };
        let out = self.out(s.angle);
        let (up, right) = (self.frame.y, self.frame.y.cross(out));
        let (x, y) = match s.turn {
            0 => (right, up),
            1 => (up, -right),
            2 => (-right, -up),
            _ => (-up, right),
        };
        // On a limb a wider curve keeps the limb's axis in its middle.
        let wider = if flat { 0.0 } else { radius - round };
        let point = self.surface(s.angle, s.along) + out * (s.offset + wider);
        let (yaw, pitch, roll) = Frame { origin: Vec3::ZERO, x, y, z: out }.euler_deg();
        let placed = Placement { origin: Vec3::ZERO, yaw, pitch, roll, radius };
        // The piece's own middle, bent as it will be, is what goes to the point.
        Placement { origin: point - placed.apply(middle), ..placed }
    }

    /// Where on this volume a piece stands, if it was put on it.
    fn locate(&self, piece: &Pattern) -> Option<(Stand, f32)> {
        let (lo, hi) = piece.bounds();
        let (p, f) = (piece.placement, piece.placement.frame());
        let middle = p.apply((lo + hi) * 0.5);
        let turn = [f.y, f.x, -f.y, -f.x].iter().position(|d| d.dot(self.frame.y) > 0.9995)?;
        let angle = f.z.dot(self.frame.x).atan2(f.z.dot(self.frame.z)).to_degrees();
        let along = (middle - self.frame.origin).dot(self.frame.y);
        let out = self.out(angle);
        let gap = middle - self.surface(angle, along);
        let offset = gap.dot(out);
        let flat = p.radius.abs() <= 1.0;
        let round = 0.5 * (self.half.x + self.half.y);
        let wider = if flat { 0.0 } else { (p.radius - round - offset).max(0.0) };
        let aside = (gap - out * offset).length();
        let on =
            aside < ON_IT && offset > -self.half.y && along.abs() < self.reach + 150.0 && p.radius >= 0.0;
        // A piece wider than its limb stands further off so as not to run into itself.
        let stand = Stand { angle, along, offset: offset - wider, turn, flat };
        on.then_some((stand, offset.abs() + aside))
    }
}

pub(super) fn volumes(l: &Landmarks) -> Vec<Volume> {
    let mut out = Vec::new();
    let widest = l.hip.x.max(l.waist.x).max(l.bust.x);
    let (top, bottom) = (l.neck_y, l.crotch_y);
    out.push(Volume {
        key: "torso",
        frame: Frame { origin: v3(0.0, (top + bottom) * 0.5, (l.front - l.back) * 0.5), ..Frame::IDENTITY },
        half: v2(widest + 45.0, (l.front + l.back) * 0.5 + 55.0),
        reach: (top - bottom) * 0.5,
    });
    let neck = l.neck_radius + 25.0;
    out.push(Volume {
        key: "neck",
        frame: Frame { origin: v3(0.0, l.neck_y + 45.0, l.shoulder.z), ..Frame::IDENTITY },
        half: v2(neck, neck),
        reach: 45.0,
    });
    for (side, arm, leg) in [(1.0f32, "left-arm", "left-leg"), (-1.0, "right-arm", "right-leg")] {
        let dir = v3(l.arm_dir.x * side, l.arm_dir.y, l.arm_dir.z);
        let shoulder = v3(l.shoulder.x * side, l.shoulder.y, l.shoulder.z);
        out.push(limb(arm, shoulder, dir, l.arm_length, l.upper_arm_radius + 25.0));
        let (hip, ankle) =
            (v3(l.leg_top.x * side, l.crotch_y, l.leg_top.z), v3(l.ankle.x * side, l.ankle.y, l.ankle.z));
        let long = hip.distance(ankle);
        out.push(limb(leg, hip, (ankle - hip).normalized(), long, l.thigh_radius + 30.0));
    }
    out
}

fn limb(key: &'static str, top: Vec3, dir: Vec3, length: f32, radius: f32) -> Volume {
    let y = -dir;
    let z = (Vec3::Z - y * Vec3::Z.dot(y)).normalized();
    let frame = Frame { origin: top + dir * (length * 0.5), x: y.cross(z), y, z };
    Volume { key, frame, half: v2(radius, radius), reach: length * 0.5 }
}

type Level = (&'static str, &'static str, &'static str, f32);

fn spots(l: &Landmarks) -> Vec<Spot> {
    const ROUND: [(&str, &str, &str, f32); 8] = [
        ("front", "front", "delante", 0.0),
        ("front-left", "front left", "delante a la izquierda", 45.0),
        ("left", "left", "izquierda", 90.0),
        ("back-left", "back left", "detrás a la izquierda", 135.0),
        ("back", "back", "detrás", 180.0),
        ("back-right", "back right", "detrás a la derecha", -135.0),
        ("right", "right", "derecha", -90.0),
        ("front-right", "front right", "delante a la derecha", -45.0),
    ];
    let mut out = Vec::new();
    for v in volumes(l) {
        let centre = v.frame.origin.y;
        let (names, levels): ((&str, &str), Vec<Level>) = match v.key {
            "torso" => (
                ("Torso", "Torso"),
                vec![
                    ("chest", "chest", "pecho", l.bust_y - centre),
                    ("waist", "waist", "cintura", l.waist_y - centre),
                    ("hip", "hip", "cadera", l.hip_y - centre),
                ],
            ),
            "neck" => (("Neck", "Cuello"), vec![("middle", "middle", "mitad", 0.0)]),
            arm if arm.ends_with("arm") => (
                if arm == "left-arm" {
                    ("Left arm", "Brazo izquierdo")
                } else {
                    ("Right arm", "Brazo derecho")
                },
                vec![
                    ("upper", "upper arm", "brazo", v.reach * 0.55),
                    ("middle", "elbow", "codo", 0.0),
                    ("lower", "forearm", "antebrazo", -v.reach * 0.5),
                    ("wrist", "wrist", "muñeca", -v.reach * 0.95),
                ],
            ),
            leg => (
                if leg == "left-leg" {
                    ("Left leg", "Pierna izquierda")
                } else {
                    ("Right leg", "Pierna derecha")
                },
                vec![
                    ("thigh", "thigh", "muslo", v.reach * 0.6),
                    ("knee", "knee", "rodilla", 0.0),
                    ("calf", "calf", "pantorrilla", -v.reach * 0.5),
                    ("ankle", "ankle", "tobillo", -v.reach * 0.95),
                ],
            ),
        };
        for (key, en, es, along) in levels {
            // All round the torso, on the four sides of everything else.
            for (side, side_en, side_es, angle) in ROUND.iter().step_by(if v.key == "torso" { 1 } else { 2 })
            {
                out.push(Spot {
                    key: format!("{}.{key}.{side}", v.key),
                    name: (format!("{}, {en}, {side_en}", names.0), format!("{}, {es}, {side_es}", names.1)),
                    volume: v,
                    angle: *angle,
                    along,
                });
            }
        }
    }
    out
}

/// The words that tell what a piece is, in the two languages, without accents.
fn says(name: &str, words: &[&str]) -> bool {
    words.iter().any(|w| name.contains(w))
}

fn plain(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

impl Session {
    /// What takes a volume from the body standing by itself to how it stands.
    fn volume_there(&mut self, key: &str) -> Frame {
        let body = self.ensure_shape();
        body.standing.volume_frame(key, &body.pose)
    }

    fn volumes_here(&mut self) -> Vec<Volume> {
        let mut all = volumes(&self.figure().0);
        for v in &mut all {
            v.frame = after(&self.volume_there(v.key), &v.frame);
        }
        all
    }

    fn spots_here(&mut self) -> Vec<Spot> {
        let here = self.volumes_here();
        let mut all = spots(&self.figure().0);
        for s in &mut all {
            if let Some(v) = here.iter().find(|v| v.key == s.volume.key) {
                s.volume = *v;
            }
        }
        all
    }

    pub(super) fn volume_lines(&mut self) -> Vec<Vec3> {
        let mut lines = Vec::new();
        for v in self.volumes_here() {
            let rings = 4;
            for r in 0..=rings {
                let y = v.reach * (2.0 * r as f32 / rings as f32 - 1.0);
                for k in 0..24 {
                    lines.extend([v.surface(k as f32 * 15.0, y), v.surface((k + 1) as f32 * 15.0, y)]);
                }
            }
            for k in 0..8 {
                let a = k as f32 * 45.0;
                lines.extend([v.surface(a, -v.reach), v.surface(a, v.reach)]);
            }
        }
        lines
    }

    /// The volume a piece stands on, where on it, and the arrangement point nearest to that.
    fn standing(&mut self, id: Id) -> Result<Option<(Volume, Stand, Spot, f32)>, CommandError> {
        let (all, points) = (self.volumes_here(), self.spots_here());
        let piece = self.pattern(id)?;
        let found = all
            .into_iter()
            .filter_map(|v| v.locate(piece).map(|(s, far)| (v, s, far)))
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((v, s, _)) = found else { return Ok(None) };
        let here = v.surface(s.angle, s.along);
        let near = points
            .into_iter()
            .filter(|p| p.volume.key == v.key)
            .map(|p| (p.volume.surface(p.angle, p.along).distance(here), p))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        Ok(near.map(|(far, spot)| (v, s, spot, far)))
    }

    fn where_json(&mut self, id: Id) -> CommandResult {
        Ok(match self.standing(id)? {
            None => Json::obj().with("placed", false.into()),
            Some((v, s, spot, far)) => Json::obj()
                .with("placed", true.into())
                .with("volume", Json::str(v.key))
                .with("point", Json::str(spot.key))
                .with("name", Json::obj().with("en", spot.name.0.into()).with("es", spot.name.1.into()))
                // How far the piece has been slid from that point.
                .with("away", Json::f32(far))
                .with("around", Json::f32(s.angle))
                .with("along", Json::f32(s.along))
                .with("offset", Json::f32(s.offset))
                .with("orientation", Json::str(ORIENTATIONS[s.turn]))
                .with("flat", s.flat.into()),
        })
    }

    fn arrange_on_point(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        let wanted = a.text("point")?.unwrap_or("");
        let all = self.spots_here();
        let spot = all.iter().find(|s| s.key == wanted);
        let spot = spot.ok_or_else(|| {
            CommandError::bad(format!("there is no arrangement point '{wanted}'; arrange.points lists them"))
        })?;
        let offset = a.number("offset", -100.0, 500.0)?.unwrap_or(0.0);
        let turn = super::word(a, "orientation", ORIENTATIONS)?.unwrap_or(0);
        let flat = a.flag("flat")?.unwrap_or(self.seeing.preferences.flat);
        let stand = Stand { angle: spot.angle, along: spot.along, offset, turn, flat };
        let piece = self.pattern_mut(id)?;
        piece.placement = spot.volume.place(piece, stand);
        // Its mirror image goes to the same point of the other side, when there is one.
        let other = wanted.replace("left", "?").replace("right", "left").replace('?', "right");
        let mirrored = self.doc.twins.iter().filter(|t| t.mirrored).find_map(|t| t.other(id));
        let both = all.iter().find(|s| s.key == other && other != wanted);
        if let (Some(twin), Some(spot)) = (mirrored, both) {
            let stand = Stand { angle: spot.angle, along: spot.along, ..stand };
            let piece = self.pattern_mut(twin)?;
            piece.placement = spot.volume.place(piece, stand);
        }
        Ok(Json::obj())
    }

    fn arrange_adjust(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("pattern")?;
        let Some((v, mut s, _, _)) = self.standing(id)? else {
            return Err(CommandError::refused(
                "this piece does not stand on a volume of the mannequin; put it on an arrangement point first",
            ));
        };
        s.angle = a.number("around", -360.0, 360.0)?.unwrap_or(s.angle);
        s.along = a.number("along", -v.reach - 100.0, v.reach + 100.0)?.unwrap_or(s.along);
        s.offset = a.number("offset", -100.0, 500.0)?.unwrap_or(s.offset);
        s.turn = super::word(a, "orientation", ORIENTATIONS)?.unwrap_or(s.turn);
        s.flat = a.flag("flat")?.unwrap_or(s.flat);
        let piece = self.pattern_mut(id)?;
        piece.placement = v.place(piece, s);
        self.where_json(id)
    }

    /// Turns a piece over where it stands, keeping its curve round the body.
    fn turn_over(&mut self, a: &Args<'_>) -> CommandResult {
        let upright = a.choice("axis")? == Some("vertical");
        let id = a.need_id("pattern")?;
        if self.standing(id)?.is_none() {
            return Err(CommandError::refused(
                "this piece does not stand on a volume of the mannequin; put it on an arrangement point first",
            ));
        }
        let piece = self.pattern_mut(id)?;
        let (lo, hi) = piece.bounds();
        let (p, f) = (piece.placement, piece.placement.frame());
        let middle = p.apply((lo + hi) * 0.5);
        // Half a turn about its own height or its own width: the outside faces in, and the curve,
        // now on the other side, still goes round the body.
        let half = if upright {
            Frame { x: f.x, y: -f.y, z: -f.z, ..f }
        } else {
            Frame { x: -f.x, y: f.y, z: -f.z, ..f }
        };
        let (yaw, pitch, roll) = half.euler_deg();
        let turned = Placement { yaw, pitch, roll, radius: -p.radius, origin: Vec3::ZERO };
        piece.placement = Placement { origin: middle - turned.apply((lo + hi) * 0.5), ..turned };
        Ok(Json::obj())
    }

    /// Lays pieces out in the room flat, as they lie on the table, in front of the mannequin.
    fn arrange_flat(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("patterns", limits::MAX_PATTERNS)?;
        self.known(&chosen)?;
        let front = self.figure().0.front + 300.0;
        let middle = self.figure().0.height * 0.6;
        let all: Vec<Vec2> =
            self.doc.patterns.iter().flat_map(|p| p.outline().into_iter().map(|q| p.to_table(q))).collect();
        if all.is_empty() {
            return Err(CommandError::refused("there are no pieces"));
        }
        let (lo, hi) = cc_core::geom::bounds(&all);
        let c = (lo + hi) * 0.5;
        // The lowest piece stays off the floor.
        let lift = (middle - (c.y - lo.y)).max(30.0) + (c.y - lo.y);
        let mut moved = 0usize;
        for p in &mut self.doc.patterns {
            if chosen.is_empty() || chosen.contains(&p.id) {
                let origin = v3(p.position.x - c.x, p.position.y - c.y + lift, front);
                p.placement = Placement { origin, yaw: 0.0, pitch: 0.0, roll: p.rotation, radius: 0.0 };
                moved += 1;
            }
        }
        Ok(Json::obj().with("pieces", moved.into()))
    }

    /// The rigid move a command asks for, about the middle of what is moved.
    fn motion(a: &Args<'_>, about: Vec3) -> Result<impl Fn(Vec3) -> Vec3, CommandError> {
        let n = |name, limit: f32| a.number(name, -limit, limit).map(|v| v.unwrap_or(0.0));
        let shift = v3(n("dx", ROOM)?, n("dy", ROOM)?, n("dz", ROOM)?);
        let axis = v3(n("ux", 1e6)?, n("uy", 1e6)?, n("uz", 1e6)?).normalized();
        let angle = n("angle", 3600.0)?.to_radians();
        if angle != 0.0 && axis == Vec3::ZERO {
            return Err(CommandError::bad("to turn, give the axis as ux, uy, uz"));
        }
        let (s, c) = angle.sin_cos();
        Ok(move |p: Vec3| {
            let d = p - about;
            about + d * c + axis.cross(d) * s + axis * (axis.dot(d) * (1.0 - c)) + shift
        })
    }

    fn arrange_move(&mut self, a: &Args<'_>) -> CommandResult {
        let (patterns, mut props) = (a.ids("patterns", 2000)?, a.ids("objects", 2000)?);
        // What is grouped goes together.
        props = props.into_iter().flat_map(|p| self.doc.moves_with(p)).collect();
        props.sort_unstable();
        props.dedup();
        self.known(&patterns)?;
        if let Some(&p) = props.iter().find(|&&p| self.doc.prop(p).is_none()) {
            return Err(CommandError::not_found("object", p));
        }
        if patterns.is_empty() && props.is_empty() {
            return Err(CommandError::bad("say what to move: patterns or objects"));
        }
        if props.iter().any(|&p| self.doc.prop(p).is_some_and(|p| p.attach.is_some())) {
            return Err(CommandError::refused("an object fastened to the cloth moves with it"));
        }
        let mut middles: Vec<Vec3> = Vec::new();
        for p in self.doc.patterns.iter().filter(|p| patterns.contains(&p.id)) {
            let (lo, hi) = p.bounds();
            middles.push(self.doc.start(p).at((lo + hi) * 0.5));
        }
        middles.extend(props.iter().filter_map(|&p| self.doc.prop(p)).map(|p| p.origin));
        let about = middles.iter().fold(Vec3::ZERO, |s, &m| s + m) / middles.len() as f32;
        let to = Session::motion(a, about)?;
        let turned = |origin: Vec3, f: Frame| {
            let moved = to(origin);
            let d = |v: Vec3| to(origin + v) - moved;
            let frame = Frame { origin: moved, x: d(f.x), y: d(f.y), z: d(f.z) };
            (moved, frame.euler_deg())
        };
        let near = |p: Vec3| p.x.abs().max(p.y.abs()).max(p.z.abs()) <= limits::COORD;
        for id in patterns {
            let p = &mut self.pattern_mut(id)?.placement;
            let (origin, (yaw, pitch, roll)) = turned(p.origin, p.frame());
            if !near(origin) {
                return Err(CommandError::refused("that is too far away"));
            }
            *p = Placement { origin, yaw, pitch, roll, radius: p.radius };
        }
        for id in props {
            let Some(p) = self.doc.prop_mut(id) else { continue };
            let (origin, angles) = turned(p.origin, Frame::from_euler_deg(p.origin, p.yaw, p.pitch, p.roll));
            if !near(origin) {
                return Err(CommandError::refused("that is too far away"));
            }
            (p.origin, (p.yaw, p.pitch, p.roll)) = (origin, angles);
        }
        Ok(Json::obj())
    }

    /// Stands a piece or an object on a point of a surface, facing away from it.
    fn arrange_at(&mut self, a: &Args<'_>) -> CommandResult {
        let n = |name, limit: f32| a.need_number(name, -limit, limit);
        let at = v3(n("x", limits::COORD)?, n("y", limits::COORD)?, n("z", limits::COORD)?);
        let out = v3(n("nx", 1e6)?, n("ny", 1e6)?, n("nz", 1e6)?).normalized();
        if out == Vec3::ZERO {
            return Err(CommandError::bad("the direction it faces cannot be zero"));
        }
        let lift = a.number("lift", 0.0, 500.0)?.unwrap_or(12.0);
        let up = if out.y.abs() < 0.95 { Vec3::Y } else { -Vec3::Z * out.y.signum() };
        let y = (up - out * up.dot(out)).normalized();
        let f = Frame { origin: at + out * lift, x: y.cross(out), y, z: out };
        let (yaw, pitch, roll) = f.euler_deg();
        match (a.id("pattern")?, a.id("object")?) {
            (Some(id), None) => {
                let p = self.pattern_mut(id)?;
                let (lo, hi) = p.bounds();
                let placed =
                    Placement { origin: Vec3::ZERO, yaw, pitch, roll, radius: p.placement.radius.max(0.0) };
                p.placement = Placement { origin: f.origin - placed.apply((lo + hi) * 0.5), ..placed };
            }
            (None, Some(id)) => {
                let p = self.doc.prop_mut(id).ok_or_else(|| CommandError::not_found("object", id))?;
                if p.attach.is_some() {
                    return Err(CommandError::refused("an object fastened to the cloth moves with it"));
                }
                (p.origin, p.yaw, p.pitch, p.roll) = (at, yaw, pitch, roll);
            }
            _ => return Err(CommandError::bad("give either a pattern or an object")),
        }
        Ok(Json::obj())
    }

    /// Arranges the pieces whose names say what they are. Two of a kind go to the two sides as they
    /// lie on the table: the one further to the right there is the one of the mannequin's left.
    fn arrange_auto(&mut self, a: &Args<'_>) -> CommandResult {
        let chosen = a.ids("patterns", limits::MAX_PATTERNS)?;
        self.known(&chosen)?;
        let (l, here) = (self.figure().0, self.volumes_here());
        let all = volumes(&l);
        let volume = |key: &str| all.iter().find(|v| v.key == key).copied();
        #[derive(Clone, Copy, PartialEq)]
        enum Part {
            Sleeve,
            Cuff,
            Collar,
            Band,
            Leg { back: bool },
            Body { back: bool, low: bool },
        }
        let mut found: Vec<(Id, Part, Option<f32>, f32)> = Vec::new();
        let mut left_out = Vec::new();
        for p in self.doc.patterns.iter().filter(|p| chosen.is_empty() || chosen.contains(&p.id)) {
            let name = plain(&p.name);
            let side = match (says(&name, &["left", "izquierd"]), says(&name, &["right", "derech"])) {
                (true, false) => Some(1.0),
                (false, true) => Some(-1.0),
                _ => None,
            };
            let back = says(&name, &["back", "espalda", "traser"]);
            let front = says(&name, &["front", "delanter"]);
            let part = if says(&name, &["cuff", "puno"]) {
                Part::Cuff
            } else if says(&name, &["sleeve", "manga"]) {
                Part::Sleeve
            } else if says(&name, &["collar", "cuello"]) {
                Part::Collar
            } else if says(&name, &["waistband", "cinturilla", "pretina"]) {
                Part::Band
            } else if says(&name, &["leg", "pierna", "pernera", "trouser", "pantalon"])
                || (side.is_some() && (back || front) && p.bounds().1.y - p.bounds().0.y > l.crotch_y * 0.85)
            {
                Part::Leg { back }
            } else if back || front {
                Part::Body { back, low: says(&name, &["skirt", "falda"]) }
            } else {
                left_out.push(p.id);
                continue;
            };
            found.push((p.id, part, side, p.position.x));
        }
        let pairs = found.clone();
        for (id, part, side, x) in found {
            // Without a side in its name, the side is where it lies next to the other of its kind.
            let others: Vec<f32> = pairs.iter().filter(|o| o.0 != id && o.1 == part).map(|o| o.3).collect();
            let side = side.or(match others[..] {
                [other] if (other - x).abs() > 1.0 => Some(if x > other { 1.0 } else { -1.0 }),
                _ => None,
            });
            let piece = self.pattern(id)?;
            let (lo, hi) = piece.bounds();
            let tall = hi.y - lo.y;
            let named = |left: &'static str, right: &'static str| {
                side.and_then(|s| volume(if s > 0.0 { left } else { right }))
            };
            let mut stand = Stand { angle: 0.0, along: 0.0, offset: 0.0, turn: 0, flat: false };
            let v = match part {
                Part::Sleeve => named("left-arm", "right-arm").inspect(|v| {
                    // From the shoulder down, its middle on the outside of the arm.
                    stand.along = v.reach - tall * 0.5;
                    stand.angle = 90.0 * side.unwrap_or(1.0);
                }),
                Part::Cuff => named("left-arm", "right-arm").inspect(|v| {
                    stand.along = -v.reach + tall * 0.5;
                    stand.angle = 90.0 * side.unwrap_or(1.0);
                }),
                Part::Collar => volume("neck").inspect(|_| stand.angle = 180.0),
                Part::Band => volume("torso").inspect(|v| stand.along = l.waist_y - v.frame.origin.y),
                Part::Leg { back } => named("left-leg", "right-leg").inspect(|v| {
                    stand.along = l.waist_y - tall * 0.5 - v.frame.origin.y;
                    stand.angle = if back { 180.0 } else { 0.0 };
                }),
                Part::Body { back, low } => volume("torso").inspect(|v| {
                    let top = if low { l.waist_y } else { l.neck_y };
                    stand.along = top - tall * 0.5 - v.frame.origin.y;
                    let aside =
                        if others.len() == 1 || side.is_some() { 40.0 * side.unwrap_or(0.0) } else { 0.0 };
                    stand.angle = if back { 180.0 - aside } else { aside };
                }),
            };
            // Worked out on the body standing by itself, and put where that part of it is.
            match v.and_then(|v| here.iter().find(|h| h.key == v.key)) {
                Some(v) => {
                    let piece = self.pattern_mut(id)?;
                    piece.placement = v.place(piece, stand);
                }
                None => left_out.push(id),
            }
        }
        let placed = self.doc.patterns.len().min(if chosen.is_empty() { usize::MAX } else { chosen.len() })
            - left_out.len();
        if placed == 0 {
            return Err(CommandError::refused(
                "no piece says in its name what it is (front, back, sleeve, collar, cuff, leg, waistband)",
            ));
        }
        left_out.sort_unstable();
        Ok(Json::obj()
            .with("placed", placed.into())
            .with("leftOut", Json::Arr(left_out.into_iter().map(|i| i.into()).collect())))
    }

    pub(super) fn edit_arrange(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "arrange.on-point" => self.arrange_on_point(a),
            "arrange.adjust" => self.arrange_adjust(a),
            "arrange.turn-over" => self.turn_over(a),
            "arrange.flat" => self.arrange_flat(a),
            "arrange.move" => self.arrange_move(a),
            "arrange.at" => self.arrange_at(a),
            "arrange.auto" => self.arrange_auto(a),
            _ => return None,
        })
    }

    pub(super) fn query_arrange(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "arrange.points" => {
                let list = self
                    .spots_here()
                    .into_iter()
                    .map(|s| {
                        Json::obj()
                            .with("point", Json::str(s.key))
                            .with("volume", Json::str(s.volume.key))
                            .with("name", Json::obj().with("en", s.name.0.into()).with("es", s.name.1.into()))
                            .with("at", vec3_json(s.volume.surface(s.angle, s.along)))
                            .with("out", vec3_json(s.volume.out(s.angle)))
                    })
                    .collect();
                Ok(Json::obj().with("points", Json::Arr(list)))
            }
            "arrange.where" => a.need_id("pattern").and_then(|id| self.where_json(id)),
            _ => return None,
        })
    }

    pub(super) fn session_arrange(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "cloth.move" => (|| {
                let ids = a.ids("patterns", 2000)?;
                self.known(&ids)?;
                self.ensure_cloth()?;
                let cloth = self.cloth.as_mut().expect("the cloth was just built");
                let pos = cloth.positions_mm();
                let of: Vec<Vec3> = cloth
                    .pieces
                    .iter()
                    .filter(|p| ids.contains(&p.pattern))
                    .flat_map(|p| p.first_point as usize..(p.first_point + p.point_count) as usize)
                    .map(|i| pos[i])
                    .collect();
                let first = *of.first().ok_or_else(|| CommandError::bad("say which pieces to move"))?;
                let (lo, hi) = of.iter().fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)));
                let to = Session::motion(a, (lo + hi) * 0.5)?;
                ids.iter().for_each(|&id| {
                    cloth.put(id, |_, p| to(p));
                });
                Ok(self.cloth_json())
            })(),
            "cloth.reset-pieces" => (|| {
                let ids = a.ids("patterns", 2000)?;
                self.known(&ids)?;
                if ids.is_empty() {
                    return Err(CommandError::bad("say which pieces to put back"));
                }
                self.ensure_cloth()?;
                let cloth = self.cloth.as_mut().expect("the cloth was just built");
                for p in self.doc.patterns.iter().filter(|p| ids.contains(&p.id)) {
                    let start = self.doc.start(p);
                    cloth.put(p.id, |flat, _| start.at(flat));
                }
                Ok(self.cloth_json())
            })(),
            _ => return None,
        })
    }
}
