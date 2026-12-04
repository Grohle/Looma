//! The project file: a garment document as JSON text (`.looma`).
//!
//! Reading is all or nothing and never trusts the file: every number is checked to be finite and
//! within the limits of `doc::limits`, every reference is checked to exist, and a file written by
//! a newer version is refused rather than half understood.

use crate::doc::{
    limits, Allowance, AllowanceCorner, Attach, Avatar, Body, Cutting, Document, EdgeRef, Elastic, Fabric,
    FabricInfo, Id, Inner, Look, Measured, Notch, NotchDirection, NotchPlacement, NotchShape, Note, Pattern,
    Pin, Placement, Point, Prop, Role, Seam, Side, SimSettings, Solver, Stage, Symbol, SymbolLine, Tack,
    TackEnd, TackLine, Taper, Twin, Unit, Weave,
};
use crate::figure::{Bones, Figure, Pose, Rigging};
use crate::json::Json;
use crate::math::{v2, v3, Vec2, Vec3};
use crate::meshio::TriMesh;
use crate::recording::Recording;
use std::sync::Arc;

pub const FORMAT: &str = "looma-project";
/// Raised when a change makes older readers misread a file. New optional fields do not raise it.
/// 2: pins, elastics, layers and the choice of simulator change how the garment hangs, and version
/// 0.1.0 would have dropped them without a word.
pub const SCHEMA: u32 = 2;
/// File name extension, without the dot.
pub const EXTENSION: &str = "looma";

#[derive(Clone, Debug, PartialEq)]
pub enum ProjectError {
    /// The text is not JSON.
    NotJson(String),
    /// It is JSON, but not a Looma project.
    NotAProject,
    /// It is a file of fabrics, to be brought in from their list.
    Fabrics,
    /// Written by a newer version of the application.
    NewerVersion(u32),
    /// A project whose contents do not hold together; the string says where.
    Damaged(String),
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::NotJson(m) => write!(f, "the file is not valid JSON: {m}"),
            ProjectError::NotAProject => write!(f, "the file is not a Looma project"),
            ProjectError::Fabrics => {
                write!(f, "the file has fabrics, not a garment: open it from the list of fabrics")
            }
            ProjectError::NewerVersion(v) => {
                write!(f, "the project was saved by a newer version (schema {v}, this version reads up to {SCHEMA})")
            }
            ProjectError::Damaged(m) => write!(f, "the project is damaged: {m}"),
        }
    }
}

impl std::error::Error for ProjectError {}

pub(crate) fn vec2_json(p: Vec2) -> Json {
    Json::Arr(vec![Json::f32(p.x), Json::f32(p.y)])
}

fn vec3_json(p: Vec3) -> Json {
    Json::Arr(vec![Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)])
}

