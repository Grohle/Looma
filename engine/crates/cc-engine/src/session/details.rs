//! Commands on `doc.details`: edge paint and its styles, seam taping, bonded interlining,
//! solidified pieces and doubled edges.

use super::twins::edge_image;
use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::details as drawn;
use cc_core::details::{
    self as core, ranges, Bond, EdgePaint, PaintStyle, SeamTape, Solidify, TapeEnd, TapePreset, MAX_DETAILS,
    MAX_PAINT_STYLES,
};
use cc_core::doc::{Document, EdgeRef, Id, Twin};
use cc_core::json::Json;
use cc_core::project::{clean_name, color_from_hex};
use cc_core::trims::{Reader, Run};

/// What says that a file holds one edge paint style.
const STYLE_FORMAT: &str = "looma-paint-style";
/// The shortest stretch of outline paint or tape is put along, in millimetres.
const SHORTEST: f32 = 1.0;

fn refused(message: impl Into<String>) -> CommandError {
    CommandError::refused(message)
}

fn done() -> CommandResult {
    Ok(Json::obj())
}

fn ids_json(ids: &[Id]) -> Json {
    Json::Arr(ids.iter().map(|&i| i.into()).collect())
}

fn color(a: &Args<'_>, name: &str) -> Result<Option<[f32; 3]>, CommandError> {
    match a.text(name)? {
        None => Ok(None),
        Some(text) => color_from_hex(text)
            .map(Some)
            .ok_or_else(|| CommandError::bad(format!("the argument '{name}' must be a colour like #a1b2c3"))),
    }
}

/// Puts an argument into a field when it was given.
macro_rules! set {
    ($target:expr, $value:expr) => {
        if let Some(v) = $value {
            $target = v;
        }
    };
}

/// What follows an edge and can be put on another piece: paint and tape.
trait Follows: Clone + PartialEq {
    fn id(&self) -> Id;
    fn run(&self) -> Run;
    fn put_on(&mut self, id: Id, run: Run);
    /// The piece's twin runs the other way: what was the start is now the end.
    fn turned(&mut self) {}
}

impl Follows for EdgePaint {
    fn id(&self) -> Id {
        self.id
    }
    fn run(&self) -> Run {
        self.run
    }
    fn put_on(&mut self, id: Id, run: Run) {
        (self.id, self.run) = (id, run);
        // A merged group belongs to the pieces it was made on; the image is a paint of its own.
        self.merged = None;
    }
}

impl Follows for SeamTape {
    fn id(&self) -> Id {
        self.id
    }
    fn run(&self) -> Run {
        self.run
    }
    fn put_on(&mut self, id: Id, run: Run) {
        (self.id, self.run) = (id, run);
    }
    fn turned(&mut self) {
        self.extend.swap(0, 1);
    }
}

/// What the session keeps for the finished details: the style new paint is given.
#[derive(Clone, Debug, Default)]
pub(crate) struct DetailUi {
    pub paint_style: Id,
}

impl DetailUi {
    pub fn to_json(&self) -> Json {
        Json::obj().with("paintStyle", self.paint_style.into())
    }
}

