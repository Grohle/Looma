//! A working session: one garment, its history, its mannequin and its cloth.
//!
//! Everything goes through `Session::execute`, by command id and JSON arguments. An edit either
//! succeeds completely and becomes one undo entry, or fails and leaves the garment untouched.

use crate::blocks::{self, Block};
use crate::command::{Args, CommandError, CommandResult, CommandSpec, Effect};
use crate::names::Language;
use crate::{catalog, export, import, materials, registry, repackshot, sizes};
use cc_core::doc::{
    limits, Attach, Avatar, Body, Document, EdgeRef, Elastic, Fabric, Id, Inner, Look, Pattern, Pin,
    Placement, Point, Prop, Solver, Unit, Weave,
};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, v3, Frame, Vec2, Vec3};
use cc_core::project;
use cc_sim::cloth::Cloth;
use cc_sim::surface::Surface as BodySurface;
use std::sync::Arc;

/// Undo entries kept. Older ones are forgotten.
const HISTORY_LIMIT: usize = 200;

mod archive;
mod autosew;
pub(crate) mod avatar;
mod capture;
pub(crate) mod design;
pub mod desk;
mod details;
mod drafting;
pub mod fabrics;
pub mod files;
mod formats;
mod inner;
mod layers;
pub mod library;
mod modular;
mod pattern_info;
mod picking;
#[cfg(test)]
mod prefs_tests;
pub(crate) mod production;
#[cfg(test)]
mod project_tests;
pub mod scripts;
pub mod seeing;
mod sewing;
mod shapes;
mod simulating;
pub mod stage;
pub mod table;
mod tacks;
mod trims;
mod twins;
pub(crate) mod wares;
mod wind;

struct Entry {
    doc: Document,
    label: (&'static str, &'static str),
}

pub struct Session {
    doc: Document,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    gesture: Option<String>,
    body: Option<avatar::BodyCache>,
    /// What the mannequin is doing: its way from one pose to another.
    moving: avatar::Moving,
    cloth: Option<Cloth>,
    /// What designing in the fitting room keeps between commands. See `design`.
    design: design::Working,
    /// What is on the cloth, ready to follow it. See `trims::Plan`.
    trim_plan: Option<crate::trims::Plan>,
    /// What the finished details keep between commands: the style new paint is given.
    detail: details::DetailUi,
    /// How the fitting room is shown, and what is measured in it.
    seeing: seeing::Seeing,
    /// What a person keeps from one garment to the next.
    desk: desk::Desk,
    /// Pictures decoded and made ready to draw. See `textures`.
    textures: crate::textures::Store,
    /// How the garment moved, and where in that it is being looked at.
    film: stage::Film,
    /// The language new things are named in.
    language: Language,
    /// Counts changes to the garment; `saved` is its value when the garment was last saved.
    revision: u64,
    saved: u64,
    /// Size of the mannequin's grid cells, in millimetres. Smaller is smoother and slower to build.
    pub body_cell: f32,
    /// A cloth the next one is to hang from, when a command changed the mesh. See `layers`.
    carried: Option<layers::Carry>,
}

impl Default for Session {
    fn default() -> Self {
        Session::new()
    }
}

/// Names what every new garment starts with in the given language.
fn name_defaults(doc: &mut Document, language: Language) {
    doc.name = language.name(&doc.name).to_string();
    for fabric in &mut doc.fabrics {
        fabric.name = language.name(&fabric.name).to_string();
    }
}

/// Whether two documents would build the same cloth mesh in the same starting place.
fn same_cloth_shape(a: &Document, b: &Document) -> bool {
    a.sim.particle_distance == b.sim.particle_distance
        && a.seams.len() == b.seams.len()
        && a.seams.iter().zip(&b.seams).all(|(s, t)| {
            // Switching a seam off or tightening it does not change the mesh it was cut for.
            (s.a, s.b, s.span_a, s.span_b, s.flip) == (t.a, t.b, t.span_a, t.span_b, t.flip)
        })
        && a.design.same_start(&b.design)
        && a.patterns.len() == b.patterns.len()
        && a.patterns.iter().zip(&b.patterns).all(|(p, q)| {
            p.id == q.id
                && p.points == q.points
                && same_inner(&p.inner, &q.inner)
                && p.placement == q.placement
                && p.particle_distance == q.particle_distance
        })
}

/// Whether two lists of fabrics move alike, whatever they look like.
fn same_behaviour(a: &[Fabric], b: &[Fabric]) -> bool {
    let moves = |f: &Fabric| {
        let threads = [f.stretch_weft, f.stretch_warp, f.shear, f.bend_weft, f.bend_warp];
        let buckling = [f.buckle_ratio, f.buckle_weft, f.buckle_warp];
        let buckling_bias = (f.buckle_ratio_bias, f.buckle_bias);
        (
            f.id,
            threads,
            [f.weight, f.thickness, f.friction, f.damping],
            f.bend_bias,
            f.measured,
            buckling,
            buckling_bias,
        )
    };
    a.len() == b.len() && a.iter().zip(b).all(|(f, g)| moves(f) == moves(g))
}

/// Whether the lines inside two pieces would cut the same mesh: how they fold does not change it.
fn same_inner(a: &[Inner], b: &[Inner]) -> bool {
    // The cloth does not know of the lines that only guide.
    let cut = |l: &&Inner| !l.guide;
    a.iter().filter(cut).count() == b.iter().filter(cut).count()
        && a.iter()
            .filter(cut)
            .zip(b.iter().filter(cut))
            .all(|(l, m)| l.points == m.points && (l.closed, l.hole) == (m.closed, m.hole))
}