/// `#rrggbb` for an sRGB colour with channels 0 to 1.
pub fn color_to_hex(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// Reads `#rgb` or `#rrggbb`.
pub fn color_from_hex(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#')?;
    if !h.is_ascii() {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok();
    match h.len() {
        3 => Some([
            digit(0)? as f32 * 17.0 / 255.0,
            digit(1)? as f32 * 17.0 / 255.0,
            digit(2)? as f32 * 17.0 / 255.0,
        ]),
        6 => {
            let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
            Some([byte(0)? as f32 / 255.0, byte(2)? as f32 / 255.0, byte(4)? as f32 / 255.0])
        }
        _ => None,
    }
}

pub fn pattern_json(p: &Pattern) -> Json {
    let points = points_json(&p.points);
    let mut o = Json::obj()
        .with("id", p.id.into())
        .with("name", Json::str(&p.name))
        .with("fabric", p.fabric.into())
        .with("position", vec2_json(p.position))
        .with("rotation", p.rotation.into())
        .with("points", points)
        .with("placement", placement_json(&p.placement));
    if let Some(d) = p.particle_distance {
        o.set("particleDistance", d.into());
    }
    if p.layer != 0 {
        o.set("layer", (p.layer as f32).into());
    }
    if p.frozen {
        o.set("frozen", true.into());
    }
    let c = &p.cutting;
    if *c != Cutting::default() {
        o.set("cutting", cutting_json(c));
    }
    if !p.inner.is_empty() {
        o.set("inner", Json::Arr(p.inner.iter().map(inner_json).collect()));
    }
    o
}

fn twin_json(t: &Twin) -> Json {
    Json::obj()
        .with("a", t.a.into())
        .with("b", t.b.into())
        .with("mirrored", t.mirrored.into())
        .with("sewing", t.sewing.into())
}

pub fn inner_json(l: &Inner) -> Json {
    Json::obj()
        .with("id", l.id.into())
        .with("points", points_json(&l.points))
        .with("closed", l.closed.into())
        .with("hole", l.hole.into())
        .with("fold", l.fold.into())
        .with("foldStrength", l.fold_strength.into())
        .with("taper", l.taper.key().into())
        .with("locked", l.locked.into())
        .with("guide", l.guide.into())
}

pub(crate) fn points_json(list: &[Point]) -> Json {
    let point = |pt: &Point| {
        let mut o = Json::obj().with("id", pt.id.into()).with("p", vec2_json(pt.p));
        if !pt.curve.is_empty() {
            o.set("curve", Json::Arr(pt.curve.iter().map(|&c| vec2_json(c)).collect()));
            if pt.bezier {
                o.set("bezier", true.into());
            }
        }
        o
    };
    Json::Arr(list.iter().map(point).collect())
}

pub fn placement_json(p: &Placement) -> Json {
    Json::obj()
        .with("origin", vec3_json(p.origin))
        .with("yaw", p.yaw.into())
        .with("pitch", p.pitch.into())
        .with("roll", p.roll.into())
        .with("radius", p.radius.into())
}

pub fn seam_json(s: &Seam) -> Json {
    let edge = |e: EdgeRef| Json::obj().with("pattern", e.pattern.into()).with("point", e.point.into());
    let span = |s: [f32; 2]| Json::Arr(vec![Json::f32(s[0]), Json::f32(s[1])]);
    Json::obj()
        .with("id", s.id.into())
        .with("a", edge(s.a))
        .with("b", edge(s.b))
        .with("spanA", span(s.span_a))
        .with("spanB", span(s.span_b))
        .with("group", s.group.map_or(Json::Null, Json::from))
        .with("active", s.active.into())
        .with("tension", s.tension.into())
        .with("tensionStrength", s.tension_strength.into())
        .with("fold", s.fold.into())
        .with("foldStrength", s.fold_strength.into())
        .with("flip", s.flip.into())
}

/// How a fabric looks, besides its colour.
pub fn look_json(o: Json, l: &Look) -> Json {
    let mut o = o
        .with("weave", Json::str(l.weave.key()))
        .with("weftColor", Json::str(color_to_hex(l.weft_color)))
        .with("threads", l.threads_per_cm.into())
        .with("depth", l.depth.into())
        .with("fuzz", l.fuzz.into())
        .with("roughness", l.roughness.into());
    let material = l.material.to_json();
    if material != Json::obj() {
        o.set("material", material);
    }
    o
}

/// The sides that do not look like the face: `back` and `edge`.
pub(crate) fn sides_json(mut o: Json, sides: &[Option<Side>; 2]) -> Json {
    for (key, side) in SIDES.iter().zip(sides) {
        if let Some(s) = side {
            let own = Json::obj()
                .with("color", Json::str(color_to_hex(s.color)))
                .with("sameColor", s.same_color.into());
            o.set(key, look_json(own, &s.look));
        }
    }
    o
}

const SIDES: [&str; 2] = ["back", "edge"];

pub(crate) fn read_sides(o: &Obj<'_>, images: &[Id]) -> Result<[Option<Side>; 2], ProjectError> {
    let mut out = [None; 2];
    for (key, to) in SIDES.iter().zip(&mut out) {
        if o.json.get(key).is_some_and(|s| !s.is_null()) {
            let s = o.child(key)?;
            let color = s.json.get("color").and_then(Json::as_str).and_then(color_from_hex);
            *to = Some(Side {
                color: color.ok_or_else(|| damaged(&s.at("color"), "is not a colour like #a1b2c3"))?,
                same_color: s.flag_or("sameColor", false)?,
                look: read_look(&s, images)?,
            });
        }
    }
    Ok(out)
}

pub fn fabric_json(f: &Fabric) -> Json {
    let mut o = Json::obj()
        .with("id", f.id.into())
        .with("name", Json::str(&f.name))
        .with("color", Json::str(color_to_hex(f.color)))
        .with("weight", f.weight.into())
        .with("thickness", f.thickness.into())
        .with("stretchWeft", f.stretch_weft.into())
        .with("stretchWarp", f.stretch_warp.into())
        .with("shear", f.shear.into())
        .with("bendWeft", f.bend_weft.into())
        .with("bendWarp", f.bend_warp.into())
        .with("friction", f.friction.into());
    for (key, text) in [
        ("item", &f.info.item),
        ("classification", &f.info.classification),
        ("supplier", &f.info.supplier),
        ("owner", &f.info.owner),
    ] {
        if !text.is_empty() {
            o.set(key, Json::str(text));
        }
    }
    if let Some(folder) = f.folder {
        o.set("folder", folder.into());
    }
    if let Some(bias) = f.bend_bias {
        o.set("bendBias", bias.into());
    }
    if f.damping > 0.0 {
        o.set("damping", f.damping.into());
    }
    if f.buckle_ratio > 0.0 {
        o.set("buckleRatio", f.buckle_ratio.into());
    }
    let base = Fabric::new(0, "");
    if f.buckle_weft != base.buckle_weft || f.buckle_warp != base.buckle_warp {
        o.set("buckleWeft", f.buckle_weft.into());
        o.set("buckleWarp", f.buckle_warp.into());
    }
    if let Some(v) = f.buckle_ratio_bias {
        o.set("buckleRatioBias", v.into());
    }
    if let Some(v) = f.buckle_bias {
        o.set("buckleBias", v.into());
    }
    sides_json(look_json(o, &f.look), &f.sides).with(
        "measured",
        f.measured.map_or(Json::Null, |m| {
            Json::obj()
                .with("stretch", m.stretch.into())
                .with("shear", m.shear.into())
                .with("bend", m.bend.into())
                .with("damping", m.damping.into())
        }),
    )
}

fn pin_json(p: &Pin) -> Json {
    Json::obj()
        .with("id", p.id.into())
        .with("pattern", p.pattern.into())
        .with("at", vec2_json(p.at))
        .with("to", vec3_json(p.to))
}

fn cutting_json(c: &Cutting) -> Json {
    let notches = c.notches.iter().map(|n| {
        Json::obj()
            .with("id", n.id.into())
            .with("point", n.point.into())
            .with("at", n.at.into())
            .with("shape", Json::str(n.shape.key()))
            .with("length", n.length.into())
            .with("angle", n.angle.into())
            .with("name", Json::str(&n.name))
            .with("flip", n.flip.into())
            .with("direction", Json::str(n.direction.key()))
            .with("placement", Json::str(n.placement.key()))
            .with("wedge", Json::Arr(n.wedge.iter().map(|p| vec2_json(*p)).collect()))
    });
    let notes = c.notes.iter().map(|n| {
        Json::obj()
            .with("id", n.id.into())
            .with("text", Json::str(&n.text))
            .with("at", vec2_json(n.at))
            .with("angle", n.angle.into())
    });
    let symbols = c.symbols.iter().map(|s| {
        Json::obj()
            .with("id", s.id.into())
            .with("point", s.point.into())
            .with("at", s.at.into())
            .with("line", Json::str(s.line.key()))
            .with("name", Json::str(&s.name))
            .with("flip", s.flip.into())
    });
    let allowances = c.allowances.iter().map(|a| {
        Json::obj()
            .with("point", a.point.into())
            .with("width", a.width.into())
            .with("corner", Json::str(a.corner.key()))
    });
    Json::obj()
        .with("locked", c.locked.into())
        .with("grain", c.grain.into())
        .with("count", c.count.into())
        .with("role", Json::str(c.role.key()))
        .with("stage", Json::str(c.stage.key()))
        .with("notches", Json::Arr(notches.collect()))
        .with("notes", Json::Arr(notes.collect()))
        .with("allowances", Json::Arr(allowances.collect()))
        .with("symbols", Json::Arr(symbols.collect()))
}

fn read_cutting(o: &Obj<'_>, points: &[Point]) -> Result<Cutting, ProjectError> {
    let base = Cutting::default();
    let word = |key: &str| o.json.get(key).and_then(Json::as_str).unwrap_or("");
    let edge = |o: &Obj<'_>| -> Result<Id, ProjectError> {
        let id = o.id("point")?;
        if points.iter().any(|p| p.id == id) {
            Ok(id)
        } else {
            Err(damaged(&o.at("point"), "names an edge that does not exist"))
        }
    };
    let mut c = Cutting {
        locked: o.flag_or("locked", false)?,
        grain: o.num_or("grain", -360.0, 360.0, 0.0)?,
        count: o.num_or("count", 0.0, 1000.0, 1.0)?.round() as u32,
        role: Role::from_key(word("role")).unwrap_or(base.role),
        stage: Stage::from_key(word("stage")).unwrap_or(base.stage),
        ..base
    };
    for (i, n) in o.list("notches", limits::MAX_POINTS)?.iter().enumerate() {
        let n = Obj::new(n, format!("{}.notches[{i}]", o.path))?;
        let wedge = n
            .json
            .get("wedge")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .enumerate()
            .map(|(k, q)| read_vec2(q, &format!("{}.wedge[{k}]", n.path)))
            .collect::<Result<Vec<_>, _>>()?;
        c.notches.push(Notch {
            id: n.id("id")?,
            point: edge(&n)?,
            at: n.num("at", 0.0, 1.0)?,
            shape: n
                .json
                .get("shape")
                .and_then(Json::as_str)
                .and_then(NotchShape::from_key)
                .unwrap_or(NotchShape::Slit),
            length: n.num_or("length", 0.5, 100.0, 5.0)?,
            angle: n.num_or("angle", -80.0, 80.0, 0.0)?,
            name: n.json.get("name").and_then(Json::as_str).unwrap_or("").chars().take(120).collect(),
            flip: n.flag_or("flip", false)?,
            direction: n
                .json
                .get("direction")
                .and_then(Json::as_str)
                .and_then(NotchDirection::from_key)
                .unwrap_or(NotchDirection::Center),
            placement: n
                .json
                .get("placement")
                .and_then(Json::as_str)
                .and_then(NotchPlacement::from_key)
                .unwrap_or(NotchPlacement::Point),
            wedge,
        });
    }
    for (i, n) in o.list("notes", limits::MAX_POINTS)?.iter().enumerate() {
        let n = Obj::new(n, format!("{}.notes[{i}]", o.path))?;
        c.notes.push(Note {
            id: n.id("id")?,
            text: n.json.get("text").and_then(Json::as_str).unwrap_or("").chars().take(2000).collect(),
            at: n.vec2("at")?,
            angle: n.num_or("angle", -3600.0, 3600.0, 0.0)?,
        });
    }
    for (i, w) in o.list("allowances", limits::MAX_POINTS)?.iter().enumerate() {
        let w = Obj::new(w, format!("{}.allowances[{i}]", o.path))?;
        c.allowances.push(Allowance {
            point: edge(&w)?,
            width: w.num("width", 0.1, 200.0)?,
            corner: w
                .json
                .get("corner")
                .and_then(Json::as_str)
                .and_then(AllowanceCorner::from_key)
                .unwrap_or(AllowanceCorner::Extension),
        });
    }
    for (i, s) in o.list("symbols", limits::MAX_POINTS)?.iter().enumerate() {
        let s = Obj::new(s, format!("{}.symbols[{i}]", o.path))?;
        c.symbols.push(Symbol {
            id: s.id("id")?,
            point: edge(&s)?,
            at: s.num("at", 0.0, 1.0)?,
            line: s
                .json
                .get("line")
                .and_then(Json::as_str)
                .and_then(SymbolLine::from_key)
                .unwrap_or(SymbolLine::PlaceOnFold),
            name: s.json.get("name").and_then(Json::as_str).unwrap_or("").chars().take(120).collect(),
            flip: s.flag_or("flip", false)?,
        });
    }
    Ok(c)
}

fn tack_json(t: &Tack) -> Json {
    let o = Json::obj().with("id", t.id.into()).with("pattern", t.pattern.into()).with("at", vec2_json(t.at));
    match t.to {
        TackEnd::Cloth { pattern, at } => o.with("toPattern", pattern.into()).with("toAt", vec2_json(at)),
        TackEnd::Room(p) => o.with("to", vec3_json(p)),
    }
    .with("thread", t.thread.into())
    .with(
        "line",
        t.line.map_or(Json::Null, |l| {
            let o = Json::obj()
                .with("point", l.edge.point.into())
                .with("span", Json::Arr(vec![l.span[0].into(), l.span[1].into()]))
                .with("reversed", l.reversed.into());
            match l.to_edge {
                Some((e, s)) => o
                    .with("toPoint", e.point.into())
                    .with("toSpan", Json::Arr(vec![s[0].into(), s[1].into()])),
                None => o.with("end", vec3_json(l.end)),
            }
        }),
    )
}

/// The lines of a line tack, on the edges of the pieces its two ends are on.
fn read_tack_line(l: &Json, tack: &Tack, patterns: &[Pattern], path: &str) -> Result<TackLine, ProjectError> {
    let o = Obj::new(l, path.to_string())?;
    let edge = |pattern: Id, key: &str| -> Result<EdgeRef, ProjectError> {
        let e = EdgeRef { pattern, point: o.id(key)? };
        match patterns.iter().find(|p| p.id == pattern).and_then(|p| p.edge_slot(e.point)) {
            Some(_) => Ok(e),
            None => Err(damaged(&o.at(key), "names an edge that does not exist")),
        }
    };
    let span = |key: &str| -> Result<[f32; 2], ProjectError> {
        match o
            .json
            .get(key)
            .and_then(Json::as_array)
            .map(|s| (s.first().and_then(Json::as_f32), s.get(1).and_then(Json::as_f32), s.len()))
        {
            Some((Some(from), Some(to), 2)) if from >= 0.0 && to <= 1.0 && from < to => Ok([from, to]),
            _ => Err(damaged(&o.at(key), "is not a stretch of the edge")),
        }
    };
    let to_edge = match tack.to {
        TackEnd::Cloth { pattern, .. } => Some((edge(pattern, "toPoint")?, span("toSpan")?)),
        TackEnd::Room(_) => None,
    };
    let end = match tack.to {
        TackEnd::Room(_) => read_vec3(o.req("end")?, &o.at("end"))?,
        TackEnd::Cloth { .. } => Vec3::ZERO,
    };
    Ok(TackLine {
        edge: edge(tack.pattern, "point")?,
        span: span("span")?,
        to_edge,
        end,
        reversed: o.flag_or("reversed", false)?,
    })
}

fn elastic_json(e: &Elastic) -> Json {
    Json::obj()
        .with("id", e.id.into())
        .with("pattern", e.edge.pattern.into())
        .with("point", e.edge.point.into())
        .with("ratio", e.ratio.into())
        .with("strength", e.strength.into())
}

pub fn avatar_json(a: &Avatar) -> Json {
    let mut json = Json::obj()
        .with("body", Json::str(a.body.key()))
        .with("height", a.height.into())
        .with("bust", a.bust.into())
        .with("waist", a.waist.into())
        .with("hip", a.hip.into())
        .with("inseam", a.inseam.into())
        .with("visible", a.visible.into());
    if a.figure != Figure::default() {
        json.set("figure", a.figure.to_json());
    }
    json
}

/// A mesh as text: its compact binary form in base64.
fn mesh_json(mesh: &TriMesh) -> Json {
    Json::str(crate::base64::encode(&mesh.to_bytes()))
}

fn read_mesh(json: &Json, path: &str) -> Result<Arc<TriMesh>, ProjectError> {
    let text = json.as_str().ok_or_else(|| damaged(path, "is not text"))?;
    let bytes = crate::base64::decode(text).map_err(|e| damaged(path, &format!("is not base64 ({e})")))?;
    let mesh = TriMesh::from_bytes(&bytes).map_err(|e| damaged(path, &format!("is not a mesh ({e})")))?;
    if mesh.is_empty() {
        return Err(damaged(path, "is an empty mesh"));
    }
    Ok(Arc::new(mesh))
}

/// A prop without its shape: what lists and inspectors need.
pub fn prop_summary_json(p: &Prop) -> Json {
    let mut o = Json::obj()
        .with("id", p.id.into())
        .with("name", Json::str(&p.name))
        .with("color", Json::str(color_to_hex(p.color)))
        .with("origin", vec3_json(p.origin))
        .with("yaw", p.yaw.into())
        .with("pitch", p.pitch.into())
        .with("roll", p.roll.into())
        .with("scale", p.scale.into())
        .with("ware", p.ware.to_json());
    if let Some(a) = p.attach {
        let attach = Json::obj()
            .with("pattern", a.pattern.into())
            .with("at", vec2_json(a.at))
            .with("lift", a.lift.into());
        o.set("attach", attach);
    }
    o
}

pub fn prop_json(p: &Prop) -> Json {
    prop_summary_json(p).with("mesh", mesh_json(&p.mesh))
}

pub fn sim_json(s: &SimSettings) -> Json {
    Json::obj()
        .with("particleDistance", s.particle_distance.into())
        .with("gravity", s.gravity.into())
        .with("substeps", s.substeps.into())
        .with("solver", Json::str(s.solver.key()))
        .with("selfCollision", s.self_collision.into())
        .with("collisionGap", s.collision_gap.into())
        .with("airDamping", s.air_damping.into())
        .with("ground", s.ground.into())
        .with("groundHeight", s.ground_height.into())
        .with("strengthened", Json::Arr(s.strengthened.iter().map(|&id| id.into()).collect()))
        .with("heldOut", Json::Arr(s.held_out.iter().map(|&id| id.into()).collect()))
        .with("muted", Json::Arr(s.muted.iter().map(|&id| id.into()).collect()))
}

/// The document's content, without the file envelope: what the interface and `inspect` see.
pub fn document_json(doc: &Document) -> Json {
    described(doc).with("stage", doc.stage.to_json(false))
}

fn described(doc: &Document) -> Json {
    Json::obj()
        .with("name", Json::str(&doc.name))
        .with("unit", Json::str(doc.unit.key()))
        .with("nextId", doc.next_id.into())
        .with("fabrics", Json::Arr(doc.fabrics.iter().map(fabric_json).collect()))
        .with("patterns", Json::Arr(doc.patterns.iter().map(pattern_json).collect()))
        .with("seams", Json::Arr(doc.seams.iter().map(seam_json).collect()))
        .with("props", Json::Arr(doc.props.iter().map(prop_summary_json).collect()))
        .with("pins", Json::Arr(doc.pins.iter().map(pin_json).collect()))
        .with("elastics", Json::Arr(doc.elastics.iter().map(elastic_json).collect()))
        .with("tacks", Json::Arr(doc.tacks.iter().map(tack_json).collect()))
        .with("twins", Json::Arr(doc.twins.iter().map(twin_json).collect()))
        .with(
            "avatar",
            avatar_json(&doc.avatar)
                .with("imported", doc.avatar.custom.is_some().into())
                .with("rigged", doc.avatar.figure.rig.is_some().into()),
        )
        .with("simulation", sim_json(&doc.sim))
        .with("trims", doc.trims.to_json())
        .with("details", doc.details.to_json())
        .with("production", doc.production.to_json())
        .with("wind", crate::wind::to_json(&doc.wind))
        .with("more", doc.more.to_json())
        .with("artwork", doc.artwork.to_json(false))
        .with("design", doc.design.to_json(false))
}

/// The document as it is stored: like `document_json`, with the shapes of props and of an
/// imported mannequin included.
fn stored_json(doc: &Document) -> Json {
    let mut json = described(doc);
    json.set("props", Json::Arr(doc.props.iter().map(prop_json).collect()));
    let mut avatar = avatar_json(&doc.avatar);
    if let Some(mesh) = &doc.avatar.custom {
        avatar.set("mesh", mesh_json(mesh));
        if let Some(rig) = &doc.avatar.figure.rig {
            avatar.set("rig", rig.to_json());
        }
        if let Some(bones) = &doc.avatar.figure.bones {
            avatar.set("bones", bones.to_json());
        }
    }
    json.set("avatar", avatar);
    json.set("more", doc.more.stored_json());
    json.set("artwork", doc.artwork.to_json(true));
    if doc.stage != crate::stage::Stage::default() {
        json.set("stage", doc.stage.to_json(true));
    }
    json.set("design", doc.design.to_json(true));
    json
}

/// A garment as it is stored, with how it hangs.
pub fn garment_json(doc: &Document, drape: Option<&Drape>) -> Json {
    let mut garment = stored_json(doc);
    if let Some(drape) = drape {
        garment.set("drape", drape.to_json());
    }
    garment
}

/// Reads what `garment_json` wrote. One that is `nested` is a version inside another garment.
pub(crate) fn read_garment(json: &Json, nested: bool) -> Result<(Document, Option<Drape>), ProjectError> {
    let mut doc = read_document(json)?;
    crate::stage::Stage::read(json.get("stage"), &mut doc, nested)?;
    doc.wind = crate::wind::read(json.get("wind"), "garment.wind")?;
    Ok((doc, json.get("drape").and_then(Drape::read)))
}

/// How a garment hung when it was saved. It only means something for the mesh it was made on,
/// which the count and the checksum of its triangles tell.
#[derive(Clone, Debug, PartialEq)]
pub struct Drape {
    pub triangles: u32,
    pub checksum: u32,
    /// One per point of the mesh, in millimetres.
    pub positions: Vec<Vec3>,
    /// How the mannequin stood, when it was still on its way to the pose it was asked for.
    pub pose: Option<Pose>,
    /// It was sewn before the mannequin moved, whatever a crease of the body now holds open.
    pub sewn: bool,
    /// Where the objects that moved with the cloth were, by their id, with their three angles.
    pub objects: Vec<(Id, Vec3, [f32; 3])>,
}

impl Drape {
    fn to_json(&self) -> Json {
        let bytes: Vec<u8> =
            self.positions.iter().flat_map(|p| [p.x, p.y, p.z]).flat_map(f32::to_le_bytes).collect();
        let json = Json::obj()
            .with("triangles", self.triangles.into())
            .with("checksum", self.checksum.into())
            .with("positions", Json::str(crate::base64::encode(&bytes)));
        let json = match &self.pose {
            Some(pose) => json.with("pose", pose.to_json()),
            None => json,
        };
        let json = if self.sewn { json.with("sewn", true.into()) } else { json };
        if self.objects.is_empty() {
            return json;
        }
        let objects = self.objects.iter().map(|(id, p, t)| {
            let place = [p.x, p.y, p.z, t[0], t[1], t[2]].map(Json::f32).to_vec();
            Json::obj().with("object", (*id).into()).with("place", Json::Arr(place))
        });
        json.with("objects", Json::Arr(objects.collect()))
    }

    fn read(json: &Json) -> Option<Drape> {
        let bytes = crate::base64::decode(json.get("positions")?.as_str()?).ok()?;
        if bytes.len() % 12 != 0 {
            return None;
        }
        let at = |c: &[u8], i: usize| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
        let positions: Vec<Vec3> =
            bytes.chunks_exact(12).map(|c| crate::math::v3(at(c, 0), at(c, 4), at(c, 8))).collect();
        // A garment a hundred metres away is not a drape.
        if !positions.iter().all(|p| p.is_finite() && p.length() < 100_000.0) {
            return None;
        }
        Some(Drape {
            triangles: json.get("triangles")?.as_u32()?,
            checksum: json.get("checksum")?.as_u32()?,
            positions,
            pose: match json.get("pose") {
                Some(pose) => Some(Pose::read(pose, "garment.drape.pose").ok()?),
                None => None,
            },
            sewn: json.get("sewn").and_then(Json::as_bool).unwrap_or(false),
            objects: match json.get("objects") {
                None => Vec::new(),
                Some(list) => {
                    let one = |o: &Json| {
                        let place = o.get("place")?.as_array()?;
                        let v: Vec<f32> = place.iter().filter_map(Json::as_f32).collect();
                        let sound = v.len() == 6 && v.iter().all(|n| n.is_finite() && n.abs() < 100_000.0);
                        let id = o.get("object")?.as_u32()?;
                        sound.then(|| (id, crate::math::v3(v[0], v[1], v[2]), [v[3], v[4], v[5]]))
                    };
                    list.as_array()?.iter().map(one).collect::<Option<_>>()?
                }
            },
        })
    }
}

/// The project file's text for a document.
pub fn write(doc: &Document) -> String {
    write_with(doc, None)
}

/// The project file's text for a document and how it hangs.
pub fn write_with(doc: &Document, drape: Option<&Drape>) -> String {
    write_all(doc, drape, None)
}

/// The same with how it moved, when that was recorded.
pub fn write_all(doc: &Document, drape: Option<&Drape>, recording: Option<&Recording>) -> String {
    let mut garment = garment_json(doc, drape);
    if let Some(r) = recording {
        garment.set("recording", r.to_json());
    }
    Json::obj()
        .with("format", Json::str(FORMAT))
        .with("schema", SCHEMA.into())
        .with("app", Json::str(concat!("Looma ", env!("CARGO_PKG_VERSION"))))
        .with("garment", garment)
        .to_pretty()
}

/// Reads a project file's text.
pub fn read(text: &str) -> Result<Document, ProjectError> {
    read_with(text).map(|(doc, _)| doc)
}

/// Reads a project file's text, and how the garment hung if the file says. A drape that cannot be
/// read is left out: it can always be simulated again, and the garment is worth more than it.
pub fn read_with(text: &str) -> Result<(Document, Option<Drape>), ProjectError> {
    read_all(text).map(|(doc, drape, _)| (doc, drape))
}

/// The same with how it moved, which is left out like a drape when it cannot be read.
pub fn read_all(text: &str) -> Result<(Document, Option<Drape>, Option<Recording>), ProjectError> {
    let root = Json::parse(text).map_err(|e| ProjectError::NotJson(e.to_string()))?;
    if root.get("format").and_then(Json::as_str) == Some("looma-fabrics") {
        return Err(ProjectError::Fabrics);
    }
    if root.get("format").and_then(Json::as_str) != Some(FORMAT) {
        return Err(ProjectError::NotAProject);
    }
    let schema = root.get("schema").and_then(Json::as_u32).ok_or(ProjectError::NotAProject)?;
    if schema > SCHEMA {
        return Err(ProjectError::NewerVersion(schema));
    }
    let garment = root.get("garment").ok_or_else(|| damaged("garment", "is missing"))?;
    let (doc, drape) = read_garment(garment, false)?;
    Ok((doc, drape, garment.get("recording").and_then(Recording::read)))
}

pub(crate) fn damaged(path: &str, what: &str) -> ProjectError {
    ProjectError::Damaged(format!("{path} {what}"))
}

/// A reader positioned on one JSON object, remembering its path for error messages.
pub(crate) struct Obj<'a> {
    pub json: &'a Json,
    pub path: String,
}