impl Session {
    pub(super) fn edit_details(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "edge-paint.add" => self.paint_add(a),
            "edge-paint.update" => self.paint_update(a),
            "edge-paint.delete" => self.paint_delete(a),
            "edge-paint.merge" => self.paint_merge(a),
            "edge-paint.unmerge" => self.paint_unmerge(a),
            "paint-style.add" => self.paint_style_add(a, false),
            "paint-style.copy" => self.paint_style_add(a, true),
            "paint-style.update" => self.paint_style_update(a),
            "paint-style.delete" => self.paint_style_delete(a),
            "paint-style.open" => self.paint_style_open(a),
            "seam-tape.add" => self.tape_add(a),
            "seam-tape.update" => self.tape_update(a),
            "seam-tape.delete" => self.tape_delete(a),
            "bond.set" => self.bond_set(a),
            "solidify.set" => self.solidify_set(a),
            "double-sided.set" => self.doubled_set(a),
            _ => return None,
        })
    }

    pub(super) fn query_details(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        Some(match id {
            "paint-style.save" => self.paint_style_save(a),
            _ => return None,
        })
    }

    /// A command that changes how the garment is worked on, not the garment itself.
    pub(super) fn session_details(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        if id != "paint-style.use" {
            return None;
        }
        let style = match self.paint_style_arg(a) {
            Ok(style) => style,
            Err(e) => return Some(Err(e)),
        };
        self.detail.paint_style = style;
        Some(Ok(Json::obj().with("style", style.into())))
    }

    // ---- arguments ----------------------------------------------------------------------------

    /// The paint style an argument names: 0, the default one, when it is left out.
    fn paint_style_arg(&self, a: &Args<'_>) -> Result<Id, CommandError> {
        let id = a.integer("style", 0, u32::MAX as i64)?.unwrap_or(0) as Id;
        if self.doc.details.paint_styles.iter().any(|s| s.id == id) {
            Ok(id)
        } else {
            Err(CommandError::not_found("edge paint style", id))
        }
    }

    /// An edge of a outline or of a line inside, from a command's arguments.
    fn detail_edge(&self, a: &Args<'_>) -> Result<EdgeRef, CommandError> {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        self.pattern(edge.pattern)?
            .edge_slot(edge.point)
            .map(|_| edge)
            .ok_or_else(|| CommandError::not_found("point", edge.point))
    }

    /// The part of an outline a command's arguments say: from a place on an edge to a place on it
    /// or on another, or all the way round.
    fn detail_run(&self, a: &Args<'_>) -> Result<Run, CommandError> {
        let edge = self.detail_edge(a)?;
        let p = self.pattern(edge.pattern)?;
        let from = a.number("from", 0.0, 1.0)?.unwrap_or(0.0);
        let mut to = a.number("to", 0.0, 1.0)?.unwrap_or(1.0);
        let mut end = a.id("to_point")?.unwrap_or(edge.point);
        if a.flag("around")?.unwrap_or(false) {
            (end, to) = (edge.point, from);
        } else if end == edge.point && a.has("from") && a.has("to") && to < from && !a.has("to_point") {
            return self.detail_checked(Run {
                pattern: p.id,
                from: edge.point,
                from_at: to,
                to: end,
                to_at: from,
            });
        }
        self.detail_checked(Run { pattern: p.id, from: edge.point, from_at: from, to: end, to_at: to })
    }

    fn detail_checked(&self, run: Run) -> Result<Run, CommandError> {
        let p = self.pattern(run.pattern)?;
        for point in [run.from, run.to] {
            p.edge_slot(point).ok_or_else(|| CommandError::not_found("point", point))?;
        }
        let run = run.tidy(p);
        if run.stretches(p).is_none() {
            return Err(refused("its two ends have to be on one line, the start before the end"));
        }
        if run.length(p) < SHORTEST {
            return Err(refused("the stretch of outline is too short"));
        }
        Ok(run)
    }

    /// A run with one or both of its ends moved.
    fn detail_moved(&self, a: &Args<'_>, run: Run) -> Result<Run, CommandError> {
        if !["point", "from", "to_point", "to"].iter().any(|k| a.has(k)) {
            return Ok(run);
        }
        self.detail_checked(Run {
            pattern: run.pattern,
            from: a.id("point")?.unwrap_or(run.from),
            from_at: a.number("from", 0.0, 1.0)?.unwrap_or(run.from_at),
            to: a.id("to_point")?.unwrap_or(run.to),
            to_at: a.number("to", 0.0, 1.0)?.unwrap_or(run.to_at),
        })
    }

    fn paints_arg(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let mut ids = a.ids("paints", MAX_DETAILS)?;
        let mut seen = std::collections::BTreeSet::new();
        ids.retain(|id| seen.insert(*id));
        if ids.is_empty() {
            return Err(CommandError::bad("say which edge paint"));
        }
        match ids.iter().find(|&&id| self.doc.details.paints.iter().all(|p| p.id != id)) {
            Some(&id) => Err(CommandError::not_found("edge paint", id)),
            None => Ok(ids),
        }
    }

    fn tapes_arg(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let mut ids = a.ids("tapes", MAX_DETAILS)?;
        let mut seen = std::collections::BTreeSet::new();
        ids.retain(|id| seen.insert(*id));
        if ids.is_empty() {
            return Err(CommandError::bad("say which seam tape"));
        }
        match ids.iter().find(|&&id| self.doc.details.tapes.iter().all(|t| t.id != id)) {
            Some(&id) => Err(CommandError::not_found("seam tape", id)),
            None => Ok(ids),
        }
    }

    /// The paint style the interface has chosen, or the default one.
    pub fn chosen_paint_style(&self) -> Id {
        let id = self.detail.paint_style;
        if self.doc.details.paint_styles.iter().any(|s| s.id == id) {
            id
        } else {
            0
        }
    }

    // ---- styles -------------------------------------------------------------------------------

    /// `Edge Paint 1`, `Edge Paint 2`: the first number free.
    fn paint_style_name(&mut self) -> String {
        let word = self.language.name("Edge Paint").to_string();
        let names: Vec<String> = self.doc.details.paint_styles.iter().map(|s| s.name.clone()).collect();
        (1..).map(|n| format!("{word} {n}")).find(|n| !names.contains(n)).unwrap_or(word)
    }

    fn paint_style_add(&mut self, a: &Args<'_>, copy: bool) -> CommandResult {
        if self.doc.details.paint_styles.len() >= MAX_PAINT_STYLES {
            return Err(refused("there are already as many edge paint styles as a garment can hold"));
        }
        let from = if copy { Some(self.paint_style_arg(a)?) } else { None };
        let name = match a.text("name")? {
            Some(name) => clean_name(name),
            None => self.paint_style_name(),
        };
        let id = self.doc.new_id();
        let mut style = self
            .doc
            .details
            .paint_styles
            .iter()
            .find(|s| s.id == from.unwrap_or(0))
            .cloned()
            .unwrap_or_else(|| PaintStyle::new(0, ""));
        (style.id, style.name) = (id, name);
        self.doc.details.paint_styles.push(style);
        Ok(Json::obj().with("style", id.into()))
    }

    fn paint_style_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.paint_style_arg(a)?;
        let s = self.doc.details.paint_styles.iter_mut().find(|s| s.id == id).expect("it was just found");
        set!(s.name, a.text("name")?.map(clean_name));
        set!(s.color, color(a, "color")?);
        set!(s.material, a.choice("material")?.and_then(core::PaintMaterial::from_key));
        done()
    }

    fn paint_style_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.paint_style_arg(a)?;
        if id == 0 {
            return Err(refused("the default style cannot be deleted"));
        }
        let uses = self.doc.details.uses_paint_style(id);
        if uses > 0 {
            return Err(CommandError::refused(format!(
                "the style is in use ({uses} times); give what uses it another style first"
            )));
        }
        self.doc.details.paint_styles.retain(|s| s.id != id);
        if self.detail.paint_style == id {
            self.detail.paint_style = 0;
        }
        Ok(Json::obj().with("removed", 1u32.into()))
    }

    fn paint_style_save(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.paint_style_arg(a)?;
        let style = self.doc.details.paint_style(id);
        let text = Json::obj()
            .with("format", Json::str(STYLE_FORMAT))
            .with("schema", 1u32.into())
            .with("style", style.to_json())
            .to_pretty();
        Ok(Json::obj()
            .with("text", Json::str(text))
            .with("extension", Json::str(cc_core::project::EXTENSION)))
    }

    fn paint_style_open(&mut self, a: &Args<'_>) -> CommandResult {
        let damaged =
            |what: &str| CommandError::refused(format!("the edge paint style file is damaged: {what}"));
        let file = Json::parse(a.text("text")?.unwrap_or("")).map_err(|e| damaged(&e.to_string()))?;
        if file.get("format").and_then(Json::as_str) != Some(STYLE_FORMAT) {
            return Err(refused("the file is not an edge paint style"));
        }
        if file.get("schema").and_then(Json::as_u32).unwrap_or(0) > 1 {
            return Err(refused("the edge paint style was saved by a newer version"));
        }
        let json = file.get("style").cloned().unwrap_or(Json::Null);
        let o = Reader::new(&json, "style").map_err(|e| damaged(&e))?;
        // Read it before making anything: a damaged file leaves the garment as it was.
        let parsed = PaintStyle::read(&o, 0).map_err(|e| damaged(&e))?;
        // Into a style that is there, replacing all of it, or as a new one.
        let id = if a.has("style") {
            self.paint_style_arg(a)?
        } else {
            if self.doc.details.paint_styles.len() >= MAX_PAINT_STYLES {
                return Err(refused("there are already as many edge paint styles as a garment can hold"));
            }
            let name = self.paint_style_name();
            let id = self.doc.new_id();
            let mut style = PaintStyle::new(id, &name);
            style.id = id;
            self.doc.details.paint_styles.push(style);
            id
        };
        if let Some(s) = self.doc.details.paint_styles.iter_mut().find(|s| s.id == id) {
            *s = PaintStyle { id, ..parsed };
        }
        Ok(Json::obj().with("style", id.into()))
    }

    // ---- paint --------------------------------------------------------------------------------

    fn paint_add(&mut self, a: &Args<'_>) -> CommandResult {
        let run = self.detail_run(a)?;
        if run.inner(self.pattern(run.pattern)?) {
            return Err(refused("paint sits on outlines only"));
        }
        if self.doc.details.paints.len() >= MAX_DETAILS {
            return Err(refused("the garment already has as much edge paint as it can hold"));
        }
        let style = if a.has("style") { self.paint_style_arg(a)? } else { self.chosen_paint_style() };
        let id = self.doc.new_id();
        let n = self.doc.details.paints.len() + 1;
        let name = format!("{} {n}", self.language.name("Edge Paint"));
        let paint = EdgePaint {
            id,
            name,
            run,
            style,
            thickness: a
                .number("thickness", ranges::PAINT_THICKNESS.0, ranges::PAINT_THICKNESS.1)?
                .unwrap_or(1.0),
            roundness: a
                .number("roundness", ranges::PAINT_ROUNDNESS.0, ranges::PAINT_ROUNDNESS.1)?
                .unwrap_or(1.0),
            merged: None,
        };
        let length = paint.run.length(self.pattern(paint.run.pattern)?);
        self.doc.details.paints.push(paint);
        Ok(Json::obj().with("paint", id.into()).with("length", length.into()))
    }

    fn paint_update(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.paints_arg(a)?;
        let style = if a.has("style") { Some(self.paint_style_arg(a)?) } else { None };
        let name = a.text("name")?.map(clean_name);
        let thickness = a.number("thickness", ranges::PAINT_THICKNESS.0, ranges::PAINT_THICKNESS.1)?;
        let roundness = a.number("roundness", ranges::PAINT_ROUNDNESS.0, ranges::PAINT_ROUNDNESS.1)?;
        // Check every run before touching any of them: a refusal leaves the garment as it was.
        let mut runs = Vec::with_capacity(ids.len());
        for &id in &ids {
            let i = self.doc.details.paints.iter().position(|p| p.id == id).expect("it was just found");
            let run = self.detail_moved(a, self.doc.details.paints[i].run)?;
            if run.inner(self.pattern(run.pattern)?) {
                return Err(refused("paint sits on outlines only"));
            }
            runs.push((i, run));
        }
        for (i, run) in runs {
            let p = &mut self.doc.details.paints[i];
            p.run = run;
            set!(p.name, name.clone());
            set!(p.style, style);
            set!(p.thickness, thickness);
            set!(p.roundness, roundness);
        }
        done()
    }

    fn paint_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.paints_arg(a)?;
        self.doc.details.paints.retain(|p| !ids.contains(&p.id));
        Ok(Json::obj().with("removed", ids.len().into()))
    }

    /// Joins the paint of layers that are sewn together. Only the sewn stretch becomes one merged
    /// paint; what is not sewn stays separate. The properties of the paint that is kept overwrite
    /// the others'.
    fn paint_merge(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.paints_arg(a)?;
        if ids.len() < 2 {
            return Err(refused("edge paint is merged across layers: say at least two paints"));
        }
        let keep = match a.id("keep")? {
            Some(id) if ids.contains(&id) => id,
            Some(id) => return Err(CommandError::not_found("edge paint of those", id)),
            None => ids[0],
        };
        let members: Vec<EdgePaint> =
            self.doc.details.paints.iter().filter(|p| ids.contains(&p.id)).cloned().collect();
        let kept = members.iter().find(|p| p.id == keep).expect("it was checked");
        // Check every sewn stretch before making anything: a refusal leaves the garment as it was.
        let mut sewn_of: Vec<(EdgePaint, [f32; 2])> = Vec::with_capacity(members.len());
        for m in &members {
            let Some(sewn) = self.sewn_stretch(m, &members) else {
                return Err(CommandError::refused(format!(
                    "the paint {} is not sewn to the others",
                    self.paint_name(m.id)
                )));
            };
            sewn_of.push((m.clone(), sewn));
        }
        // Each member's stretch that is sewn to another member, and the rest of it, if any.
        let mut trimmed: Vec<EdgePaint> = Vec::new();
        let mut rest: Vec<EdgePaint> = Vec::new();
        for (mut m, sewn) in sewn_of {
            if sewn != [m.run.from_at, m.run.to_at] {
                // What is not sewn stays separate.
                let piece = self.pattern(m.run.pattern)?.clone();
                if m.run.from_at < sewn[0] - 1e-4 {
                    let mut spare = m.clone();
                    (spare.id, spare.run.to_at) = (self.doc.new_id(), sewn[0]);
                    spare.merged = None;
                    if spare.run.length(&piece) >= SHORTEST {
                        rest.push(spare);
                    }
                }
                if m.run.to_at > sewn[1] + 1e-4 {
                    let mut spare = m.clone();
                    (spare.id, spare.run.from_at) = (self.doc.new_id(), sewn[1]);
                    spare.merged = None;
                    if spare.run.length(&piece) >= SHORTEST {
                        rest.push(spare);
                    }
                }
                m.run.from_at = sewn[0];
                m.run.to_at = sewn[1];
            }
            (m.style, m.thickness, m.roundness) = (kept.style, kept.thickness, kept.roundness);
            m.merged = Some(keep);
            trimmed.push(m);
        }
        self.doc.details.paints.retain(|p| !ids.contains(&p.id));
        self.doc.details.paints.extend(trimmed);
        self.doc.details.paints.extend(rest);
        Ok(Json::obj().with("merged", keep.into()).with("paints", ids_json(&ids)))
    }

    fn paint_unmerge(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.paints_arg(a)?;
        let mut any = false;
        for p in self.doc.details.paints.iter_mut().filter(|p| ids.contains(&p.id)) {
            if p.merged.take().is_some() {
                any = true;
            }
        }
        if !any {
            return Err(refused("that edge paint is not merged"));
        }
        Ok(Json::obj().with("unmerged", ids_json(&ids)))
    }

    fn paint_name(&self, id: Id) -> String {
        self.doc
            .details
            .paints
            .iter()
            .find(|p| p.id == id)
            .map_or_else(|| format!("#{id}"), |p| p.name.clone())
    }

    /// The stretch of a member's run that is sewn to another member's edge, `[from, to]` shares of
    /// its own edge. `None` when nothing of it is.
    fn sewn_stretch(&self, paint: &EdgePaint, members: &[EdgePaint]) -> Option<[f32; 2]> {
        let run = &paint.run;
        if run.from != run.to {
            return None;
        }
        let mine = EdgeRef { pattern: run.pattern, point: run.from };
        let mut best: Option<[f32; 2]> = None;
        for seam in self.doc.seams.iter().filter(|s| s.active) {
            for (side, other, span) in [(seam.a, seam.b, seam.span_a), (seam.b, seam.a, seam.span_b)] {
                if side != mine {
                    continue;
                }
                let sewn_to_member = members.iter().any(|m| {
                    m.id != paint.id
                        && m.run.pattern == other.pattern
                        && m.run.from == other.point
                        && m.run.from == m.run.to
                });
                if !sewn_to_member {
                    continue;
                }
                let overlap = [span[0].max(run.from_at), span[1].min(run.to_at)];
                let wider = overlap[1] - overlap[0] > 1e-4
                    && best.is_none_or(|b| overlap[1] - overlap[0] > b[1] - b[0]);
                if wider {
                    best = Some(overlap);
                }
            }
        }
        best
    }

    // ---- seam taping --------------------------------------------------------------------------

    fn tape_add(&mut self, a: &Args<'_>) -> CommandResult {
        if self.doc.details.tapes.len() >= MAX_DETAILS {
            return Err(refused("the garment already has as much seam taping as it can hold"));
        }
        let run = self.detail_run(a)?;
        let id = self.doc.new_id();
        let mut tape = SeamTape {
            id,
            run,
            width: a.number("width", ranges::TAPE_WIDTH.0, ranges::TAPE_WIDTH.1)?.unwrap_or(15.0),
            preset: TapePreset::Plain,
            extend: [TapeEnd::None; 2],
        };
        if let Some(key) = a.choice("preset")? {
            tape.preset = TapePreset::from_key(key).unwrap_or(TapePreset::Plain);
            tape.width = width_of(tape.preset);
        }
        let length = tape.run.length(self.pattern(tape.run.pattern)?);
        self.doc.details.tapes.push(tape);
        Ok(Json::obj().with("tape", id.into()).with("length", length.into()))
    }

    fn tape_update(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.tapes_arg(a)?;
        let width = a.number("width", ranges::TAPE_WIDTH.0, ranges::TAPE_WIDTH.1)?;
        let preset = a.choice("preset")?.and_then(TapePreset::from_key);
        let extend_start = a.choice("extend_start")?.and_then(TapeEnd::from_key);
        let extend_end = a.choice("extend_end")?.and_then(TapeEnd::from_key);
        // Check every run before touching any of them: a refusal leaves the garment as it was.
        let mut runs = Vec::with_capacity(ids.len());
        for &id in &ids {
            let i = self.doc.details.tapes.iter().position(|t| t.id == id).expect("it was just found");
            runs.push((i, self.detail_moved(a, self.doc.details.tapes[i].run)?));
        }
        for (i, run) in runs {
            let t = &mut self.doc.details.tapes[i];
            t.run = run;
            set!(t.width, width);
            if let Some(preset) = preset {
                t.preset = preset;
                if width.is_none() {
                    t.width = width_of(preset);
                }
            }
            set!(t.extend[0], extend_start);
            set!(t.extend[1], extend_end);
        }
        Ok(Json::obj().with("tapes", ids_json(&ids)))
    }

    fn tape_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.tapes_arg(a)?;
        self.doc.details.tapes.retain(|t| !ids.contains(&t.id));
        Ok(Json::obj().with("removed", ids.len().into()))
    }

    // ---- bond, solidify, doubled edges --------------------------------------------------------

    fn bond_set(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        self.pattern(pattern)?;
        let line = a.id("line")?;
        let shape = match line {
            None => None,
            Some(id) => {
                if self.pattern(pattern)?.inner.iter().any(|l| l.id == id && l.closed) {
                    Some(id)
                } else {
                    return Err(CommandError::refused(
                        "a bond fuses onto a whole piece or a closed shape inside it",
                    ));
                }
            }
        };
        let place =
            |d: &Document| d.details.bonds.iter().position(|b| b.pattern == pattern && b.shape == shape);
        if !a.flag("bond")?.unwrap_or(true) {
            let before = self.doc.details.bonds.len();
            self.doc.details.bonds.retain(|b| !(b.pattern == pattern && b.shape == shape));
            if self.doc.details.bonds.len() == before {
                return Err(CommandError::refused("that piece is not bonded"));
            }
            return Ok(Json::obj().with("bond", false.into()));
        }
        let mut bond = match place(&self.doc) {
            Some(i) => self.doc.details.bonds[i].clone(),
            None => {
                if self.doc.details.bonds.len() >= MAX_DETAILS {
                    return Err(refused("the garment already has as many bonds as it can hold"));
                }
                // A bond switched on with nothing else said is the common fusible.
                let mut bond = Bond {
                    pattern,
                    shape,
                    preset: core::BondPreset::Custom,
                    weight: 0.0,
                    stretch: 0.0,
                    bend: 0.0,
                };
                bond.take_preset(core::BondPreset::Common);
                bond
            }
        };
        if let Some(key) = a.choice("preset")? {
            match core::BondPreset::from_key(key) {
                Some(preset) => bond.take_preset(preset),
                None => return Err(CommandError::bad(format!("'{key}' is not a kind of interlining"))),
            }
        }
        let stretch = a.number("stretch", ranges::BOND_STRETCH.0, ranges::BOND_STRETCH.1)?;
        let bend = a.number("bending", ranges::BOND_BEND.0, ranges::BOND_BEND.1)?;
        let weight = a.number("weight", ranges::BOND_WEIGHT.0, ranges::BOND_WEIGHT.1)?;
        if stretch.is_some() || bend.is_some() || weight.is_some() {
            bond.preset = core::BondPreset::Custom;
        }
        set!(bond.stretch, stretch);
        set!(bond.bend, bend);
        set!(bond.weight, weight);
        match place(&self.doc) {
            Some(i) => self.doc.details.bonds[i] = bond,
            None => self.doc.details.bonds.push(bond),
        }
        Ok(Json::obj().with("bond", true.into()))
    }

    fn solidify_set(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        self.pattern(pattern)?;
        if !a.flag("solidify")?.unwrap_or(true) {
            let before = self.doc.details.solidify.len();
            self.doc.details.solidify.retain(|s| s.pattern != pattern);
            if self.doc.details.solidify.len() == before {
                return Err(CommandError::refused("that piece is not solidified"));
            }
            return Ok(Json::obj().with("solidify", false.into()));
        }
        let strength = a.number("strength", ranges::SOLIDIFY_STRENGTH.0, ranges::SOLIDIFY_STRENGTH.1)?;
        match self.doc.details.solidify.iter_mut().find(|s| s.pattern == pattern) {
            Some(s) => set!(s.strength, strength),
            None => {
                if self.doc.details.solidify.len() >= MAX_DETAILS {
                    return Err(refused("the garment already has as many solidified pieces as it can hold"));
                }
                self.doc.details.solidify.push(Solidify { pattern, strength: strength.unwrap_or(50.0) });
            }
        }
        Ok(Json::obj().with("solidify", true.into()))
    }

    fn doubled_set(&mut self, a: &Args<'_>) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        self.pattern(pattern)?;
        let on = a.flag("doubled")?.unwrap_or(true);
        let there = self.doc.details.doubled.contains(&pattern);
        if on == there {
            return Err(CommandError::refused(if on {
                "that piece is already drawn double-sided"
            } else {
                "that piece is not drawn double-sided"
            }));
        }
        if on {
            self.doc.details.doubled.push(pattern);
        } else {
            self.doc.details.doubled.retain(|&id| id != pattern);
        }
        Ok(Json::obj().with("doubled", on.into()))
    }

    // ---- linked pieces ------------------------------------------------------------------------

    /// Paint and tape put on a piece, changed or taken off are so on its twins. See
    /// `follow_trims`, which this follows.
    pub(super) fn follow_details(&mut self, before: &Document) {
        if self.doc.details.paints == before.details.paints && self.doc.details.tapes == before.details.tapes
        {
            return;
        }
        for twin in self.doc.twins.clone() {
            self.follow_the_along(&twin, &before.details.paints, |d| &mut d.paints);
            self.follow_the_along(&twin, &before.details.tapes, |d| &mut d.tapes);
        }
    }

    fn follow_the_along<T: Follows>(
        &mut self,
        twin: &Twin,
        was: &[T],
        list: fn(&mut core::Details) -> &mut Vec<T>,
    ) {
        let is = list(&mut self.doc.details).clone();
        // Only what the edit did, and not what following it does to the other piece.
        let touched = |id: Id| is.iter().find(|x| x.id() == id) != was.iter().find(|x| x.id() == id);
        let on = |x: &T| [twin.a, twin.b].contains(&x.run().pattern);
        let image = |s: &Session, x: &T| {
            let (run, turned) = s.detail_run_image(twin, &x.run())?;
            let mut x = x.clone();
            x.put_on(x.id(), run);
            if turned {
                x.turned();
            }
            Some(x)
        };
        let key =
            |r: Run| (r.pattern, r.from, r.to, [r.from_at, r.to_at].map(|v| (v * 1000.0).round() as i32));
        for old in was.iter().filter(|x| on(x) && !is.iter().any(|y| y.id() == x.id())) {
            if let Some(gone) = image(self, old) {
                list(&mut self.doc.details).retain(|y| touched(y.id()) || key(y.run()) != key(gone.run()));
            }
        }
        for new in is.iter().filter(|x| on(x) && touched(x.id())) {
            let Some(like) = image(self, new) else { continue };
            // Where it was, its image was too; or there is one already where it is now.
            let old = was.iter().find(|x| x.id() == new.id()).and_then(|x| image(self, x));
            let place = key(old.map_or(like.run(), |x| x.run()));
            let there = |y: &T, at| y.id() != new.id() && key(y.run()) == at;
            let all = list(&mut self.doc.details);
            if let Some(y) = all.iter_mut().find(|y| there(y, place)) {
                if !touched(y.id()) {
                    let id = y.id();
                    *y = like;
                    y.put_on(id, y.run());
                }
            } else if all.len() < MAX_DETAILS && !all.iter().any(|y| there(y, key(like.run()))) {
                let id = self.doc.new_id();
                let mut made = like;
                made.put_on(id, made.run());
                list(&mut self.doc.details).push(made);
            }
        }
    }

    /// The run that answers to another on its piece's twin, and whether it runs the other way there.
    fn detail_run_image(&self, twin: &Twin, r: &Run) -> Option<(Run, bool)> {
        let on = |point: Id| edge_image(&self.doc, twin, EdgeRef { pattern: r.pattern, point });
        let ((from, turned), (to, _)) = (on(r.from)?, on(r.to)?);
        let pattern = from.pattern;
        Some(if turned {
            let (from_at, to_at) = (1.0 - r.to_at, 1.0 - r.from_at);
            (Run { pattern, from: to.point, from_at, to: from.point, to_at }, true)
        } else {
            (Run { pattern, from: from.point, to: to.point, ..*r }, false)
        })
    }

    // ---- geometry for the interface -----------------------------------------------------------

    /// The edge paint as it is on the cloth now; nothing when there is no cloth.
    pub fn paint_parts(&mut self) -> Vec<drawn::DetailPart> {
        let Some(cloth) = &self.cloth else { return Vec::new() };
        if self.doc.details.paints.is_empty() {
            return Vec::new();
        }
        drawn::paint_parts(&self.doc, cloth)
    }

    /// Gives every solidified piece the shape the cloth has now. Called whenever the cloth is
    /// built, restored or re-tied: the shape it keeps is wherever it then hangs.
    pub(super) fn reapply_solidify(&mut self) {
        let Some(cloth) = self.cloth.as_mut() else { return };
        for s in &self.doc.details.solidify {
            cloth.solidify(s.pattern, s.strength);
        }
    }
}