impl Session {
    pub fn new() -> Session {
        Session {
            doc: Document::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
            body: None,
            moving: avatar::Moving::default(),
            cloth: None,
            design: design::Working::default(),
            trim_plan: None,
            detail: Default::default(),
            seeing: seeing::Seeing::default(),
            desk: desk::Desk::default(),
            textures: Default::default(),
            film: stage::Film::default(),
            language: Language::default(),
            revision: 0,
            saved: 0,
            body_cell: 10.0,
            carried: None,
        }
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// Replaces the garment with one read from a project file's text. Clears the history.
    pub fn load(&mut self, text: &str) -> Result<(), project::ProjectError> {
        let (doc, drape, recording) = project::read_all(text)?;
        self.replace(doc);
        self.film = stage::Film::of(recording);
        self.hang(drape);
        Ok(())
    }

    /// Hangs the garment as it was when it was saved, if that is still how it would be meshed.
    fn hang(&mut self, drape: Option<project::Drape>) {
        if let Some(drape) = drape {
            if let Ok(mut cloth) = Cloth::build(&self.cloth_doc()) {
                if cloth.hang(&drape) {
                    // It may have been saved with the mannequin still on its way to its pose.
                    self.moving.stands(drape.pose.unwrap_or_else(|| self.doc.avatar.figure.pose.clone()));
                    self.moving.sewn = drape.sewn;
                    self.cloth = Some(cloth);
                    // What was solidified keeps the shape it was saved with.
                    self.reapply_solidify();
                }
            }
        }
    }

    fn replace(&mut self, doc: Document) {
        self.doc = doc;
        self.undo.clear();
        self.redo.clear();
        self.gesture = None;
        self.cloth = None;
        self.design.forget();
        self.moving.stands(self.doc.avatar.figure.pose.clone());
        self.seeing.forget();
        self.desk.table.before.clear();
        self.textures = Default::default();
        self.film = stage::Film::default();
        self.revision += 1;
        self.saved = self.revision;
    }

    /// The project file's text. Marks the garment as saved.
    pub fn save(&mut self) -> String {
        self.saved = self.revision;
        self.project_text()
    }

    /// The project file's text, with how the garment hangs when it has been draped.
    pub fn project_text(&self) -> String {
        let drape = self.cloth.as_ref().filter(|c| c.time > 0.0).map(Cloth::drape);
        let drape =
            drape.map(|d| project::Drape { pose: self.moving.away(&self.doc), sewn: self.moving.sewn, ..d });
        project::write_all(&self.doc, drape.as_ref(), self.film.recording.as_ref())
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved
    }

    // ---- mannequin and cloth ---------------------------------------------------------------

    /// The cloth, built from the patterns if it is not there yet.
    pub fn ensure_cloth(&mut self) -> Result<&Cloth, CommandError> {
        if self.cloth.is_none() {
            let cloth = Cloth::build(&self.cloth_doc()).map_err(|e| CommandError::refused(e.to_string()))?;
            self.cloth = Some(cloth);
            self.hang_again();
            self.hold_ties();
            self.reapply_solidify();
        }
        Ok(self.cloth.as_ref().expect("the cloth was just built"))
    }

    pub fn cloth(&self) -> Option<&Cloth> {
        self.cloth.as_ref()
    }

    fn step(&mut self, frames: u32) -> Result<(), CommandError> {
        self.ensure_cloth()?;
        for _ in 0..frames {
            self.before_step();
            self.move_body();
            let (Some(cloth), Some(body)) = (self.cloth.as_mut(), self.body.as_ref()) else {
                return Ok(());
            };
            cloth.step(&self.doc, self.doc.avatar.figure.solid.then_some(&body.grid));
            self.record_step();
        }
        if !self.cloth.as_ref().is_some_and(Cloth::is_sound) {
            self.cloth = None;
            return Err(CommandError::refused("the simulation became unstable and was reset; try a larger particle distance or more substeps"));
        }
        Ok(())
    }

    // ---- props -----------------------------------------------------------------------------

    /// Where a prop is in the room: on the cloth it is fastened to, or where it was put.
    fn prop_frame(&self, prop: &Prop) -> Frame {
        let own = Frame::from_euler_deg(prop.origin, prop.yaw, prop.pitch, prop.roll);
        let Some(attach) = prop.attach else {
            // One that is simulated is where it went.
            return self.cloth.as_ref().and_then(|c| c.object_frame(prop.id)).unwrap_or(own);
        };
        // The cloth's own frame at the point: z out of the cloth, x along the pattern's x.
        let on_cloth = self.cloth.as_ref().and_then(|cloth| {
            let piece = cloth.pieces.iter().find(|p| p.pattern == attach.pattern)?;
            let range = piece.first_point as usize..(piece.first_point + piece.point_count) as usize;
            let nearest = |to: Vec2| {
                range
                    .clone()
                    .min_by(|&a, &b| cloth.flat[a].distance(to).total_cmp(&cloth.flat[b].distance(to)))
            };
            let (here, beside) = (nearest(attach.at)?, nearest(attach.at + v2(25.0, 0.0))?);
            let positions = cloth.positions_mm();
            let normal = cloth.normals()[here];
            Some((positions[here], normal, positions[beside] - positions[here]))
        });
        let (point, normal, along) = match on_cloth {
            Some(found) => found,
            None => match self.doc.pattern(attach.pattern) {
                // Not draped yet: where the piece is arranged.
                Some(pattern) => {
                    let f = pattern.placement.frame();
                    (self.doc.start(pattern).at(attach.at), f.z, f.x)
                }
                None => return own,
            },
        };
        let z = if normal.length() > 0.5 { normal } else { Vec3::Z };
        let mut x = along - z * along.dot(z);
        if x.length() < 1e-3 {
            x = z.cross(Vec3::Y);
        }
        let x = x.normalized();
        let base = Frame { origin: point + z * attach.lift, x, y: z.cross(x), z };
        // The prop's own turn is applied on the cloth.
        Frame { origin: base.origin, x: base.rotate(own.x), y: base.rotate(own.y), z: base.rotate(own.z) }
    }

    /// Every prop that is shown as a surface in the room, in document order, with its id and colour.
    pub fn prop_surfaces(&self) -> Vec<(Id, [f32; 3], BodySurface)> {
        self.doc
            .props
            .iter()
            .filter(|p| !p.ware.hidden)
            .map(|prop| {
                let frame = self.prop_frame(prop);
                let positions = prop.mesh.positions.iter().map(|&p| frame.apply(prop.sized(p))).collect();
                (prop.id, prop.color, BodySurface::new(positions, prop.faces()))
            })
            .chain(self.worn_surfaces())
            .collect()
    }

    // ---- state for the interface -----------------------------------------------------------

    /// Everything the interface draws from, except the meshes.
    pub fn state(&self) -> Json {
        let label = |e: Option<&Entry>| match e {
            Some(e) => Json::obj().with("en", Json::str(e.label.0)).with("es", Json::str(e.label.1)),
            None => Json::Null,
        };
        let mut garment = project::document_json(&self.doc);
        // The lights a render is made with, which need not be the garment's own.
        let lit = cc_core::stage::Stage { lights: self.lighting(), ..Default::default() }.to_json(false);
        let mut stage = self.doc.stage.to_json(false);
        stage.set("lighting", lit.get("lights").cloned().unwrap_or(Json::Null));
        garment.set("stage", stage);
        Json::obj()
            .with("revision", Json::num(self.revision as f64))
            .with("dirty", self.is_dirty().into())
            .with("undo", label(self.undo.last()))
            .with("redo", label(self.redo.last()))
            .with("garment", garment)
            .with("cloth", self.cloth_json())
            .with("mannequin", self.moving_json())
            .with("view", self.look_json())
            .with("film", self.film_json())
            .with("preferences", self.seeing.preferences.to_json())
            .with("detail", self.detail.to_json())
            .with("table", self.desk.table.to_json())
            .with("desk", self.desk.to_json())
    }

    fn cloth_json(&self) -> Json {
        match &self.cloth {
            None => Json::obj().with("built", false.into()),
            Some(c) => {
                let (mean, max) = c.seam_gap();
                Json::obj()
                    .with("built", true.into())
                    .with("points", c.point_count().into())
                    .with("triangles", c.triangles.len().into())
                    .with("seconds", c.time.into())
                    .with("speed", c.speed.into())
                    .with("seamGapMean", mean.into())
                    .with("seamGapMax", max.into())
                    .with("strain", c.mean_strain().into())
            }
        }
    }

    // ---- commands --------------------------------------------------------------------------

    pub fn execute(&mut self, id: &str, args: &Json) -> CommandResult {
        let spec = registry::find(id)
            .ok_or_else(|| CommandError::new("unknown-command", format!("there is no command '{id}'")))?;
        let a = Args::new(spec, args)?;
        match spec.effect {
            Effect::Query => self.query(spec, &a),
            Effect::Session => self.session_command(spec, &a),
            Effect::Edit => {
                let before = self.doc.clone();
                self.land_objects(&a);
                match self.edit(spec, &a) {
                    Err(e) => {
                        self.doc = before;
                        Err(e)
                    }
                    Ok(result) => {
                        if let Err(e) = self.follow_twins(&before) {
                            self.doc = before;
                            return Err(e);
                        }
                        self.forms_follow(&before, spec.id);
                        self.doc.settle();
                        if a.gesture().is_none() {
                            self.seeing.remember(spec.id, args);
                        }
                        if self.doc != before {
                            self.committed(before, spec, a.gesture());
                        }
                        Ok(result)
                    }
                }
            }
        }
    }

    /// After the garment changed from `before`: drops the cloth when it would be another mesh, and
    /// otherwise lets it hang where it is with whatever else changed.
    fn refresh_cloth(&mut self, before: &Document) {
        // A garment that hangs stays on a mannequin that changes its pose: only where its pieces would be
        // arranged again has moved.
        let mut was = before.as_worn();
        if before.avatar.figure.pose != self.doc.avatar.figure.pose
            && self.cloth.as_ref().is_some_and(|c| c.time > 0.0)
        {
            for (p, q) in was.to_mut().patterns.iter_mut().zip(&self.doc.patterns) {
                p.placement = q.placement;
            }
        }
        if !same_cloth_shape(&was, &self.doc.as_worn()) || before.sim.held_out != self.doc.sim.held_out {
            if self.carried.is_some() {
                // A layer copied over a piece: the cloth is made again round the old one.
                self.cloth = None;
                self.carry_drape();
            } else {
                // Kept while it hangs, for the cloth cut anew to start where it was.
                self.put_by(before);
            }
        } else if !same_behaviour(&before.fabrics, &self.doc.fabrics)
            || before.details.felt() != self.doc.details.felt()
            || before.artwork.pieces.iter().map(|p| (p.pattern, p.collision)).ne(self
                .doc
                .artwork
                .pieces
                .iter()
                .map(|p| (p.pattern, p.collision)))
            || before.pins != self.doc.pins
            || before.elastics != self.doc.elastics
            || before.tacks != self.doc.tacks
            || before.trims.holds() != self.doc.trims.holds()
            || trims::strips_felt(before) != trims::strips_felt(&self.doc)
            || trims::glue_felt(before) != trims::glue_felt(&self.doc)
            || !before.props.iter().map(wares::felt).eq(self.doc.props.iter().map(wares::felt))
            || before.seams != self.doc.seams
            || before.design.ties != self.doc.design.ties
            || (!self.doc.design.ties.is_empty() && before.design.lines != self.doc.design.lines)
            || before.sim.self_collision != self.doc.sim.self_collision
            || before.sim.strengthened != self.doc.sim.strengthened
            || before.patterns.iter().zip(&self.doc.patterns).any(|(p, q)| {
                (p.fabric, p.layer, p.frozen, p.cutting.grain)
                    != (q.fabric, q.layer, q.frozen, q.cutting.grain)
                    || p.inner != q.inner
            })
        {
            // Same mesh, different cloth: rebuild its links and keep it where it hangs.
            if let Some(old) = self.cloth.take() {
                if let Ok(mut fresh) = Cloth::build(&self.cloth_doc()) {
                    fresh.adopt(&old);
                    self.cloth = Some(fresh);
                    self.hold_ties();
                    self.reapply_solidify();
                }
            }
        }
    }

    /// Records an edit that changed the garment.
    fn committed(&mut self, before: Document, spec: &'static CommandSpec, gesture: Option<&str>) {
        self.refresh_cloth(&before);
        self.desk.table.remember(&before.patterns, &self.doc.patterns);
        let merge = gesture.is_some() && self.gesture.as_deref() == gesture && !self.undo.is_empty();
        if !merge {
            self.undo.push(Entry { doc: before, label: spec.title });
            if self.undo.len() > HISTORY_LIMIT {
                self.undo.remove(0);
            }
        }
        self.gesture = gesture.map(str::to_string);
        self.redo.clear();
        self.revision += 1;
    }

    fn session_command(&mut self, spec: &'static CommandSpec, a: &Args<'_>) -> CommandResult {
        match spec.id {
            "project.new" => {
                let mut doc = Document::new();
                name_defaults(&mut doc, self.language);
                if let Some(name) = a.text("name")? {
                    doc.name = project::clean_name(name);
                }
                if let Some(body) = a.choice("body")?.and_then(Body::from_key) {
                    doc.avatar = Avatar::preset(body);
                }
                doc.unit = self.seeing.preferences.unit().unwrap_or(doc.unit);
                self.replace(doc);
                self.dress_new();
                self.saved = self.revision;
                Ok(Json::obj().with("name", Json::str(&self.doc.name)))
            }
            "session.language" => {
                let language = a
                    .choice("language")?
                    .and_then(Language::from_key)
                    .ok_or_else(|| CommandError::bad("unknown language"))?;
                // A garment nobody has touched changes with the language; from the first edit on,
                // its names are the person's.
                let mut untouched = Document::new();
                name_defaults(&mut untouched, self.language);
                if self.doc == untouched && self.undo.is_empty() && self.redo.is_empty() {
                    name_defaults(&mut self.doc, language);
                }
                self.language = language;
                Ok(Json::obj())
            }
            "project.mark-saved" => {
                self.saved = self.revision;
                Ok(Json::obj())
            }
            "project.load" => {
                self.load(a.text("text")?.unwrap_or("")).map_err(|e| CommandError::refused(e.to_string()))?;
                Ok(Json::obj().with("name", Json::str(&self.doc.name)))
            }
            "edit.undo" => {
                let Some(entry) = self.undo.pop() else {
                    return Err(CommandError::refused("there is nothing to undo"));
                };
                self.swap_history(entry, true)
            }
            "edit.redo" => {
                let Some(entry) = self.redo.pop() else {
                    return Err(CommandError::refused("there is nothing to redo"));
                };
                self.swap_history(entry, false)
            }
            "sim.grab" => {
                let radius = a.number("radius", 5.0, 500.0)?.unwrap_or(60.0);
                let (origin, direction) = ray(a)?;
                self.ensure_cloth()?;
                let Some((point, hit, piece)) = self.pick_shown(origin, direction) else {
                    return Ok(Json::obj().with("hit", false.into()));
                };
                let cloth = self.cloth.as_mut().expect("the cloth was just built");
                cloth.grab(point, radius);
                let at = cloth.flat[point as usize];
                let pattern = cloth.pieces[piece].pattern;
                Ok(pick_json(point, at, hit, pattern))
            }
            "sim.drag" => {
                let c = limits::COORD;
                let hand =
                    v3(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?, a.need_number("z", -c, c)?);
                match self.cloth.as_mut() {
                    Some(cloth) if cloth.is_held() => {
                        cloth.drag(hand);
                        Ok(Json::obj())
                    }
                    _ => Err(CommandError::refused("no cloth is held; take hold of it with sim.grab first")),
                }
            }
            "sim.release" => {
                if let Some(cloth) = self.cloth.as_mut() {
                    cloth.release();
                }
                Ok(Json::obj())
            }
            "sim.reset" => {
                self.cloth = None;
                self.design.forget_cloth();
                self.ensure_cloth()?;
                Ok(self.cloth_json())
            }
            "sim.step" => {
                let frames = a.integer("frames", 1, 600)?.unwrap_or(1) as u32;
                self.step(frames)?;
                Ok(self
                    .cloth_json()
                    .with("moves", self.body_moves().into())
                    .with("sewn", self.seams_rest().into()))
            }
            "sim.drape" => {
                let max = a.integer("max_frames", 1, 6000)?.unwrap_or(480) as u32;
                let mut frames = 0;
                let mut calm = 0;
                while frames < max && calm < 20 {
                    self.step(1)?;
                    frames += 1;
                    let cloth = self.cloth.as_ref().expect("stepping keeps the cloth");
                    // At rest: nothing moves faster than a slow crawl and the seams are shut.
                    let still = cloth.speed < 12.0 && self.seams_rest() && !self.body_moves();
                    calm = if still { calm + 1 } else { 0 };
                }
                Ok(self.cloth_json().with("frames", frames.into()).with("settled", (calm >= 20).into()))
            }
            other => self
                .session_avatar(other, a)
                .or_else(|| self.session_sewing(other, a))
                .or_else(|| self.session_seeing(other, a))
                .or_else(|| self.session_files(other, a))
                .or_else(|| self.session_timeline(other, a))
                .or_else(|| self.session_review(other, a))
                .or_else(|| self.session_strips(other, a))
                .or_else(|| self.session_design(other, a))
                .or_else(|| self.session_details(other, a))
                .unwrap_or_else(|| {
                    Err(CommandError::new("unknown-command", format!("'{other}' has no handler")))
                }),
        }
    }

    fn swap_history(&mut self, entry: Entry, undo: bool) -> CommandResult {
        let label = entry.label;
        let current = std::mem::replace(&mut self.doc, entry.doc);
        self.refresh_cloth(&current);
        let back = Entry { doc: current, label };
        if undo {
            self.redo.push(back);
        } else {
            self.undo.push(back);
        }
        self.gesture = None;
        self.revision += 1;
        Ok(Json::obj().with("en", Json::str(label.0)).with("es", Json::str(label.1)))
    }

    fn pattern_mut(&mut self, id: Id) -> Result<&mut Pattern, CommandError> {
        self.doc.pattern_mut(id).ok_or_else(|| CommandError::not_found("pattern", id))
    }

    /// The points among which one is, its place there, and whether the last of them joins the first.
    fn path_mut(&mut self, id: Id, point: Id) -> Result<(&mut Vec<Point>, usize, bool), CommandError> {
        self.pattern_mut(id)?.path_mut(point).ok_or_else(|| CommandError::not_found("point", point))
    }

    /// The same for the edge that starts at a point: the last point of a line starts none.
    fn edge_path_mut(&mut self, id: Id, point: Id) -> Result<(&mut Vec<Point>, usize), CommandError> {
        let (path, i, closed) = self.path_mut(id, point)?;
        if !closed && i + 1 == path.len() {
            return Err(CommandError::refused("a line ends at that point: no edge starts there"));
        }
        Ok((path, i))
    }

    fn pattern(&self, id: Id) -> Result<&Pattern, CommandError> {
        self.doc.pattern(id).ok_or_else(|| CommandError::not_found("pattern", id))
    }

    /// Adds a pattern from an outline in table coordinates: it is centred on its own origin and
    /// that origin is placed where the outline's centre was.
    fn add_pattern(
        &mut self,
        name: Option<&str>,
        default_name: &str,
        corners: Vec<(Vec2, Vec<Vec2>)>,
    ) -> Result<Json, CommandError> {
        self.add_path(name, default_name, corners, false)
    }

    /// Like `add_pattern`; with `bezier` each corner's curve is the two handles of its edge.
    fn add_path(
        &mut self,
        name: Option<&str>,
        default_name: &str,
        corners: Vec<(Vec2, Vec<Vec2>)>,
        bezier: bool,
    ) -> Result<Json, CommandError> {
        if self.doc.patterns.len() >= limits::MAX_PATTERNS {
            return Err(CommandError::refused("the garment already has as many patterns as it can hold"));
        }
        let all: Vec<Vec2> =
            corners.iter().flat_map(|(p, c)| std::iter::once(*p).chain(c.iter().copied())).collect();
        let (lo, hi) = geom::bounds(&all);
        let centre = (lo + hi) * 0.5;
        let fabric = self
            .doc
            .fabrics
            .first()
            .map(|f| f.id)
            .ok_or_else(|| CommandError::refused("the garment has no fabric"))?;
        let ends: Vec<Vec2> = (0..corners.len()).map(|i| corners[(i + 1) % corners.len()].0).collect();
        let points = corners
            .into_iter()
            .zip(ends)
            .map(|((p, curve), end)| {
                // Handles that lie on their own anchors draw a straight edge.
                let straight = bezier
                    && curve.len() == 2
                    && curve[0].distance(p) < 0.01
                    && curve[1].distance(end) < 0.01;
                let curve: Vec<Vec2> =
                    if straight { Vec::new() } else { curve.into_iter().map(|c| c - centre).collect() };
                Point { id: self.doc.new_id(), p: p - centre, bezier: bezier && !curve.is_empty(), curve }
            })
            .collect();
        let id = self.doc.new_id();
        let number = self.doc.patterns.len() + 1;
        let lm = self.landmarks();
        let mut pattern = Pattern {
            id,
            name: name.map_or_else(|| format!("{default_name} {number}"), project::clean_name),
            points,
            position: centre,
            rotation: 0.0,
            fabric,
            placement: Placement {
                origin: v3(0.0, lm.bust_y - 100.0, lm.front + 55.0),
                ..Placement::default()
            },
            particle_distance: None,
            layer: 0,
            frozen: false,
            cutting: cc_core::doc::Cutting::default(),
            inner: Vec::new(),
        };
        pattern.make_counter_clockwise();
        if let Some(problem) = pattern.problems().into_iter().next() {
            return Err(CommandError::refused(problem));
        }
        self.doc.patterns.push(pattern);
        Ok(Json::obj().with("pattern", id.into()))
    }

    fn edit(&mut self, spec: &'static CommandSpec, a: &Args<'_>) -> CommandResult {
        let ok = || Ok(Json::obj());
        match spec.id {
            "project.rename" => {
                self.doc.name = project::clean_name(a.text("name")?.unwrap_or(""));
                ok()
            }
            "project.set-unit" => {
                self.doc.unit = a.choice("unit")?.and_then(Unit::from_key).unwrap_or(self.doc.unit);
                ok()
            }
            "pattern.add-rectangle" | "pattern.add-ellipse" => {
                let (mut w, mut h) =
                    (a.need_number("width", 1.0, 5000.0)?, a.need_number("height", 1.0, 5000.0)?);
                let ellipse = spec.id == "pattern.add-ellipse";
                let round = if ellipse { a.number("circumference", 3.0, 15_000.0)? } else { None };
                if let Some(round) = round {
                    // The same shape, sized so that its edge measures what was asked for.
                    let mut ring = ellipse_outline(w, h);
                    ring.push(ring[0]);
                    let k = round / geom::polyline_length(&ring);
                    (w, h) = (w * k, h * k);
                }
                let copies = a.integer("copies", 1, 50)?.unwrap_or(1);
                let gap = a.number("gap", 0.0, 5000.0)?.unwrap_or(20.0);
                let start = self.next_free_x();
                let c = v2(
                    a.number("x", -limits::COORD, limits::COORD)?.unwrap_or(start + w * 0.5),
                    a.number("y", -limits::COORD, limits::COORD)?.unwrap_or(0.0),
                );
                let mut made = Vec::new();
                for k in 0..copies {
                    let c = c + v2(k as f32 * (w + gap), 0.0);
                    let name = self.language.name(if ellipse { "Ellipse" } else { "Rectangle" });
                    let corners = if ellipse {
                        let part = |q| {
                            let (from, handles, _) = ellipse_quarter(w, h, q);
                            (c + from, handles.iter().map(|&p| c + p).collect())
                        };
                        (0..4).map(part).collect()
                    } else {
                        let corners = [v2(-w, -h), v2(w, -h), v2(w, h), v2(-w, h)];
                        corners.iter().map(|&p| (c + p * 0.5, vec![])).collect()
                    };
                    made.push(self.add_path(a.text("name")?, name, corners, ellipse)?);
                }
                let first = made.swap_remove(0);
                Ok(first)
            }
            "pattern.add-polygon" => {
                let pts = a.points("points", limits::MAX_POINTS)?.unwrap_or_default();
                if pts.len() < 3 {
                    return Err(CommandError::bad("a polygon needs at least three points"));
                }
                self.add_pattern(
                    a.text("name")?,
                    self.language.name("Pattern"),
                    pts.into_iter().map(|p| (p, vec![])).collect(),
                )
            }
            "pattern.add-path" => {
                let anchors = a.points("points", limits::MAX_POINTS)?.unwrap_or_default();
                let handles = a.points("handles", 2 * limits::MAX_POINTS)?.unwrap_or_default();
                if anchors.len() < 3 {
                    return Err(CommandError::bad("a piece needs at least three points"));
                }
                if !handles.is_empty() && handles.len() != 2 * anchors.len() {
                    return Err(CommandError::bad("every edge needs its two handles"));
                }
                let n = anchors.len();
                let corners = (0..n)
                    .map(|i| (anchors[i], handles.get(2 * i..2 * i + 2).map_or(Vec::new(), <[_]>::to_vec)))
                    .collect();
                self.add_path(a.text("name")?, self.language.name("Pattern"), corners, true)
            }
            "pattern.delete" => {
                let id = a.need_id("pattern")?;
                self.pattern(id)?;
                Ok(Json::obj().with("seamsRemoved", self.remove_piece(id).into()))
            }
            "pattern.duplicate" => {
                let id = self.duplicate(a.need_id("pattern")?, a.flag("mirror")?.unwrap_or(false))?;
                Ok(Json::obj().with("pattern", id.into()))
            }
            "pattern.rename" => {
                let name = project::clean_name(a.text("name")?.unwrap_or(""));
                self.pattern_mut(a.need_id("pattern")?)?.name = name;
                ok()
            }
            "pattern.move" => {
                let (x, y) = (
                    a.number("x", -limits::COORD, limits::COORD)?,
                    a.number("y", -limits::COORD, limits::COORD)?,
                );
                let (dx, dy) = (
                    a.number("dx", -limits::COORD, limits::COORD)?.unwrap_or(0.0),
                    a.number("dy", -limits::COORD, limits::COORD)?.unwrap_or(0.0),
                );
                let p = self.pattern_mut(a.need_id("pattern")?)?;
                let target = v2(x.unwrap_or(p.position.x) + dx, y.unwrap_or(p.position.y) + dy);
                p.position = v2(
                    target.x.clamp(-limits::COORD, limits::COORD),
                    target.y.clamp(-limits::COORD, limits::COORD),
                );
                ok()
            }
            "pattern.rotate" => {
                let (angle, by) =
                    (a.number("angle", -3600.0, 3600.0)?, a.number("by", -3600.0, 3600.0)?.unwrap_or(0.0));
                let p = self.pattern_mut(a.need_id("pattern")?)?;
                p.rotation = (angle.unwrap_or(p.rotation) + by).rem_euclid(360.0);
                ok()
            }
            "pattern.flip" => {
                let id = a.need_id("pattern")?;
                let horizontal = a.choice("axis")? != Some("vertical");
                let p = self.pattern_mut(id)?;
                let renamed = mirror_pattern(p, horizontal);
                let over = |q: Vec2| if horizontal { v2(-q.x, q.y) } else { v2(q.x, -q.y) };
                self.doc.design.redrawn(id, over, |p| p);
                self.edges_flipped(id, horizontal, &renamed);
                ok()
            }
            "pattern.scale" => {
                let f = a.number("factor", 0.01, 100.0)?.unwrap_or(1.0);
                let (fx, fy) =
                    (a.number("fx", 0.01, 100.0)?.unwrap_or(f), a.number("fy", 0.01, 100.0)?.unwrap_or(f));
                let p = self.pattern_mut(a.need_id("pattern")?)?;
                for pt in p.points.iter_mut() {
                    pt.p = v2(pt.p.x * fx, pt.p.y * fy);
                    for c in pt.curve.iter_mut() {
                        *c = v2(c.x * fx, c.y * fy);
                    }
                }
                p.move_inner(|q| v2(q.x * fx, q.y * fy));
                let id = a.need_id("pattern")?;
                self.doc.design.redrawn(id, |q| v2(q.x * fx, q.y * fy), |p| p);
                for pin in self.doc.pins.iter_mut().filter(|p| p.pattern == id) {
                    pin.at = v2(pin.at.x * fx, pin.at.y * fy);
                }
                self.doc.trims.scale(id, fx, fy);
                self.doc.artwork.scale(id, fx, fy);
                self.check_pattern(id)?;
                ok()
            }
            "pattern.set-fabric" => {
                let fabric = a.need_id("fabric")?;
                self.doc.fabric(fabric).ok_or_else(|| CommandError::not_found("fabric", fabric))?;
                self.pattern_mut(a.need_id("pattern")?)?.fabric = fabric;
                ok()
            }
            "pattern.set-particle-distance" => {
                let d = a.number("distance", limits::PARTICLE_DISTANCE.0, limits::PARTICLE_DISTANCE.1)?;
                self.pattern_mut(a.need_id("pattern")?)?.particle_distance = d;
                ok()
            }
            "pattern.place" => {
                let c = limits::COORD;
                let (x, y, z) = (a.number("x", -c, c)?, a.number("y", -c, c)?, a.number("z", -c, c)?);
                let (yaw, pitch, roll) = (
                    a.number("yaw", -3600.0, 3600.0)?,
                    a.number("pitch", -3600.0, 3600.0)?,
                    a.number("roll", -3600.0, 3600.0)?,
                );
                let radius = a.number("radius", -c, c)?;
                let pl = &mut self.pattern_mut(a.need_id("pattern")?)?.placement;
                pl.origin = v3(x.unwrap_or(pl.origin.x), y.unwrap_or(pl.origin.y), z.unwrap_or(pl.origin.z));
                pl.yaw = yaw.unwrap_or(pl.yaw);
                pl.pitch = pitch.unwrap_or(pl.pitch);
                pl.roll = roll.unwrap_or(pl.roll);
                pl.radius = radius.unwrap_or(pl.radius);
                ok()
            }
            "pattern.arrange" => {
                let lm = self.landmarks();
                let side = a.choice("side")?.unwrap_or("front");
                let flat = a.flag("flat")?.unwrap_or(false);
                let height = a.number("height", 0.0, 3000.0)?;
                let p = self.pattern_mut(a.need_id("pattern")?)?;
                let (lo, hi) = p.bounds();
                let half = (hi.x - lo.x) * 0.5;
                let depth_front = lm.front + 55.0;
                let depth_back = lm.back + 70.0;
                let reach = lm.hip.x.max(lm.bust.x) + 80.0;
                let y = height.unwrap_or(p.placement.origin.y);
                let (origin, yaw) = match side {
                    "back" => (v3(0.0, y, -depth_back), 180.0),
                    "left" => (v3(reach, y, 0.0), 90.0),
                    "right" => (v3(-reach, y, 0.0), -90.0),
                    _ => (v3(0.0, y, depth_front), 0.0),
                };
                p.placement = Placement {
                    origin,
                    yaw,
                    pitch: 0.0,
                    roll: 0.0,
                    radius: if flat { 0.0 } else { (half * 0.95).max(60.0) },
                };
                ok()
            }
            "point.move" => {
                let c = limits::COORD;
                let (x, y) = (a.number("x", -c, c)?, a.number("y", -c, c)?);
                let (dx, dy) = (a.number("dx", -c, c)?.unwrap_or(0.0), a.number("dy", -c, c)?.unwrap_or(0.0));
                let (pid, point) = (a.need_id("pattern")?, a.need_id("point")?);
                let (path, i, closed) = self.path_mut(pid, point)?;
                let old = path[i].p;
                let new = v2((x.unwrap_or(old.x) + dx).clamp(-c, c), (y.unwrap_or(old.y) + dy).clamp(-c, c));
                follow_corner(path, closed, i, new - old);
                path[i].p = new;
                self.check_pattern(pid)?;
                ok()
            }
            "point.add" => {
                let at = a.number("at", 0.02, 0.98)?.unwrap_or(0.5);
                let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
                let point = self.split_edge(edge, at)?;
                Ok(Json::obj().with("point", point.into()))
            }
            "point.delete" => {
                let (pid, point) = (a.need_id("pattern")?, a.need_id("point")?);
                let (path, i, closed) = self.path_mut(pid, point)?;
                let n = path.len();
                if n <= if closed { 3 } else { 2 } {
                    return Err(CommandError::refused(if closed {
                        "an outline needs at least three points"
                    } else {
                        "a line needs at least two points"
                    }));
                }
                let before = (i + n - 1) % n;
                // Two drawn curves become one that leaves and arrives as they did; otherwise the
                // edge that closes the gap is straight.
                if closed || (i > 0 && i + 1 < n) {
                    if path[before].bezier && path[i].bezier {
                        let (from, to) = (path[before].curve[0], path[i].curve[path[i].curve.len() - 1]);
                        path[before].curve = vec![from, to];
                    } else {
                        path[before].curve.clear();
                        path[before].bezier = false;
                    }
                } else if i > 0 {
                    // The last point of a line starts no edge.
                    path[before].curve.clear();
                    path[before].bezier = false;
                }
                path.remove(i);
                self.check_pattern(pid)?;
                let seams = self.doc.drop_dangling_seams();
                Ok(Json::obj().with("seamsRemoved", seams.into()))
            }
            "edge.set-curve" => {
                let through = a.points("through", limits::MAX_CURVE_POINTS)?.unwrap_or_default();
                let (pid, point) = (a.need_id("pattern")?, a.need_id("point")?);
                let (path, i) = self.edge_path_mut(pid, point)?;
                path[i].curve = through;
                path[i].bezier = false;
                self.check_pattern(pid)?;
                ok()
            }
            "edge.set-handles" => {
                let handles = a.points("handles", limits::MAX_CURVE_POINTS)?.unwrap_or_default();
                if !handles.is_empty() && !geom::are_controls(&handles) {
                    return Err(CommandError::bad(
                        "a curve needs two handles, and a point and two handles for each further span",
                    ));
                }
                let (pid, point) = (a.need_id("pattern")?, a.need_id("point")?);
                let (path, i) = self.edge_path_mut(pid, point)?;
                path[i].bezier = !handles.is_empty();
                path[i].curve = handles;
                self.check_pattern(pid)?;
                ok()
            }
            "points.move" => {
                let c = limits::COORD;
                let (dx, dy) = (a.number("dx", -c, c)?.unwrap_or(0.0), a.number("dy", -c, c)?.unwrap_or(0.0));
                let ids = a.ids("points", limits::MAX_POINTS)?;
                let pid = a.need_id("pattern")?;
                let delta = v2(dx, dy);
                let mut waiting: std::collections::BTreeSet<Id> = ids.iter().copied().collect();
                // One path at a time: the outline, or a line inside.
                while let Some(&id) = waiting.iter().next() {
                    let (path, _, closed) = self.path_mut(pid, id)?;
                    let n = path.len();
                    let moved: Vec<bool> = path.iter().map(|p| waiting.remove(&p.id)).collect();
                    // An edge whose two ends move goes along whole; its curve is moved once.
                    let whole = |i: usize| moved[i] && moved[(i + 1) % n] && (closed || i + 1 < n);
                    for i in (0..n).filter(|&i| moved[i]) {
                        let before = (i + n - 1) % n;
                        let keep = (path[i].curve.clone(), path[before].curve.clone());
                        follow_corner(path, closed, i, delta);
                        if whole(i) {
                            path[i].curve = keep.0.iter().map(|&q| q + delta).collect();
                        }
                        if whole(before) {
                            path[before].curve = keep.1;
                        }
                        path[i].p += delta;
                    }
                }
                self.check_pattern(pid)?;
                ok()
            }
            "fabric.add" => {
                let id = self.doc.new_id();
                let preset = a.choice("preset")?.and_then(materials::find);
                let plain = preset.is_none();
                let mut fabric = Fabric::new(id, self.language.name("Fabric"));
                if let Some(material) = preset {
                    materials::apply(&mut fabric, &material, true);
                    fabric.name = match self.language {
                        Language::English => material.names.0,
                        Language::Spanish => material.names.1,
                    };
                }
                if let Some(name) = a.text("name")? {
                    fabric.name = project::clean_name(name);
                }
                self.doc.fabrics.push(fabric);
                if plain {
                    self.dress_fabric(id);
                }
                Ok(Json::obj().with("fabric", id.into()))
            }
            "fabric.update" => {
                let id = a.need_id("fabric")?;
                let name = a.text("name")?.map(project::clean_name);
                let color = match a.text("color")? {
                    None => None,
                    Some(c) => Some(
                        project::color_from_hex(c)
                            .ok_or_else(|| CommandError::bad("the colour must look like #a1b2c3"))?,
                    ),
                };
                let weight = a.number("weight", limits::FABRIC_WEIGHT.0, limits::FABRIC_WEIGHT.1)?;
                let thickness =
                    a.number("thickness", limits::FABRIC_THICKNESS.0, limits::FABRIC_THICKNESS.1)?;
                let res = |n: &str| a.number(n, 0.0, 100.0);
                let (sw, sp, sh, bw, bp) = (
                    res("stretch_weft")?,
                    res("stretch_warp")?,
                    res("shear")?,
                    res("bend_weft")?,
                    res("bend_warp")?,
                );
                let friction = a.number("friction", 0.0, 1.0)?;
                let (bias, damping) = (a.number("bend_bias", 0.0, 100.0)?, res("damping")?);
                let even = a.flag("bias_from_threads")?.unwrap_or(false);
                let buckle = [res("buckle_ratio")?, res("buckle_weft")?, res("buckle_warp")?];
                let (buckle_ratio_bias, buckle_bias) = (res("buckle_ratio_bias")?, res("buckle_bias")?);
                let buckle_even = a.flag("buckle_bias_from_threads")?.unwrap_or(false);
                let weave = a.choice("weave")?.and_then(Weave::from_key);
                let weft_color = match a.text("weft_color")? {
                    None => None,
                    Some(c) => Some(
                        project::color_from_hex(c)
                            .ok_or_else(|| CommandError::bad("the colour must look like #a1b2c3"))?,
                    ),
                };
                let threads = a.number("threads", limits::THREADS.0, limits::THREADS.1)?;
                let share = |n: &str| a.number(n, 0.0, 1.0);
                let (depth, fuzz, roughness) = (share("depth")?, share("fuzz")?, share("roughness")?);
                let f = self.doc.fabric_mut(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
                f.look = Look {
                    weave: weave.unwrap_or(f.look.weave),
                    weft_color: weft_color.unwrap_or(f.look.weft_color),
                    threads_per_cm: threads.unwrap_or(f.look.threads_per_cm),
                    depth: depth.unwrap_or(f.look.depth),
                    fuzz: fuzz.unwrap_or(f.look.fuzz),
                    roughness: roughness.unwrap_or(f.look.roughness),
                    ..f.look
                };
                // A fabric stops being the measured one as soon as it is made to behave otherwise.
                if [sw, sp, sh, bw, bp].iter().any(Option::is_some) {
                    f.measured = None;
                }
                f.name = name.unwrap_or_else(|| f.name.clone());
                // Colours are kept as whole 255ths so that saving never changes them.
                f.color = color.unwrap_or(f.color);
                f.weight = weight.unwrap_or(f.weight);
                f.thickness = thickness.unwrap_or(f.thickness);
                f.stretch_weft = sw.unwrap_or(f.stretch_weft);
                f.stretch_warp = sp.unwrap_or(f.stretch_warp);
                f.shear = sh.unwrap_or(f.shear);
                f.bend_weft = bw.unwrap_or(f.bend_weft);
                f.bend_warp = bp.unwrap_or(f.bend_warp);
                f.friction = friction.unwrap_or(f.friction);
                f.bend_bias = if even { None } else { bias.or(f.bend_bias) };
                f.damping = damping.unwrap_or(f.damping);
                f.buckle_ratio = buckle[0].unwrap_or(f.buckle_ratio);
                f.buckle_weft = buckle[1].unwrap_or(f.buckle_weft);
                f.buckle_warp = buckle[2].unwrap_or(f.buckle_warp);
                if buckle_even {
                    (f.buckle_ratio_bias, f.buckle_bias) = (None, None);
                }
                f.buckle_ratio_bias = buckle_ratio_bias.or(f.buckle_ratio_bias);
                f.buckle_bias = buckle_bias.or(f.buckle_bias);
                ok()
            }
            "fabric.apply-preset" => {
                let id = a.need_id("fabric")?;
                let material = a
                    .choice("preset")?
                    .and_then(materials::find)
                    .ok_or_else(|| CommandError::bad("unknown preset"))?;
                let look = a.flag("look")?.unwrap_or(false);
                let f = self.doc.fabric_mut(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
                // A fabric still called after a material takes the new one's name with its look; a
                // name the person chose stays.
                if look && materials::is_name(&f.name) {
                    f.name = match self.language {
                        Language::English => material.names.0.clone(),
                        Language::Spanish => material.names.1.clone(),
                    };
                }
                materials::apply(f, &material, look);
                ok()
            }
            "fabric.delete" => {
                let id = a.need_id("fabric")?;
                self.doc.fabric(id).ok_or_else(|| CommandError::not_found("fabric", id))?;
                if self.doc.fabrics.len() <= 1 {
                    return Err(CommandError::refused("a garment needs at least one fabric"));
                }
                self.doc.fabrics.retain(|f| f.id != id);
                let fallback = self.doc.fabrics[0].id;
                for p in self.doc.patterns.iter_mut().filter(|p| p.fabric == id) {
                    p.fabric = fallback;
                }
                ok()
            }
            "avatar.set" => {
                let g = limits::GIRTH;
                if let Some(body) = a.choice("body")?.and_then(Body::from_key) {
                    self.doc.avatar.body = body;
                }
                let measures = ["body", "height", "bust", "waist", "hip", "inseam"];
                if self.doc.avatar.custom.is_some() && measures.iter().any(|k| a.has(k)) {
                    return Err(CommandError::refused(
                        "this mannequin was imported from a file, so its measurements are what they are; go back to the built-in one (avatar.builtin) to change them",
                    ));
                }
                let av = &mut self.doc.avatar;
                let was = (av.height, av.bust + av.waist + av.hip);
                let set = |name: &str, lo: f32, hi: f32, slot: &mut f32| -> Result<(), CommandError> {
                    if let Some(v) = a.number(name, lo, hi)? {
                        *slot = v;
                    }
                    Ok(())
                };
                set("height", limits::HEIGHT.0, limits::HEIGHT.1, &mut av.height)?;
                set("bust", g.0, g.1, &mut av.bust)?;
                set("waist", g.0, g.1, &mut av.waist)?;
                set("hip", g.0, g.1, &mut av.hip)?;
                set("inseam", 400.0, 1200.0, &mut av.inseam)?;
                if let Some(v) = a.flag("visible")? {
                    av.visible = v;
                }
                let is = (av.height / was.0, (av.bust + av.waist + av.hip) / was.1);
                self.details_follow(is.0, is.1);
                ok()
            }
            "avatar.preset" => {
                let body = a.choice("body")?.and_then(Body::from_key).unwrap_or(Body::Female);
                let visible = self.doc.avatar.visible;
                let figure = self.doc.avatar.figure.for_another_size();
                self.doc.avatar = Avatar { visible, figure, ..Avatar::preset(body) };
                ok()
            }
            "avatar.size" => {
                let standard = a.text("standard")?.unwrap_or("");
                let size = sizes::find(standard, a.text("size")?.unwrap_or("")).map_err(CommandError::bad)?;
                let av = &mut self.doc.avatar;
                av.figure = av.figure.for_another_size();
                av.custom = None;
                av.figure.forget_file();
                av.body = Body::from_key(&size.body).unwrap_or(av.body);
                let mut given = Vec::new();
                for (name, value, slot) in [
                    ("height", size.height, &mut av.height),
                    ("bust", size.bust, &mut av.bust),
                    ("waist", size.waist, &mut av.waist),
                    ("hip", size.hip, &mut av.hip),
                    ("inseam", size.inseam, &mut av.inseam),
                ] {
                    if let Some(v) = value {
                        *slot = v;
                        given.push(Json::str(name));
                    }
                }
                Ok(Json::obj()
                    .with("set", Json::Arr(given))
                    .with("avatar", project::avatar_json(&self.doc.avatar)))
            }
            "avatar.import" => {
                let bytes = model_bytes(a)?;
                let name = a.text("name")?.unwrap_or("model");
                let (mesh, l) = import::body(
                    name,
                    &bytes,
                    a.choice("unit")?.unwrap_or("auto"),
                    a.choice("up")?.unwrap_or("y"),
                )
                .map_err(CommandError::refused)?;
                let bones = crate::session::avatar::skins::bones_of(
                    name,
                    &bytes,
                    a.choice("up")?.unwrap_or("y"),
                    &mesh,
                );
                let av = &mut self.doc.avatar;
                av.custom = Some(Arc::new(mesh));
                av.figure.forget_file();
                av.figure.bones = bones;
                // Its measurements are what the tape reads on it.
                av.height = l.height.clamp(limits::HEIGHT.0, limits::HEIGHT.1);
                av.bust = l.bust_girth.clamp(limits::GIRTH.0, limits::GIRTH.1);
                av.waist = l.waist_girth.clamp(limits::GIRTH.0, limits::GIRTH.1);
                av.hip = l.hip_girth.clamp(limits::GIRTH.0, limits::GIRTH.1);
                av.inseam = l.crotch_y.clamp(400.0, 1200.0);
                Ok(Json::obj().with("avatar", project::avatar_json(&self.doc.avatar)))
            }
            "avatar.builtin" => {
                self.doc.avatar.custom = None;
                self.doc.avatar.figure.forget_file();
                ok()
            }
            "prop.add" => {
                if self.doc.props.len() >= 2_000 {
                    return Err(CommandError::refused(
                        "the garment already has as many objects as it can hold",
                    ));
                }
                let name = a.text("name")?.unwrap_or(self.language.name("Object"));
                let bytes = model_bytes(a)?;
                let mesh = import::object(
                    name,
                    &bytes,
                    a.choice("unit")?.unwrap_or("auto"),
                    a.choice("up")?.unwrap_or("y"),
                )
                .map_err(CommandError::refused)?;
                let lm = self.landmarks();
                let id = self.doc.new_id();
                // The file's name without its extension makes a good first name.
                let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
                self.doc.props.push(Prop {
                    id,
                    name: project::clean_name(stem),
                    mesh: Arc::new(mesh),
                    color: [128.0 / 255.0; 3],
                    origin: v3(0.0, lm.bust_y, lm.front + 90.0),
                    yaw: 0.0,
                    pitch: 0.0,
                    roll: 0.0,
                    scale: 1.0,
                    attach: None,
                    ware: cc_core::ware::Ware { motion: cc_core::ware::Motion::Free, ..Default::default() },
                });
                Ok(Json::obj().with("prop", id.into()))
            }
            "prop.update" => {
                let id = a.need_id("prop")?;
                let c = limits::COORD;
                let name = a.text("name")?.map(project::clean_name);
                let color = match a.text("color")? {
                    None => None,
                    Some(text) => Some(
                        project::color_from_hex(text)
                            .ok_or_else(|| CommandError::bad("the colour must look like #a1b2c3"))?,
                    ),
                };
                let (x, y, z) = (a.number("x", -c, c)?, a.number("y", -c, c)?, a.number("z", -c, c)?);
                let turn = |n: &str| a.number(n, -3600.0, 3600.0);
                let (yaw, pitch, roll) = (turn("yaw")?, turn("pitch")?, turn("roll")?);
                let scale = a.number("scale", 0.01, 100.0)?;
                let p = self.doc.prop_mut(id).ok_or_else(|| CommandError::not_found("object", id))?;
                p.name = name.unwrap_or_else(|| p.name.clone());
                p.color = color.unwrap_or(p.color);
                p.origin = v3(x.unwrap_or(p.origin.x), y.unwrap_or(p.origin.y), z.unwrap_or(p.origin.z));
                p.yaw = yaw.unwrap_or(p.yaw);
                p.pitch = pitch.unwrap_or(p.pitch);
                p.roll = roll.unwrap_or(p.roll);
                p.scale = scale.unwrap_or(p.scale);
                self.share_article(id);
                ok()
            }
            "prop.attach" => {
                let (id, pattern) = (a.need_id("prop")?, a.need_id("pattern")?);
                let c = limits::COORD;
                let at = v2(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?);
                let lift = a.number("lift", -1000.0, 1000.0)?.unwrap_or(1.0);
                let piece = self.pattern(pattern)?;
                if !geom::point_in_polygon(at, &piece.outline()) {
                    return Err(CommandError::refused(format!("that point is not on {}", piece.name)));
                }
                let p = self.doc.prop_mut(id).ok_or_else(|| CommandError::not_found("object", id))?;
                // Fastened, its own turn is counted from lying flat on the cloth.
                if p.attach.is_none() {
                    p.yaw = 0.0;
                    p.pitch = 0.0;
                    p.roll = 0.0;
                }
                p.attach = Some(Attach { pattern, at, lift });
                ok()
            }
            "prop.detach" => {
                let id = a.need_id("prop")?;
                let prop = self.doc.prop(id).ok_or_else(|| CommandError::not_found("object", id))?;
                let frame = self.prop_frame(prop);
                let (yaw, pitch, roll) = frame.euler_deg();
                if let Some(p) = self.doc.prop_mut(id) {
                    p.attach = None;
                    p.origin = frame.origin;
                    p.yaw = yaw;
                    p.pitch = pitch;
                    p.roll = roll;
                }
                ok()
            }
            "prop.delete" => {
                let id = a.need_id("prop")?;
                self.doc.prop(id).ok_or_else(|| CommandError::not_found("object", id))?;
                self.doc.props.retain(|p| p.id != id);
                ok()
            }
            "block.add" => {
                let block = a
                    .choice("block")?
                    .and_then(Block::from_key)
                    .ok_or_else(|| CommandError::bad("unknown block"))?;
                let fabric = a.id("fabric")?;
                if let Some(f) = fabric {
                    self.doc.fabric(f).ok_or_else(|| CommandError::not_found("fabric", f))?;
                }
                // Drafted to the body's measures, whatever its pose, and then put round it as it stands.
                let lm = self.standing_landmarks();
                let added = blocks::add_block(&mut self.doc, &lm, block, fabric);
                self.pieces_to_pose(&added.patterns);
                for p in self.doc.patterns.iter_mut().filter(|p| added.patterns.contains(&p.id)) {
                    p.name = self.language.name(&p.name).to_string();
                }
                Ok(Json::obj()
                    .with("patterns", Json::Arr(added.patterns.iter().map(|&i| i.into()).collect()))
                    .with("seams", Json::Arr(added.seams.iter().map(|&i| i.into()).collect())))
            }
            "pattern.set-layer" => {
                let id = a.need_id("pattern")?;
                let layer = a
                    .number("layer", limits::LAYER.0 as f32, limits::LAYER.1 as f32)?
                    .ok_or_else(|| CommandError::bad("layer is needed"))?;
                let p = self.doc.pattern_mut(id).ok_or_else(|| CommandError::not_found("pattern", id))?;
                p.layer = layer.round() as i32;
                ok()
            }
            "pattern.freeze" => {
                let id = a.need_id("pattern")?;
                let frozen = a.flag("frozen")?.unwrap_or(true);
                let p = self.doc.pattern_mut(id).ok_or_else(|| CommandError::not_found("pattern", id))?;
                p.frozen = frozen;
                ok()
            }
            "pin.add" => {
                let pattern = a.need_id("pattern")?;
                let c = limits::COORD;
                let at = v2(a.need_number("x", -c, c)?, a.need_number("y", -c, c)?);
                if self.doc.pins.len() >= limits::MAX_PINS {
                    return Err(CommandError::refused("the garment already has as many pins as it can hold"));
                }
                // Where the cloth is now, or, before it is draped, where the piece is arranged.
                let placed = self.doc.start(self.pattern(pattern)?).at(at);
                let to = self.cloth.as_ref().and_then(|c| c.point_at(pattern, at)).unwrap_or(placed);
                let id = self.doc.new_id();
                self.doc.pins.push(Pin { id, pattern, at, to });
                Ok(Json::obj().with("pin", id.into()))
            }
            "pin.move" => {
                let id = a.need_id("pin")?;
                let c = limits::COORD;
                let (x, y, z) = (a.number("x", -c, c)?, a.number("y", -c, c)?, a.number("z", -c, c)?);
                let pin = self
                    .doc
                    .pins
                    .iter_mut()
                    .find(|p| p.id == id)
                    .ok_or_else(|| CommandError::not_found("pin", id))?;
                pin.to = v3(x.unwrap_or(pin.to.x), y.unwrap_or(pin.to.y), z.unwrap_or(pin.to.z));
                ok()
            }
            "pin.delete" => {
                let id = a.need_id("pin")?;
                let before = self.doc.pins.len();
                self.doc.pins.retain(|p| p.id != id);
                if self.doc.pins.len() == before {
                    return Err(CommandError::not_found("pin", id));
                }
                ok()
            }
            "pin.clear" => {
                let only = a.id("pattern")?;
                let before = self.doc.pins.len();
                self.doc.pins.retain(|p| only.is_some_and(|id| id != p.pattern));
                Ok(Json::obj().with("removed", (before - self.doc.pins.len()).into()))
            }
            "elastic.set" => {
                let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
                self.doc
                    .pattern(edge.pattern)
                    .ok_or_else(|| CommandError::not_found("pattern", edge.pattern))?
                    .edge_slot(edge.point)
                    .ok_or_else(|| CommandError::not_found("point", edge.point))?;
                let ratio = a.number("ratio", limits::ELASTIC_RATIO.0, limits::ELASTIC_RATIO.1)?;
                let strength = a.number("strength", 0.0, 100.0)?;
                if let Some(e) = self.doc.elastics.iter_mut().find(|e| e.edge == edge) {
                    e.ratio = ratio.unwrap_or(e.ratio);
                    e.strength = strength.unwrap_or(e.strength);
                    return Ok(Json::obj().with("elastic", e.id.into()));
                }
                let id = self.doc.new_id();
                self.doc.elastics.push(Elastic {
                    id,
                    edge,
                    ratio: ratio.unwrap_or(0.8),
                    strength: strength.unwrap_or(60.0),
                });
                Ok(Json::obj().with("elastic", id.into()))
            }
            "elastic.delete" => {
                let id = a.need_id("elastic")?;
                let before = self.doc.elastics.len();
                self.doc.elastics.retain(|e| e.id != id);
                if self.doc.elastics.len() == before {
                    return Err(CommandError::not_found("elastic", id));
                }
                ok()
            }
            "sim.settings" => {
                let solver = a.choice("solver")?.and_then(Solver::from_key);
                let self_collision = a.flag("self_collision")?;
                let s = &mut self.doc.sim;
                s.solver = solver.unwrap_or(s.solver);
                s.self_collision = self_collision.unwrap_or(s.self_collision);
                if let Some(v) =
                    a.number("particle_distance", limits::PARTICLE_DISTANCE.0, limits::PARTICLE_DISTANCE.1)?
                {
                    s.particle_distance = v;
                }
                if let Some(v) = a.number("gravity", limits::GRAVITY.0, limits::GRAVITY.1)? {
                    s.gravity = v;
                }
                if let Some(v) =
                    a.integer("substeps", limits::SUBSTEPS.0 as i64, limits::SUBSTEPS.1 as i64)?
                {
                    s.substeps = v as u32;
                }
                if let Some(v) =
                    a.number("collision_gap", limits::COLLISION_GAP.0, limits::COLLISION_GAP.1)?
                {
                    s.collision_gap = v;
                }
                if let Some(v) = a.number("air_damping", 0.0, 1.0)? {
                    s.air_damping = v;
                }
                s.ground = a.flag("ground")?.unwrap_or(s.ground);
                if let Some(v) =
                    a.number("ground_height", limits::GROUND_HEIGHT.0, limits::GROUND_HEIGHT.1)?
                {
                    s.ground_height = v;
                }
                ok()
            }
            other => self
                .edit_archive(other, a)
                .or_else(|| self.edit_capture(other, a))
                .or_else(|| self.edit_sewing(other, a))
                .or_else(|| self.edit_drafting(other, a))
                .or_else(|| self.edit_pattern_info(other, a))
                .or_else(|| self.edit_avatar(other, a))
                .or_else(|| self.edit_trims(other, a))
                .or_else(|| self.edit_details(other, a))
                .or_else(|| self.edit_wares(other, a))
                .or_else(|| self.edit_production(other, a))
                .or_else(|| self.edit_inner(other, a))
                .or_else(|| self.edit_twins(other, a))
                .or_else(|| self.edit_layers(other, a))
                .or_else(|| self.edit_autosew(other, a))
                .or_else(|| self.edit_tacks(other, a))
                .or_else(|| self.edit_simulating(other, a))
                .or_else(|| self.edit_shapes(other, a))
                .or_else(|| self.edit_seeing(other, a))
                .or_else(|| self.edit_project(other, a))
                .or_else(|| self.edit_fabrics(other, a))
                .or_else(|| self.edit_stage(other, a))
                .or_else(|| self.edit_design(other, a))
                .or_else(|| self.edit_wind(other, a))
                .unwrap_or_else(|| {
                    Err(CommandError::new("unknown-command", format!("'{other}' has no handler")))
                }),
        }
    }

    /// After a piece was drawn anew as its mirror image: what names its edges, and places on it, follows.
    fn edges_flipped(&mut self, id: Id, horizontal: bool, renamed: &[(Id, Id)]) {
        // Each edge is now named by the point that used to end it, and runs the other way:
        // reversing the seam's direction once per affected side keeps the same points joined.
        for seam in self.doc.seams.iter_mut() {
            for (side, span) in [(&mut seam.a, &mut seam.span_a), (&mut seam.b, &mut seam.span_b)] {
                if side.pattern == id {
                    if let Some(&(_, new)) = renamed.iter().find(|(old, _)| *old == side.point) {
                        side.point = new;
                        seam.flip = !seam.flip;
                        *span = [1.0 - span[1], 1.0 - span[0]];
                    }
                }
            }
        }
        self.doc.production.mirrored(id, horizontal, renamed);
        self.doc.design.mirrored(id, renamed);
        self.doc.details.mirror(id, renamed);
        for elastic in self.doc.elastics.iter_mut().filter(|e| e.edge.pattern == id) {
            if let Some(&(_, new)) = renamed.iter().find(|(old, _)| *old == elastic.edge.point) {
                elastic.edge.point = new;
            }
        }
        for pin in self.doc.pins.iter_mut().filter(|p| p.pattern == id) {
            pin.at = if horizontal { v2(-pin.at.x, pin.at.y) } else { v2(pin.at.x, -pin.at.y) };
        }
        self.doc.trims.mirror(id, horizontal, renamed);
        self.doc.more.modular.mirrored(id, renamed);
        self.doc.artwork.mirror(id, horizontal);
    }

    /// Puts a copy of a pattern, or its mirror image, beside it.
    /// Takes a piece off the table, with what was sewn to it. Returns how many seams went.
    fn remove_piece(&mut self, id: Id) -> usize {
        self.doc.patterns.retain(|p| p.id != id);
        // Objects fastened to it stay in the room, where they were.
        let fastened = |p: &&Prop| p.attach.is_some_and(|a| a.pattern == id);
        let loose: Vec<(Id, Frame)> =
            self.doc.props.iter().filter(fastened).map(|p| (p.id, self.prop_frame(p))).collect();
        for (prop, frame) in loose {
            if let Some(p) = self.doc.prop_mut(prop) {
                p.attach = None;
                p.origin = frame.origin;
            }
        }
        self.doc.drop_dangling_seams()
    }

    fn duplicate(&mut self, id: Id, mirror: bool) -> Result<Id, CommandError> {
        let mut copy = self.pattern(id)?.clone();
        let (lo, hi) = copy.bounds();
        self.doc.renew_ids(&mut copy);
        copy.name = project::clean_name(&self.language.copy_of(&copy.name));
        copy.position.x += (hi.x - lo.x) + 60.0;
        if mirror {
            let renamed = mirror_pattern(&mut copy, true);
            self.doc.production.mirrored(copy.id, true, &renamed);
            self.doc.design.redrawn(copy.id, |q| v2(-q.x, q.y), |p| v3(-p.x, p.y, p.z));
            self.doc.design.mirrored(copy.id, &renamed);
            self.doc.trims.mirror(copy.id, true, &renamed);
            self.doc.details.mirror(copy.id, &renamed);
            self.doc.artwork.mirror(copy.id, true);
            copy.placement.origin.x = -copy.placement.origin.x;
            copy.placement.yaw = -copy.placement.yaw;
            copy.placement.roll = -copy.placement.roll;
        }
        let id = copy.id;
        self.doc.patterns.push(copy);
        Ok(id)
    }

    /// Refuses an edit that left a pattern impossible to cut.
    fn check_pattern(&self, id: Id) -> Result<(), CommandError> {
        match self.pattern(id)?.problems().into_iter().next() {
            Some(problem) => Err(CommandError::refused(problem)),
            None if geom::signed_area(&self.pattern(id)?.outline()) <= 0.0 => {
                Err(CommandError::refused("the outline would turn inside out"))
            }
            None => Ok(()),
        }
    }

    /// The x on the table just to the right of everything already there.
    fn next_free_x(&self) -> f32 {
        self.doc.patterns.iter().map(|p| p.position.x + p.bounds().1.x + 60.0).fold(0.0, f32::max)
    }

    fn query(&mut self, spec: &'static CommandSpec, a: &Args<'_>) -> CommandResult {
        match spec.id {
            "pattern.select" => self.choose(a),
            "sim.pick" => {
                let (origin, direction) = ray(a)?;
                self.ensure_cloth()?;
                let cloth = self.cloth.as_ref().expect("the cloth was just built");
                Ok(match self.pick_shown(origin, direction) {
                    Some((point, hit, piece)) => {
                        pick_json(point, cloth.flat[point as usize], hit, cloth.pieces[piece].pattern)
                    }
                    None => Json::obj().with("hit", false.into()),
                })
            }
            "avatar.standards" => Ok(sizes::list()),
            "fabric.presets" => Ok(materials::list()),
            "inspect" => Ok(self.inspect()),
            "project.save" => Ok(Json::obj()
                .with("text", Json::str(self.project_text()))
                .with("extension", Json::str(project::EXTENSION))),
            "doctor" => Ok(self.doctor()),
            "measure" => {
                let l = self.standing_landmarks();
                Ok(Json::obj()
                    .with("height", l.height.into())
                    .with("bustGirth", l.bust_girth.into())
                    .with("waistGirth", l.waist_girth.into())
                    .with("hipGirth", l.hip_girth.into())
                    .with("inseam", l.crotch_y.into())
                    .with("neckHeight", l.neck_y.into())
                    .with("shoulderHeight", l.shoulder_y.into())
                    .with("bustHeight", l.bust_y.into())
                    .with("waistHeight", l.waist_y.into())
                    .with("hipHeight", l.hip_y.into())
                    .with("armLength", l.arm_length.into()))
            }
            "export.obj" => {
                let with_avatar = a.flag("avatar")?.unwrap_or(false);
                self.ensure_cloth()?;
                let body = if with_avatar { Some(self.ensure_body().mesh.clone()) } else { None };
                let trims = self.trim_parts(true);
                let cloth = self.cloth.as_ref().expect("the cloth was just built");
                Ok(Json::obj()
                    .with(
                        "text",
                        Json::str(export::obj(
                            &self.doc,
                            cloth,
                            body.as_ref(),
                            &self.prop_surfaces(),
                            &trims,
                        )),
                    )
                    .with("extension", Json::str("obj")))
            }
            "export.repackshot" => {
                let with_avatar = a.flag("avatar")?.unwrap_or(true);
                self.ensure_cloth()?;
                let body = if with_avatar { Some(self.ensure_body().mesh.clone()) } else { None };
                let trims = self.trim_parts(true);
                let (parts, pictures) = self.dressed_parts(body.as_ref(), false, true)?;
                let cloth = self.cloth.as_ref().expect("the cloth was just built");
                Ok(Json::obj()
                    .with(
                        "text",
                        Json::str(repackshot::project(
                            &self.doc,
                            cloth,
                            body.as_ref(),
                            &self.prop_surfaces(),
                            &trims,
                            (&parts, &pictures),
                        )),
                    )
                    .with("extension", Json::str("repack")))
            }
            "export.pattern-table" => Ok(Json::obj()
                .with("text", Json::str(self.pattern_table()))
                .with("extension", Json::str("csv"))),
            "export.svg" => Ok(Json::obj()
                .with("text", Json::str(export::svg(&self.doc)))
                .with("extension", Json::str("svg"))),
            "export.dxf" => self.patterns_dxf(a),
            "catalog.search" => {
                let limit = a.integer("limit", 1, 500)?.unwrap_or(20) as usize;
                Ok(catalog::search(a.text("query")?.unwrap_or(""), a.text("area")?, limit))
            }
            "catalog.stats" => Ok(catalog::stats()),
            other => self
                .query_trims(other, a)
                .or_else(|| self.query_details(other, a))
                .or_else(|| self.query_wares(other, a))
                .or_else(|| self.query_pattern_info(other, a))
                .or_else(|| self.query_picking(other, a))
                .or_else(|| self.query_tacks(other, a))
                .or_else(|| self.query_sewing(other, a))
                .or_else(|| self.query_avatar(other, a))
                .or_else(|| self.query_production(other, a))
                .or_else(|| self.query_seeing(other, a))
                .or_else(|| self.query_archive(other, a))
                .or_else(|| self.query_capture(other, a))
                .or_else(|| self.query_project(other, a))
                .or_else(|| self.query_desk(other, a))
                .or_else(|| self.query_fabrics(other, a))
                .or_else(|| self.query_stage(other, a))
                .or_else(|| self.query_design(other, a))
                .or_else(|| self.query_wind(other, a))
                .or_else(|| self.query_formats(other, a))
                .unwrap_or_else(|| {
                    Err(CommandError::new("unknown-command", format!("'{other}' has no handler")))
                }),
        }
    }

    fn inspect(&self) -> Json {
        let doc = &self.doc;
        let patterns = doc
            .patterns
            .iter()
            .map(|p| {
                let (lo, hi) = p.bounds();
                let edges = (0..p.points.len())
                    .map(|i| {
                        let e = EdgeRef { pattern: p.id, point: p.points[i].id };
                        let mut o = Json::obj()
                            .with("point", p.points[i].id.into())
                            .with("length", geom::polyline_length(&p.edge_polyline(i)).into())
                            .with("curved", (!p.points[i].curve.is_empty()).into());
                        if let Some(s) = doc.seam_of(e) {
                            o.set("seam", s.id.into());
                        }
                        o
                    })
                    .collect();
                Json::obj()
                    .with("id", p.id.into())
                    .with("name", Json::str(&p.name))
                    .with("fabric", p.fabric.into())
                    .with("width", (hi.x - lo.x).into())
                    .with("height", (hi.y - lo.y).into())
                    .with("area", p.area().into())
                    .with("perimeter", p.perimeter().into())
                    .with("edges", Json::Arr(edges))
            })
            .collect();
        let seams = doc
            .seams
            .iter()
            .map(|s| {
                let name = |e: EdgeRef| doc.pattern(e.pattern).map_or(String::new(), |p| p.name.clone());
                Json::obj()
                    .with("id", s.id.into())
                    .with("a", Json::str(name(s.a)))
                    .with("b", Json::str(name(s.b)))
                    .with("lengthA", doc.seam_lengths(s).0.into())
                    .with("lengthB", doc.seam_lengths(s).1.into())
                    .with("flip", s.flip.into())
            })
            .collect();
        Json::obj()
            .with("name", Json::str(&doc.name))
            .with("unit", Json::str(doc.unit.key()))
            .with("patterns", Json::Arr(patterns))
            .with("seams", Json::Arr(seams))
            .with("fabrics", Json::Arr(doc.fabrics.iter().map(project::fabric_json).collect()))
            .with("props", Json::Arr(doc.props.iter().map(project::prop_summary_json).collect()))
            .with(
                "avatar",
                project::avatar_json(&doc.avatar).with("imported", doc.avatar.custom.is_some().into()),
            )
            .with("simulation", project::sim_json(&doc.sim))
            .with("cloth", self.cloth_json())
    }

    /// Problems worth a person's attention, each with the command that fixes it when there is one.
    fn doctor(&self) -> Json {
        let doc = &self.doc;
        let mut issues: Vec<Json> = Vec::new();
        let mut issue =
            |code: &str, severe: bool, en: String, es: String, target: Json, fix: Option<Json>| {
                let mut o = Json::obj()
                    .with("code", Json::str(code))
                    .with("severity", Json::str(if severe { "problem" } else { "advice" }))
                    .with("message", Json::obj().with("en", Json::str(en)).with("es", Json::str(es)))
                    .with("target", target);
                if let Some(fix) = fix {
                    o.set("fix", fix);
                }
                issues.push(o);
            };
        if doc.patterns.is_empty() {
            issue(
                "empty",
                false,
                "The garment has no patterns yet. Add a block or draw a pattern.".into(),
                "La prenda aún no tiene patrones. Añade una prenda base o dibuja un patrón.".into(),
                Json::Null,
                Some(
                    Json::obj()
                        .with("command", Json::str("block.add"))
                        .with("args", Json::obj().with("block", Json::str("t-shirt"))),
                ),
            );
        }
        for p in &doc.patterns {
            for problem in p.problems() {
                issue(
                    "outline",
                    true,
                    format!("{}: {problem}.", p.name),
                    format!("{}: el contorno no se puede cortar ({problem}).", p.name),
                    Json::obj().with("pattern", p.id.into()),
                    None,
                );
            }
            let sewn =
                p.points.iter().any(|pt| doc.seam_of(EdgeRef { pattern: p.id, point: pt.id }).is_some());
            if !sewn && doc.patterns.len() > 1 {
                issue(
                    "unsewn",
                    false,
                    format!("{} is not sewn to anything and will fall on its own.", p.name),
                    format!("{} no está cosido a nada y caerá por su cuenta.", p.name),
                    Json::obj().with("pattern", p.id.into()),
                    None,
                );
            }
        }
        for s in &doc.seams {
            let (la, lb) = doc.seam_lengths(s);
            let (short, long) = (la.min(lb), la.max(lb));
            if short > 0.0 && long / short > 1.08 {
                let pct = (long / short - 1.0) * 100.0;
                issue(
                    "seam-length",
                    long / short > 1.25,
                    format!("Seam {} joins {la:.0} mm to {lb:.0} mm ({pct:.0} % apart): the longer side will gather.", s.id),
                    format!("La costura {} une {la:.0} mm con {lb:.0} mm ({pct:.0} % de diferencia): el lado largo se fruncirá.", s.id),
                    Json::obj().with("seam", s.id.into()),
                    None,
                );
            }
        }
        if let Some(c) = &self.cloth {
            let (_, max) = c.seam_gap();
            if c.time > 2.0 && max > 15.0 {
                issue(
                    "seam-open",
                    true,
                    format!("A seam is still {max:.0} mm apart after draping: it may be sewn the wrong way round or its pieces are too small for the body."),
                    format!("Una costura sigue abierta {max:.0} mm tras drapear: puede estar cosida al revés o sus piezas son pequeñas para el cuerpo."),
                    Json::Null,
                    None,
                );
            }
            if c.mean_strain() > 0.05 {
                issue(
                    "tight",
                    false,
                    format!("The cloth is stretched {:.0} % on average: the garment is tight on this mannequin.", c.mean_strain() * 100.0),
                    format!("La tela está estirada un {:.0} % de media: la prenda queda ajustada en este maniquí.", c.mean_strain() * 100.0),
                    Json::Null,
                    None,
                );
            }
        }
        Json::obj().with("issues", Json::Arr(issues))
    }
}

/// The bytes of the model file a command was given, from its base64 `data` argument.
fn model_bytes(a: &Args<'_>) -> Result<Vec<u8>, CommandError> {
    cc_core::base64::decode(a.text("data")?.unwrap_or(""))
        .map_err(|e| CommandError::bad(format!("the model's data is not base64: {e}")))
}

/// The ray a command was given: where it starts (millimetres) and its direction.
fn ray(a: &Args<'_>) -> Result<(Vec3, Vec3), CommandError> {
    let c = limits::COORD * 10.0;
    let origin = v3(a.need_number("ox", -c, c)?, a.need_number("oy", -c, c)?, a.need_number("oz", -c, c)?);
    let direction = v3(
        a.need_number("dx", -1.0e6, 1.0e6)?,
        a.need_number("dy", -1.0e6, 1.0e6)?,
        a.need_number("dz", -1.0e6, 1.0e6)?,
    );
    if direction.length() < 1e-6 {
        return Err(CommandError::bad("the ray's direction cannot be zero"));
    }
    Ok((origin, direction))
}

fn pick_json(point: u32, at: Vec2, hit: Vec3, pattern: Id) -> Json {
    Json::obj()
        .with("hit", true.into())
        .with("pattern", pattern.into())
        .with("point", point.into())
        // Where on the piece, in the pattern's own coordinates.
        .with("u", at.x.into())
        .with("v", at.y.into())
        .with("x", hit.x.into())
        .with("y", hit.y.into())
        .with("z", hit.z.into())
}

/// Lets the curves of the two edges that meet at corner `i` follow it as it moves by `delta` (the
/// corner itself is moved by the caller).
fn follow_corner(path: &mut [Point], closed: bool, i: usize, delta: Vec2) {
    let n = path.len();
    // Handles belong to their anchor and go with it. The points of a spline follow the corner
    // fading to nothing at the far end, so a curved edge keeps its character.
    let m = path[i].curve.len();
    if path[i].bezier {
        path[i].curve[0] += delta;
    } else {
        for (k, cp) in path[i].curve.iter_mut().enumerate() {
            *cp += delta * (1.0 - (k + 1) as f32 / (m + 1) as f32);
        }
    }
    if !closed && i == 0 {
        return;
    }
    let prev = (i + n - 1) % n;
    let m = path[prev].curve.len();
    if path[prev].bezier {
        path[prev].curve[m - 1] += delta;
    } else {
        for (k, cp) in path[prev].curve.iter_mut().enumerate() {
            *cp += delta * ((k + 1) as f32 / (m + 1) as f32);
        }
    }
}

/// A quarter of an ellipse as a corner on an axis, the handles of its edge and the next corner: an arc
/// to within three parts in ten thousand.
fn ellipse_quarter(w: f32, h: f32, q: usize) -> (Vec2, [Vec2; 2], Vec2) {
    const ARC: f32 = 0.552_284_8;
    let axis = [v2(0.5 * w, 0.0), v2(0.0, 0.5 * h), v2(-0.5 * w, 0.0), v2(0.0, -0.5 * h)];
    let (from, to) = (axis[q], axis[(q + 1) % 4]);
    (from, [from + to * ARC, to + from * ARC], to)
}

fn ellipse_outline(w: f32, h: f32) -> Vec<Vec2> {
    let quarter = |q| {
        let (from, handles, to) = ellipse_quarter(w, h, q);
        let mut line = geom::bezier_polyline(from, &handles, to);
        line.pop();
        line
    };
    (0..4).flat_map(quarter).collect()
}

/// Mirrors a pattern's outline (left to right, or top to bottom) and restores its counter-clockwise
/// order. Returns `(old, new)` pairs: the edge that started at point `old` now starts at `new`.
fn mirror_pattern(p: &mut Pattern, horizontal: bool) -> Vec<(Id, Id)> {
    let m = |q: Vec2| if horizontal { v2(-q.x, q.y) } else { v2(q.x, -q.y) };
    let n = p.points.len();
    let mut renamed: Vec<(Id, Id)> = (0..n).map(|i| (p.points[i].id, p.points[(i + 1) % n].id)).collect();
    for pt in p.points.iter_mut() {
        pt.p = m(pt.p);
        for c in pt.curve.iter_mut() {
            *c = m(*c);
        }
    }
    p.make_counter_clockwise();
    let now = |old: Id| renamed.iter().find(|(o, _)| *o == old).map_or(old, |(_, n)| *n);
    for n in p.cutting.notches.iter_mut() {
        (n.point, n.at, n.angle) = (now(n.point), 1.0 - n.at, -n.angle);
    }
    for s in p.cutting.symbols.iter_mut() {
        (s.point, s.at) = (now(s.point), 1.0 - s.at);
    }
    for n in p.cutting.notes.iter_mut() {
        n.angle = -n.angle;
    }
    p.cutting.allowances.iter_mut().for_each(|w| w.point = now(w.point));
    p.cutting.grain = -p.cutting.grain;
    p.move_inner(m);
    for l in p.inner.iter_mut().filter(|l| l.closed) {
        renamed.extend(l.make_counter_clockwise());
    }
    renamed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let args = Json::parse(args).unwrap();
        s.execute(id, &args).unwrap_or_else(|e| panic!("{id} failed: {e}"))
    }

    fn fails(s: &mut Session, id: &str, args: &str) -> CommandError {
        let args = Json::parse(args).unwrap();
        s.execute(id, &args).expect_err("the command should fail")
    }

    #[test]
    fn every_command_has_a_handler() {
        // Each command either runs or complains about its arguments or its target; none is unknown.
        for spec in registry::COMMANDS {
            let mut s = Session::new();
            s.body_cell = 30.0;
            if let Err(e) = s.execute(spec.id, &Json::obj()) {
                assert_ne!(e.code, "unknown-command", "{} is in the registry but has no handler", spec.id);
            }
        }
    }

    #[test]
    fn new_things_are_named_in_the_chosen_language_and_old_ones_stay() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "session.language", r#"{"language":"es"}"#);
        assert_eq!(s.doc().name, "Sin título");
        assert_eq!(s.doc().fabrics[0].name, "Algodón");
        assert!(!s.is_dirty());
        for (block, first) in [
            ("t-shirt", "Delantero"),
            ("skirt", "Falda delantera"),
            ("dress", "Vestido delantero"),
            ("trousers", "Delantero izquierdo"),
        ] {
            run(&mut s, "project.new", "{}");
            run(&mut s, "block.add", &format!(r#"{{"block":"{block}"}}"#));
            let names: Vec<&str> = s.doc().patterns.iter().map(|p| p.name.as_str()).collect();
            assert!(names.contains(&first), "{names:?}");
            for name in names {
                assert_ne!(Language::English.name(name), name, "{name} has no translation");
            }
        }
        run(&mut s, "session.language", r#"{"language":"en"}"#);
        assert_eq!(s.doc().name, "Sin título");
        run(&mut s, "fabric.add", r#"{"preset":"denim"}"#);
        assert_eq!(s.doc().fabrics[1].name, "Denim");
    }

    #[test]
    fn an_edit_is_undone_and_redone_exactly() {
        let mut s = Session::new();
        let start = s.doc().clone();
        let id = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":400}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let with = s.doc().clone();
        assert_eq!(with.patterns.len(), 1);
        assert_eq!(with.patterns[0].id, id);
        assert!(s.is_dirty());
        run(&mut s, "edit.undo", "{}");
        assert_eq!(s.doc(), &start);
        run(&mut s, "edit.redo", "{}");
        assert_eq!(s.doc(), &with);
        assert_eq!(fails(&mut s, "edit.redo", "{}").code, "refused");
    }

    #[test]
    fn a_failed_edit_changes_nothing() {
        let mut s = Session::new();
        let id = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":400}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let before = s.doc().clone();
        let point = before.patterns[0].points[0].id;
        // Dragging a corner across the opposite side makes the outline cross itself.
        let e =
            fails(&mut s, "point.move", &format!(r#"{{"pattern":{id},"point":{point},"x":400,"y":300}}"#));
        assert_eq!(e.code, "refused");
        assert_eq!(s.doc(), &before);
        assert_eq!(fails(&mut s, "pattern.delete", r#"{"pattern":999}"#).code, "not-found");
        assert_eq!(fails(&mut s, "pattern.delete", r#"{"patern":1}"#).code, "bad-argument");
        assert_eq!(
            fails(&mut s, "pattern.add-rectangle", r#"{"width":-5,"height":10}"#).code,
            "bad-argument"
        );
        assert_eq!(fails(&mut s, "nonsense", "{}").code, "unknown-command");
        assert_eq!(s.doc(), &before);
    }

    #[test]
    fn a_drag_is_one_undo_entry() {
        let mut s = Session::new();
        let id = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":400}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let placed = s.doc().clone();
        for step in 1..=5 {
            run(&mut s, "pattern.move", &format!(r#"{{"pattern":{id},"dx":{step},"gesture":"drag-1"}}"#));
        }
        assert_eq!(s.doc().patterns[0].position.x, placed.patterns[0].position.x + 15.0);
        run(&mut s, "edit.undo", "{}");
        assert_eq!(s.doc(), &placed);
    }

    #[test]
    fn flipping_a_pattern_keeps_its_seams_on_the_same_points() {
        let mut s = Session::new();
        let a = run(&mut s, "pattern.add-polygon", r#"{"points":[[0,0],[300,0],[260,400],[0,400]]}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let b = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":400}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let (pa, pb) = (s.doc().patterns[0].points[1].id, s.doc().patterns[1].points[3].id);
        run(
            &mut s,
            "seam.add",
            &format!(r#"{{"pattern_a":{a},"point_a":{pa},"pattern_b":{b},"point_b":{pb}}}"#),
        );
        // Where the seam's ends are, as points of pattern A, before the flip (mirrored to compare).
        let ends = |s: &Session| {
            let seam = &s.doc().seams[0];
            let line = s.doc().edge_polyline(seam.a).unwrap();
            let (first, last) = (line[0], line[line.len() - 1]);
            if seam.flip {
                (last, first)
            } else {
                (first, last)
            }
        };
        let before = ends(&s);
        run(&mut s, "pattern.flip", &format!(r#"{{"pattern":{a},"axis":"horizontal"}}"#));
        let after = ends(&s);
        assert!((after.0 - v2(-before.0.x, before.0.y)).length() < 1e-3, "{before:?} became {after:?}");
        assert!((after.1 - v2(-before.1.x, before.1.y)).length() < 1e-3);
        assert!(geom::signed_area(&s.doc().patterns[0].outline()) > 0.0);
        // Flipping twice is back where it started, seam included.
        let once = s.doc().clone();
        run(&mut s, "pattern.flip", &format!(r#"{{"pattern":{a},"axis":"horizontal"}}"#));
        run(&mut s, "pattern.flip", &format!(r#"{{"pattern":{a},"axis":"horizontal"}}"#));
        assert_eq!(s.doc().seams, once.seams);
    }

    #[test]
    fn a_copy_has_marks_of_its_own_on_its_own_edges() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        let id = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":400}"#);
        let id = id.get("pattern").and_then(Json::as_u32).unwrap();
        let right = s.doc().patterns[0].points[1].id;
        run(&mut s, "notch.add", &format!(r#"{{"pattern":{id},"point":{right},"at":0.25}}"#));
        run(&mut s, "edge.set-allowance", &format!(r#"{{"pattern":{id},"point":{right},"width":15}}"#));
        run(&mut s, "note.add", &format!(r#"{{"pattern":{id},"text":"cut","x":40,"y":10}}"#));
        for mirror in [false, true] {
            run(&mut s, "pattern.duplicate", &format!(r#"{{"pattern":{id},"mirror":{mirror}}}"#));
            assert_eq!(&project::read(&s.project_text()).unwrap(), s.doc());
            let copy = s.doc().patterns.last().unwrap();
            let notch = &copy.cutting.notches[0];
            let at = geom::point_at(&copy.edge_polyline(copy.point_index(notch.point).unwrap()), notch.at);
            let side = if mirror { -150.0 } else { 150.0 };
            assert!(at.distance(v2(side, -100.0)) < 1e-3, "{at:?}");
            assert_eq!(copy.cutting.notes[0].at.x, if mirror { -40.0 } else { 40.0 });
            assert!((geom::bounds(&copy.cut_line()).1.x - if mirror { 150.0 } else { 165.0 }).abs() < 0.1);
        }
    }

    #[test]
    fn splitting_and_joining_an_edge() {
        let mut s = Session::new();
        let id = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":400}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let area = s.doc().patterns[0].area();
        let first = s.doc().patterns[0].points[0].id;
        let new = run(&mut s, "point.add", &format!(r#"{{"pattern":{id},"point":{first},"at":0.25}}"#))
            .get("point")
            .and_then(Json::as_u32)
            .unwrap();
        let p = &s.doc().patterns[0];
        assert_eq!(p.points.len(), 5);
        assert_eq!(p.points[1].id, new);
        assert!((p.points[1].p - v2(-75.0, -200.0)).length() < 1e-3);
        assert!((p.area() - area).abs() < 1e-2);
        run(&mut s, "point.delete", &format!(r#"{{"pattern":{id},"point":{new}}}"#));
        assert_eq!(s.doc().patterns[0].points.len(), 4);
        for _ in 0..1 {
            let pt = s.doc().patterns[0].points[0].id;
            run(&mut s, "point.delete", &format!(r#"{{"pattern":{id},"point":{pt}}}"#));
        }
        let pt = s.doc().patterns[0].points[0].id;
        assert_eq!(
            fails(&mut s, "point.delete", &format!(r#"{{"pattern":{id},"point":{pt}}}"#)).code,
            "refused"
        );
    }

    #[test]
    fn a_t_shirt_drapes_on_the_mannequin() {
        let mut s = Session::new();
        s.body_cell = 14.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":26}"#);
        run(&mut s, "block.add", r#"{"block":"t-shirt"}"#);
        let result = run(&mut s, "sim.drape", r#"{"max_frames":420}"#);
        let gap = result.get("seamGapMax").and_then(Json::as_f32).unwrap();
        assert!(gap < 6.0, "a seam is still {gap} mm open: {}", result.to_compact());
        let lm = s.landmarks();
        let cloth = s.cloth().unwrap();
        let pos = cloth.positions_mm();
        let lowest = pos.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let highest = pos.iter().map(|p| p.y).fold(0.0, f32::max);
        assert!(highest > lm.shoulder_y, "the shirt slid off the shoulders (top at {highest})");
        assert!(lowest > lm.crotch_y - 80.0 && lowest < lm.waist_y, "the hem hangs at {lowest}");
        assert!(cloth.mean_strain() < 0.04, "strain {}", cloth.mean_strain());
        // A snapshot comes out as a PNG of the size asked for.
        let png = s.snapshot("front", 120, 160, false);
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(&png[16..24], &[0, 0, 0, 120, 0, 0, 0, 160]);
    }

    #[test]
    fn changing_a_fabric_keeps_the_drape_and_changing_a_shape_resets_it() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":40}"#);
        let id = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":300}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        run(&mut s, "sim.step", r#"{"frames":20}"#);
        let hung = s.cloth().unwrap().positions_mm();
        let fabric = s.doc().fabrics[0].id;
        run(&mut s, "fabric.update", &format!(r#"{{"fabric":{fabric},"bend_weft":80}}"#));
        assert_eq!(s.cloth().unwrap().positions_mm(), hung, "retuning a fabric must not move the cloth");
        run(&mut s, "pattern.scale", &format!(r#"{{"pattern":{id},"factor":1.2}}"#));
        assert!(s.cloth().is_none(), "a new shape needs a new mesh");
    }

    #[test]
    fn the_doctor_finds_a_mismatched_seam() {
        let mut s = Session::new();
        let a = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":400}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let b = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":600}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let (pa, pb) = (s.doc().patterns[0].points[1].id, s.doc().patterns[1].points[3].id);
        run(
            &mut s,
            "seam.add",
            &format!(r#"{{"pattern_a":{a},"point_a":{pa},"pattern_b":{b},"point_b":{pb}}}"#),
        );
        let report = run(&mut s, "doctor", "{}");
        let issues = report.get("issues").and_then(Json::as_array).unwrap();
        assert!(issues.iter().any(|i| i.get("code").and_then(Json::as_str) == Some("seam-length")));
        let e = fails(
            &mut s,
            "seam.add",
            &format!(r#"{{"pattern_a":{a},"point_a":{pa},"pattern_b":{b},"point_b":{pb}}}"#),
        );
        assert_eq!(e.code, "refused", "an edge is sewn only once");
    }

    /// A small box as an OBJ file, 20 x 20 x 4 mm, drawn in millimetres.
    fn button_obj() -> String {
        let mut text = String::new();
        for (x, y, z) in
            [(0, 0, 0), (20, 0, 0), (20, 20, 0), (0, 20, 0), (0, 0, 4), (20, 0, 4), (20, 20, 4), (0, 20, 4)]
        {
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
        text.push_str("f 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n");
        text
    }

    #[test]
    fn a_mannequin_is_made_to_a_size_of_a_standard() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        let r = run(&mut s, "avatar.size", r#"{"standard":"en-13402-women","size":"96"}"#);
        let av = s.doc().avatar.clone();
        assert_eq!((av.bust, av.waist, av.hip), (960.0, 800.0, 1040.0));
        // This standard gives no height: the mannequin keeps the one it had.
        assert_eq!(av.height, 1680.0);
        assert_eq!(r.get("set").and_then(Json::as_array).map(<[Json]>::len), Some(3));
        let l = s.landmarks();
        assert!((l.bust_girth - 960.0).abs() < 10.0 && (l.waist_girth - 800.0).abs() < 10.0, "{l:?}");
        assert_eq!(
            fails(&mut s, "avatar.size", r#"{"standard":"en-13402-women","size":"97"}"#).code,
            "bad-argument"
        );
        run(&mut s, "edit.undo", "{}");
        assert_eq!(s.doc().avatar.bust, 880.0);
        let list = run(&mut s, "avatar.standards", "{}");
        assert!(list.get("standards").and_then(Json::as_array).is_some_and(|a| a.len() >= 10));
    }

    #[test]
    fn a_body_from_a_file_becomes_the_mannequin() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        // The built-in mannequin, written out in centimetres, comes back in as an imported body.
        let male = Avatar::preset(Body::Male);
        let (surface, _) = cc_sim::human::build(&male);
        let mut obj = String::new();
        for p in &surface.positions {
            obj.push_str(&format!("v {} {} {}\n", p.x * 0.1, p.y * 0.1, p.z * 0.1));
        }
        for t in &surface.triangles {
            obj.push_str(&format!("f {} {} {}\n", t[0] + 1, t[1] + 1, t[2] + 1));
        }
        let data = cc_core::base64::encode(obj.as_bytes());
        run(&mut s, "avatar.import", &format!(r#"{{"data":"{data}","name":"man.obj"}}"#));
        let av = s.doc().avatar.clone();
        assert!(av.custom.is_some());
        assert!(
            (av.height - 1780.0).abs() < 2.0 && (av.bust - male.bust).abs() < 12.0,
            "{} {}",
            av.height,
            av.bust
        );
        assert_eq!(fails(&mut s, "avatar.set", r#"{"waist":700}"#).code, "refused");
        run(&mut s, "avatar.set", r#"{"visible":false}"#);
        // It survives a save, and garments are drafted to it.
        let text = s.save();
        let mut t = Session::new();
        t.body_cell = 30.0;
        t.load(&text).unwrap();
        assert_eq!(t.doc(), s.doc());
        run(&mut t, "block.add", r#"{"block":"t-shirt"}"#);
        assert!(t.landmarks().shoulder.x > 150.0);
        run(&mut s, "avatar.builtin", "{}");
        assert!(s.doc().avatar.custom.is_none());
        // What is not a body is refused and changes nothing.
        let cube = cc_core::base64::encode(button_obj().as_bytes());
        let before = s.doc().clone();
        assert_eq!(
            fails(&mut s, "avatar.import", &format!(r#"{{"data":"{cube}","unit":"m"}}"#)).code,
            "refused"
        );
        assert_eq!(fails(&mut s, "avatar.import", r#"{"data":"@@@"}"#).code, "bad-argument");
        assert_eq!(s.doc(), &before);
    }

    #[test]
    fn an_object_is_imported_fastened_and_follows_the_cloth() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":40}"#);
        let piece = run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":300}"#)
            .get("pattern")
            .and_then(Json::as_u32)
            .unwrap();
        let data = cc_core::base64::encode(button_obj().as_bytes());
        let id = run(&mut s, "prop.add", &format!(r#"{{"data":"{data}","name":"button.obj","unit":"mm"}}"#))
            .get("prop")
            .and_then(Json::as_u32)
            .unwrap();
        assert_eq!(s.doc().props[0].name, "button");
        // Loose, it sits where it was put.
        run(
            &mut s,
            "prop.update",
            &format!(r##"{{"prop":{id},"x":500,"y":900,"z":10,"scale":2,"color":"#336699"}}"##),
        );
        let (lo, hi) = s.prop_surfaces()[0].2.bounds();
        assert!(
            ((lo + hi) * 0.5 - v3(500.0, 900.0, 10.0)).length() < 1e-2 && (hi.x - lo.x - 40.0).abs() < 1e-2,
            "{lo:?} {hi:?}"
        );
        // Fastened to the middle of the piece, it lies on the cloth and falls with it.
        assert_eq!(
            fails(&mut s, "prop.attach", &format!(r#"{{"prop":{id},"pattern":{piece},"x":900,"y":0}}"#)).code,
            "refused"
        );
        run(&mut s, "prop.attach", &format!(r#"{{"prop":{id},"pattern":{piece},"x":0,"y":0,"lift":2}}"#));
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let centre = |s: &Session| {
            let (lo, hi) = s.prop_surfaces()[0].2.bounds();
            (lo + hi) * 0.5
        };
        let start = centre(&s);
        let on_cloth =
            s.cloth().unwrap().positions_mm().iter().map(|p| p.distance(start)).fold(f32::INFINITY, f32::min);
        assert!(on_cloth < 45.0, "the button is {on_cloth} mm from the cloth");
        run(&mut s, "sim.step", r#"{"frames":30}"#);
        assert!(centre(&s).y < start.y - 100.0, "the button did not fall with the cloth");
        // It is in the exported model and in the saved project.
        let obj = run(&mut s, "export.obj", "{}");
        assert!(obj.get("text").and_then(Json::as_str).unwrap().contains(&format!("g button_{id}")));
        let mut t = Session::new();
        t.load(&s.save()).unwrap();
        assert_eq!(t.doc().props, s.doc().props);
        // Unfastened it stays where it hangs; deleting its piece unfastens it too.
        let hung = centre(&s);
        run(&mut s, "prop.detach", &format!(r#"{{"prop":{id}}}"#));
        assert!(centre(&s).distance(hung) < 1.0);
        run(&mut s, "edit.undo", "{}");
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{piece}}}"#));
        assert!(s.doc().props[0].attach.is_none());
        run(&mut s, "prop.delete", &format!(r#"{{"prop":{id}}}"#));
        assert!(s.doc().props.is_empty());
    }

    #[test]
    fn saving_and_loading_round_trips_and_clears_dirt() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "block.add", r#"{"block":"skirt"}"#);
        assert!(s.is_dirty());
        let text = s.save();
        assert!(!s.is_dirty());
        let mut t = Session::new();
        t.load(&text).unwrap();
        assert_eq!(t.doc(), s.doc());
        assert!(!t.is_dirty());
        assert!(t.load("{}").is_err());
        assert_eq!(t.doc(), s.doc(), "a failed load leaves the garment alone");
    }

    #[test]
    fn every_block_drapes_in_both_simulators() {
        for solver in ["looma", "repackshot"] {
            for block in ["t-shirt", "skirt", "dress", "trousers"] {
                // Repackshot's takes several times as long: the two garments that are hardest to
                // sew speak for the rest.
                if solver == "repackshot" && (block == "skirt" || block == "dress") {
                    continue;
                }
                let mut s = Session::new();
                s.body_cell = 14.0;
                run(&mut s, "sim.settings", &format!(r#"{{"particle_distance":32,"solver":"{solver}"}}"#));
                run(&mut s, "block.add", &format!(r#"{{"block":"{block}"}}"#));
                run(&mut s, "sim.drape", r#"{"max_frames":300}"#);
                let c = s.cloth().unwrap();
                assert!(c.is_sound());
                assert!(c.seam_gap().1 < 12.0, "{solver} {block}: seams {:?} mm apart", c.seam_gap());
                assert!(c.mean_strain().abs() < 0.06, "{solver} {block}: strain {}", c.mean_strain());
                let lowest = c.positions_mm().iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
                assert!(lowest > 50.0, "{solver} {block}: the garment fell off ({lowest} mm)");
            }
        }
    }

    #[test]
    fn a_garment_goes_to_repackshot_and_comes_back() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":50}"#);
        run(&mut s, "fabric.add", r#"{"preset":"repackshot.denim"}"#);
        let fabric = s.doc().fabrics[1].id;
        run(&mut s, "block.add", &format!(r#"{{"block":"skirt","fabric":{fabric}}}"#));
        let text = run(&mut s, "export.repackshot", r#"{"avatar":false}"#);
        let text = text.get("text").and_then(Json::as_str).unwrap();
        let root = Json::parse(text).unwrap();
        let state = root.get("state").unwrap();
        let materials = state.get("materials").and_then(Json::as_object).unwrap();
        assert_eq!(materials.len(), 1, "both pieces wear one fabric");
        let weave = materials[0].1.get("params").and_then(|p| p.get("weave")).and_then(Json::as_str);
        assert_eq!(weave, Some("TWILL31"));
        assert_eq!(root.get("meshes").and_then(Json::as_array).map(<[Json]>::len), Some(2));
        // Read back, every point is where the cloth has it.
        let back = repackshot::read(text.as_bytes()).unwrap();
        let cloth = s.cloth().unwrap();
        assert_eq!(back.triangles.len(), cloth.triangles.len());
        for (p, q) in back.positions.iter().zip(cloth.positions_mm()) {
            assert!(p.distance(q) < 0.01, "{p:?} {q:?}");
        }
        // And as an object it comes in through the same command as any other model.
        let data = cc_core::base64::encode(text.as_bytes());
        run(&mut s, "prop.add", &format!(r#"{{"data":"{data}","name":"skirt.repack"}}"#));
        assert_eq!(s.doc().props[0].name, "skirt");
    }

    #[test]
    fn the_drape_comes_back_with_the_project() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":50}"#);
        run(&mut s, "block.add", r#"{"block":"skirt"}"#);
        run(&mut s, "sim.step", r#"{"frames":30}"#);
        let hung = s.cloth().unwrap().positions_mm();
        let text = s.save();
        let mut t = Session::new();
        t.load(&text).unwrap();
        let again = t.cloth().expect("the drape was stored").positions_mm();
        assert!(hung.iter().zip(&again).all(|(a, b)| a.distance(*b) < 1e-2));
        // A garment that was never draped stores none.
        run(&mut s, "sim.reset", "{}");
        assert!(!s.save().contains("\"drape\""));
    }

    #[test]
    fn pins_elastics_and_layers_are_edited_and_undone() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "pattern.add-rectangle", r#"{"width":300,"height":200}"#);
        let (p, point) = (s.doc().patterns[0].id, s.doc().patterns[0].points[0].id);
        run(&mut s, "pin.add", &format!(r#"{{"pattern":{p},"x":0,"y":100}}"#));
        run(&mut s, "elastic.set", &format!(r#"{{"pattern":{p},"point":{point},"ratio":0.7}}"#));
        run(&mut s, "elastic.set", &format!(r#"{{"pattern":{p},"point":{point},"strength":90}}"#));
        run(&mut s, "pattern.set-layer", &format!(r#"{{"pattern":{p},"layer":3}}"#));
        assert_eq!((s.doc().pins.len(), s.doc().elastics.len()), (1, 1));
        assert_eq!((s.doc().elastics[0].ratio, s.doc().elastics[0].strength), (0.7, 90.0));
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{p}}}"#));
        assert_eq!((s.doc().pins.len(), s.doc().elastics.len()), (0, 0));
        run(&mut s, "edit.undo", "{}");
        run(&mut s, "edit.undo", "{}");
        assert_eq!((s.doc().pins.len(), s.doc().patterns[0].layer), (1, 0));
        fails(&mut s, "pin.delete", r#"{"pin":999}"#);
    }

    #[test]
    fn the_pen_draws_and_its_handles_are_edited() {
        let mut s = Session::new();
        // A leaf: two straight edges and one curve, drawn clockwise.
        let made = run(
            &mut s,
            "pattern.add-path",
            r#"{"points":[[0,0],[0,200],[200,0]],"handles":[[0,0],[0,200],[100,220],[220,100],[200,0],[0,0]]}"#,
        );
        let p = made.get("pattern").and_then(Json::as_u32).unwrap();
        let curved = |s: &Session| s.doc().patterns[0].points.iter().filter(|q| q.bezier).count();
        assert_eq!(curved(&s), 1);
        let area = s.doc().patterns[0].area();
        assert!(area > 25_000.0, "the curve bulges outwards: {area}");
        let i = s.doc().patterns[0].points.iter().position(|q| q.bezier).unwrap();
        let point = s.doc().patterns[0].points[i].id;
        // Adding an anchor on the curve does not change the shape; taking the curve off does.
        run(&mut s, "point.add", &format!(r#"{{"pattern":{p},"point":{point},"at":0.4}}"#));
        assert_eq!(curved(&s), 2);
        assert!((s.doc().patterns[0].area() - area).abs() < area * 0.001);
        run(&mut s, "edit.undo", "{}");
        // A corner takes its handle along.
        let before = s.doc().patterns[0].points[i].clone();
        run(&mut s, "point.move", &format!(r#"{{"pattern":{p},"point":{point},"dx":10,"dy":5}}"#));
        let after = &s.doc().patterns[0].points[i];
        assert!((after.curve[0] - before.curve[0]).distance(v2(10.0, 5.0)) < 1e-3);
        assert_eq!(after.curve[1], before.curve[1]);
        // Every point together moves the outline and keeps its shape.
        let ids: Vec<String> = s.doc().patterns[0].points.iter().map(|q| q.id.to_string()).collect();
        let area = s.doc().patterns[0].area();
        run(
            &mut s,
            "points.move",
            &format!(r#"{{"pattern":{p},"points":[{}],"dx":7,"dy":-9}}"#, ids.join(",")),
        );
        assert!((s.doc().patterns[0].area() - area).abs() < 1.0);
        run(&mut s, "edge.set-handles", &format!(r#"{{"pattern":{p},"point":{point}}}"#));
        assert_eq!(curved(&s), 0);
        fails(&mut s, "edge.set-handles", &format!(r#"{{"pattern":{p},"point":{point},"handles":[[1,1]]}}"#));
        let text = s.save();
        assert_eq!(s.doc(), &cc_core::project::read(&text).unwrap());
    }
}