impl<'a> Obj<'a> {
    pub fn new(json: &'a Json, path: impl Into<String>) -> Result<Obj<'a>, ProjectError> {
        let path = path.into();
        if json.as_object().is_none() {
            return Err(damaged(&path, "is not an object"));
        }
        Ok(Obj { json, path })
    }

    pub fn at(&self, key: &str) -> String {
        format!("{}.{key}", self.path)
    }

    pub fn req(&self, key: &str) -> Result<&'a Json, ProjectError> {
        self.json.get(key).ok_or_else(|| damaged(&self.at(key), "is missing"))
    }

    pub fn num(&self, key: &str, lo: f32, hi: f32) -> Result<f32, ProjectError> {
        let v = self.req(key)?.as_f32().ok_or_else(|| damaged(&self.at(key), "is not a number"))?;
        if !v.is_finite() || v < lo || v > hi {
            return Err(damaged(&self.at(key), &format!("is out of range ({lo} to {hi})")));
        }
        Ok(v)
    }

    /// A number that may be absent: the default then applies.
    pub fn num_or(&self, key: &str, lo: f32, hi: f32, default: f32) -> Result<f32, ProjectError> {
        match self.json.get(key) {
            None | Some(Json::Null) => Ok(default),
            Some(_) => self.num(key, lo, hi),
        }
    }