/// The width a tape preset is laid at, in millimetres.
fn width_of(preset: TapePreset) -> f32 {
    match preset {
        TapePreset::Narrow => 10.0,
        TapePreset::Plain => 15.0,
        TapePreset::Wide => 20.0,
        TapePreset::Heavy => 25.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::details::{BondPreset, PaintMaterial, TapePreset};

    /// Runs a command; the garment saved and read back is the same.
    fn run(s: &mut Session, id: &str, args: &str) -> Json {
        let out = s.execute(id, &Json::parse(args).unwrap()).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
        assert_eq!(&cc_core::project::read(&s.project_text()).unwrap(), s.doc(), "after {id}");
        out
    }

    /// A command that must be refused, and leave the garment as it was.
    fn fails(s: &mut Session, id: &str, args: &str) -> String {
        let before = s.doc().clone();
        let e = s.execute(id, &Json::parse(args).unwrap()).expect_err(&format!("{id} {args} was accepted"));
        assert_eq!(s.doc(), &before, "{id} changed something");
        e.message
    }

    fn id_of(j: &Json, key: &str) -> Id {
        j.get(key).and_then(Json::as_u32).unwrap_or_else(|| panic!("no {key}"))
    }

    /// A 200 by 100 rectangle, with its four point ids.
    fn piece(s: &mut Session) -> (Id, Vec<Id>) {
        run(s, "pattern.add-rectangle", r#"{"width":200,"height":100}"#);
        let p = s.doc().patterns.last().unwrap();
        (p.id, p.points.iter().map(|q| q.id).collect())
    }

    #[test]
    fn paint_goes_along_an_outline_and_its_style_is_shared() {
        let mut s = Session::new();
        let (p, pts) = piece(&mut s);
        // The bottom edge is 200 mm long; a quarter to three quarters is 100 mm.
        let made = run(
            &mut s,
            "edge-paint.add",
            &format!(r#"{{"pattern":{p},"point":{},"from":0.25,"to":0.75}}"#, pts[0]),
        );
        let paint = id_of(&made, "paint");
        assert!((made.get("length").and_then(Json::as_f32).unwrap() - 100.0).abs() < 1e-3);
        assert_eq!(s.doc().details.paints.len(), 1);
        assert_eq!(s.doc().details.paints[0].style, 0);
        assert_eq!(s.doc().details.paints[0].name, "Edge Paint 1");
        run(
            &mut s,
            "edge-paint.update",
            &format!(r#"{{"paints":[{paint}],"thickness":2.5,"roundness":0.4}}"#),
        );
        assert_eq!((s.doc().details.paints[0].thickness, s.doc().details.paints[0].roundness), (2.5, 0.4));
        // A style of its own, chosen, then given to new paint; editing it changes what uses it.
        let style = id_of(&run(&mut s, "paint-style.add", r#"{"name":"Saddle"}"#), "style");
        assert_eq!(s.doc().details.paint_style(style).name, "Saddle");
        run(
            &mut s,
            "paint-style.update",
            &format!(r##"{{"style":{style},"color":"#402010","material":"gloss"}}"##),
        );
        assert_eq!(s.doc().details.paint_style(style).material, PaintMaterial::Gloss);
        run(&mut s, "paint-style.use", &format!(r#"{{"style":{style}}}"#));
        let second = id_of(
            &run(
                &mut s,
                "edge-paint.add",
                &format!(r#"{{"pattern":{p},"point":{},"from":0,"to":1}}"#, pts[1]),
            ),
            "paint",
        );
        assert_eq!(s.doc().details.paints.iter().find(|x| x.id == second).unwrap().style, style);
        assert_eq!(s.doc().details.uses_paint_style(style), 1);
        assert!(fails(&mut s, "paint-style.delete", &format!(r#"{{"style":{style}}}"#)).contains("in use"));
        run(&mut s, "paint-style.update", &format!(r#"{{"style":{style},"name":"Chestnut"}}"#));
        run(&mut s, "edge-paint.update", &format!(r#"{{"paints":[{second}],"style":0}}"#));
        assert_eq!(s.doc().details.uses_paint_style(style), 0);
        let copy = id_of(&run(&mut s, "paint-style.copy", &format!(r#"{{"style":{style}}}"#)), "style");
        assert_eq!(s.doc().details.paint_style(copy).color, s.doc().details.paint_style(style).color);
        let removed = run(&mut s, "paint-style.delete", &format!(r#"{{"style":{style}}}"#));
        assert_eq!(removed.get("removed").and_then(Json::as_u32), Some(1));
        assert_eq!(s.doc().details.paint_styles.len(), 2);
        run(&mut s, "edge-paint.delete", &format!(r#"{{"paints":[{paint}]}}"#));
        assert_eq!(s.doc().details.paints.len(), 1);
        run(&mut s, "edge-paint.delete", &format!(r#"{{"paints":[{second}]}}"#));
        assert!(s.doc().details.paints.is_empty());
    }

    #[test]
    fn paint_refuses_what_is_not_an_outline_and_bad_values() {
        let mut s = Session::new();
        let (p, pts) = piece(&mut s);
        let line = id_of(
            &run(&mut s, "line.add-rectangle", &format!(r#"{{"pattern":{p},"width":40,"height":30}}"#)),
            "line",
        );
        let first_inner = s.doc().pattern(p).unwrap().inner[0].points[0].id;
        let _ = line;
        assert!(fails(
            &mut s,
            "edge-paint.add",
            &format!(r#"{{"pattern":{p},"point":{first_inner},"from":0,"to":1}}"#)
        )
        .contains("outlines only"));
        fails(
            &mut s,
            "edge-paint.add",
            &format!(r#"{{"pattern":{p},"point":{},"from":0,"to":0.5,"thickness":50}}"#, pts[0]),
        );
        // Two ends on different paths cannot make a run along one of them.
        fails(
            &mut s,
            "edge-paint.add",
            &format!(r#"{{"pattern":{p},"point":{},"from":0.5,"to_point":{first_inner},"to":0.5}}"#, pts[0]),
        );
        fails(&mut s, "edge-paint.delete", r#"{"paints":[9999]}"#);
        fails(&mut s, "edge-paint.unmerge", r#"{"paints":[9999]}"#);
        let style = id_of(&run(&mut s, "paint-style.add", "{}"), "style");
        fails(&mut s, "paint-style.use", r#"{"style":9999}"#);
        fails(&mut s, "paint-style.delete", r#"{"style":0}"#);
        fails(&mut s, "paint-style.open", r#"{"text":"{}"}"#);
        // A style opened in place of one that is not there leaves everything as it was.
        let file = {
            let text = run(&mut s, "paint-style.save", &format!(r#"{{"style":{style}}}"#));
            text.get("text").and_then(Json::as_str).unwrap().to_string()
        };
        let args = Json::obj().with("style", 9999u32.into()).with("text", Json::str(&file)).to_compact();
        let before = s.doc().clone();
        assert!(s.execute("paint-style.open", &Json::parse(&args).unwrap()).is_err());
        assert_eq!(s.doc(), &before, "a refused open changed the garment");
    }

    #[test]
    fn a_style_travels_in_a_file_of_its_own() {
        let mut s = Session::new();
        let style = id_of(&run(&mut s, "paint-style.add", r#"{"name":"Burnished"}"#), "style");
        run(
            &mut s,
            "paint-style.update",
            &format!(r##"{{"style":{style},"color":"#332211","material":"leather"}}"##),
        );
        let file = run(&mut s, "paint-style.save", &format!(r#"{{"style":{style}}}"#));
        let text = file.get("text").and_then(Json::as_str).unwrap().to_string();
        assert_eq!(file.get("extension").and_then(Json::as_str), Some(cc_core::project::EXTENSION));
        // As a new style, and in place of another.
        let mut other = Session::new();
        let opened =
            run(&mut other, "paint-style.open", &Json::obj().with("text", Json::str(&text)).to_compact());
        let opened = id_of(&opened, "style");
        assert_eq!(other.doc().details.paint_style(opened).color, s.doc().details.paint_style(style).color);
        assert_eq!(other.doc().details.paint_style(opened).material, PaintMaterial::Leather);
        run(&mut other, "paint-style.update", &format!(r#"{{"style":{opened},"material":"matte"}}"#));
        run(
            &mut other,
            "paint-style.open",
            &Json::obj().with("style", opened.into()).with("text", Json::str(&text)).to_compact(),
        );
        assert_eq!(other.doc().details.paint_style(opened).material, PaintMaterial::Leather);
    }

    #[test]
    fn a_tape_is_laid_where_it_is_told_and_its_ends_run_on() {
        let mut s = Session::new();
        let (p, pts) = piece(&mut s);
        let made = run(
            &mut s,
            "seam-tape.add",
            &format!(r#"{{"pattern":{p},"point":{},"from":0.2,"to":0.8,"preset":"heavy"}}"#, pts[0]),
        );
        let tape = id_of(&made, "tape");
        assert!((made.get("length").and_then(Json::as_f32).unwrap() - 120.0).abs() < 1e-3);
        assert_eq!(s.doc().details.tapes[0].width, 25.0);
        // A preset with no width of its own sets the width; a width said wins.
        run(&mut s, "seam-tape.update", &format!(r#"{{"tapes":[{tape}],"preset":"wide"}}"#));
        assert_eq!(s.doc().details.tapes[0].width, 20.0);
        run(&mut s, "seam-tape.update", &format!(r#"{{"tapes":[{tape}],"preset":"narrow","width":12}}"#));
        assert_eq!(s.doc().details.tapes[0].width, 12.0);
        assert_eq!(s.doc().details.tapes[0].preset, TapePreset::Narrow);
        // To the outline takes the end to the corner of the edge.
        run(
            &mut s,
            "seam-tape.update",
            &format!(r#"{{"tapes":[{tape}],"extend_start":"outline","extend_end":"outline"}}"#),
        );
        let run_ = s.doc().details.tape_run(&s.doc().details.tapes[0], &s.doc().patterns);
        assert_eq!((run_.from_at, run_.to_at), (0.0, 1.0));
        fails(&mut s, "seam-tape.delete", r#"{"tapes":[9999]}"#);
        fails(&mut s, "seam-tape.update", &format!(r#"{{"tapes":[{tape}],"width":500}}"#));
        run(&mut s, "seam-tape.delete", &format!(r#"{{"tapes":[{tape}]}}"#));
        assert!(s.doc().details.tapes.is_empty());
    }

    #[test]
    fn paint_is_drawn_on_the_cloth_where_its_edge_is() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":20,"gravity":0}"#);
        let (p, pts) = piece(&mut s);
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{p},"x":0,"y":1100,"z":700}}"#));
        let paint = id_of(
            &run(
                &mut s,
                "edge-paint.add",
                &format!(r#"{{"pattern":{p},"point":{},"from":0,"to":1,"thickness":3}}"#, pts[0]),
            ),
            "paint",
        );
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let parts = s.paint_parts();
        let part = parts.iter().find(|x| x.kind == "paint" && x.id == paint).expect("the paint is drawn");
        assert_eq!(part.color, s.doc().details.paint_style(0).color);
        let (lo, hi) = part
            .surface
            .positions
            .iter()
            .fold((part.surface.positions[0], part.surface.positions[0]), |(lo, hi), &q| {
                (lo.min(q), hi.max(q))
            });
        // A 200 mm bottom edge: the bead runs all of that across, and stands 3 mm out of it.
        assert!(hi.x - lo.x > 195.0 && hi.x - lo.x < 205.0, "{lo:?} {hi:?}");
        assert!(hi.y - lo.y > 3.5, "the bead stands out of the cloth: {lo:?} {hi:?}");
        // Below the edge, which is at 1100 mm less half its 100 mm: thicker paint stands further out,
        // and a square bead is fuller than a round one.
        let bead = |s: &mut Session| {
            let parts = s.paint_parts();
            let part = parts.iter().find(|x| x.id == paint).expect("the paint is drawn");
            let low = part.surface.positions.iter().map(|q| q.y).fold(f32::INFINITY, f32::min);
            // How far out the bead is on average across its section, beyond the edge.
            let out: Vec<f32> =
                part.surface.positions.iter().map(|q| 1050.0 - q.y).filter(|&d| d > 1e-3).collect();
            (1050.0 - low, out.iter().sum::<f32>() / out.len() as f32)
        };
        let (out, _) = bead(&mut s);
        assert!((out - 3.0).abs() < 0.3, "the bead stands {out} mm out of the edge");
        run(&mut s, "edge-paint.update", &format!(r#"{{"paints":[{paint}],"thickness":6,"roundness":1}}"#));
        let (out, round) = bead(&mut s);
        assert!((out - 6.0).abs() < 0.5, "the bead stands {out} mm out of the edge");
        run(&mut s, "edge-paint.update", &format!(r#"{{"paints":[{paint}],"roundness":0}}"#));
        let (_, square) = bead(&mut s);
        assert!(
            square > round * 1.15,
            "a square bead stands {square} mm out on average, a round one {round}"
        );
    }

    #[test]
    fn sewn_layers_read_as_one_painted_edge() {
        let mut s = Session::new();
        let (a, pa) = piece(&mut s);
        let (b, pb) = piece(&mut s);
        run(
            &mut s,
            "seam.add",
            &format!(r#"{{"pattern_a":{a},"point_a":{},"pattern_b":{b},"point_b":{}}}"#, pa[1], pb[3]),
        );
        let first = id_of(
            &run(
                &mut s,
                "edge-paint.add",
                &format!(r#"{{"pattern":{a},"point":{},"from":0,"to":1}}"#, pa[1]),
            ),
            "paint",
        );
        let second = id_of(
            &run(
                &mut s,
                "edge-paint.add",
                &format!(r#"{{"pattern":{b},"point":{},"from":0,"to":1}}"#, pb[3]),
            ),
            "paint",
        );
        run(&mut s, "edge-paint.merge", &format!(r#"{{"paints":[{first},{second}],"keep":{second}}}"#));
        assert_eq!(s.doc().details.paints.len(), 2);
        assert!(s.doc().details.paints.iter().all(|p| p.merged == Some(second)));
        // The beads of both layers are one: only the lead is drawn.
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let ids: Vec<_> = s.paint_parts().iter().map(|p| p.id).collect();
        assert_eq!(ids, [second]);
        run(&mut s, "edge-paint.unmerge", &format!(r#"{{"paints":[{first},{second}]}}"#));
        assert!(s.doc().details.paints.iter().all(|p| p.merged.is_none()));
        assert!(
            fails(&mut s, "edge-paint.unmerge", &format!(r#"{{"paints":[{first}]}}"#)).contains("not merged")
        );
    }

    #[test]
    fn bond_stiffens_a_piece_or_a_closed_shape_inside_it() {
        let mut s = Session::new();
        let (p, _) = piece(&mut s);
        run(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"preset":"common"}}"#));
        let bond = s.doc().details.bond_of(p).expect("the whole piece is bonded");
        assert_eq!(
            (bond.preset, bond.weight, bond.stretch, bond.bend),
            (BondPreset::Common, 47.0, 20.0, 45.0)
        );
        // Editing a value by hand makes it custom; the other values stay.
        run(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"stretch":60}}"#));
        let bond = s.doc().details.bond_of(p).unwrap();
        assert_eq!(
            (bond.preset, bond.weight, bond.stretch, bond.bend),
            (BondPreset::Custom, 47.0, 60.0, 45.0)
        );
        run(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"bending":80,"weight":55}}"#));
        let bond = s.doc().details.bond_of(p).unwrap();
        assert_eq!((bond.weight, bond.stretch, bond.bend), (55.0, 60.0, 80.0));
        // A closed shape inside the piece, apart from the piece's own bond.
        let line = id_of(
            &run(&mut s, "line.add-rectangle", &format!(r#"{{"pattern":{p},"width":40,"height":30}}"#)),
            "line",
        );
        run(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"line":{line},"preset":"undercollar"}}"#));
        assert_eq!(s.doc().details.shape_bonds(p).count(), 1);
        assert_eq!(s.doc().details.shape_bonds(p).next().unwrap().weight, 180.0);
        // An open line cannot take a bond; off takes one away and a second off is refused.
        let point = s.doc().pattern(p).unwrap().points[0].id;
        let made =
            run(&mut s, "line.add-parallel", &format!(r#"{{"pattern":{p},"point":{point},"distance":10}}"#));
        let open = made
            .get("lines")
            .and_then(Json::as_array)
            .and_then(|lines| lines.first())
            .and_then(Json::as_u32)
            .expect("the parallel line");
        assert!(fails(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"line":{open},"bond":true}}"#))
            .contains("closed"));
        run(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"bond":false}}"#));
        assert!(s.doc().details.bond_of(p).is_none());
        fails(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"bond":false}}"#));
        fails(&mut s, "bond.set", &format!(r#"{{"pattern":{p},"preset":"nonsense"}}"#));
    }

    #[test]
    fn solidify_keeps_the_shape_and_double_sided_is_a_visible_edge() {
        let mut s = Session::new();
        let (p, _) = piece(&mut s);
        run(&mut s, "solidify.set", &format!(r#"{{"pattern":{p},"strength":60}}"#));
        assert_eq!(s.doc().details.solidify_of(p).unwrap().strength, 60.0);
        run(&mut s, "solidify.set", &format!(r#"{{"pattern":{p},"strength":85}}"#));
        assert_eq!(s.doc().details.solidify_of(p).unwrap().strength, 85.0);
        fails(&mut s, "solidify.set", &format!(r#"{{"pattern":{p},"strength":101}}"#));
        run(&mut s, "solidify.set", &format!(r#"{{"pattern":{p},"solidify":false}}"#));
        assert!(s.doc().details.solidify_of(p).is_none());
        fails(&mut s, "solidify.set", &format!(r#"{{"pattern":{p},"solidify":false}}"#));

        run(&mut s, "double-sided.set", &format!(r#"{{"pattern":{p},"doubled":true}}"#));
        assert!(s.doc().details.doubled(p));
        assert!(fails(&mut s, "double-sided.set", &format!(r#"{{"pattern":{p},"doubled":true}}"#))
            .contains("already"));
        run(&mut s, "double-sided.set", &format!(r#"{{"pattern":{p},"doubled":false}}"#));
        assert!(!s.doc().details.doubled(p));
        assert!(fails(&mut s, "double-sided.set", &format!(r#"{{"pattern":{p},"doubled":false}}"#))
            .contains("not drawn"));
    }

    #[test]
    fn details_follow_a_linked_piece() {
        let mut s = Session::new();
        let (p, pts) = piece(&mut s);
        let twin = id_of(
            &run(&mut s, "pattern.clone-linked", &format!(r#"{{"pattern":{p},"mirror":false}}"#)),
            "pattern",
        );
        let paint = id_of(
            &run(
                &mut s,
                "edge-paint.add",
                &format!(r#"{{"pattern":{p},"point":{},"from":0.1,"to":0.6}}"#, pts[0]),
            ),
            "paint",
        );
        let tape = id_of(
            &run(
                &mut s,
                "seam-tape.add",
                &format!(r#"{{"pattern":{p},"point":{},"from":0,"to":1}}"#, pts[1]),
            ),
            "tape",
        );
        assert!(s.doc().details.paints.iter().any(|x| x.run.pattern == twin));
        assert!(s.doc().details.tapes.iter().any(|x| x.run.pattern == twin), "the tape went along");
        // Editing the paint moves its image too.
        run(&mut s, "edge-paint.update", &format!(r#"{{"paints":[{paint}],"from":0.2,"to":0.5}}"#));
        let image = s.doc().details.paints.iter().find(|x| x.run.pattern == twin).unwrap();
        assert!((image.run.from_at - 0.2).abs() < 1e-4 && (image.run.to_at - 0.5).abs() < 1e-4);
        run(&mut s, "edge-paint.delete", &format!(r#"{{"paints":[{paint}]}}"#));
        assert!(!s.doc().details.paints.iter().any(|x| x.run.pattern == twin));
        assert!(s.doc().details.tapes.iter().any(|x| x.id == tape));
    }

    #[test]
    fn a_piece_solidified_as_it_hangs_keeps_that_shape_when_it_lands() {
        // A piece rolled round a tube falls to the floor: free, it slumps; solidified a frame after it
        // starts, it lands as the tube it was.
        let landed = |solid: bool| {
            let mut s = Session::new();
            s.body_cell = 30.0;
            run(&mut s, "sim.settings", r#"{"particle_distance":20}"#);
            let (p, _) = piece(&mut s);
            run(&mut s, "pattern.place", &format!(r#"{{"pattern":{p},"x":0,"y":300,"z":700,"radius":40}}"#));
            run(&mut s, "sim.step", r#"{"frames":1}"#);
            if solid {
                run(&mut s, "solidify.set", &format!(r#"{{"pattern":{p},"strength":100}}"#));
            }
            run(&mut s, "sim.step", r#"{"frames":150}"#);
            let at = s.cloth().unwrap().positions_mm();
            let (lo, hi) =
                at.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
            assert!(lo < 10.0, "the piece is on the floor, {lo} mm above it");
            hi - lo
        };
        let (free, solid) = (landed(false), landed(true));
        assert!(solid > 70.0, "solidified, it stands {solid} mm high");
        assert!(free < solid * 0.6, "free, it stands {free} mm high; solidified, {solid}");
    }

    #[test]
    fn a_double_sided_edge_is_drawn_as_two_layers_meeting_in_a_groove() {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":20}"#);
        let (p, _) = piece(&mut s);
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{p},"x":0,"y":1000,"z":700,"radius":0}}"#));
        s.ensure_cloth().unwrap();
        run(&mut s, "view.style", r#"{"garment":"thick"}"#);
        let points = s.cloth().unwrap().point_count();
        let one = s.drawn_cloth().unwrap();
        run(&mut s, "double-sided.set", &format!(r#"{{"pattern":{p}}}"#));
        let two = s.drawn_cloth().unwrap();
        // A point more for each point of the piece, and the rim made of twice as many triangles.
        assert_eq!((one.positions.len(), two.positions.len()), (2 * points, 3 * points));
        let rim =
            |d: &crate::session::seeing::Dressed| d.triangles.len() - 2 * s.cloth().unwrap().triangles.len();
        assert_eq!(rim(&two), 2 * rim(&one));
        // Every side of the surface still has its other: it is closed.
        let mut sides: Vec<(u32, u32)> =
            two.triangles.iter().flat_map(|t| (0..3).map(move |c| (t[c], t[(c + 1) % 3]))).collect();
        sides.sort_unstable();
        assert!(sides.iter().all(|&(a, b)| sides.binary_search(&(b, a)).is_ok()), "the surface is open");
        // The groove of a point of the edge is on the mid-plane, half the cloth (0.2 mm) into the piece;
        // the cloth stands upright facing forwards, so into it from the bottom edge is up.
        let bottom = (0..points)
            .filter(|&i| (s.cloth().unwrap().flat[i].y + 50.0).abs() < 1e-3)
            .filter(|&i| s.cloth().unwrap().flat[i].x.abs() < 60.0)
            .collect::<Vec<_>>();
        assert!(bottom.len() >= 3);
        for i in bottom {
            let (out, inn, groove) =
                (two.positions[i], two.positions[points + i], two.positions[2 * points + i]);
            let middle = (out + inn) * 0.5;
            assert!((groove.z - middle.z).abs() < 1e-3, "{groove:?} {middle:?}");
            assert!((groove.y - middle.y - 0.2).abs() < 1e-3, "{groove:?} {middle:?}");
        }
    }
}