    pub fn id(&self, key: &str) -> Result<Id, ProjectError> {
        match self.req(key)?.as_u32() {
            Some(v) if v > 0 => Ok(v),
            _ => Err(damaged(&self.at(key), "is not an identifier")),
        }
    }

    pub fn text(&self, key: &str) -> Result<String, ProjectError> {
        let s = self.req(key)?.as_str().ok_or_else(|| damaged(&self.at(key), "is not text"))?;
        Ok(clean_name(s))
    }

    pub fn flag_or(&self, key: &str, default: bool) -> Result<bool, ProjectError> {
        match self.json.get(key) {
            None | Some(Json::Null) => Ok(default),
            Some(v) => v.as_bool().ok_or_else(|| damaged(&self.at(key), "is not true or false")),
        }
    }

    pub fn list(&self, key: &str, max: usize) -> Result<&'a [Json], ProjectError> {
        let a = self.req(key)?.as_array().ok_or_else(|| damaged(&self.at(key), "is not a list"))?;
        if a.len() > max {
            return Err(damaged(&self.at(key), &format!("has more than {max} items")));
        }
        Ok(a)
    }

    pub fn vec2(&self, key: &str) -> Result<Vec2, ProjectError> {
        read_vec2(self.req(key)?, &self.at(key))
    }

    pub fn child(&self, key: &str) -> Result<Obj<'a>, ProjectError> {
        Obj::new(self.req(key)?, self.at(key))
    }
}

/// A name as stored: one line, no control characters, at most 120 characters, never empty.
pub fn clean_name(s: &str) -> String {
    let cleaned: String = s.chars().filter(|c| !c.is_control()).take(120).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn read_vec2(json: &Json, path: &str) -> Result<Vec2, ProjectError> {
    match json.as_array() {
        Some([x, y]) => match (x.as_f32(), y.as_f32()) {
            (Some(x), Some(y))
                if x.is_finite() && y.is_finite() && x.abs() <= limits::COORD && y.abs() <= limits::COORD =>
            {
                Ok(v2(x, y))
            }
            _ => Err(damaged(path, "is not a point within ten metres of the origin")),
        },
        _ => Err(damaged(path, "is not a pair of numbers")),
    }
}

fn read_vec3(json: &Json, path: &str) -> Result<Vec3, ProjectError> {
    let ok = |v: f32| v.is_finite() && v.abs() <= limits::COORD;
    match json.as_array() {
        Some([x, y, z]) => match (x.as_f32(), y.as_f32(), z.as_f32()) {
            (Some(x), Some(y), Some(z)) if ok(x) && ok(y) && ok(z) => Ok(v3(x, y, z)),
            _ => Err(damaged(path, "is not a point within ten metres of the origin")),
        },
        _ => Err(damaged(path, "is not a triple of numbers")),
    }
}

pub fn read_document(json: &Json) -> Result<Document, ProjectError> {
    let g = Obj::new(json, "garment")?;
    let unit_key = g.req("unit")?.as_str().unwrap_or("");
    let unit = Unit::from_key(unit_key).ok_or_else(|| damaged("garment.unit", "is not mm, cm or in"))?;

    let mut ids: Vec<Id> = Vec::new();
    let mut artwork = match g.json.get("artwork") {
        Some(a) => crate::artwork::Artwork::read_images(a, &mut ids)?,
        None => Default::default(),
    };
    let images: Vec<Id> = artwork.images.iter().map(|i| i.id).collect();
    let mut fabrics = Vec::new();
    for (i, f) in g.list("fabrics", 10_000)?.iter().enumerate() {
        let fabric = read_fabric(&Obj::new(f, format!("garment.fabrics[{i}]"))?, &images)?;
        if fabric.folder.is_some_and(|id| !artwork.folders.iter().any(|x| x.id == id)) {
            return Err(damaged(
                &format!("garment.fabrics[{i}].folder"),
                "names a folder that does not exist",
            ));
        }
        ids.push(fabric.id);
        fabrics.push(fabric);
    }
    if fabrics.is_empty() {
        return Err(damaged("garment.fabrics", "is empty: a garment needs at least one fabric"));
    }

    let mut patterns = Vec::new();
    for (i, p) in g.list("patterns", limits::MAX_PATTERNS)?.iter().enumerate() {
        let pattern = read_pattern(&Obj::new(p, format!("garment.patterns[{i}]"))?)?;
        if !fabrics.iter().any(|f| f.id == pattern.fabric) {
            return Err(damaged(
                &format!("garment.patterns[{i}].fabric"),
                "names a fabric that does not exist",
            ));
        }
        ids.push(pattern.id);
        ids.extend(pattern.cutting.notches.iter().map(|n| n.id));
        ids.extend(pattern.cutting.notes.iter().map(|n| n.id));
        ids.extend(pattern.cutting.symbols.iter().map(|s| s.id));
        ids.extend(pattern.points.iter().map(|pt| pt.id));
        ids.extend(pattern.inner.iter().flat_map(|l| l.points.iter().map(|pt| pt.id).chain([l.id])));
        patterns.push(pattern);
    }

    let mut seams: Vec<Seam> = Vec::new();
    for (i, s) in g.list("seams", 100_000)?.iter().enumerate() {
        let path = format!("garment.seams[{i}]");
        let o = Obj::new(s, path.clone())?;
        let edge = |key: &str| -> Result<EdgeRef, ProjectError> {
            let e = o.child(key)?;
            let r = EdgeRef { pattern: e.id("pattern")?, point: e.id("point")? };
            let exists = patterns.iter().any(|p| p.id == r.pattern && p.edge_slot(r.point).is_some());
            if !exists {
                return Err(damaged(&format!("{path}.{key}"), "names an edge that does not exist"));
            }
            Ok(r)
        };
        let seam = Seam::whole(o.id("id")?, edge("a")?, edge("b")?, o.flag_or("flip", false)?);
        let span = |key: &str| -> Result<[f32; 2], ProjectError> {
            match o.json.get(key).map(Json::as_array) {
                None => Ok([0.0, 1.0]),
                Some(Some([from, to])) => match (from.as_f32(), to.as_f32()) {
                    (Some(from), Some(to)) if from >= 0.0 && to <= 1.0 && from < to => Ok([from, to]),
                    _ => Err(damaged(&o.at(key), "is not a stretch of the edge")),
                },
                Some(_) => Err(damaged(&o.at(key), "is not a stretch of the edge")),
            }
        };
        let group = o.json.get("group").and_then(Json::as_u32);
        let seam = Seam {
            span_a: span("spanA")?,
            span_b: span("spanB")?,
            group,
            active: o.flag_or("active", true)?,
            tension: o.num_or("tension", 0.2, 2.0, 1.0)?,
            tension_strength: o.num_or("tensionStrength", 0.0, 100.0, 50.0)?,
            fold: o.num_or("fold", 0.0, 360.0, 180.0)?,
            fold_strength: o.num_or("foldStrength", 0.0, 100.0, 0.0)?,
            ..seam
        };
        if seam.uses(seam.a, seam.span_a)
            && seam.a == seam.b
            && seam.span_a[0] < seam.span_b[1]
            && seam.span_b[0] < seam.span_a[1]
        {
            return Err(damaged(&path, "sews a stretch of an edge to itself"));
        }
        // A stretch may be sewn to several (a third layer, a pleat), two stretches to each other once.
        if seam.a != seam.b
            && seams.iter().any(|t| t.uses(seam.a, seam.span_a) && t.uses(seam.b, seam.span_b))
        {
            return Err(damaged(&path, "sews two stretches that another seam already sews together"));
        }
        ids.push(seam.id);
        seams.push(seam);
    }

    let mut props = Vec::new();
    if let Some(list) = g.json.get("props") {
        let list = list.as_array().ok_or_else(|| damaged("garment.props", "is not a list"))?;
        if list.len() > 2_000 {
            return Err(damaged("garment.props", "has more than 2000 items"));
        }
        for (i, p) in list.iter().enumerate() {
            let path = format!("garment.props[{i}]");
            let o = Obj::new(p, path.clone())?;
            let attach = match o.json.get("attach") {
                None | Some(Json::Null) => None,
                Some(a) => {
                    let ao = Obj::new(a, format!("{path}.attach"))?;
                    let pattern = ao.id("pattern")?;
                    if !patterns.iter().any(|q| q.id == pattern) {
                        return Err(damaged(&ao.at("pattern"), "names a pattern that does not exist"));
                    }
                    Some(Attach {
                        pattern,
                        at: ao.vec2("at")?,
                        lift: ao.num_or("lift", -1000.0, 1000.0, 0.0)?,
                    })
                }
            };
            let color_text = o.req("color")?.as_str().unwrap_or("");
            let color = color_from_hex(color_text)
                .ok_or_else(|| damaged(&o.at("color"), "is not a colour like #a1b2c3"))?;
            let prop = Prop {
                id: o.id("id")?,
                name: o.text("name")?,
                mesh: read_mesh(o.req("mesh")?, &o.at("mesh"))?,
                color,
                origin: read_vec3(o.req("origin")?, &o.at("origin"))?,
                yaw: o.num_or("yaw", -3600.0, 3600.0, 0.0)?,
                pitch: o.num_or("pitch", -3600.0, 3600.0, 0.0)?,
                roll: o.num_or("roll", -3600.0, 3600.0, 0.0)?,
                scale: o.num_or("scale", 0.001, 1000.0, 1.0)?,
                attach,
                ware: match o.json.get("ware") {
                    None => crate::ware::Ware::default(),
                    Some(w) => crate::ware::Ware::read(w, &o.at("ware"), &patterns, &mut ids)
                        .map_err(ProjectError::Damaged)?,
                },
            };
            ids.push(prop.id);
            props.push(prop);
        }
    }

    let mut pins = Vec::new();
    if g.json.get("pins").is_some() {
        for (i, p) in g.list("pins", limits::MAX_PINS)?.iter().enumerate() {
            let o = Obj::new(p, format!("garment.pins[{i}]"))?;
            let pin = Pin {
                id: o.id("id")?,
                pattern: o.id("pattern")?,
                at: o.vec2("at")?,
                to: read_vec3(o.req("to")?, &o.at("to"))?,
            };
            if !patterns.iter().any(|q| q.id == pin.pattern) {
                return Err(damaged(&o.at("pattern"), "names a pattern that does not exist"));
            }
            ids.push(pin.id);
            pins.push(pin);
        }
    }
    let mut elastics: Vec<Elastic> = Vec::new();
    if g.json.get("elastics").is_some() {
        for (i, e) in g.list("elastics", 100_000)?.iter().enumerate() {
            let o = Obj::new(e, format!("garment.elastics[{i}]"))?;
            let edge = EdgeRef { pattern: o.id("pattern")?, point: o.id("point")? };
            if !patterns.iter().any(|p| p.id == edge.pattern && p.edge_slot(edge.point).is_some()) {
                return Err(damaged(&o.path, "names an edge that does not exist"));
            }
            if elastics.iter().any(|f| f.edge == edge) {
                return Err(damaged(&o.path, "is on an edge that already has an elastic"));
            }
            let (low, high) = limits::ELASTIC_RATIO;
            let elastic = Elastic {
                id: o.id("id")?,
                edge,
                ratio: o.num("ratio", low, high)?,
                strength: o.num_or("strength", 0.0, 100.0, 60.0)?,
            };
            ids.push(elastic.id);
            elastics.push(elastic);
        }
    }

    let mut twins: Vec<Twin> = Vec::new();
    if g.json.get("twins").is_some() {
        for (i, t) in g.list("twins", limits::MAX_PATTERNS)?.iter().enumerate() {
            let o = Obj::new(t, format!("garment.twins[{i}]"))?;
            let twin = Twin {
                a: o.id("a")?,
                b: o.id("b")?,
                mirrored: o.flag_or("mirrored", false)?,
                sewing: o.flag_or("sewing", false)?,
            };
            let shape = |id: Id| {
                let p: &Pattern = patterns.iter().find(|p| p.id == id)?;
                let inner: Vec<(usize, bool)> = p.inner.iter().map(|l| (l.points.len(), l.closed)).collect();
                Some((p.points.len(), inner))
            };
            let (a, b) = (shape(twin.a), shape(twin.b));
            if twin.a == twin.b || a.is_none() || a != b {
                return Err(damaged(&o.path, "ties two patterns that are not alike"));
            }
            twins.push(twin);
        }
    }
    let mut tacks = Vec::new();
    if g.json.get("tacks").is_some() {
        for (i, t) in g.list("tacks", limits::MAX_PINS)?.iter().enumerate() {
            let o = Obj::new(t, format!("garment.tacks[{i}]"))?;
            let to = if o.json.get("toPattern").is_some() {
                TackEnd::Cloth { pattern: o.id("toPattern")?, at: o.vec2("toAt")? }
            } else {
                TackEnd::Room(read_vec3(o.req("to")?, &o.at("to"))?)
            };
            let tack = Tack {
                id: o.id("id")?,
                pattern: o.id("pattern")?,
                at: o.vec2("at")?,
                to,
                thread: o.num_or("thread", 0.0, 1000.0, 0.0)?,
                line: None,
            };
            let tack = match o.json.get("line").filter(|l| !l.is_null()) {
                None => tack,
                Some(l) => Tack { line: Some(read_tack_line(l, &tack, &patterns, &o.at("line"))?), ..tack },
            };
            let known = |id: Id| patterns.iter().any(|p| p.id == id);
            if !known(tack.pattern) || matches!(tack.to, TackEnd::Cloth { pattern, .. } if !known(pattern)) {
                return Err(damaged(&o.path, "names a pattern that does not exist"));
            }
            ids.push(tack.id);
            tacks.push(tack);
        }
    }

    let trims = match g.json.get("trims") {
        Some(t) => crate::trims::Trims::read(t, &patterns, &fabrics, &mut ids)
            .map_err(|e| ProjectError::Damaged(format!("garment.{e}")))?,
        None => Default::default(),
    };
    let details = match g.json.get("details") {
        Some(d) => crate::details::Details::read(d, &patterns, &mut ids)
            .map_err(|e| ProjectError::Damaged(format!("garment.{e}")))?,
        None => Default::default(),
    };
    if let Some(a) = g.json.get("artwork") {
        artwork.read(a, &patterns, &fabrics, &mut ids)?;
    }
    let production = match g.json.get("production") {
        Some(p) => {
            crate::production::Production::read(p, &mut ids, &patterns, &fabrics, &props, &trims, &artwork)?
        }
        None => Default::default(),
    };

    let more = match g.json.get("more") {
        Some(m) => {
            let sewn: Vec<Id> = seams.iter().map(|s| s.id).collect();
            crate::more::More::read(m, &mut ids, &patterns, &sewn)?
        }
        None => Default::default(),
    };

    let avatar = match g.json.get("avatar") {
        Some(a) => read_avatar(&Obj::new(a, "garment.avatar")?)?,
        None => Avatar::preset(Body::Female),
    };
    let imported = avatar.custom.as_ref().map_or(0, |m| m.triangles.len() as u32);
    let design = match g.json.get("design") {
        Some(d) => crate::design::Design::read(d, &patterns, imported, &mut ids)?,
        None => Default::default(),
    };

    ids.sort_unstable();
    if ids.windows(2).any(|w| w[0] == w[1]) {
        return Err(damaged("garment", "uses the same identifier twice"));
    }
    let highest = ids.last().copied().unwrap_or(0);
    let next_id = match g.json.get("nextId").and_then(Json::as_u32) {
        Some(n) if n > highest => n,
        _ => highest.checked_add(1).ok_or_else(|| damaged("garment", "has run out of identifiers"))?,
    };

    let sim = match g.json.get("simulation") {
        Some(s) => read_sim(&Obj::new(s, "garment.simulation")?)?,
        None => SimSettings::default(),
    };
    let piece = |id: &Id| patterns.iter().any(|p| p.id == *id);
    if !sim.strengthened.iter().chain(&sim.held_out).all(piece)
        || !sim.muted.iter().all(|id| seams.iter().any(|s| s.id == *id))
    {
        return Err(damaged("garment.simulation", "names a piece or a seam that does not exist"));
    }
    Ok(Document {
        name: g.text("name")?,
        unit,
        patterns,
        seams,
        fabrics,
        props,
        pins,
        elastics,
        tacks,
        twins,
        trims,
        details,
        production,
        more,
        artwork,
        stage: Default::default(),
        wind: Default::default(),
        design,
        avatar,
        sim,
        next_id,
    })
}

/// Reads the fabrics of a fabric file, with their prints and the pictures they name.
pub fn read_fabrics(root: &Json) -> Result<(Vec<Fabric>, crate::artwork::Artwork), ProjectError> {
    let o = Obj::new(root, "file")?;
    let mut ids = Vec::new();
    let none = Json::obj();
    let drawn = root.get("artwork").unwrap_or(&none);
    let mut artwork = crate::artwork::Artwork::read_images(drawn, &mut ids)?;
    let images: Vec<Id> = artwork.images.iter().map(|i| i.id).collect();
    let mut fabrics = Vec::new();
    for (i, f) in o.list("fabrics", 10_000)?.iter().enumerate() {
        let fabric = read_fabric(&Obj::new(f, format!("file.fabrics[{i}]"))?, &images)?;
        ids.push(fabric.id);
        fabrics.push(Fabric { folder: None, ..fabric });
    }
    if fabrics.is_empty() {
        return Err(damaged("file.fabrics", "is empty"));
    }
    artwork.read(drawn, &[], &fabrics, &mut ids)?;
    ids.sort_unstable();
    if ids.windows(2).any(|w| w[0] == w[1]) {
        return Err(damaged("file", "uses the same identifier twice"));
    }
    Ok((fabrics, artwork))
}

/// Reads what `look_json` wrote.
pub(crate) fn read_look(o: &Obj<'_>, images: &[Id]) -> Result<Look, ProjectError> {
    let base = Look::default();
    let word = |key: &str| o.json.get(key).and_then(Json::as_str);
    Ok(Look {
        // A weave of a later version is drawn as the plainest one.
        weave: word("weave").and_then(Weave::from_key).unwrap_or(Weave::Plain),
        // A project from before fabrics had a look has one colour: both threads take it.
        weft_color: word("weftColor")
            .or(word("color"))
            .and_then(color_from_hex)
            .ok_or_else(|| damaged(&o.at("weftColor"), "is not a colour like #a1b2c3"))?,
        threads_per_cm: o.num_or("threads", limits::THREADS.0, limits::THREADS.1, base.threads_per_cm)?,
        depth: o.num_or("depth", 0.0, 1.0, base.depth)?,
        fuzz: o.num_or("fuzz", 0.0, 1.0, base.fuzz)?,
        roughness: o.num_or("roughness", 0.0, 1.0, base.roughness)?,
        material: crate::material::Material::read(o.json.get("material"), o.at("material"), images)?,
    })
}

/// Reads a fabric; `images` are the pictures it may name.
pub(crate) fn read_fabric(o: &Obj<'_>, images: &[Id]) -> Result<Fabric, ProjectError> {
    let base = Fabric::new(0, "");
    let words = |key: &str, most: usize| -> String {
        o.json
            .get(key)
            .and_then(Json::as_str)
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(most)
            .collect()
    };
    let color_text = o.req("color")?.as_str().unwrap_or("");
    let color =
        color_from_hex(color_text).ok_or_else(|| damaged(&o.at("color"), "is not a colour like #a1b2c3"))?;
    Ok(Fabric {
        id: o.id("id")?,
        name: o.text("name")?,
        color,
        weight: o.num_or("weight", limits::FABRIC_WEIGHT.0, limits::FABRIC_WEIGHT.1, base.weight)?,
        thickness: o.num_or(
            "thickness",
            limits::FABRIC_THICKNESS.0,
            limits::FABRIC_THICKNESS.1,
            base.thickness,
        )?,
        stretch_weft: o.num_or("stretchWeft", 0.0, 100.0, base.stretch_weft)?,
        stretch_warp: o.num_or("stretchWarp", 0.0, 100.0, base.stretch_warp)?,
        shear: o.num_or("shear", 0.0, 100.0, base.shear)?,
        bend_weft: o.num_or("bendWeft", 0.0, 100.0, base.bend_weft)?,
        bend_warp: o.num_or("bendWarp", 0.0, 100.0, base.bend_warp)?,
        friction: o.num_or("friction", 0.0, 1.0, base.friction)?,
        look: read_look(o, images)?,
        sides: read_sides(o, images)?,
        info: FabricInfo {
            item: words("item", 120),
            classification: words("classification", 500),
            supplier: words("supplier", 200),
            owner: words("owner", 200),
        },
        folder: o.json.get("folder").and_then(Json::as_u32),
        bend_bias: match o.json.get("bendBias") {
            None | Some(Json::Null) => None,
            Some(_) => Some(o.num("bendBias", 0.0, 100.0)?),
        },
        damping: o.num_or("damping", 0.0, 100.0, 0.0)?,
        buckle_ratio: o.num_or("buckleRatio", 0.0, 100.0, base.buckle_ratio)?,
        buckle_ratio_bias: match o.json.get("buckleRatioBias") {
            None | Some(Json::Null) => None,
            Some(_) => Some(o.num("buckleRatioBias", 0.0, 100.0)?),
        },
        buckle_weft: o.num_or("buckleWeft", 0.0, 100.0, base.buckle_weft)?,
        buckle_warp: o.num_or("buckleWarp", 0.0, 100.0, base.buckle_warp)?,
        buckle_bias: match o.json.get("buckleBias") {
            None | Some(Json::Null) => None,
            Some(_) => Some(o.num("buckleBias", 0.0, 100.0)?),
        },
        measured: match o.json.get("measured") {
            None | Some(Json::Null) => None,
            Some(m) => {
                let mo = Obj::new(m, o.at("measured"))?;
                Some(Measured {
                    stretch: mo.num("stretch", 1.0, 1.0e6)?,
                    shear: mo.num("shear", 0.1, 1.0e6)?,
                    bend: mo.num("bend", 0.0, 1.0)?,
                    damping: mo.num_or("damping", 0.0, 20.0, 1.0)?,
                })
            }
        },
    })
}

/// The points of an outline, or of a line inside a piece.
pub(crate) fn read_points(o: &Obj<'_>) -> Result<Vec<Point>, ProjectError> {
    let mut points = Vec::new();
    for (i, p) in o.list("points", limits::MAX_POINTS)?.iter().enumerate() {
        let po = Obj::new(p, format!("{}.points[{i}]", o.path))?;
        let mut curve = Vec::new();
        if let Some(c) = po.json.get("curve") {
            let list = c.as_array().ok_or_else(|| damaged(&po.at("curve"), "is not a list"))?;
            if list.len() > limits::MAX_CURVE_POINTS {
                return Err(damaged(&po.at("curve"), "has too many points"));
            }
            for (k, q) in list.iter().enumerate() {
                curve.push(read_vec2(q, &format!("{}.curve[{k}]", po.path))?);
            }
        }
        let bezier = po.flag_or("bezier", false)? && !curve.is_empty();
        if bezier && !crate::geom::are_controls(&curve) {
            return Err(damaged(&po.at("curve"), "does not have the handles of a Bézier edge"));
        }
        points.push(Point { id: po.id("id")?, p: po.vec2("p")?, curve, bezier });
    }
    Ok(points)
}

fn read_inner(o: &Obj<'_>) -> Result<Inner, ProjectError> {
    let closed = o.flag_or("closed", false)?;
    let points = read_points(o)?;
    if points.len() < if closed { 3 } else { 2 } {
        return Err(damaged(&o.at("points"), "has too few points"));
    }
    Ok(Inner {
        hole: closed && o.flag_or("hole", false)?,
        fold: o.num_or("fold", 0.0, 360.0, 180.0)?,
        fold_strength: o.num_or("foldStrength", 0.0, 100.0, 50.0)?,
        taper: o.json.get("taper").and_then(Json::as_str).and_then(Taper::from_key).unwrap_or(Taper::Uniform),
        locked: o.flag_or("locked", false)?,
        guide: o.flag_or("guide", false)?,
        ..Inner::new(o.id("id")?, points, closed)
    })
}

pub(crate) fn read_placement(o: &Obj<'_>) -> Result<Placement, ProjectError> {
    Ok(Placement {
        origin: read_vec3(o.req("origin")?, &o.at("origin"))?,
        yaw: o.num_or("yaw", -3600.0, 3600.0, 0.0)?,
        pitch: o.num_or("pitch", -3600.0, 3600.0, 0.0)?,
        roll: o.num_or("roll", -3600.0, 3600.0, 0.0)?,
        radius: o.num_or("radius", -limits::COORD, limits::COORD, 0.0)?,
    })
}

pub(crate) fn read_pattern(o: &Obj<'_>) -> Result<Pattern, ProjectError> {
    let points = read_points(o)?;
    if points.len() < 3 {
        return Err(damaged(&o.at("points"), "has fewer than three points"));
    }
    let placement = match o.json.get("placement") {
        Some(p) => read_placement(&Obj::new(p, o.at("placement"))?)?,
        None => Placement::default(),
    };
    let particle_distance = match o.json.get("particleDistance") {
        None | Some(Json::Null) => None,
        Some(_) => {
            Some(o.num("particleDistance", limits::PARTICLE_DISTANCE.0, limits::PARTICLE_DISTANCE.1)?)
        }
    };
    let mut inner = Vec::new();
    if o.json.get("inner").is_some() {
        for (i, l) in o.list("inner", limits::MAX_POINTS)?.iter().enumerate() {
            inner.push(read_inner(&Obj::new(l, format!("{}.inner[{i}]", o.path))?)?);
        }
    }
    let cutting = match o.json.get("cutting") {
        Some(c) => read_cutting(&Obj::new(c, o.at("cutting"))?, &points)?,
        None => Cutting::default(),
    };
    let mut pattern = Pattern {
        id: o.id("id")?,
        name: o.text("name")?,
        points,
        position: o.vec2("position")?,
        rotation: o.num_or("rotation", -3600.0, 3600.0, 0.0)?,
        fabric: o.id("fabric")?,
        placement,
        particle_distance,
        layer: o.num_or("layer", limits::LAYER.0 as f32, limits::LAYER.1 as f32, 0.0)?.round() as i32,
        frozen: o.flag_or("frozen", false)?,
        cutting,
        inner,
    };
    // Seams rely on counter-clockwise outlines. A clockwise one in a file cannot be repaired
    // without knowing which seams meant which edge, so it is refused.
    if crate::geom::signed_area(&pattern.outline()) < 0.0 {
        return Err(damaged(&o.at("points"), "run clockwise; outlines are stored counter-clockwise"));
    }
    pattern.rotation = pattern.rotation.rem_euclid(360.0);
    Ok(pattern)
}

fn read_avatar(o: &Obj<'_>) -> Result<Avatar, ProjectError> {
    let body_key = o.req("body")?.as_str().unwrap_or("");
    let body = Body::from_key(body_key).ok_or_else(|| damaged(&o.at("body"), "is not female or male"))?;
    let base = Avatar::preset(body);
    let girth = |key: &str, default: f32| o.num_or(key, limits::GIRTH.0, limits::GIRTH.1, default);
    let custom = match o.json.get("mesh") {
        None | Some(Json::Null) => None,
        Some(m) => Some(read_mesh(m, &o.at("mesh"))?),
    };
    let mut figure = match o.json.get("figure") {
        None | Some(Json::Null) => Figure::default(),
        Some(f) => Figure::read(f, &o.at("figure"))?,
    };
    figure.rig = match (o.json.get("rig"), &custom) {
        (None, _) => None,
        (Some(r), Some(mesh)) => Some(Arc::new(Rigging::read(r, &o.at("rig"), mesh.positions.len())?)),
        (Some(_), None) => return Err(damaged(&o.at("rig"), "is a skeleton for a body that is not there")),
    };
    figure.bones = match (o.json.get("bones"), &custom) {
        (None, _) => None,
        (Some(b), Some(mesh)) => Some(Arc::new(Bones::read(b, &o.at("bones"), mesh.positions.len())?)),
        (Some(_), None) => return Err(damaged(&o.at("bones"), "is a skeleton for a body that is not there")),
    };
    let joints = figure.bones.as_ref().map_or(0, |b| b.joints.len());
    if figure.mapping.iter().flatten().any(|&k| k as usize >= joints) {
        return Err(damaged(&o.at("figure.mapping"), "names a joint the body's skeleton does not have"));
    }
    if figure.registered.is_some() && figure.rig.is_none() {
        return Err(damaged(&o.at("figure.registered"), "is a stance of a skeleton that is not there"));
    }
    Ok(Avatar {
        body,
        height: o.num_or("height", limits::HEIGHT.0, limits::HEIGHT.1, base.height)?,
        bust: girth("bust", base.bust)?,
        waist: girth("waist", base.waist)?,
        hip: girth("hip", base.hip)?,
        inseam: o.num_or("inseam", 400.0, 1200.0, base.inseam)?,
        visible: o.flag_or("visible", true)?,
        custom,
        figure,
    })
}

fn read_sim(o: &Obj<'_>) -> Result<SimSettings, ProjectError> {
    let base = SimSettings::default();
    let substeps =
        o.num_or("substeps", limits::SUBSTEPS.0 as f32, limits::SUBSTEPS.1 as f32, base.substeps as f32)?;
    Ok(SimSettings {
        solver: o.json.get("solver").and_then(Json::as_str).and_then(Solver::from_key).unwrap_or_default(),
        self_collision: o.flag_or("selfCollision", true)?,
        particle_distance: o.num_or(
            "particleDistance",
            limits::PARTICLE_DISTANCE.0,
            limits::PARTICLE_DISTANCE.1,
            base.particle_distance,
        )?,
        gravity: o.num_or("gravity", limits::GRAVITY.0, limits::GRAVITY.1, base.gravity)?,
        substeps: substeps.round() as u32,
        collision_gap: o.num_or(
            "collisionGap",
            limits::COLLISION_GAP.0,
            limits::COLLISION_GAP.1,
            base.collision_gap,
        )?,
        air_damping: o.num_or("airDamping", 0.0, 1.0, base.air_damping)?,
        ground: o.flag_or("ground", true)?,
        ground_height: o.num_or(
            "groundHeight",
            limits::GROUND_HEIGHT.0,
            limits::GROUND_HEIGHT.1,
            base.ground_height,
        )?,
        strengthened: read_ids(o, "strengthened")?,
        held_out: read_ids(o, "heldOut")?,
        muted: read_ids(o, "muted")?,
    })
}

/// A list of identifiers, none twice; empty when it is not there.
fn read_ids(o: &Obj<'_>, key: &str) -> Result<Vec<Id>, ProjectError> {
    let Some(list) = o.json.get(key) else { return Ok(Vec::new()) };
    let bad = || damaged(&o.at(key), "is not a list of identifiers");
    let items = list.as_array().ok_or_else(bad)?;
    if items.len() > 100_000 {
        return Err(bad());
    }
    let mut ids: Vec<Id> = items.iter().map(|x| x.as_u32().ok_or_else(bad)).collect::<Result<_, _>>()?;
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::rectangle_points;

    fn sample() -> Document {
        let mut doc = Document::new();
        doc.name = "Test \"shirt\"".into();
        let fabric = doc.fabrics[0].id;
        let make = |doc: &mut Document, name: &str| {
            let points = rectangle_points(400.0, 600.0)
                .into_iter()
                .map(|p| Point { id: doc.new_id(), p, curve: Vec::new(), bezier: false })
                .collect();
            let id = doc.new_id();
            doc.patterns.push(Pattern {
                id,
                name: name.into(),
                points,
                position: v2(10.5, -3.25),
                rotation: 15.0,
                fabric,
                placement: Placement {
                    origin: v3(0.0, 1200.0, 180.0),
                    yaw: 180.0,
                    pitch: 0.0,
                    roll: 0.0,
                    radius: 160.0,
                },
                particle_distance: Some(12.0),
                layer: 2,
                frozen: true,
                cutting: crate::doc::Cutting::default(),
                inner: Vec::new(),
            });
            id
        };
        let a = make(&mut doc, "Front");
        let b = make(&mut doc, "Back");
        doc.patterns[0].points[2].curve = vec![v2(0.0, 320.0)];
        let (pa, pb) = (doc.patterns[0].points[1].id, doc.patterns[1].points[3].id);
        let id = doc.new_id();
        doc.seams.push(Seam::whole(
            id,
            EdgeRef { pattern: a, point: pa },
            EdgeRef { pattern: b, point: pb },
            true,
        ));
        let id = doc.new_id();
        doc.pins.push(Pin { id, pattern: a, at: v2(10.0, 20.0), to: v3(1.0, 1300.5, 2.0) });
        let id = doc.new_id();
        let edge = EdgeRef { pattern: b, point: doc.patterns[1].points[0].id };
        doc.elastics.push(Elastic { id, edge, ratio: 0.75, strength: 40.0 });
        doc.sim.solver = Solver::Repackshot;
        doc.sim.self_collision = false;
        doc.fabrics[0].look.weave = Weave::Twill31;
        doc.fabrics[0].measured =
            Some(Measured { stretch: 8000.0, shear: 100.0, bend: 6.0e-5, damping: 1.2 });
        doc
    }

    #[test]
    fn a_drape_travels_with_the_project_and_a_damaged_one_is_left_out() {
        let doc = sample();
        let drape = Drape {
            triangles: 7,
            checksum: 0xdead_beef,
            positions: vec![v3(0.1, 2.0, -3.5), v3(4.0, 5.0, 6.0)],
            pose: Some(Pose::of(&[(6, [0.0, -30.0, 0.0])])),
            sewn: true,
            objects: vec![(9, crate::math::v3(1.5, 900.0, -2.0), [10.0, -20.0, 30.0])],
        };
        let text = write_with(&doc, Some(&drape));
        assert_eq!(read_with(&text).unwrap(), (doc.clone(), Some(drape)));
        let broken = text.replace("\"positions\": \"", "\"positions\": \"!");
        assert_eq!(read_with(&broken).unwrap(), (doc, None));
    }

    #[test]
    fn a_document_survives_the_round_trip_exactly() {
        let doc = sample();
        let text = write(&doc);
        let back = read(&text).unwrap();
        assert_eq!(doc, back);
        assert_eq!(text, write(&back), "saving twice gives the same bytes");
    }

    #[test]
    fn foreign_and_newer_files_are_refused() {
        assert_eq!(read("{}"), Err(ProjectError::NotAProject));
        assert!(matches!(read("not json"), Err(ProjectError::NotJson(_))));
        let newer = write(&sample()).replace(&format!("\"schema\": {SCHEMA}"), "\"schema\": 99");
        assert_eq!(read(&newer), Err(ProjectError::NewerVersion(99)));
    }

    fn broken(edit: impl Fn(&str) -> String) -> String {
        let text = edit(&write(&sample()));
        match read(&text) {
            Err(ProjectError::Damaged(m)) => m,
            other => panic!("expected a damaged project, got {other:?}"),
        }
    }

    #[test]
    fn damage_is_reported_with_its_place() {
        let m = broken(|t| t.replacen("\"fabric\": 1", "\"fabric\": 77", 1));
        assert!(m.contains("garment.patterns[0].fabric"), "{m}");
        let m = broken(|t| t.replacen("\"rotation\": 15", "\"rotation\": 1e30", 1));
        assert!(m.contains("rotation"), "{m}");
        let m = broken(|t| t.replacen("\"color\": \"#d1d1cc\"", "\"color\": \"red\"", 1));
        assert!(m.contains("color"), "{m}");
        // A seam that names a point of the wrong pattern.
        let m = broken(|t| t.replacen("\"point\": 3", "\"point\": 999", 1));
        assert!(m.contains("garment.seams[0].a"), "{m}");
    }

    #[test]
    fn duplicate_ids_and_clockwise_outlines_are_refused() {
        let m = broken(|t| t.replacen("\"id\": 4,", "\"id\": 2,", 1));
        assert!(m.contains("identifier twice"), "{m}");
        let mut doc = sample();
        doc.seams.clear();
        doc.patterns[1].points.reverse();
        let text = write(&doc);
        assert!(matches!(read(&text), Err(ProjectError::Damaged(m)) if m.contains("clockwise")));
    }

    #[test]
    fn next_id_never_goes_backwards() {
        let text = write(&sample()).replacen("\"nextId\": 15", "\"nextId\": 2", 1);
        assert!(text.contains("\"nextId\": 2"));
        let doc = read(&text).unwrap();
        assert_eq!(doc.next_id, 15);
    }

    #[test]
    fn colours_read_and_write() {
        assert_eq!(color_from_hex("#fff"), Some([1.0, 1.0, 1.0]));
        assert_eq!(color_to_hex([1.0, 0.0, 0.5]), "#ff0080");
        assert_eq!(color_from_hex("#ff0080").map(color_to_hex), Some("#ff0080".to_string()));
        for bad in ["", "fff", "#ffff", "#gggggg", "#ñññ"] {
            assert_eq!(color_from_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  a\nb\u{0}  "), "ab");
        assert_eq!(clean_name("   "), "Untitled");
        assert_eq!(clean_name(&"x".repeat(500)).len(), 120);
    }
}
