//! Commands on `doc.trims`: styles, buttons and buttonholes, topstitches, piping, binding, zippers.

use super::twins::edge_image;
use super::{ray, Session};
use crate::command::{Args, CommandError, CommandResult};
use crate::trims::{self, Plan, TrimPart};
use cc_core::doc::{limits, Document, EdgeRef, Id, Pattern, Twin};
use cc_core::geom;
use cc_core::json::Json;
use cc_core::math::{v2, Vec2};
use cc_core::project::{clean_name, color_from_hex};
use cc_core::trims::{
    ranges, thread_thickness, Binding, ButtonShape, ButtonStyle, Corner, Cover, Face, Fastener, HoleShape,
    HoleStyle, InRow, Part, Piping, PuckerStyle, Reader, Run, SnapStyle, StitchKind, StitchStyle, StyleKind,
    Teeth, Thread, Topstitch, Trims, ZipStyle, Zipper, MAX_STYLES, MAX_TRIMS,
};

/// What says that a file holds one trim style.
const STYLE_FORMAT: &str = "looma-trim-style";
/// The shortest stretch of outline a trim is put along, in millimetres.
const SHORTEST: f32 = 1.0;

fn refused(message: &str) -> CommandError {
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

/// A text of one line, which may be empty.
fn line(a: &Args<'_>, name: &str) -> Result<Option<String>, CommandError> {
    Ok(a.text(name)?.map(|t| t.chars().filter(|c| !c.is_control()).take(120).collect()))
}

/// Puts an argument into a field when it was given.
macro_rules! set {
    ($target:expr, $value:expr) => {
        if let Some(v) = $value {
            $target = v;
        }
    };
}

/// The same for the styles of a kind, whichever kind it is.
macro_rules! of_kind {
    ($kind:expr, $trims:expr, $list:ident => $body:expr) => {
        match $kind {
            StyleKind::Button => {
                let $list = &mut $trims.button_styles;
                $body
            }
            StyleKind::Hole => {
                let $list = &mut $trims.hole_styles;
                $body
            }
            StyleKind::Snap => {
                let $list = &mut $trims.snap_styles;
                $body
            }
            StyleKind::Stitch => {
                let $list = &mut $trims.stitch_styles;
                $body
            }
            StyleKind::Zip => {
                let $list = &mut $trims.zip_styles;
                $body
            }
            StyleKind::Pucker => {
                let $list = &mut $trims.pucker_styles;
                $body
            }
        }
    };
}

/// A fresh style of the kind a list holds.
trait Fresh: Sized {
    fn fresh(&self, id: Id, name: &str) -> Self;
}

macro_rules! fresh {
    ($($style:ident),*) => { $(impl Fresh for $style {
        fn fresh(&self, id: Id, name: &str) -> Self { $style::new(id, name) }
    })* };
}
fresh!(ButtonStyle, HoleStyle, SnapStyle, StitchStyle, ZipStyle, PuckerStyle);

/// Reads a style of the kind it is called on from a file's object.
trait Reread: Sized {
    fn reread(&self, o: &Reader<'_>, id: Id) -> Result<Self, String>;
}

macro_rules! reread {
    ($($style:ident),*) => { $(impl Reread for $style {
        fn reread(&self, o: &Reader<'_>, id: Id) -> Result<Self, String> { $style::read(o, id) }
    })* };
}
reread!(ButtonStyle, HoleStyle, SnapStyle, StitchStyle, ZipStyle, PuckerStyle);

/// What goes along edges and can be put on another piece.
trait Along: Clone + PartialEq {
    fn id(&self) -> Id;
    fn run(&self) -> Run;
    fn put_on(&mut self, id: Id, run: Run);
    /// Its piece is the image of the one it was on; `turned` when its edges run the other way there.
    fn mirrored(&mut self, _mirrored: bool, _turned: bool) {}
}

macro_rules! along {
    ($kind:ident { $($more:item)* }) => {
        impl Along for $kind {
            fn id(&self) -> Id {
                self.id
            }
            fn run(&self) -> Run {
                self.run
            }
            fn put_on(&mut self, id: Id, run: Run) {
                (self.id, self.run) = (id, run);
            }
            $($more)*
        }
    };
}
along!(Topstitch {
    fn mirrored(&mut self, mirrored: bool, turned: bool) {
        if turned {
            self.extend.swap(0, 1);
        } else if mirrored {
            // An open line inside keeps its way, so what was on its left is on its right.
            self.other_side = !self.other_side;
        }
    }
});
along!(Piping {});
along!(Binding {});

fn inside(p: &Pattern, at: Vec2) -> bool {
    let outline = p.outline();
    geom::point_in_polygon(at, &outline) || geom::distance_to_polygon(at, &outline) < 0.5
}

/// What of glue the simulation feels: the glues, and where their pieces lie on the table, which says
/// where each point is bonded.
pub(super) fn glue_felt(doc: &Document) -> Vec<(cc_core::glue::Glue, [(cc_core::math::Vec2, f32); 2])> {
    let at = |id: Id| doc.pattern(id).map_or((Vec2::ZERO, 0.0), |p| (p.position, p.rotation));
    doc.trims.glues.iter().map(|g| (g.clone(), [at(g.piece), at(g.base)])).collect()
}

/// What of binding and piping the simulation feels: when it changes the cloth is tied anew.
pub(super) fn strips_felt(doc: &Document) -> impl PartialEq + '_ {
    let t = &doc.trims;
    let pipings: Vec<_> =
        t.pipings.iter().map(|p| (p.id, p.run, p.fabric, p.width, p.active, p.frozen)).collect();
    let bindings: Vec<_> = t
        .bindings
        .iter()
        .map(|b| (b.id, b.run, b.fabric, b.width, b.cover, (b.active, b.frozen), (b.length, b.grain, b.gap)))
        .collect();
    (pipings, bindings)
}

impl Session {
    /// Laying binding and piping afresh on the cloth as it hangs: they are not part of the garment.
    pub(super) fn session_strips(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let (kind, what) = match id {
            "piping.refresh" => ("piping", a.id("piping")),
            "binding.reset" => ("binding", a.id("binding")),
            _ => return None,
        };
        Some((|| {
            let one = what?;
            let known = |id: Id| match kind {
                "piping" => self.doc.trims.pipings.iter().any(|p| p.id == id),
                _ => self.doc.trims.bindings.iter().any(|b| b.id == id),
            };
            if let Some(id) = one.filter(|&id| !known(id)) {
                return Err(CommandError::not_found(kind, id));
            }
            self.ensure_cloth()?;
            let cloth = self.cloth.as_mut().expect("the cloth was just built");
            let ids: Vec<Id> = match one {
                Some(id) => vec![id],
                // All of the kind.
                None => match kind {
                    "piping" => self.doc.trims.pipings.iter().map(|p| p.id).collect(),
                    _ => self.doc.trims.bindings.iter().map(|b| b.id).collect(),
                },
            };
            let ids: Vec<Id> = ids.into_iter().filter(|id| cloth.strip_ids().contains(id)).collect();
            if ids.is_empty() {
                return Err(CommandError::refused(format!(
                    "no {kind} of this garment is cloth now: make it active"
                )));
            }
            let laid = cloth.lay_strips(&ids);
            Ok(Json::obj().with("laid", laid.into()))
        })())
    }

    /// Whether a piece of the cloth that is a binding or a piping is drawn.
    pub(super) fn strip_shown(&self, id: Id) -> bool {
        let t = &self.doc.trims;
        !t.pipings.iter().any(|p| p.id == id && (p.hidden || t.hide_piping))
    }

    pub(super) fn edit_trims(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        if let Some(done) = self
            .edit_puckers(id, a)
            .or_else(|| self.edit_glue(id, a))
            .or_else(|| self.edit_volumes(id, a))
            .or_else(|| self.edit_lacings(id, a))
        {
            return Some(done);
        }
        Some(match id {
            "trim-style.add" | "trim-style.copy" => self.style_add(a, id == "trim-style.copy"),
            "trim-style.delete" => self.style_delete(a),
            "trim-style.reset" => self.style_reset(a),
            "trim-style.assign" => self.style_assign(a, false),
            "trim-style.assign-new" => self.style_assign(a, true),
            "trim-style.open" => self.style_open(a),
            "button-style.update" => self.button_style(a),
            "buttonhole-style.update" => self.hole_style(a),
            "snap-style.update" => self.snap_style(a),
            "topstitch-style.update" => self.stitch_style(a),
            "zipper-style.update" => self.zip_style(a),
            "button.add" => self.fastener_add(a, Part::Button),
            "buttonhole.add" => self.fastener_add(a, Part::Hole),
            "snap.add" => match a.choice("part").map(|p| p.and_then(Part::from_key)) {
                Ok(part) => self.fastener_add(a, part.unwrap_or(Part::Stud)),
                Err(e) => Err(e),
            },
            "fastener.add-row" => self.fastener_row(a),
            "fastener.move" => self.fastener_move(a),
            "fastener.update" => self.fastener_update(a),
            "fastener.flip" => self.fastener_flip(a),
            "fastener.delete" => self.fastener_delete(a),
            "fastener.convert" => self.fastener_convert(a),
            "fastener.align" => self.fastener_align(a),
            "fastener.distribute" => self.fastener_distribute(a),
            "fastener.paste" => self.fastener_paste(a),
            "fastener.duplicate-symmetric" => self.fastener_symmetric(a),
            "fastener.fasten" => self.fasten(a),
            "fastener.unfasten" => self.unfasten(a),
            "fastener.unlink" => self.fastener_unlink(a),
            "topstitch.add" => self.stitch_add(a),
            "topstitch.add-seam" => self.stitch_add_seam(a),
            "topstitch.update" => self.stitch_update(a),
            "topstitch.delete" => self.stitch_delete(a),
            "piping.add" => self.piping_add(a),
            "piping.update" => self.piping_update(a),
            "piping.delete" => self.piping_delete(a),
            "piping.show-all" => {
                self.doc.trims.pipings.iter_mut().for_each(|p| p.hidden = false);
                done()
            }
            "binding.add" => self.binding_add(a),
            "binding.update" => self.binding_update(a),
            "binding.delete" => self.binding_delete(a),
            "zipper.add" => self.zipper_add(a),
            "zipper.update" => self.zipper_update(a),
            "zipper.delete" => self.zipper_delete(a),
            "zipper.copy-symmetric" => self.zipper_symmetric(a),
            "trims.show" => self.trims_show(a),
            _ => return None,
        })
    }

    pub(super) fn query_trims(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        if let Some(found) = self.query_puckers(id, a) {
            return Some(found);
        }
        Some(match id {
            "trim-style.save" => self.style_save(a),
            "fastener.measure" => self.fastener_measure(a),
            "topstitch.same" => self.stitch_same(a),
            "trims.pick" => self.trims_pick(a),
            _ => return None,
        })
    }

    // ---- geometry -----------------------------------------------------------------------------

    /// The trims as they are on the cloth now; nothing when there is no cloth. `threads` false leaves
    /// the stitching out.
    pub fn trim_parts(&mut self, threads: bool) -> Vec<TrimPart> {
        if !trims::any(&self.doc) {
            self.trim_plan = None;
            return Vec::new();
        }
        let volumes = self.volume_parts();
        let Some(cloth) = &self.cloth else { return volumes };
        if !self.trim_plan.as_ref().is_some_and(|p| p.fits(&self.doc, cloth, threads)) {
            self.trim_plan = Some(Plan::new(&self.doc, cloth, threads));
        }
        let mut parts = self.trim_plan.as_ref().map_or(Vec::new(), |p| p.parts(cloth, threads));
        parts.extend(volumes);
        parts
    }

    // ---- styles -------------------------------------------------------------------------------

    fn kind(a: &Args<'_>) -> Result<StyleKind, CommandError> {
        a.choice("kind")?
            .and_then(StyleKind::from_key)
            .ok_or_else(|| CommandError::bad("say which kind of style it is"))
    }

    /// The style an argument names: 0, the default one, when it is left out.
    fn style_arg(&self, a: &Args<'_>, kind: StyleKind) -> Result<Id, CommandError> {
        let id = a.integer("style", 0, u32::MAX as i64)?.unwrap_or(0) as Id;
        if self.doc.trims.style_ids(kind).contains(&id) {
            Ok(id)
        } else {
            Err(CommandError::not_found("style of that kind", id))
        }
    }

    /// `Button 1`, `Button 2`: the first number free.
    fn style_name(&mut self, kind: StyleKind) -> String {
        let word = match kind {
            StyleKind::Button => "Button",
            StyleKind::Hole => "Buttonhole",
            StyleKind::Snap => "Snap",
            StyleKind::Stitch => "Topstitch",
            StyleKind::Zip => "Zipper",
            StyleKind::Pucker => "Puckering",
        };
        let word = self.language.name(word).to_string();
        let names: Vec<String> =
            of_kind!(kind, self.doc.trims, list => list.iter().map(|s| s.name.clone()).collect());
        (1..).map(|n| format!("{word} {n}")).find(|n| !names.contains(n)).unwrap_or(word)
    }

    /// Adds a style like the one at `from`, or the default one as it comes. Returns its id.
    fn new_style(&mut self, kind: StyleKind, from: Option<Id>, name: String) -> Result<Id, CommandError> {
        let id = self.doc.new_id();
        of_kind!(kind, self.doc.trims, list => {
            if list.len() >= MAX_STYLES {
                return Err(refused("there are already as many styles of that kind as a garment can hold"));
            }
            // A new style starts as the default one is now, so that the default is the template.
            let mut s = list.iter().find(|s| s.id == from.unwrap_or(0)).unwrap_or(&list[0]).clone();
            (s.id, s.name) = (id, name);
            list.push(s);
        });
        Ok(id)
    }

    fn style_add(&mut self, a: &Args<'_>, copy: bool) -> CommandResult {
        let kind = Self::kind(a)?;
        let from = if copy { Some(self.style_arg(a, kind)?) } else { None };
        let name = match a.text("name")? {
            Some(name) => clean_name(name),
            None => self.style_name(kind),
        };
        let id = self.new_style(kind, from, name)?;
        Ok(Json::obj().with("style", id.into()))
    }

    fn style_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let kind = Self::kind(a)?;
        if a.flag("unused")?.unwrap_or(false) {
            let trims = &self.doc.trims;
            let idle: Vec<Id> = trims
                .style_ids(kind)
                .into_iter()
                .filter(|&id| id != 0 && trims.uses(kind, id) == 0)
                .collect();
            of_kind!(kind, self.doc.trims, list => list.retain(|s| !idle.contains(&s.id)));
            return Ok(Json::obj().with("removed", idle.len().into()));
        }
        let id = self.style_arg(a, kind)?;
        if id == 0 {
            return Err(refused("the default style cannot be deleted"));
        }
        let uses = self.doc.trims.uses(kind, id);
        if uses > 0 {
            return Err(CommandError::refused(format!(
                "the style is in use ({uses} times); give what uses it another style first"
            )));
        }
        of_kind!(kind, self.doc.trims, list => list.retain(|s| s.id != id));
        Ok(Json::obj().with("removed", 1u32.into()))
    }

    fn style_reset(&mut self, a: &Args<'_>) -> CommandResult {
        let kind = Self::kind(a)?;
        let id = self.style_arg(a, kind)?;
        of_kind!(kind, self.doc.trims, list => {
            if let Some(s) = list.iter_mut().find(|s| s.id == id) {
                *s = s.fresh(id, &s.name.clone());
            }
        });
        done()
    }

    fn style_assign(&mut self, a: &Args<'_>, new: bool) -> CommandResult {
        let kind = Self::kind(a)?;
        let items = a.ids("items", MAX_TRIMS)?;
        if items.is_empty() {
            return Err(CommandError::bad("say what to give the style to"));
        }
        let t = &self.doc.trims;
        for &item in &items {
            let fits = match kind {
                StyleKind::Stitch => t.stitches.iter().any(|s| s.id == item),
                StyleKind::Zip => t.zippers.iter().any(|z| z.id == item),
                StyleKind::Pucker => t.puckers.iter().any(|x| x.id == item),
                _ => t.fastener(item).is_some_and(|f| f.part.style_kind() == kind),
            };
            if !fits {
                return Err(CommandError::not_found("trim of that kind", item));
            }
        }
        let style = if new {
            let name = self.style_name(kind);
            self.new_style(kind, None, name)?
        } else {
            self.style_arg(a, kind)?
        };
        let t = &mut self.doc.trims;
        t.fasteners.iter_mut().filter(|f| items.contains(&f.id)).for_each(|f| f.style = style);
        t.stitches.iter_mut().filter(|s| items.contains(&s.id)).for_each(|s| s.style = style);
        t.zippers.iter_mut().filter(|z| items.contains(&z.id)).for_each(|z| z.style = style);
        t.puckers.iter_mut().filter(|x| items.contains(&x.id)).for_each(|x| x.style = style);
        Ok(Json::obj().with("style", style.into()))
    }

    fn style_save(&mut self, a: &Args<'_>) -> CommandResult {
        let kind = Self::kind(a)?;
        let id = self.style_arg(a, kind)?;
        let style = of_kind!(kind, self.doc.trims, list => {
            list.iter().find(|s| s.id == id).map(|s| s.to_json()).unwrap_or(Json::Null)
        });
        let text = Json::obj()
            .with("format", Json::str(STYLE_FORMAT))
            .with("schema", 1u32.into())
            .with("kind", Json::str(kind.key()))
            .with("style", style)
            .to_pretty();
        Ok(Json::obj()
            .with("text", Json::str(text))
            .with("extension", Json::str(cc_core::project::EXTENSION)))
    }

    fn style_open(&mut self, a: &Args<'_>) -> CommandResult {
        let kind = Self::kind(a)?;
        let damaged = |what: &str| CommandError::refused(format!("the trim style file is damaged: {what}"));
        let file = Json::parse(a.text("text")?.unwrap_or("")).map_err(|e| damaged(&e.to_string()))?;
        if file.get("format").and_then(Json::as_str) != Some(STYLE_FORMAT) {
            return Err(refused("the file is not a trim style"));
        }
        if file.get("schema").and_then(Json::as_u32).unwrap_or(0) > 1 {
            return Err(refused("the trim style was saved by a newer version"));
        }
        let found = file.get("kind").and_then(Json::as_str).unwrap_or("");
        if found != kind.key() {
            return Err(CommandError::refused(format!(
                "the file holds a {found} style, not a {} one",
                kind.key()
            )));
        }
        let json = file.get("style").cloned().unwrap_or(Json::Null);
        let o = Reader::new(&json, "style").map_err(|e| damaged(&e))?;
        // Into a style that is there, replacing all of it, or as a new one.
        let id = if a.has("style") {
            self.style_arg(a, kind)?
        } else {
            let name = self.style_name(kind);
            self.new_style(kind, None, name)?
        };
        of_kind!(kind, self.doc.trims, list => {
            if let Some(s) = list.iter_mut().find(|s| s.id == id) {
                *s = s.reread(&o, id).map_err(|e| damaged(&e))?;
            }
        });
        Ok(Json::obj().with("style", id.into()))
    }

    fn button_style(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.style_arg(a, StyleKind::Button)?;
        let trims = &mut self.doc.trims;
        let s = trims.button_styles.iter_mut().find(|s| s.id == id).expect("it was just found");
        let before = s.width;
        set!(s.name, a.text("name")?.map(clean_name));
        set!(s.item, line(a, "item")?);
        set!(s.shape, a.choice("shape")?.and_then(ButtonShape::from_key));
        let (lo, hi) = ranges::BUTTON_WIDTH;
        set!(s.width, a.number("width", lo, hi)?);
        // A ligne is the fortieth part of an inch.
        set!(s.width, a.number("ligne", lo / 0.635, hi / 0.635)?.map(|l| l * 0.635));
        set!(s.thickness, a.number("thickness", ranges::BUTTON_THICKNESS.0, ranges::BUTTON_THICKNESS.1)?);
        if let Some(h) = a.integer("holes", 0, 4)? {
            if ![0, 2, 4].contains(&h) {
                return Err(CommandError::bad("a button has 2 or 4 holes, or none and a shank"));
            }
            s.holes = h as u32;
        }
        set!(s.thread, a.choice("thread")?.and_then(Thread::from_key));
        set!(s.color, color(a, "color")?);
        set!(s.shine, a.number("shine", 0.0, 1.0)?);
        match (a.flag("same_thread")?, color(a, "thread_color")?) {
            (Some(true), _) => s.thread_color = None,
            (_, Some(c)) => s.thread_color = Some(c),
            (Some(false), None) if s.thread_color.is_none() => s.thread_color = Some(s.color),
            _ => {}
        }
        set!(s.weight, a.number("weight", ranges::WEIGHT.0, ranges::WEIGHT.1)?);
        set!(s.link, a.flag("link")?);
        let (grown, link) = (s.width - before, s.link);
        if link && grown != 0.0 {
            let holes: Vec<Id> = trims
                .fastenings()
                .filter(|(f, to)| f.style == id && f.part == Part::Button && to.part == Part::Hole)
                .map(|(_, to)| to.style)
                .collect();
            for h in trims.hole_styles.iter_mut().filter(|h| holes.contains(&h.id)) {
                h.size = (h.size + grown).clamp(ranges::HOLE_SIZE.0, ranges::HOLE_SIZE.1);
            }
        }
        done()
    }

    fn hole_style(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.style_arg(a, StyleKind::Hole)?;
        let s = self.doc.trims.hole_styles.iter_mut().find(|s| s.id == id).expect("it was just found");
        set!(s.name, a.text("name")?.map(clean_name));
        set!(s.shape, a.choice("shape")?.and_then(HoleShape::from_key));
        set!(s.size, a.number("size", ranges::HOLE_SIZE.0, ranges::HOLE_SIZE.1)?);
        set!(s.band, a.number("band", ranges::HOLE_BAND.0, ranges::HOLE_BAND.1)?);
        set!(s.color, color(a, "color")?);
        done()
    }

    fn snap_style(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.style_arg(a, StyleKind::Snap)?;
        let s = self.doc.trims.snap_styles.iter_mut().find(|s| s.id == id).expect("it was just found");
        set!(s.name, a.text("name")?.map(clean_name));
        set!(s.item, line(a, "item")?);
        set!(s.width, a.number("width", ranges::SNAP_WIDTH.0, ranges::SNAP_WIDTH.1)?);
        set!(s.spacing, a.number("spacing", ranges::SPACING.0, ranges::SPACING.1)?);
        set!(s.color, color(a, "color")?);
        set!(s.weight, a.number("weight", ranges::WEIGHT.0, ranges::WEIGHT.1)?);
        done()
    }

    fn stitch_style(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.style_arg(a, StyleKind::Stitch)?;
        let s = self.doc.trims.stitch_styles.iter_mut().find(|s| s.id == id).expect("it was just found");
        set!(s.name, a.text("name")?.map(clean_name));
        if let Some(key) = a.choice("preset")? {
            s.preset(key);
        }
        set!(s.kind, a.choice("stitch")?.and_then(StitchKind::from_key));
        set!(s.length, a.number("length", ranges::STITCH_LENGTH.0, ranges::STITCH_LENGTH.1)?);
        set!(s.space, a.number("space", ranges::STITCH_SPACE.0, ranges::STITCH_SPACE.1)?);
        if let Some(spi) = a.number("spi", 1.0, 80.0)? {
            // So many stitches in an inch, the space between them kept.
            s.length = 25.4 / spi - s.space;
            if s.length < ranges::STITCH_LENGTH.0 {
                return Err(refused("with that space between stitches, so many do not fit in an inch"));
            }
        }
        if s.length + s.space < ranges::SHORTEST_PITCH {
            return Err(refused(
                "stitches would lie on top of each other: make them longer or the space larger",
            ));
        }
        if let Some(number) = a.number("thread", 0.01, 10_000.0)? {
            let thread = thread_thickness(number, a.choice("thread_unit")?.unwrap_or("mm"));
            let (lo, hi) = ranges::STITCH_THREAD;
            if !(lo..=hi).contains(&thread) {
                return Err(CommandError::refused(format!(
                    "that thread would be {thread:.2} mm thick; it goes from {lo} to {hi}"
                )));
            }
            s.thread = thread;
        }
        set!(s.width, a.number("width", ranges::STITCH_WIDTH.0, ranges::STITCH_WIDTH.1)?);
        set!(s.rows, a.integer("rows", 1, ranges::ROWS.1 as i64)?.map(|r| r as u32));
        set!(s.gap, a.number("gap", ranges::ROW_GAP.0, ranges::ROW_GAP.1)?);
        set!(s.offset, a.number("offset", ranges::OFFSET.0, ranges::OFFSET.1)?);
        set!(s.color, color(a, "color")?);
        set!(s.face, a.choice("face")?.and_then(Face::from_key));
        Ok(Json::obj().with("thread", s.thread.into()).with("length", s.length.into()))
    }

    fn zip_style(&mut self, a: &Args<'_>) -> CommandResult {
        let id = self.style_arg(a, StyleKind::Zip)?;
        let s = self.doc.trims.zip_styles.iter_mut().find(|s| s.id == id).expect("it was just found");
        set!(s.name, a.text("name")?.map(clean_name));
        set!(s.item, line(a, "item")?);
        set!(s.supplier, line(a, "supplier")?);
        set!(s.teeth, a.choice("teeth")?.and_then(Teeth::from_key));
        set!(s.gauge, a.number("gauge", ranges::GAUGE.0, ranges::GAUGE.1)?);
        set!(s.tape, a.number("tape", ranges::TAPE.0, ranges::TAPE.1)?);
        let (lo, hi) = ranges::PART_SIZE;
        set!(s.slider, a.number("slider_size", lo, hi)?);
        set!(s.puller, a.number("puller_size", lo, hi)?);
        set!(s.stopper, a.number("stopper_size", lo, hi)?);
        set!(s.color, color(a, "color")?);
        set!(s.tape_color, color(a, "tape_color")?);
        set!(s.pull_color, color(a, "pull_color")?);
        let (lo, hi) = ranges::WEIGHT;
        for (k, name) in ["slider_weight", "puller_weight", "stopper_weight"].into_iter().enumerate() {
            set!(s.weights[k], a.number(name, lo, hi)?);
        }
        for (k, name) in
            ["tape_name", "teeth_name", "slider_name", "puller_name", "stopper_name"].into_iter().enumerate()
        {
            set!(s.parts[k], line(a, name)?);
        }
        done()
    }

    // ---- buttons, buttonholes and snaps -------------------------------------------------------

    fn fasteners_arg(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let mut ids = a.ids("fasteners", MAX_TRIMS)?;
        let mut seen = std::collections::BTreeSet::new();
        ids.retain(|id| seen.insert(*id));
        if ids.is_empty() {
            return Err(CommandError::bad("say which buttons, buttonholes or snaps"));
        }
        match ids.iter().find(|&&id| self.doc.trims.fastener(id).is_none()) {
            Some(&id) => Err(CommandError::not_found("button, buttonhole or snap", id)),
            None => Ok(ids),
        }
    }

    fn push_fastener(&mut self, f: Fastener) -> Result<Id, CommandError> {
        if self.doc.trims.fasteners.len() >= MAX_TRIMS {
            return Err(refused("the garment already has as many buttons and buttonholes as it can hold"));
        }
        if !inside(self.pattern(f.pattern)?, f.at) {
            return Err(refused("that point is outside the piece"));
        }
        self.doc.trims.fasteners.push(f);
        Ok(f.id)
    }

    /// The place on a piece a command's arguments say: a point, or distances from the sides of it.
    fn fastener_place(&self, a: &Args<'_>, pattern: Id) -> Result<Vec2, CommandError> {
        let c = limits::COORD;
        let (lo, hi) = self.pattern(pattern)?.bounds();
        let far = |name: &str| a.number(name, 0.0, c);
        let x = match (a.number("x", -c, c)?, far("left")?, far("right")?) {
            (Some(x), ..) => x,
            (_, Some(d), _) => lo.x + d,
            (.., Some(d)) => hi.x - d,
            _ => (lo.x + hi.x) * 0.5,
        };
        let y = match (a.number("y", -c, c)?, far("up")?, far("down")?) {
            (Some(y), ..) => y,
            (_, Some(d), _) => hi.y - d,
            (.., Some(d)) => lo.y + d,
            _ => (lo.y + hi.y) * 0.5,
        };
        Ok(v2(x, y))
    }

    fn fastener(id: Id, part: Part, pattern: Id, at: Vec2, style: Id) -> Fastener {
        Fastener {
            id,
            part,
            pattern,
            at,
            style,
            angle: 0.0,
            back: false,
            lift: 0.0,
            bind: 0.5,
            active: true,
            frozen: false,
            to: None,
            row: None,
        }
    }

    fn fastener_add(&mut self, a: &Args<'_>, part: Part) -> CommandResult {
        let pattern = a.need_id("pattern")?;
        let at = self.fastener_place(a, pattern)?;
        let style = self.style_arg(a, part.style_kind())?;
        let id = self.doc.new_id();
        let mut f = Self::fastener(id, part, pattern, at, style);
        set!(f.angle, a.number("angle", -3600.0, 3600.0)?);
        if part == Part::Socket {
            // A socket looks at the stud, which is on the piece below.
            f.back = true;
        }
        self.push_fastener(f)?;
        Ok(Json::obj().with("fastener", id.into()).with("x", at.x.into()).with("y", at.y.into()))
    }

    fn fastener_row(&mut self, a: &Args<'_>) -> CommandResult {
        let edge = self.any_edge(a)?;
        let part = a.choice("part")?.and_then(Part::from_key).unwrap_or(Part::Button);
        let style = self.style_arg(a, part.style_kind())?;
        let length = self.doc.edge_length(edge).unwrap_or(0.0);
        let count = a.integer("count", 1, 500)?.unwrap_or(5) as usize;
        let start = a.number("start", 0.0, limits::COORD)?.unwrap_or(15.0);
        let inset = a.number("inset", 0.0, 1000.0)?.unwrap_or(15.0);
        let spread = a.choice("type")?.unwrap_or("distribute") == "distribute";
        let end = a.number("end", 0.0, limits::COORD)?.unwrap_or(start);
        let interval = if spread {
            if start + end > length {
                return Err(refused("the edge is shorter than what is left free at its two ends"));
            }
            (length - start - end) / (count.max(2) - 1) as f32
        } else {
            a.number("interval", 1.0, limits::COORD)?.unwrap_or(80.0)
        };
        if start + interval * (count - 1) as f32 > length + 0.01 {
            return Err(refused("the row is longer than the edge"));
        }
        let back = a.flag("reverse")?.unwrap_or(false);
        let mut made = Vec::new();
        for k in 0..count {
            let d = start + interval * k as f32;
            let share = (if back { length - d } else { d }) / length.max(1e-3);
            let id = self.doc.new_id();
            let group = made.first().copied().unwrap_or(id);
            let row = InRow { group, point: edge.point, share: share.clamp(0.0, 1.0), inset };
            let at = cc_core::trims::row_point(self.pattern(edge.pattern)?, &row)
                .ok_or_else(|| CommandError::not_found("point", edge.point))?;
            let mut f = Fastener { row: Some(row), ..Self::fastener(id, part, edge.pattern, at, style) };
            f.back = part == Part::Socket;
            set!(f.angle, a.number("angle", -3600.0, 3600.0)?);
            made.push(self.push_fastener(f)?);
        }
        Ok(Json::obj().with("fasteners", ids_json(&made)).with("interval", interval.into()))
    }

    fn fastener_move(&mut self, a: &Args<'_>) -> CommandResult {
        let (ids, c) = (self.fasteners_arg(a)?, limits::COORD);
        let first = *self.doc.trims.fastener(ids[0]).expect("it was just found");
        let by = if ["dx", "dy"].iter().any(|k| a.has(k)) {
            v2(a.number("dx", -c, c)?.unwrap_or(0.0), a.number("dy", -c, c)?.unwrap_or(0.0))
        } else {
            let to =
                v2(a.number("x", -c, c)?.unwrap_or(first.at.x), a.number("y", -c, c)?.unwrap_or(first.at.y));
            // Or measured from the sides of the piece.
            let sides = ["left", "right", "up", "down"].iter().any(|k| a.has(k));
            (if sides { self.sides_arg(a, &first)? } else { to }) - first.at
        };
        // Those on other pieces go the same way on the table.
        let p = self.pattern(first.pattern)?;
        let on_table = p.to_table(by) - p.to_table(Vec2::ZERO);
        for id in ids {
            let f = *self.doc.trims.fastener(id).expect("it was just found");
            if f.row.is_some() {
                return Err(refused("it is in a row made along an edge; unlink the row to move one of it"));
            }
            let p = self.pattern(f.pattern)?;
            let at = p.from_table(p.to_table(f.at) + on_table);
            if !inside(p, at) {
                return Err(refused("that point is outside the piece"));
            }
            self.doc.trims.fastener_mut(id).expect("it was just found").at = at;
        }
        done()
    }

    /// Like `fastener_place`, but what is not said stays as it is.
    fn sides_arg(&self, a: &Args<'_>, f: &Fastener) -> Result<Vec2, CommandError> {
        let at = self.fastener_place(a, f.pattern)?;
        let x = if a.has("left") || a.has("right") { at.x } else { f.at.x };
        Ok(v2(x, if a.has("up") || a.has("down") { at.y } else { f.at.y }))
    }

    fn fastener_update(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.fasteners_arg(a)?;
        for id in ids {
            let part = self.doc.trims.fastener(id).expect("it was just found").part;
            let style = if a.has("style") { Some(self.style_arg(a, part.style_kind())?) } else { None };
            let f = self.doc.trims.fastener_mut(id).expect("it was just found");
            set!(f.style, style);
            set!(f.angle, a.number("angle", -3600.0, 3600.0)?);
            set!(f.lift, a.number("lift", ranges::LIFT.0, ranges::LIFT.1)?);
            set!(f.bind, a.number("bind", 0.0, 100.0)?.map(|b| b / 100.0));
            set!(f.back, a.flag("back")?);
            set!(f.active, a.flag("active")?);
            set!(f.frozen, a.flag("frozen")?);
        }
        done()
    }

    fn fastener_flip(&mut self, a: &Args<'_>) -> CommandResult {
        for id in self.fasteners_arg(a)? {
            let f = self.doc.trims.fastener_mut(id).expect("it was just found");
            f.back = !f.back;
        }
        done()
    }

    fn fastener_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.fasteners_arg(a)?;
        // What was fastened to them comes loose by itself: see `Trims::settle`.
        self.doc.trims.fasteners.retain(|f| !ids.contains(&f.id));
        Ok(Json::obj().with("removed", ids.len().into()))
    }

    fn loosen(&mut self, ids: &[Id]) -> usize {
        let mut loose = 0;
        for f in self.doc.trims.fasteners.iter_mut() {
            if f.to.is_some_and(|to| ids.contains(&to) || ids.contains(&f.id)) {
                f.to = None;
                loose += 1;
            }
        }
        loose
    }

    fn fastener_convert(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.fasteners_arg(a)?;
        self.loosen(&ids);
        for id in ids {
            let f = self.doc.trims.fastener_mut(id).expect("it was just found");
            let snap = f.part.style_kind() == StyleKind::Snap;
            f.part = f.part.partner();
            (f.lift, f.bind) = (0.0, 0.5);
            if snap {
                // The two halves look at each other.
                f.back = !f.back;
            } else {
                f.style = 0;
            }
        }
        done()
    }

    fn on_table(&self, f: &Fastener) -> Result<Vec2, CommandError> {
        Ok(self.pattern(f.pattern)?.to_table(f.at))
    }

    /// Puts fasteners where a function of their places on the table says.
    fn rearrange(&mut self, ids: &[Id], to: &dyn Fn(&[Vec2]) -> Vec<Vec2>) -> CommandResult {
        let mut places = Vec::new();
        for &id in ids {
            let f = *self.doc.trims.fastener(id).expect("it was just found");
            if f.row.is_some() {
                return Err(refused("it is in a row made along an edge; unlink the row to move one of it"));
            }
            places.push(self.on_table(&f)?);
        }
        for (&id, q) in ids.iter().zip(to(&places)) {
            let f = *self.doc.trims.fastener(id).expect("it was just found");
            let p = self.pattern(f.pattern)?;
            let at = p.from_table(q);
            if !inside(p, at) {
                return Err(refused("one of them would end up outside its piece"));
            }
            self.doc.trims.fastener_mut(id).expect("it was just found").at = at;
        }
        done()
    }

    fn fastener_align(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.fasteners_arg(a)?;
        if ids.len() < 2 {
            return Err(CommandError::bad("at least two are needed to line them up"));
        }
        let side = a.choice("to")?.unwrap_or("left");
        self.rearrange(&ids, &|places| {
            let (lo, hi) = geom::bounds(places);
            let mid = (lo + hi) * 0.5;
            places
                .iter()
                .map(|p| match side {
                    "left" => v2(lo.x, p.y),
                    "center" => v2(mid.x, p.y),
                    "right" => v2(hi.x, p.y),
                    "top" => v2(p.x, hi.y),
                    "middle" => v2(p.x, mid.y),
                    _ => v2(p.x, lo.y),
                })
                .collect()
        })
    }

    fn fastener_distribute(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.fasteners_arg(a)?;
        if ids.len() < 3 {
            return Err(CommandError::bad("at least three are needed to space them evenly"));
        }
        let across = a.choice("axis")?.unwrap_or("vertical") == "horizontal";
        self.rearrange(&ids, &|places| {
            let of = |p: &Vec2| if across { p.x } else { p.y };
            let mut order: Vec<usize> = (0..places.len()).collect();
            order.sort_by(|&i, &j| of(&places[i]).total_cmp(&of(&places[j])));
            let (lo, hi) = (of(&places[order[0]]), of(&places[order[order.len() - 1]]));
            let mut out = places.to_vec();
            for (k, &i) in order.iter().enumerate() {
                let v = lo + (hi - lo) * k as f32 / (order.len() - 1) as f32;
                out[i] = if across { v2(v, places[i].y) } else { v2(places[i].x, v) };
            }
            out
        })
    }

    /// Copies fasteners onto a piece, the first of them at a point and the others round it as they
    /// were, once or several times at an interval down the piece.
    fn fastener_paste(&mut self, a: &Args<'_>) -> CommandResult {
        let (ids, pattern) = (self.fasteners_arg(a)?, a.need_id("pattern")?);
        let at = self.fastener_place(a, pattern)?;
        let mirror = a.flag("mirror")?.unwrap_or(false);
        let count = a.integer("count", 1, 500)?.unwrap_or(1);
        let interval = a.number("interval", -limits::COORD, limits::COORD)?.unwrap_or(80.0);
        let originals: Vec<Fastener> =
            ids.iter().filter_map(|&id| self.doc.trims.fastener(id).copied()).collect();
        let from = originals[0].at;
        let mut made = Vec::new();
        for k in 0..count {
            for f in &originals {
                let away = f.at - from;
                let away = if mirror { v2(-away.x, away.y) } else { away };
                let id = self.doc.new_id();
                let place = at + away - v2(0.0, interval * k as f32);
                // Only where they are is mirrored: each keeps its own angle. Rows and fastenings stay
                // with the originals.
                made.push(self.push_fastener(Fastener {
                    id,
                    pattern,
                    at: place,
                    to: None,
                    row: None,
                    ..*f
                })?);
            }
        }
        Ok(Json::obj().with("fasteners", ids_json(&made)))
    }

    /// The piece that is the mirror image of another, as `pattern.duplicate` makes them, and by how
    /// much they are apart: `-x + dx, y + dy`. A piece that is its own mirror image is its own.
    /// The same stretch of edge on the mirror piece. A mirror image runs the other way round.
    fn mirror_run(&self, r: &Run) -> Result<Run, CommandError> {
        let (to, shift) = self.mirror_piece(r.pattern)?;
        let (p, q) = (self.pattern(r.pattern)?, self.pattern(to)?);
        let image = |edge: Id, share: f32| -> Option<Vec2> {
            let at = cc_core::trims::geom_at(&p.line_of(edge)?, share).0;
            Some(v2(-at.x, at.y) + shift)
        };
        let (Some(a), Some(b)) = (image(r.from, r.from_at), image(r.to, r.to_at)) else {
            return Err(refused("that part of the edge has no image"));
        };
        // The edge and the place on it nearest a point; at a corner, the edge that starts there for a
        // start, the one that ends there for an end.
        let edges = q.all_edges();
        let find = |at: Vec2, start: bool| -> Option<(Id, f32)> {
            let near: Vec<(f32, Id, f32)> = edges
                .iter()
                .map(|(e, line)| {
                    let (d, share) = geom::distance_to_polyline(at, line);
                    (d, *e, share)
                })
                .collect();
            let best = near.iter().map(|x| x.0).fold(f32::INFINITY, f32::min);
            let close = near.into_iter().filter(|x| x.0 <= best + 0.01 && x.0 < 1.0);
            let key = |x: &(f32, Id, f32)| if start { -x.2 } else { x.2 };
            close.max_by(|x, y| key(x).total_cmp(&key(y))).map(|x| (x.1, x.2))
        };
        let (Some((from, from_at)), Some((end, to_at))) = (find(b, true), find(a, false)) else {
            return Err(refused("the mirror piece has no edge there"));
        };
        Ok(Run { pattern: to, from, from_at, to: end, to_at }.tidy(q))
    }

    fn zipper_symmetric(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("zipper")?;
        let z = self.doc.trims.zippers.iter().find(|z| z.id == id).cloned();
        let z = z.ok_or_else(|| CommandError::not_found("zipper", id))?;
        let (one, two) = (self.mirror_run(&z.a)?, self.mirror_run(&z.b)?);
        if [z.a.pattern, z.b.pattern].contains(&one.pattern) && one == z.a {
            return Err(refused("the zipper is on the middle of a piece that is its own mirror image"));
        }
        let copy = self.doc.new_id();
        // Both halves turned round: it still closes from the same end.
        self.doc.trims.zippers.push(Zipper { id: copy, a: one, b: two, reverse: !z.reverse, ..z });
        Ok(Json::obj().with("zipper", copy.into()))
    }

    pub(super) fn mirror_piece(&self, pattern: Id) -> Result<(Id, Vec2), CommandError> {
        let p = self.pattern(pattern)?;
        // A linked mirror image has the same coordinates, turned over.
        if let Some(twin) = self.doc.twins.iter().find(|t| t.mirrored && t.other(pattern).is_some()) {
            return Ok((twin.other(pattern).unwrap_or(pattern), Vec2::ZERO));
        }
        let sorted = |outline: Vec<Vec2>| -> (Vec<Vec2>, Vec2) {
            let (lo, hi) = geom::bounds(&outline);
            let middle = (lo + hi) * 0.5;
            (outline.into_iter().map(|q| q - middle).collect(), middle)
        };
        let (want, middle) = sorted(p.outline().iter().map(|q| v2(-q.x, q.y)).collect());
        let others = self.doc.patterns.iter().filter(|q| q.id != pattern);
        for q in others.chain(std::iter::once(p)) {
            let (have, there) = sorted(q.outline());
            let near = |a: &[Vec2], b: &[Vec2]| a.iter().all(|x| b.iter().any(|y| x.distance(*y) < 0.5));
            if want.len() == have.len() && near(&want, &have) && near(&have, &want) {
                return Ok((q.id, there - middle));
            }
        }
        Err(refused("no piece is the mirror image of that one; make it with a mirrored copy of the piece"))
    }

    fn fastener_symmetric(&mut self, a: &Args<'_>) -> CommandResult {
        let opposite = a.flag("opposite")?.unwrap_or(false);
        let mut made = Vec::new();
        for id in self.fasteners_arg(a)? {
            let f = *self.doc.trims.fastener(id).expect("it was just found");
            let (pattern, by) = self.mirror_piece(f.pattern)?;
            let id = self.doc.new_id();
            let at = v2(-f.at.x, f.at.y) + by;
            let mut copy = Fastener { id, pattern, at, angle: -f.angle, to: None, row: None, ..f };
            copy.bind = 1.0 - f.bind;
            if opposite {
                copy.part = f.part.partner();
                if f.part.style_kind() == StyleKind::Snap {
                    copy.back = !f.back;
                } else {
                    (copy.style, copy.lift, copy.bind) = (0, 0.0, 0.5);
                }
            }
            made.push(self.push_fastener(copy)?);
        }
        Ok(Json::obj().with("fasteners", ids_json(&made)))
    }

    fn fasten(&mut self, a: &Args<'_>) -> CommandResult {
        let mut from = self.fasteners_arg(a)?;
        let mut to = a.ids("to", MAX_TRIMS)?;
        let part = |s: &Session, id: Id| s.doc.trims.fastener(id).map(|f| f.part);
        let Some(first) = to.first().copied() else {
            return Err(CommandError::bad("say what to fasten them to"));
        };
        let (Some(p), Some(q)) = (part(self, from[0]), part(self, first)) else {
            return Err(CommandError::not_found("button, buttonhole or snap", first));
        };
        if q != p.partner() {
            return Err(refused(match p.style_kind() {
                StyleKind::Snap => "a stud is fastened to a socket",
                _ => "a button is fastened to a buttonhole",
            }));
        }
        if to.len() == 1 && from.len() > 1 {
            to = self.series(&from, first)?;
            // The same row seen from its other end: the first of one goes to the first of the other.
            from = self.in_line(&from, &to)?;
        }
        if to.len() != from.len() {
            return Err(refused("there are not as many on one side as on the other"));
        }
        for (&x, &y) in from.iter().zip(&to) {
            if part(self, x) != Some(p) || part(self, y) != Some(q) {
                return Err(refused("they are not all of the kinds that go together"));
            }
            let (lead, other) = if p.leads() { (x, y) } else { (y, x) };
            let t = &self.doc.trims;
            if p.style_kind() == StyleKind::Snap
                && t.fastener(lead).map(|f| f.style) != t.fastener(other).map(|f| f.style)
            {
                return Err(refused("a stud only goes into a socket of its own style"));
            }
            self.loosen(&[x, y]);
            self.doc.trims.fastener_mut(lead).expect("it was just found").to = Some(other);
        }
        Ok(Json::obj().with("fastened", from.len().into()))
    }

    /// As many of a kind as there are in `from`, on the piece of `first` and from it on: the nearest
    /// to it, then the next.
    fn series(&self, from: &[Id], first: Id) -> Result<Vec<Id>, CommandError> {
        let f =
            *self.doc.trims.fastener(first).ok_or_else(|| CommandError::not_found("buttonhole", first))?;
        let mut all: Vec<(f32, Id)> = self
            .doc
            .trims
            .fasteners
            .iter()
            .filter(|o| o.pattern == f.pattern && o.part == f.part && !from.contains(&o.id))
            .map(|o| (o.at.distance(f.at), o.id))
            .collect();
        all.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        if all.len() < from.len() {
            return Err(refused("there are fewer on that piece than were chosen on the other"));
        }
        Ok(all[..from.len()].iter().map(|x| x.1).collect())
    }

    /// The chosen ones in order along their line, starting at the end that answers to the start of `to`.
    fn in_line(&self, from: &[Id], to: &[Id]) -> Result<Vec<Id>, CommandError> {
        let place = |id: &Id| self.on_table(self.doc.trims.fastener(*id).expect("it was just found"));
        let there = place(&to[to.len() - 1])? - place(&to[0])?;
        let mut out: Vec<(f32, Id)> = Vec::new();
        for id in from {
            out.push((place(id)?.dot(there), *id));
        }
        out.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        Ok(out.into_iter().map(|x| x.1).collect())
    }

    fn unfasten(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.fasteners_arg(a)?;
        match self.loosen(&ids) {
            0 => Err(refused("none of them is fastened")),
            n => Ok(Json::obj().with("unfastened", n.into())),
        }
    }

    fn fastener_unlink(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.fasteners_arg(a)?;
        let groups: Vec<Id> =
            ids.iter().filter_map(|&id| self.doc.trims.fastener(id)?.row.map(|r| r.group)).collect();
        if groups.is_empty() {
            return Err(refused("they are not in a row"));
        }
        for f in self.doc.trims.fasteners.iter_mut() {
            f.row = f.row.filter(|r| !groups.contains(&r.group));
        }
        done()
    }

    /// How far the middle of one is from the outline to each side, measured along the pattern's axes.
    fn fastener_measure(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("fastener")?;
        let f = *self
            .doc
            .trims
            .fastener(id)
            .ok_or_else(|| CommandError::not_found("button, buttonhole or snap", id))?;
        let outline = self.pattern(f.pattern)?.outline();
        let to = |d: Vec2| {
            outline
                .iter()
                .zip(outline.iter().cycle().skip(1))
                .filter_map(|(&p, &q)| {
                    let side = q - p;
                    let det = d.cross(side);
                    if det.abs() < 1e-9 {
                        return None;
                    }
                    let (t, u) = ((p - f.at).cross(side) / det, (p - f.at).cross(d) / det);
                    (t >= 0.0 && (0.0..=1.0).contains(&u)).then_some(t)
                })
                .min_by(f32::total_cmp)
                .map_or(Json::Null, Json::f32)
        };
        Ok(Json::obj()
            .with("left", to(v2(-1.0, 0.0)))
            .with("right", to(v2(1.0, 0.0)))
            .with("up", to(v2(0.0, 1.0)))
            .with("down", to(v2(0.0, -1.0))))
    }

    // ---- along the outline --------------------------------------------------------------------

    /// An edge of the outline or of a line inside, from a command's arguments.
    fn any_edge(&self, a: &Args<'_>) -> Result<EdgeRef, CommandError> {
        let edge = EdgeRef { pattern: a.need_id("pattern")?, point: a.need_id("point")? };
        let there = self.pattern(edge.pattern)?.edge_slot(edge.point);
        there.map(|_| edge).ok_or_else(|| CommandError::not_found("point", edge.point))
    }

    /// The part of an outline a command's arguments say: from a place on an edge to a place on it or on
    /// another, or all the way round.
    fn run_arg(&self, a: &Args<'_>) -> Result<Run, CommandError> {
        let edge = self.any_edge(a)?;
        let p = self.pattern(edge.pattern)?;
        let from = a.number("from", 0.0, 1.0)?.unwrap_or(0.0);
        let mut to = a.number("to", 0.0, 1.0)?.unwrap_or(1.0);
        let mut end = a.id("to_point")?.unwrap_or(edge.point);
        if a.flag("around")?.unwrap_or(false) {
            (end, to) = (edge.point, from);
        } else if end == edge.point && a.has("from") && a.has("to") && to < from && !a.has("to_point") {
            return self.checked(Run { pattern: p.id, from: edge.point, from_at: to, to: end, to_at: from });
        }
        self.checked(Run { pattern: p.id, from: edge.point, from_at: from, to: end, to_at: to })
    }

    fn checked(&self, run: Run) -> Result<Run, CommandError> {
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
    fn moved_run(&self, a: &Args<'_>, run: Run) -> Result<Run, CommandError> {
        if !["point", "from", "to_point", "to"].iter().any(|k| a.has(k)) {
            return Ok(run);
        }
        self.checked(Run {
            pattern: run.pattern,
            from: a.id("point")?.unwrap_or(run.from),
            from_at: a.number("from", 0.0, 1.0)?.unwrap_or(run.from_at),
            to: a.id("to_point")?.unwrap_or(run.to),
            to_at: a.number("to", 0.0, 1.0)?.unwrap_or(run.to_at),
        })
    }

    fn room_for(&self, there: usize) -> Result<(), CommandError> {
        if there < MAX_TRIMS {
            Ok(())
        } else {
            Err(refused("the garment already has as many of those as it can hold"))
        }
    }

    fn push_stitch(&mut self, a: &Args<'_>, run: Run) -> Result<Id, CommandError> {
        self.room_for(self.doc.trims.stitches.len())?;
        let style = self.style_arg(a, StyleKind::Stitch)?;
        let id = self.doc.new_id();
        // An end at a corner is brought to the outline; one in the middle of an edge is where it was put.
        let outline = !run.inner(self.pattern(run.pattern)?);
        let extend = [outline && run.from_at == 0.0, outline && run.to_at == 1.0];
        let corner = Corner::Square;
        self.doc.trims.stitches.push(Topstitch {
            id,
            run,
            style,
            lift: 0.0,
            corner,
            extend,
            other_side: false,
        });
        Ok(id)
    }

    fn stitch_add(&mut self, a: &Args<'_>) -> CommandResult {
        let run = self.run_arg(a)?;
        let id = self.push_stitch(a, run)?;
        let length = run.length(self.pattern(run.pattern)?);
        Ok(Json::obj().with("topstitch", id.into()).with("length", length.into()))
    }

    /// Along a seam, on the two pieces it joins.
    fn stitch_add_seam(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("seam")?;
        let seam = self.doc.seam(id).ok_or_else(|| CommandError::not_found("seam", id))?.clone();
        let (x, y) = (a.number("from", 0.0, 1.0)?.unwrap_or(0.0), a.number("to", 0.0, 1.0)?.unwrap_or(1.0));
        let (from, to) = (x.min(y), x.max(y));
        let mut made = Vec::new();
        for (k, (edge, span)) in seam.sides().into_iter().enumerate() {
            // Walking along one side the other is met backwards, unless the seam is flipped.
            let (u, v) = if k == 0 || seam.flip { (from, to) } else { (1.0 - to, 1.0 - from) };
            let at = |t: f32| span[0] + (span[1] - span[0]) * t;
            let run =
                Run { pattern: edge.pattern, from: edge.point, from_at: at(u), to: edge.point, to_at: at(v) };
            let run = self.checked(run)?;
            made.push(self.push_stitch(a, run)?);
        }
        Ok(Json::obj().with("topstitches", ids_json(&made)))
    }

    fn stitches_arg(&self, a: &Args<'_>) -> Result<Vec<Id>, CommandError> {
        let ids = a.ids("topstitches", MAX_TRIMS)?;
        if ids.is_empty() {
            return Err(CommandError::bad("say which topstitches"));
        }
        match ids.iter().find(|&&id| !self.doc.trims.stitches.iter().any(|s| s.id == id)) {
            Some(&id) => Err(CommandError::not_found("topstitch", id)),
            None => Ok(ids),
        }
    }

    fn stitch_update(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.stitches_arg(a)?;
        let style = if a.has("style") { Some(self.style_arg(a, StyleKind::Stitch)?) } else { None };
        for id in ids {
            let i = self.doc.trims.stitches.iter().position(|s| s.id == id).expect("it was just found");
            let run = self.moved_run(a, self.doc.trims.stitches[i].run)?;
            let other_side = a.flag("other_side")?;
            if other_side == Some(true) && !run.inner(self.pattern(run.pattern)?) {
                return Err(refused("along the outline a topstitch is always on the inside"));
            }
            let s = &mut self.doc.trims.stitches[i];
            s.run = run;
            set!(s.other_side, other_side);
            set!(s.style, style);
            set!(s.lift, a.number("lift", ranges::LIFT.0, ranges::LIFT.1)?);
            set!(s.corner, a.choice("corner")?.and_then(Corner::from_key));
            set!(s.extend[0], a.flag("extend_start")?);
            set!(s.extend[1], a.flag("extend_end")?);
        }
        done()
    }

    fn stitch_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let ids = self.stitches_arg(a)?;
        self.doc.trims.stitches.retain(|s| !ids.contains(&s.id));
        Ok(Json::obj().with("removed", ids.len().into()))
    }

    fn stitch_same(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("topstitch")?;
        let all = &self.doc.trims.stitches;
        let like = all.iter().find(|s| s.id == id).ok_or_else(|| CommandError::not_found("topstitch", id))?;
        let same: Vec<Id> = all
            .iter()
            .filter(|s| {
                (s.style, s.lift, s.corner, s.extend, s.other_side)
                    == (like.style, like.lift, like.corner, like.extend, like.other_side)
            })
            .map(|s| s.id)
            .collect();
        Ok(Json::obj().with("topstitches", ids_json(&same)))
    }

    fn fabric_arg(&self, a: &Args<'_>, default: Id) -> Result<Id, CommandError> {
        let id = a.id("fabric")?.unwrap_or(default);
        self.doc.fabric(id).map(|f| f.id).ok_or_else(|| CommandError::not_found("fabric", id))
    }

    fn piping_add(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for(self.doc.trims.pipings.len())?;
        let run = self.run_arg(a)?;
        let p = self.pattern(run.pattern)?;
        let length = run.length(p);
        let fabric = self.fabric_arg(a, p.fabric)?;
        let id = self.doc.new_id();
        let n = self.doc.trims.pipings.len() + 1;
        let name = format!("{} {n}", self.language.name("Piping"));
        let (lo, hi) = ranges::PIPING_WIDTH;
        let width = a.number("width", lo, hi)?.unwrap_or(4.0);
        let item = String::new();
        let piping = Piping {
            id,
            name,
            item,
            run,
            width,
            fabric,
            fineness: 4.0,
            capped: true,
            hidden: false,
            active: true,
            frozen: false,
        };
        self.doc.trims.pipings.push(piping);
        Ok(Json::obj().with("piping", id.into()).with("length", length.into()))
    }

    fn piping_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("piping")?;
        let i = self
            .doc
            .trims
            .pipings
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| CommandError::not_found("piping", id))?;
        let run = self.moved_run(a, self.doc.trims.pipings[i].run)?;
        let fabric = self.fabric_arg(a, self.doc.trims.pipings[i].fabric)?;
        let p = &mut self.doc.trims.pipings[i];
        (p.run, p.fabric) = (run, fabric);
        set!(p.name, a.text("name")?.map(clean_name));
        set!(p.item, line(a, "item")?);
        set!(p.width, a.number("width", ranges::PIPING_WIDTH.0, ranges::PIPING_WIDTH.1)?);
        set!(p.fineness, a.number("fineness", ranges::FINENESS.0, ranges::FINENESS.1)?);
        set!(p.capped, a.flag("capped")?);
        set!(p.hidden, a.flag("hidden")?);
        set!(p.active, a.flag("active")?);
        set!(p.frozen, a.flag("frozen")?);
        done()
    }

    fn piping_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("piping")?;
        let before = self.doc.trims.pipings.len();
        self.doc.trims.pipings.retain(|p| p.id != id);
        if self.doc.trims.pipings.len() == before {
            return Err(CommandError::not_found("piping", id));
        }
        done()
    }

    fn binding_add(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for(self.doc.trims.bindings.len())?;
        let run = self.run_arg(a)?;
        let p = self.pattern(run.pattern)?;
        let length = run.length(p);
        let fabric = self.fabric_arg(a, p.fabric)?;
        let id = self.doc.new_id();
        let n = self.doc.trims.bindings.len() + 1;
        let name = format!("{} {n}", self.language.name("Binding"));
        let width = a.number("width", ranges::BINDING_WIDTH.0, ranges::BINDING_WIDTH.1)?.unwrap_or(8.0);
        let cover = a.choice("cover")?.and_then(Cover::from_key).unwrap_or(Cover::Both);
        let binding = Binding {
            id,
            name,
            run,
            cover,
            width,
            fabric,
            fineness: 5.0,
            stitch: None,
            active: true,
            frozen: false,
            length: 1.0,
            grain: 45.0,
            gap: 0.0,
        };
        self.doc.trims.bindings.push(binding);
        Ok(Json::obj().with("binding", id.into()).with("length", length.into()))
    }

    fn binding_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("binding")?;
        let i = self
            .doc
            .trims
            .bindings
            .iter()
            .position(|b| b.id == id)
            .ok_or_else(|| CommandError::not_found("binding", id))?;
        let run = self.moved_run(a, self.doc.trims.bindings[i].run)?;
        let fabric = self.fabric_arg(a, self.doc.trims.bindings[i].fabric)?;
        let stitch = match (a.flag("topstitch")?, a.has("style")) {
            (Some(false), _) => Some(None),
            (Some(true), _) | (None, true) => Some(Some(self.style_arg(a, StyleKind::Stitch)?)),
            _ => None,
        };
        let (lo, hi) = ranges::STRIP_LENGTH;
        let mut length = a.number("length", lo * 100.0, hi * 100.0)?.map(|percent| percent / 100.0);
        // The same typed as a length: a share of the edge it goes along.
        if let Some(mm) = a.number("length_mm", SHORTEST, limits::COORD)? {
            let edge = self.pattern(run.pattern)?;
            let share = mm / run.length(edge).max(1e-3);
            if !(lo..=hi).contains(&share) {
                return Err(CommandError::refused(format!(
                    "a strip is cut from {:.0} to {:.0} mm for this edge",
                    lo * run.length(edge),
                    hi * run.length(edge)
                )));
            }
            length = Some(share);
        }
        let b = &mut self.doc.trims.bindings[i];
        (b.run, b.fabric) = (run, fabric);
        set!(b.active, a.flag("active")?);
        set!(b.frozen, a.flag("frozen")?);
        set!(b.length, length);
        set!(b.grain, a.number("grain", -90.0, 90.0)?);
        set!(b.gap, a.number("gap", ranges::STRIP_GAP.0, ranges::STRIP_GAP.1)?);
        set!(b.name, a.text("name")?.map(clean_name));
        set!(b.cover, a.choice("cover")?.and_then(Cover::from_key));
        set!(b.width, a.number("width", ranges::BINDING_WIDTH.0, ranges::BINDING_WIDTH.1)?);
        set!(b.fineness, a.number("fineness", ranges::FINENESS.0, ranges::FINENESS.1)?);
        set!(b.stitch, stitch);
        done()
    }

    fn binding_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("binding")?;
        let before = self.doc.trims.bindings.len();
        self.doc.trims.bindings.retain(|b| b.id != id);
        if self.doc.trims.bindings.len() == before {
            return Err(CommandError::not_found("binding", id));
        }
        done()
    }

    fn zipper_add(&mut self, a: &Args<'_>) -> CommandResult {
        self.room_for(self.doc.trims.zippers.len())?;
        let flip = a.flag("flip")?.unwrap_or(false);
        let mut halves = Vec::new();
        for side in ["a", "b"] {
            let of = |name: &str| format!("{name}_{side}");
            let (pattern, point) = (a.need_id(&of("pattern"))?, a.need_id(&of("point"))?);
            let x = a.number(&of("from"), 0.0, 1.0)?.unwrap_or(0.0);
            let y = a.number(&of("to"), 0.0, 1.0)?.unwrap_or(1.0);
            let run = Run { pattern, from: point, from_at: x.min(y), to: point, to_at: x.max(y) };
            halves.push(self.checked(run)?);
        }
        let (mut one, mut two) = (halves[0], halves[1]);
        if one == two || (one.pattern == two.pattern && one.from == two.from) {
            return Err(refused("the two halves go along two different edges"));
        }
        for run in [&one, &two] {
            let edge = EdgeRef { pattern: run.pattern, point: run.from };
            if self.doc.seam_on(edge, [run.from_at, run.to_at]).is_some_and(|s| s.active) {
                return Err(refused("one of the edges is sewn there; unpick it first"));
            }
        }
        // The two sides are always the same length: the longer gives up what is over at its far end.
        let (la, lb) = (one.length(self.pattern(one.pattern)?), two.length(self.pattern(two.pattern)?));
        let length = la.min(lb);
        one.to_at = one.from_at + (one.to_at - one.from_at) * length / la;
        if flip {
            two.to_at = two.from_at + (two.to_at - two.from_at) * length / lb;
        } else {
            two.from_at = two.to_at - (two.to_at - two.from_at) * length / lb;
        }
        let style = self.style_arg(a, StyleKind::Zip)?;
        let id = self.doc.new_id();
        let slider = a.number("slider", 0.0, 1.0)?.unwrap_or(1.0);
        self.doc.trims.zippers.push(Zipper {
            id,
            a: one,
            b: two,
            style,
            flip,
            slider,
            reverse: a.flag("reverse")?.unwrap_or(false),
            other_side: false,
            active: true,
            frozen: false,
            hide: [false; 3],
        });
        Ok(Json::obj().with("zipper", id.into()).with("length", length.into()))
    }

    fn zipper_update(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("zipper")?;
        let i = self
            .doc
            .trims
            .zippers
            .iter()
            .position(|z| z.id == id)
            .ok_or_else(|| CommandError::not_found("zipper", id))?;
        let style = if a.has("style") { Some(self.style_arg(a, StyleKind::Zip)?) } else { None };
        let mut z = self.doc.trims.zippers[i].clone();
        set!(z.style, style);
        set!(z.slider, a.flag("fasten")?.map(|f| if f { 1.0 } else { 0.0 }));
        set!(z.slider, a.number("slider", 0.0, 1.0)?);
        set!(z.reverse, a.flag("reverse")?);
        set!(z.other_side, a.flag("other_side")?);
        set!(z.active, a.flag("active")?);
        set!(z.frozen, a.flag("frozen")?);
        for (k, name) in ["hide_slider", "hide_puller", "hide_stoppers"].into_iter().enumerate() {
            set!(z.hide[k], a.flag(name)?);
        }
        set!(z.flip, a.flag("flip")?);
        // Longer or shorter at one end, both halves alike.
        if let Some(by) = a.number("extend", -limits::COORD, limits::COORD)? {
            // Where it closes from is its start; closing from the other end, that end is.
            let at_end = !matches!(a.choice("at")?, Some("start")) != z.reverse;
            let back = !z.flip;
            for (run, backwards) in [(&mut z.a, false), (&mut z.b, back)] {
                let edge = EdgeRef { pattern: run.pattern, point: run.from };
                if run.from != run.to {
                    return Err(CommandError::refused(
                        "only a zipper along one edge is lengthened at an end",
                    ));
                }
                let d = by / self.doc.edge_length(edge).unwrap_or(1.0);
                // Its end is at the far end of a half walked forwards, at its start for one walked back.
                match at_end != backwards {
                    true => run.to_at += d,
                    false => run.from_at -= d,
                }
                if run.from_at < -1e-4 || run.to_at > 1.0 + 1e-4 || run.to_at - run.from_at < 0.005 {
                    return Err(CommandError::refused("the edge it is on does not go that far"));
                }
                (run.from_at, run.to_at) = (run.from_at.max(0.0), run.to_at.min(1.0));
            }
        }
        if let Some(length) = a.number("length", SHORTEST, limits::COORD)? {
            // From the same start, on both sides, as far as the edges go.
            let back = !z.flip;
            for (run, backwards) in [(&mut z.a, false), (&mut z.b, back)] {
                let edge = EdgeRef { pattern: run.pattern, point: run.from };
                let whole = self.doc.edge_length(edge).unwrap_or(1.0);
                let room = if backwards { run.to_at } else { 1.0 - run.from_at } * whole;
                if length > room + 0.01 {
                    return Err(CommandError::refused(format!(
                        "one of the edges only has {room:.0} mm for it"
                    )));
                }
                if backwards {
                    run.from_at = (run.to_at - length / whole).max(0.0);
                } else {
                    run.to_at = (run.from_at + length / whole).min(1.0);
                }
            }
        }
        self.doc.trims.zippers[i] = z;
        done()
    }

    fn zipper_delete(&mut self, a: &Args<'_>) -> CommandResult {
        let id = a.need_id("zipper")?;
        let before = self.doc.trims.zippers.len();
        self.doc.trims.zippers.retain(|z| z.id != id);
        if self.doc.trims.zippers.len() == before {
            return Err(CommandError::not_found("zipper", id));
        }
        done()
    }

    fn trims_show(&mut self, a: &Args<'_>) -> CommandResult {
        let hide = !a.flag("visible")?.unwrap_or(true);
        let t = &mut self.doc.trims;
        match a.choice("what")?.unwrap_or("buttons") {
            "piping" => t.hide_piping = hide,
            "topstitches-2d" => t.hide_stitches = hide,
            "puckering" => t.hide_puckers = hide,
            _ => t.hide_buttons = hide,
        }
        done()
    }

    /// A piece was made out of others: the buttons that lie within it and what went along edges that
    /// came through whole are on it too. They are copies when the others are kept.
    pub(super) fn carry_trims(
        &mut self,
        from: &[Pattern],
        to: Id,
        whole: &[(EdgeRef, Id)],
        here: &dyn Fn(Vec2) -> bool,
        copy: bool,
    ) -> Result<(), CommandError> {
        let made = self.pattern(to)?.clone();
        for p in from {
            let on: Vec<Fastener> =
                self.doc.trims.fasteners.iter().filter(|f| f.pattern == p.id).copied().collect();
            for f in on.into_iter().filter(|f| here(p.to_table(f.at))) {
                let at = made.from_table(p.to_table(f.at));
                let (angle, row) = (f.angle + p.rotation - made.rotation, None);
                let f = Fastener { pattern: to, at, angle, row, ..f };
                if copy {
                    let id = self.doc.new_id();
                    self.doc.trims.fasteners.push(Fastener { id, to: None, ..f });
                } else if let Some(old) = self.doc.trims.fastener_mut(f.id) {
                    *old = f;
                }
            }
        }
        self.carry_along(whole, to, |t| &mut t.stitches);
        self.carry_along(whole, to, |t| &mut t.pipings);
        self.carry_along(whole, to, |t| &mut t.bindings);
        Ok(())
    }

    fn carry_along<T: Along>(
        &mut self,
        whole: &[(EdgeRef, Id)],
        to: Id,
        list: fn(&mut Trims) -> &mut Vec<T>,
    ) {
        for x in list(&mut self.doc.trims).clone() {
            let run = x.run();
            let now = whole.iter().find(|(e, _)| e.pattern == run.pattern && e.point == run.from);
            let Some(&(_, point)) = now.filter(|_| run.from == run.to) else { continue };
            let mut x = x;
            let id = self.doc.new_id();
            x.put_on(id, Run { pattern: to, from: point, to: point, ..run });
            list(&mut self.doc.trims).push(x);
        }
    }

    // ---- linked pieces ------------------------------------------------------------------------

    /// The run that answers to another on its piece's twin, and whether it runs the other way there.
    fn run_image(&self, twin: &Twin, r: &Run) -> Option<(Run, bool)> {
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

    /// Topstitches, piping and binding put on a piece, changed or taken off are so on its twins. What
    /// closes a garment is not the same on its two sides, so buttons and zippers are left to
    /// `fastener.duplicate-symmetric`.
    pub(super) fn follow_trims(&mut self, before: &Document) {
        for twin in self.doc.twins.clone() {
            self.follow_along(&twin, &before.trims.stitches, |t| &mut t.stitches);
            self.follow_along(&twin, &before.trims.pipings, |t| &mut t.pipings);
            self.follow_along(&twin, &before.trims.bindings, |t| &mut t.bindings);
        }
    }

    fn follow_along<T: Along>(&mut self, twin: &Twin, was: &[T], list: fn(&mut Trims) -> &mut Vec<T>) {
        let is = list(&mut self.doc.trims).clone();
        // Only what the edit did, and not what following it does to the other piece.
        let touched = |id: Id| is.iter().find(|x| x.id() == id) != was.iter().find(|x| x.id() == id);
        let on = |x: &T| [twin.a, twin.b].contains(&x.run().pattern);
        let image = |s: &Session, x: &T| {
            let (run, turned) = s.run_image(twin, &x.run())?;
            let mut x = x.clone();
            x.put_on(x.id(), run);
            x.mirrored(twin.mirrored, turned);
            Some(x)
        };
        let key =
            |r: Run| (r.pattern, r.from, r.to, [r.from_at, r.to_at].map(|v| (v * 1000.0).round() as i32));
        for old in was.iter().filter(|x| on(x) && !is.iter().any(|y| y.id() == x.id())) {
            if let Some(gone) = image(self, old) {
                list(&mut self.doc.trims).retain(|y| touched(y.id()) || key(y.run()) != key(gone.run()));
            }
        }
        for new in is.iter().filter(|x| on(x) && touched(x.id())) {
            let Some(like) = image(self, new) else { continue };
            // Where it was, its image was too; or there is one already where it is now.
            let old = was.iter().find(|x| x.id() == new.id()).and_then(|x| image(self, x));
            let place = key(old.map_or(like.run(), |x| x.run()));
            let there = |y: &T, at| y.id() != new.id() && key(y.run()) == at;
            let all = list(&mut self.doc.trims);
            if let Some(y) = all.iter_mut().find(|y| there(y, place)) {
                if !touched(y.id()) {
                    let id = y.id();
                    *y = like;
                    y.put_on(id, y.run());
                }
            } else if all.len() < MAX_TRIMS && !all.iter().any(|y| there(y, key(like.run()))) {
                let id = self.doc.new_id();
                let mut made = like;
                made.put_on(id, made.run());
                list(&mut self.doc.trims).push(made);
            }
        }
    }

    /// What is under a ray in the fitting room: the place on the cloth, the edge near it, and the
    /// button, buttonhole or snap there.
    fn trims_pick(&mut self, a: &Args<'_>) -> CommandResult {
        let (origin, direction) = ray(a)?;
        self.ensure_cloth()?;
        self.trim_parts(false);
        let cloth = self.cloth.as_ref().expect("the cloth was just built");
        let Some((pattern, at, hit)) = trims::touch(cloth, origin, direction) else {
            return Ok(Json::obj().with("hit", false.into()));
        };
        let mut out = Json::obj()
            .with("hit", true.into())
            .with("pattern", pattern.into())
            .with("x", at.x.into())
            .with("y", at.y.into())
            .with("at", Json::Arr(vec![Json::f32(hit.x), Json::f32(hit.y), Json::f32(hit.z)]));
        // The nearest fastener within its own size, or a fingertip if it is small.
        let spots = self.trim_plan.as_ref().map_or(Vec::new(), |p| p.fastener_spots(cloth));
        let t = &self.doc.trims;
        let near = spots
            .into_iter()
            .filter_map(|(id, p)| {
                let f = t.fastener(id)?;
                let reach = match f.part {
                    Part::Button => t.button_style(f.style).width,
                    Part::Hole => t.hole_style(f.style).size,
                    _ => t.snap_style(f.style).width,
                };
                let d = p.distance(hit);
                (d < (reach * 0.6).max(8.0)).then_some((d, id))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, id)) = near {
            out.set("fastener", id.into());
        }
        // The zipper whose half goes by here: how far up it, and how far (mm) that is from its slider.
        let mut zip: Option<(f32, Json)> = None;
        for z in &self.doc.trims.zippers {
            for (run, back) in [(&z.a, false), (&z.b, !z.flip)] {
                if run.pattern != pattern {
                    continue;
                }
                let p = self.pattern(pattern)?;
                let (off, share) = geom::distance_to_polyline(at, &run.line(p));
                let share = if back != z.reverse { 1.0 - share } else { share };
                if off < 25.0 && zip.as_ref().is_none_or(|b| off < b.0) {
                    let away = (share - z.slider).abs() * run.length(p);
                    let found = Json::obj().with("id", z.id.into()).with("share", share.into());
                    zip = Some((off, found.with("away", away.into())));
                }
            }
        }
        if let Some((_, found)) = zip {
            out.set("zipper", found);
        }
        let p = self.pattern(pattern)?;
        let edge = p
            .all_edges()
            .into_iter()
            .map(|(point, line)| (geom::distance_to_polyline(at, &line), point))
            .min_by(|x, y| x.0 .0.total_cmp(&y.0 .0));
        if let Some(((d, share), point)) = edge {
            out.set(
                "edge",
                Json::obj().with("point", point.into()).with("at", share.into()).with("off", d.into()),
            );
        }
        Ok(out)
    }
}

mod glue;
mod lacing;
mod pucker;
mod volume;

#[cfg(test)]
mod tests {
    use super::*;
    use cc_core::math::Vec3;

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

    fn all_of(j: &Json, key: &str) -> Vec<Id> {
        j.get(key).and_then(Json::as_array).unwrap().iter().map(|v| v.as_u32().unwrap()).collect()
    }

    /// Two rectangles of 200 by 300 facing the viewer, the second to the right, lapping over the first
    /// by 30 mm and nearer the viewer. Their edges, from the bottom, go right, up, left and down.
    fn fronts() -> (Session, Vec<(Id, Vec<Id>)>) {
        let mut s = Session::new();
        s.body_cell = 30.0;
        run(&mut s, "sim.settings", r#"{"particle_distance":20,"gravity":0}"#);
        let mut out = Vec::new();
        for k in 0..2 {
            run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":300}"#);
            let p = s.doc().patterns.last().unwrap();
            let (id, points) = (p.id, p.points.iter().map(|q| q.id).collect());
            let (x, z) = (170 * k, 700 + 15 * k);
            run(&mut s, "pattern.place", &format!(r#"{{"pattern":{id},"x":{x},"y":1100,"z":{z}}}"#));
            out.push((id, points));
        }
        (s, out)
    }

    fn at(s: &Session, id: Id) -> Vec2 {
        s.doc().trims.fastener(id).unwrap().at
    }

    /// The box round what is drawn of a trim.
    fn seen(s: &mut Session, kind: &str, id: Id) -> Option<(Vec3, Vec3)> {
        let parts = s.trim_parts(true);
        let mut points =
            parts.iter().filter(|p| p.kind == kind && p.id == id).flat_map(|p| &p.surface.positions);
        let first = *points.next()?;
        Some(points.fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p))))
    }

    /// Where a point of a piece is in the room, between the points of the mesh.
    fn exact(s: &Session, pattern: Id, p: Vec2) -> Vec3 {
        let cloth = s.cloth().unwrap();
        let piece = cloth.pieces.iter().find(|x| x.pattern == pattern).unwrap();
        let positions = cloth.positions_mm();
        let range = piece.first_triangle as usize..(piece.first_triangle + piece.triangle_count) as usize;
        for t in &cloth.triangles[range] {
            let [a, b, c] = t.map(|i| cloth.flat[i as usize]);
            let area = (b - a).cross(c - a);
            let w = [(b - p).cross(c - p) / area, (c - p).cross(a - p) / area, (a - p).cross(b - p) / area];
            if w.iter().all(|w| *w >= -1e-4) {
                return (0..3).fold(Vec3::ZERO, |sum, k| sum + positions[t[k] as usize] * w[k]);
            }
        }
        panic!("the point is not on the piece");
    }

    #[test]
    fn a_button_goes_where_it_is_told_and_is_drawn_there() {
        let (mut s, t) = fronts();
        let p = t[0].0;
        let b =
            id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":20,"y":-30}}"#)), "fastener");
        assert_eq!(at(&s, b), v2(20.0, -30.0));
        // Measured from the sides: 15 from the right, 40 from the top.
        let c = id_of(
            &run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"right":15,"up":40}}"#)),
            "fastener",
        );
        assert_eq!(at(&s, c), v2(85.0, 110.0));
        assert!(fails(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":120}}"#)).contains("outside"));
        fails(&mut s, "button.add", &format!(r#"{{"pattern":{p},"style":77}}"#));
        fails(&mut s, "button.add", r#"{"pattern":999}"#);
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let (lo, hi) = seen(&mut s, "button", b).unwrap();
        // 15 mm wide, lying on the cloth, its middle at the point.
        let place = exact(&s, p, v2(20.0, -30.0));
        assert!((hi.x - lo.x - 15.0).abs() < 0.3 && (hi.y - lo.y - 15.0).abs() < 0.3, "{lo:?} {hi:?}");
        let middle = (lo + hi) * 0.5;
        assert!((middle.x - place.x).abs() < 0.5 && (middle.y - place.y).abs() < 0.5);
        assert!(lo.z > place.z && lo.z < place.z + 1.0 && hi.z > place.z + 3.0, "{lo:?} {hi:?} {place:?}");
        // On the other side of the cloth it is behind it.
        run(&mut s, "fastener.flip", &format!(r#"{{"fasteners":[{b}]}}"#));
        assert!(seen(&mut s, "button", b).unwrap().1.z < place.z);
        run(&mut s, "trims.show", r#"{"what":"buttons","visible":false}"#);
        assert!(seen(&mut s, "button", b).is_none());
        run(&mut s, "edit.undo", "{}");
        // The cloth moves and the button goes with it.
        run(&mut s, "sim.settings", r#"{"gravity":9.81}"#);
        let before = seen(&mut s, "button", b).unwrap().0.y;
        run(&mut s, "sim.step", r#"{"frames":30}"#);
        let now = seen(&mut s, "button", b).unwrap().0.y;
        assert!(now < before - 100.0, "{before} {now}");
        let place = exact(&s, p, v2(20.0, -30.0));
        let (lo, hi) = seen(&mut s, "button", b).unwrap();
        assert!(((lo + hi) * 0.5).distance(place) < 4.0);
    }

    #[test]
    fn a_style_is_shared_and_edited_once() {
        let (mut s, t) = fronts();
        let p = t[0].0;
        let style = id_of(&run(&mut s, "trim-style.add", r#"{"kind":"button"}"#), "style");
        assert_eq!(s.doc().trims.button_style(style).name, "Button 1");
        let a = id_of(
            &run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":-40,"style":{style}}}"#)),
            "fastener",
        );
        let b = id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":40}}"#)), "fastener");
        run(&mut s, "fastener.update", &format!(r#"{{"fasteners":[{b}],"style":{style}}}"#));
        run(
            &mut s,
            "button-style.update",
            &format!(
                r##"{{"style":{style},"ligne":40,"thickness":5,"holes":2,"shape":"rimmed","color":"#804020","thread_color":"#ffffff","weight":2,"item":"B-7"}}"##
            ),
        );
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        for id in [a, b] {
            let (lo, hi) = seen(&mut s, "button", id).unwrap();
            assert!((hi.x - lo.x - 25.4).abs() < 0.4, "40 lignes are an inch: {}", hi.x - lo.x);
        }
        let colors: Vec<_> = s.trim_parts(true).iter().filter(|x| x.id == a).map(|x| x.color).collect();
        assert_eq!(colors, [color_from_hex("#804020").unwrap(), [1.0; 3]]);
        run(&mut s, "button-style.update", &format!(r#"{{"style":{style},"same_thread":true}}"#));
        assert!(s.doc().trims.button_style(style).thread_color.is_none());
        fails(&mut s, "button-style.update", &format!(r#"{{"style":{style},"holes":3}}"#));
        // In use it cannot go; a copy can, and the default one never does.
        assert!(fails(&mut s, "trim-style.delete", &format!(r#"{{"kind":"button","style":{style}}}"#))
            .contains("in use (2"));
        assert!(fails(&mut s, "trim-style.delete", r#"{"kind":"button"}"#).contains("default"));
        let copy = id_of(
            &run(&mut s, "trim-style.copy", &format!(r#"{{"kind":"button","style":{style}}}"#)),
            "style",
        );
        assert_eq!(s.doc().trims.button_style(copy).width, s.doc().trims.button_style(style).width);
        let removed = run(&mut s, "trim-style.delete", r#"{"kind":"button","unused":true}"#);
        assert_eq!(id_of(&removed, "removed"), 1);
        run(&mut s, "trim-style.reset", &format!(r#"{{"kind":"button","style":{style}}}"#));
        assert_eq!(s.doc().trims.button_style(style), &ButtonStyle::new(style, "Button 1"));
        let new = run(&mut s, "trim-style.assign-new", &format!(r#"{{"kind":"button","items":[{a}]}}"#));
        assert_eq!(s.doc().trims.fastener(a).unwrap().style, id_of(&new, "style"));
        run(&mut s, "trim-style.assign", &format!(r#"{{"kind":"button","style":0,"items":[{a},{b}]}}"#));
        assert_eq!(s.doc().trims.uses(StyleKind::Button, 0), 2);
        fails(&mut s, "trim-style.assign", &format!(r#"{{"kind":"topstitch","style":0,"items":[{a}]}}"#));
    }

    #[test]
    fn a_style_travels_in_a_file_of_its_own() {
        let mut s = Session::new();
        for (kind, edit) in [
            ("button", r#"{"width":22,"thread":"square"}"#),
            ("buttonhole", r#"{"size":25,"shape":"keyhole"}"#),
            ("snap", r#"{"width":9}"#),
            ("topstitch", r#"{"preset":"zigzag"}"#),
            ("zipper", r#"{"teeth":"metal","gauge":8}"#),
        ] {
            run(&mut s, &format!("{kind}-style.update"), edit);
            let file = run(&mut s, "trim-style.save", &format!(r#"{{"kind":"{kind}"}}"#));
            let text = file.get("text").and_then(Json::as_str).unwrap().to_string();
            let mut other = Session::new();
            let args = |text: &str, kind: &str| {
                Json::obj().with("kind", Json::str(kind)).with("text", Json::str(text)).to_compact()
            };
            let id = id_of(&run(&mut other, "trim-style.open", &args(&text, kind)), "style");
            let kind_ = StyleKind::from_key(kind).unwrap();
            assert_eq!(other.doc().trims.style_ids(kind_), [0, id]);
            let wrong = if kind == "button" { "snap" } else { "button" };
            assert!(fails(&mut other, "trim-style.open", &args(&text, wrong)).contains("holds a"));
            fails(&mut other, "trim-style.open", &args("{}", kind));
            fails(
                &mut other,
                "trim-style.open",
                &args(&text.replace("\"schema\": 1", "\"schema\": 9"), kind),
            );
            // In place of the default one, it is the same as where it came from.
            let into = Json::parse(&args(&text, kind)).unwrap().with("style", 0u32.into()).to_compact();
            run(&mut other, "trim-style.open", &into);
            let (a, b) = (s.doc().trims.to_json(), other.doc().trims.to_json());
            let key = format!("{kind}Styles");
            let first = |j: &Json| j.get(&key).and_then(Json::as_array).unwrap()[0].clone();
            assert_eq!(first(&a), first(&b));
        }
        let text = r#"{"format":"looma-trim-style","schema":1,"kind":"button","style":{"width":1e9}}"#;
        let args = Json::obj().with("kind", Json::str("button")).with("text", Json::str(text));
        assert!(fails(&mut s, "trim-style.open", &args.to_compact()).contains("style.width"));
    }

    #[test]
    fn rows_follow_their_edge_until_they_are_unlinked() {
        let (mut s, t) = fronts();
        let (p, right) = (t[0].0, t[0].1[1]);
        let row = run(
            &mut s,
            "fastener.add-row",
            &format!(r#"{{"pattern":{p},"point":{right},"count":5,"start":20,"end":40,"inset":12}}"#),
        );
        let ids = all_of(&row, "fasteners");
        let ys: Vec<f32> = ids.iter().map(|&i| at(&s, i).y).collect();
        assert!(ids.iter().all(|&i| (at(&s, i).x - 88.0).abs() < 0.01));
        let wanted = [-130.0, -70.0, -10.0, 50.0, 110.0];
        assert!(ys.iter().zip(wanted).all(|(y, w)| (y - w).abs() < 0.05), "{ys:?}");
        // At an interval, from the other end.
        let from_top = run(
            &mut s,
            "fastener.add-row",
            &format!(
                r#"{{"pattern":{p},"point":{right},"part":"buttonhole","type":"start","count":2,"start":10,"interval":50,"reverse":true}}"#
            ),
        );
        let holes = all_of(&from_top, "fasteners");
        assert!((at(&s, holes[0]).y - 140.0).abs() < 0.05 && (at(&s, holes[1]).y - 90.0).abs() < 0.05);
        fails(
            &mut s,
            "fastener.add-row",
            &format!(r#"{{"pattern":{p},"point":{right},"type":"start","count":5,"interval":100}}"#),
        );
        // One of a row stays in it; the edge moves and the row goes along; cut in two it stays put.
        let move_one = format!(r#"{{"fasteners":[{}],"dx":-5}}"#, ids[0]);
        assert!(fails(&mut s, "fastener.move", &move_one).contains("unlink"));
        let top = t[0].1[2];
        run(&mut s, "points.move", &format!(r#"{{"pattern":{p},"points":[{right},{top}],"dx":30,"dy":0}}"#));
        assert!((at(&s, ids[2]).x - 118.0).abs() < 0.01);
        let before: Vec<Vec2> = ids.iter().map(|&i| at(&s, i)).collect();
        run(&mut s, "point.add", &format!(r#"{{"pattern":{p},"point":{right},"at":0.4}}"#));
        for (&i, b) in ids.iter().zip(&before) {
            assert!(at(&s, i).distance(*b) < 0.1);
        }
        run(&mut s, "fastener.unlink", &format!(r#"{{"fasteners":[{}]}}"#, ids[3]));
        assert!(ids.iter().all(|&i| s.doc().trims.fastener(i).unwrap().row.is_none()));
        assert!(s.doc().trims.fastener(holes[0]).unwrap().row.is_some(), "the other row is another");
        run(&mut s, "fastener.move", &move_one);
        assert!((at(&s, ids[0]).x - 113.0).abs() < 0.1);
        fails(&mut s, "fastener.unlink", &format!(r#"{{"fasteners":[{}]}}"#, ids[0]));
    }

    #[test]
    fn several_are_moved_lined_up_spaced_and_copied() {
        let (mut s, t) = fronts();
        let p = t[0].0;
        let mut ids = Vec::new();
        for (x, y) in [(-50, 100), (-20, 60), (10, -80)] {
            let add = run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":{x},"y":{y}}}"#));
            ids.push(id_of(&add, "fastener"));
        }
        let list = format!("[{},{},{}]", ids[0], ids[1], ids[2]);
        run(&mut s, "fastener.move", &format!(r#"{{"fasteners":{list},"dx":5,"dy":-10}}"#));
        assert_eq!(at(&s, ids[2]), v2(15.0, -90.0));
        run(&mut s, "fastener.move", &format!(r#"{{"fasteners":[{}],"left":60}}"#, ids[0]));
        assert_eq!(at(&s, ids[0]), v2(-40.0, 90.0));
        assert!(
            fails(&mut s, "fastener.move", &format!(r#"{{"fasteners":{list},"dx":90}}"#)).contains("outside")
        );
        run(&mut s, "fastener.align", &format!(r#"{{"fasteners":{list},"to":"left"}}"#));
        assert!(ids.iter().all(|&i| (at(&s, i).x + 40.0).abs() < 1e-3));
        run(&mut s, "fastener.distribute", &format!(r#"{{"fasteners":{list}}}"#));
        assert!((at(&s, ids[1]).y - 0.0).abs() < 1e-3, "{:?}", at(&s, ids[1]));
        fails(&mut s, "fastener.align", &format!(r#"{{"fasteners":[{}]}}"#, ids[0]));
        fails(&mut s, "fastener.distribute", &format!(r#"{{"fasteners":[{},{}]}}"#, ids[0], ids[1]));
        // Copied to the other piece, mirrored, with their own turn.
        run(&mut s, "fastener.update", &format!(r#"{{"fasteners":[{}],"angle":30}}"#, ids[0]));
        run(&mut s, "fastener.move", &format!(r#"{{"fasteners":[{}],"dx":12}}"#, ids[1]));
        let q = t[1].0;
        let copy = run(
            &mut s,
            "fastener.paste",
            &format!(
                r#"{{"fasteners":[{},{}],"pattern":{q},"x":50,"y":100,"mirror":true,"count":2,"interval":20}}"#,
                ids[0], ids[1]
            ),
        );
        let made = all_of(&copy, "fasteners");
        let places: Vec<Vec2> = made.iter().map(|&i| at(&s, i)).collect();
        assert_eq!(places, [v2(50.0, 100.0), v2(38.0, 10.0), v2(50.0, 80.0), v2(38.0, -10.0)]);
        assert_eq!(s.doc().trims.fastener(made[0]).unwrap().angle, 30.0);
        fails(
            &mut s,
            "fastener.paste",
            &format!(r#"{{"fasteners":[{}],"pattern":{q},"x":50,"y":-100,"count":9}}"#, ids[0]),
        );
        let d = run(&mut s, "fastener.measure", &format!(r#"{{"fastener":{}}}"#, made[0]));
        let of = |k: &str| d.get(k).and_then(Json::as_f32).unwrap();
        let got = [of("left"), of("right"), of("up"), of("down")];
        assert!(got.iter().zip([150.0, 50.0, 50.0, 250.0]).all(|(a, b)| (a - b).abs() < 0.01), "{got:?}");
        run(&mut s, "fastener.delete", &format!(r#"{{"fasteners":[{},{}]}}"#, made[0], made[1]));
        assert_eq!(s.doc().trims.fasteners.len(), 5);
        fails(&mut s, "fastener.delete", &format!(r#"{{"fasteners":[{}]}}"#, made[0]));
    }

    #[test]
    fn they_are_copied_to_the_mirror_piece_and_turned_into_each_other() {
        let (mut s, t) = fronts();
        let p = t[0].0;
        // A piece with a slanted side, so that its mirror image is another.
        run(&mut s, "point.move", &format!(r#"{{"pattern":{p},"point":{},"x":60}}"#, t[0].1[2]));
        let b = id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":30,"y":20}}"#)), "fastener");
        let symmetric = format!(r#"{{"fasteners":[{b}],"opposite":true}}"#);
        assert!(fails(&mut s, "fastener.duplicate-symmetric", &symmetric).contains("mirror image"));
        let copy = id_of(
            &run(&mut s, "pattern.duplicate", &format!(r#"{{"pattern":{p},"mirror":true}}"#)),
            "pattern",
        );
        // The copy of the piece has a copy of the button, mirrored with it.
        let twin = *s.doc().trims.fasteners.iter().find(|f| f.pattern == copy).unwrap();
        assert_eq!(twin.at, v2(-30.0, 20.0));
        run(&mut s, "fastener.delete", &format!(r#"{{"fasteners":[{}]}}"#, twin.id));
        let made = all_of(&run(&mut s, "fastener.duplicate-symmetric", &symmetric), "fasteners");
        let hole = *s.doc().trims.fastener(made[0]).unwrap();
        assert_eq!((hole.pattern, hole.part), (copy, Part::Hole));
        assert!(hole.at.distance(v2(-30.0, 20.0)) < 1e-3);
        run(&mut s, "fastener.fasten", &format!(r#"{{"fasteners":[{b}],"to":[{}]}}"#, hole.id));
        run(&mut s, "fastener.convert", &format!(r#"{{"fasteners":[{}]}}"#, hole.id));
        assert_eq!(s.doc().trims.fastener(hole.id).unwrap().part, Part::Button);
        assert!(s.doc().trims.fastener(b).unwrap().to.is_none(), "it was fastened to what is no more");
        // Flipping a piece on its place mirrors what is on it.
        run(&mut s, "pattern.flip", &format!(r#"{{"pattern":{p},"axis":"horizontal"}}"#));
        assert_eq!(at(&s, b), v2(-30.0, 20.0));
        run(&mut s, "pattern.scale", &format!(r#"{{"pattern":{p},"fx":2}}"#));
        assert_eq!(at(&s, b), v2(-60.0, 20.0));
        run(&mut s, "pattern.delete", &format!(r#"{{"pattern":{p}}}"#));
        assert!(s.doc().trims.fastener(b).is_none());
    }

    #[test]
    fn a_fastened_button_is_held_at_its_buttonhole() {
        for solver in ["looma", "repackshot"] {
            let (mut s, t) = fronts();
            run(&mut s, "sim.settings", &format!(r#"{{"solver":"{solver}"}}"#));
            // With Looma's own simulator the piece with the buttonholes is also on a layer of its own.
            run(
                &mut s,
                "pattern.set-layer",
                &format!(r#"{{"pattern":{},"layer":{}}}"#, t[1].0, i32::from(solver == "looma")),
            );
            // Both hang by their top corners, as from a rail.
            run(&mut s, "sim.settings", r#"{"gravity":9.81}"#);
            for (piece, _) in &t {
                for x in [-100, 100] {
                    run(&mut s, "pin.add", &format!(r#"{{"pattern":{piece},"x":{x},"y":150}}"#));
                }
            }
            let mut row = |piece: usize, edge: usize, part: &str| {
                let (p, e) = (t[piece].0, t[piece].1[edge]);
                let args = format!(
                    r#"{{"pattern":{p},"point":{e},"part":"{part}","count":3,"start":43,"inset":15}}"#
                );
                all_of(&run(&mut s, "fastener.add-row", &args), "fasteners")
            };
            let buttons = row(0, 1, "button");
            let holes = row(1, 3, "buttonhole");
            assert!(fails(
                &mut s,
                "fastener.fasten",
                &format!(r#"{{"fasteners":[{}],"to":[{}]}}"#, buttons[0], buttons[1])
            )
            .contains("buttonhole"));
            run(&mut s, "sim.step", r#"{"frames":1}"#);
            // All three to the row that starts at the lowest buttonhole, which is the last one made:
            // the left edge runs downwards.
            let fasten = format!(
                r#"{{"fasteners":[{},{},{}],"to":[{}]}}"#,
                buttons[0], buttons[1], buttons[2], holes[2]
            );
            run(&mut s, "fastener.fasten", &fasten);
            assert!(s.cloth().is_some_and(|c| c.time > 0.0), "fastening leaves the cloth where it hangs");
            let pairs: Vec<(Id, Id)> = s.doc().trims.fastenings().map(|(f, to)| (f.id, to.id)).collect();
            assert_eq!(pairs, [(buttons[0], holes[2]), (buttons[1], holes[1]), (buttons[2], holes[0])]);
            let apart = |s: &Session| -> Vec<f32> {
                let t = &s.doc().trims;
                t.fastenings()
                    .map(|(f, to)| exact(s, f.pattern, f.at).distance(exact(s, to.pattern, t.hold_point(to))))
                    .collect()
            };
            // Pulled apart sideways first.
            run(&mut s, "sim.step", r#"{"frames":200}"#);
            let d = apart(&s);
            assert!(d.iter().all(|d| *d < 4.0), "{solver}: {d:?}");
            // It is drawn on the outside of the piece with the buttonhole.
            let place = exact(&s, t[1].0, at(&s, holes[1]));
            let (lo, hi) = seen(&mut s, "button", buttons[1]).unwrap();
            assert!(((lo + hi) * 0.5).distance(place) < 5.0);
            // Moved, a pair stays a pair; the buttonhole holds it at another place of its slit.
            run(&mut s, "fastener.unlink", &format!(r#"{{"fasteners":[{},{}]}}"#, buttons[0], holes[0]));
            let to = format!(r#"{{"fasteners":[{},{}],"dy":10}}"#, buttons[1], holes[1]);
            run(&mut s, "fastener.move", &to);
            run(&mut s, "fastener.update", &format!(r#"{{"fasteners":[{}],"bind":80}}"#, holes[1]));
            run(&mut s, "sim.step", r#"{"frames":120}"#);
            let d = apart(&s);
            assert!(d.len() == 3 && d.iter().all(|d| *d < 4.0), "{solver}: {d:?}");
            // Off, or undone, it lets go.
            run(&mut s, "fastener.update", &format!(r#"{{"fasteners":[{}],"active":false}}"#, buttons[1]));
            assert_eq!(s.doc().trims.fastenings().count(), 2);
            run(&mut s, "fastener.unfasten", &format!(r#"{{"fasteners":[{},{}]}}"#, holes[0], buttons[0]));
            assert_eq!(s.doc().trims.fastenings().count(), 0);
            fails(&mut s, "fastener.unfasten", &format!(r#"{{"fasteners":[{}]}}"#, holes[0]));
        }
    }

    #[test]
    fn a_linked_buttonhole_grows_with_its_button() {
        let (mut s, t) = fronts();
        let b = id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{}}}"#, t[0].0)), "fastener");
        let h = id_of(&run(&mut s, "buttonhole.add", &format!(r#"{{"pattern":{}}}"#, t[1].0)), "fastener");
        run(&mut s, "button-style.update", r#"{"link":true,"width":18}"#);
        assert_eq!(s.doc().trims.hole_style(0).size, 17.0, "not fastened yet");
        run(&mut s, "fastener.fasten", &format!(r#"{{"fasteners":[{h}],"to":[{b}]}}"#));
        run(&mut s, "button-style.update", r#"{"width":21}"#);
        assert_eq!(s.doc().trims.hole_style(0).size, 20.0);
        run(
            &mut s,
            "buttonhole-style.update",
            r##"{"size":24,"band":3,"shape":"rounded","color":"#112233"}"##,
        );
        run(&mut s, "fastener.unfasten", &format!(r#"{{"fasteners":[{b}]}}"#));
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let (lo, hi) = seen(&mut s, "buttonhole", h).unwrap();
        // Rounded: the slit and the stitching round both its ends.
        assert!((hi.x - lo.x - 30.0).abs() < 1.0 && (hi.y - lo.y - 6.0).abs() < 1.0, "{lo:?} {hi:?}");
        run(&mut s, "fastener.update", &format!(r#"{{"fasteners":[{h}],"angle":90,"lift":2}}"#));
        let (lo, hi) = seen(&mut s, "buttonhole", h).unwrap();
        assert!((hi.y - lo.y - 30.0).abs() < 1.0, "{lo:?} {hi:?}");
    }

    #[test]
    fn buttons_weigh_on_the_cloth() {
        let low = |grams: f32| {
            let mut s = Session::new();
            s.body_cell = 30.0;
            run(&mut s, "avatar.set", r#"{"visible":false}"#);
            run(&mut s, "sim.settings", r#"{"particle_distance":20}"#);
            run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":200}"#);
            let p = s.doc().patterns[0].id;
            run(&mut s, "pattern.place", &format!(r#"{{"pattern":{p},"y":1200,"z":800}}"#));
            for x in [-100, 100] {
                run(&mut s, "pin.add", &format!(r#"{{"pattern":{p},"x":{x},"y":100}}"#));
            }
            run(&mut s, "button-style.update", &format!(r#"{{"weight":{grams}}}"#));
            run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":0,"y":80}}"#));
            run(&mut s, "sim.step", r#"{"frames":240}"#);
            exact(&s, p, v2(0.0, 80.0)).y
        };
        // Between two pins a heavy one draws the cloth down more; it does not tear it.
        let (light, heavy) = (low(0.0), low(20.0));
        assert!(heavy < light - 2.0 && heavy > light - 60.0, "{light} {heavy}");
    }

    #[test]
    fn snaps_go_stud_to_socket_of_one_style() {
        let (mut s, t) = fronts();
        let stud =
            id_of(&run(&mut s, "snap.add", &format!(r#"{{"pattern":{},"x":85}}"#, t[0].0)), "fastener");
        let socket = id_of(
            &run(&mut s, "snap.add", &format!(r#"{{"pattern":{},"part":"socket","x":-85}}"#, t[1].0)),
            "fastener",
        );
        assert!(s.doc().trims.fastener(socket).unwrap().back, "a socket looks at the piece below");
        let other = id_of(&run(&mut s, "trim-style.add", r#"{"kind":"snap"}"#), "style");
        run(&mut s, "fastener.update", &format!(r#"{{"fasteners":[{stud}],"style":{other}}}"#));
        let fasten = format!(r#"{{"fasteners":[{socket}],"to":[{stud}]}}"#);
        assert!(fails(&mut s, "fastener.fasten", &fasten).contains("own style"));
        run(&mut s, "fastener.update", &format!(r#"{{"fasteners":[{stud}],"style":0}}"#));
        run(&mut s, "fastener.fasten", &fasten);
        run(&mut s, "snap-style.update", r##"{"width":14,"spacing":1,"color":"#887766","weight":1.5}"##);
        run(&mut s, "sim.step", r#"{"frames":200}"#);
        let d = exact(&s, t[0].0, v2(85.0, 0.0)).distance(exact(&s, t[1].0, v2(-85.0, 0.0)));
        assert!(d < 7.0, "{d}");
        let (lo, hi) = seen(&mut s, "snap", socket).unwrap();
        assert!((hi - lo).length() > 14.0);
        run(&mut s, "fastener.convert", &format!(r#"{{"fasteners":[{stud}]}}"#));
        let f = *s.doc().trims.fastener(stud).unwrap();
        assert!(f.part == Part::Socket && f.back && s.doc().trims.fastenings().count() == 0);
    }

    #[test]
    fn topstitches_have_their_length_rows_and_distance() {
        let (mut s, t) = fronts();
        let (p, e) = (t[0].0, t[0].1.clone());
        let add = run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, e[0]));
        let id = id_of(&add, "topstitch");
        assert_eq!(add.get("length").and_then(Json::as_f32), Some(200.0));
        run(
            &mut s,
            "topstitch-style.update",
            r##"{"spi":8,"space":1,"rows":2,"gap":4,"offset":10,"thread":40,"thread_unit":"tex","color":"#aa5500","face":"front"}"##,
        );
        let style = s.doc().trims.stitch_style(0).clone();
        assert!((style.length + style.space - 25.4 / 8.0).abs() < 1e-3, "8 stitches to the inch");
        assert!((style.thread - 0.248).abs() < 0.01, "{}", style.thread);
        assert_eq!(style.preset_key(), None);
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let (lo, hi) = seen(&mut s, "topstitch", id).unwrap();
        // The piece is from 950 up: rows at 960 and 964.
        assert!((lo.y - 960.0).abs() < 0.3 && (hi.y - 964.0).abs() < 0.3, "{lo:?} {hi:?}");
        assert!(lo.x < -99.0 && hi.x > 99.0 && lo.z > 699.9, "{lo:?} {hi:?}");
        // 200 mm take 63 stitches of 3.175 to a row.
        let one = |s: &mut Session| {
            s.trim_parts(true).iter().filter(|x| x.id == id).map(|x| x.surface.triangles.len()).sum::<usize>()
        };
        let all = one(&mut s);
        run(&mut s, "topstitch-style.update", r#"{"rows":1}"#);
        assert_eq!(one(&mut s) * 2, all);
        assert_eq!(one(&mut s) % 63, 0);
        run(&mut s, "topstitch-style.update", r#"{"face":"both"}"#);
        assert_eq!(one(&mut s), all);
        assert!(s.trim_parts(false).iter().all(|x| x.kind != "topstitch"), "left out of a moving garment");
        for preset in cc_core::trims::STITCH_PRESETS {
            run(&mut s, "topstitch-style.update", &format!(r#"{{"preset":"{preset}"}}"#));
            assert_eq!(s.doc().trims.stitch_style(0).preset_key(), Some(*preset));
            assert!(one(&mut s) > 0, "{preset}");
        }
        fails(&mut s, "topstitch-style.update", r#"{"length":2,"space":-2}"#);
        fails(&mut s, "topstitch-style.update", r#"{"thread":100000,"thread_unit":"tex"}"#);
        // It is in the exports and in the engine's own picture.
        let obj = run(&mut s, "export.obj", "{}");
        assert!(obj.get("text").and_then(Json::as_str).unwrap().contains(&format!("g topstitch_{id}")));
        let repack = run(&mut s, "export.repackshot", r#"{"avatar":false}"#);
        let text = repack.get("text").and_then(Json::as_str).unwrap().to_string();
        assert!(text.contains(&format!("topstitch {id}")));
        let mesh = crate::repackshot::read(text.as_bytes()).unwrap();
        assert!(mesh.triangles.len() > s.cloth().unwrap().triangles.len() + 100);
        run(
            &mut s,
            "topstitch-style.update",
            r##"{"preset":"single","thread":5,"width":9,"color":"#ff0000"}"##,
        );
        let with = s.snapshot("front", 600, 600, false);
        run(&mut s, "topstitch.delete", &format!(r#"{{"topstitches":[{id}]}}"#));
        assert_ne!(with, s.snapshot("front", 600, 600, false));
        fails(&mut s, "topstitch.delete", &format!(r#"{{"topstitches":[{id}]}}"#));
    }

    #[test]
    fn topstitches_go_along_parts_corners_and_seams() {
        let (mut s, t) = fronts();
        let (p, e) = (t[0].0, t[0].1.clone());
        let part = run(
            &mut s,
            "topstitch.add",
            &format!(r#"{{"pattern":{p},"point":{},"from":0.25,"to":0.75}}"#, e[0]),
        );
        assert_eq!(part.get("length").and_then(Json::as_f32), Some(100.0));
        let part = id_of(&part, "topstitch");
        // From the middle of the bottom to the middle of the right side, and all the way round.
        let corner = run(
            &mut s,
            "topstitch.add",
            &format!(r#"{{"pattern":{p},"point":{},"from":0.5,"to_point":{},"to":0.5}}"#, e[0], e[1]),
        );
        assert_eq!(corner.get("length").and_then(Json::as_f32), Some(250.0));
        let round =
            run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{p},"point":{},"around":true}}"#, e[2]));
        assert_eq!(round.get("length").and_then(Json::as_f32), Some(1000.0));
        fails(
            &mut s,
            "topstitch.add",
            &format!(r#"{{"pattern":{p},"point":{},"from":0.5,"to":0.501}}"#, e[0]),
        );
        run(
            &mut s,
            "topstitch.update",
            &format!(
                r#"{{"topstitches":[{part}],"from":0,"to":1,"corner":"curved","lift":1,"extend_start":false,"extend_end":false}}"#
            ),
        );
        assert_eq!(s.doc().trims.stitches[0].run, Run::edge(p, e[0]));
        // Cut under a stitch, the edge keeps it whole; the stitch that was round is still round.
        let new = id_of(
            &run(&mut s, "point.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.3}}"#, e[0])),
            "point",
        );
        let piece = s.doc().pattern(p).unwrap();
        let lengths: Vec<f32> = s.doc().trims.stitches.iter().map(|x| x.run.length(piece)).collect();
        assert!((lengths[0] - 200.0).abs() < 0.1 && (lengths[1] - 250.0).abs() < 0.1, "{lengths:?}");
        assert!((lengths[2] - 1000.0).abs() < 0.1, "{lengths:?}");
        assert_eq!(s.doc().trims.stitches[0].run.to, new);
        // A seam: both sides of the same stretch, each from its own end.
        let sew = format!(
            r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{},"point_b":{}}}"#,
            e[1], t[1].0, t[1].1[3]
        );
        let seam = id_of(&run(&mut s, "seam.add", &sew), "seam");
        let two = run(&mut s, "topstitch.add-seam", &format!(r#"{{"seam":{seam},"from":0.1,"to":0.5}}"#));
        let two = all_of(&two, "topstitches");
        let runs: Vec<Run> =
            two.iter().map(|i| s.doc().trims.stitches.iter().find(|x| x.id == *i).unwrap().run).collect();
        assert_eq!((runs[0].from_at, runs[0].to_at), (0.1, 0.5));
        assert!((runs[1].from_at - 0.5).abs() < 1e-6 && (runs[1].to_at - 0.9).abs() < 1e-6);
        let same = run(&mut s, "topstitch.same", &format!(r#"{{"topstitch":{}}}"#, two[0]));
        assert_eq!(
            all_of(&same, "topstitches"),
            [id_of(&corner, "topstitch"), two[0], two[1]],
            "those that start and end away from the corners"
        );
        // The corner a run starts at is removed: the run goes with it.
        run(&mut s, "seam.delete", &format!(r#"{{"seam":{seam}}}"#));
        run(&mut s, "point.delete", &format!(r#"{{"pattern":{p},"point":{}}}"#, e[2]));
        assert_eq!(s.doc().trims.stitches.len(), 4);
        // Flipped, a stitch is on the same cloth as before.
        let before = s.doc().trims.stitches[1].run.length(s.doc().pattern(p).unwrap());
        run(&mut s, "pattern.flip", &format!(r#"{{"pattern":{p},"axis":"horizontal"}}"#));
        let after = s.doc().trims.stitches[1].run.length(s.doc().pattern(p).unwrap());
        assert!((before - after).abs() < 0.1, "{before} {after}");
    }

    #[test]
    fn piping_and_binding_have_their_size_and_their_fabric() {
        let (mut s, t) = fronts();
        let (p, e) = (t[0].0, t[0].1.clone());
        let red = id_of(&run(&mut s, "fabric.add", r##"{"preset":"satin"}"##), "fabric");
        run(&mut s, "fabric.update", &format!(r##"{{"fabric":{red},"color":"#cc2222"}}"##));
        let add = run(
            &mut s,
            "piping.add",
            &format!(r#"{{"pattern":{p},"point":{},"width":6,"fabric":{red}}}"#, e[2]),
        );
        let cord = id_of(&add, "piping");
        assert_eq!(add.get("length").and_then(Json::as_f32), Some(200.0));
        // Not cloth: drawn along its edge, as these measure it.
        run(&mut s, "piping.update", &format!(r#"{{"piping":{cord},"active":false}}"#));
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        let (lo, hi) = seen(&mut s, "piping", cord).unwrap();
        // Along the top (y 1250): as thick as it is wide, half of it beyond the edge and a little more.
        assert!((hi.y - lo.y - 6.0).abs() < 0.4 && (hi.z - lo.z - 6.0).abs() < 0.4, "{lo:?} {hi:?}");
        assert!((hi.y - 1254.5).abs() < 0.4 && (hi.x - lo.x - 200.0).abs() < 0.5, "{lo:?} {hi:?}");
        let cloth = s.trim_parts(true).iter().find(|x| x.kind == "piping").unwrap().color;
        assert_eq!(cloth, color_from_hex("#cc2222").unwrap());
        let points = |s: &mut Session, id: Id| {
            s.trim_parts(true).iter().filter(|x| x.id == id).map(|x| x.surface.positions.len()).sum::<usize>()
        };
        let (fine, capped) = (points(&mut s, cord), points(&mut s, cord));
        run(&mut s, "piping.update", &format!(r#"{{"piping":{cord},"capped":false}}"#));
        assert!(points(&mut s, cord) < capped);
        run(
            &mut s,
            "piping.update",
            &format!(r#"{{"piping":{cord},"fineness":20,"name":"Cord","item":"P1","from":0.5}}"#),
        );
        assert!(points(&mut s, cord) < fine / 4);
        let (lo, hi) = seen(&mut s, "piping", cord).unwrap();
        assert!((hi.x - lo.x - 100.0).abs() < 0.5);
        run(&mut s, "piping.update", &format!(r#"{{"piping":{cord},"hidden":true}}"#));
        assert!(seen(&mut s, "piping", cord).is_none());
        run(&mut s, "piping.show-all", "{}");
        assert!(seen(&mut s, "piping", cord).is_some());
        run(&mut s, "trims.show", r#"{"what":"piping","visible":false}"#);
        assert!(seen(&mut s, "piping", cord).is_none());

        let add = format!(r#"{{"pattern":{p},"point":{},"width":12,"cover":"over"}}"#, e[0]);
        let b = id_of(&run(&mut s, "binding.add", &add), "binding");
        run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"active":false}}"#));
        let (lo, hi) = seen(&mut s, "binding", b).unwrap();
        // Along the bottom (y 950), 12 mm up, on the outside only.
        assert!((hi.y - 962.0).abs() < 0.2 && lo.y < 950.0 && lo.y > 948.0, "{lo:?} {hi:?}");
        assert!(lo.z > 699.0, "{lo:?}");
        run(
            &mut s,
            "binding.update",
            &format!(r#"{{"binding":{b},"cover":"both","width":8,"fineness":10}}"#),
        );
        let (lo, hi) = seen(&mut s, "binding", b).unwrap();
        assert!(lo.z < 699.8 && hi.z > 700.2 && (hi.y - 958.0).abs() < 0.2, "{lo:?} {hi:?}");
        let bare = points(&mut s, b);
        run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"topstitch":true,"fabric":{red}}}"#));
        assert!(points(&mut s, b) > bare);
        assert!(fails(&mut s, "trim-style.delete", r#"{"kind":"topstitch"}"#).contains("default"));
        // The fabric goes: what was made of it is made of another.
        run(&mut s, "fabric.delete", &format!(r#"{{"fabric":{red}}}"#));
        assert_eq!(s.doc().trims.bindings[0].fabric, s.doc().fabrics[0].id);
        fails(&mut s, "binding.add", &format!(r#"{{"pattern":{p},"point":{},"fabric":{red}}}"#, e[0]));
        run(&mut s, "binding.delete", &format!(r#"{{"binding":{b}}}"#));
        run(&mut s, "piping.delete", &format!(r#"{{"piping":{cord}}}"#));
        fails(&mut s, "piping.delete", &format!(r#"{{"piping":{cord}}}"#));
        fails(&mut s, "binding.delete", &format!(r#"{{"binding":{b}}}"#));
        assert!(!trims::any(s.doc()));
    }

    #[test]
    fn a_zipper_closes_up_to_its_slider() {
        let (mut s, t) = fronts();
        let (p, q) = (t[0].0, t[1].0);
        run(&mut s, "pattern.place", &format!(r#"{{"pattern":{q},"x":230}}"#));
        let halves =
            format!(r#""pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}"#, t[0].1[1], t[1].1[3]);
        let add = run(&mut s, "zipper.add", &format!(r#"{{{halves},"to_a":0.8,"slider":0.5}}"#));
        let z = id_of(&add, "zipper");
        // The longer half gives way: both are 240 mm, from the bottom up.
        assert_eq!(add.get("length").and_then(Json::as_f32).unwrap().round(), 240.0);
        let zip = s.doc().trims.zippers[0].clone();
        assert!((zip.b.length(s.doc().pattern(q).unwrap()) - 240.0).abs() < 0.1);
        assert!((zip.b.from_at - 0.2).abs() < 1e-3 && zip.b.to_at == 1.0, "{:?}", zip.b);
        run(&mut s, "sim.step", r#"{"frames":300}"#);
        // How far apart the two edges are, so far up from the bottom.
        let gap = |s: &Session, up: f32| {
            exact(s, p, v2(99.99, up - 150.0)).distance(exact(s, q, v2(-99.99, up - 150.0)))
        };
        let g = [gap(&s, 5.0), gap(&s, 60.0), gap(&s, 110.0), gap(&s, 235.0)];
        assert!(g[..3].iter().all(|d| *d < 6.5), "closed below the slider: {g:?}");
        assert!(g[3] > 10.0, "open above it: {g:?}");
        let (lo, hi) = seen(&mut s, "zipper", z).unwrap();
        assert!((hi - lo).length() > 180.0, "{lo:?} {hi:?}");
        run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"fasten":true}}"#));
        run(&mut s, "sim.step", r#"{"frames":200}"#);
        assert!(gap(&s, 235.0) < 6.5, "{}", gap(&s, 235.0));
        // From the other end, half of it: now the bottom may open.
        run(
            &mut s,
            "zipper.update",
            &format!(r#"{{"zipper":{z},"reverse":true,"slider":0.4,"other_side":true}}"#),
        );
        let flat = trims::lines_json(s.doc());
        let line = flat.as_array().unwrap()[0].get("lines").and_then(Json::as_array).unwrap()[0].clone();
        assert!(line.as_array().unwrap()[1].as_f32().unwrap() > 80.0, "its line starts where it closes from");
        run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"length":100}}"#));
        assert!((s.doc().trims.zippers[0].a.length(s.doc().pattern(p).unwrap()) - 100.0).abs() < 0.1);
        fails(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"length":400}}"#));
        run(
            &mut s,
            "zipper-style.update",
            r##"{"teeth":"metal","gauge":8,"tape":18,"slider_size":1.2,"puller_size":1.5,"stopper_size":0.8,"color":"#998844","supplier":"Z"}"##,
        );
        for teeth in ["nylon", "plastic", "metal"] {
            run(&mut s, "zipper-style.update", &format!(r#"{{"teeth":"{teeth}"}}"#));
            assert!(seen(&mut s, "zipper", z).is_some());
        }
        run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"active":false,"flip":true}}"#));
        assert!(fails(
            &mut s,
            "zipper.add",
            &format!(r#"{{"pattern_a":{p},"point_a":{0},"pattern_b":{p},"point_b":{0}}}"#, t[0].1[0])
        )
        .contains("two different"));
        let sew =
            format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, t[0].1[0], t[1].1[0]);
        run(&mut s, "seam.add", &sew);
        let on_seam =
            format!(r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}}}"#, t[0].1[0], t[1].1[1]);
        assert!(fails(&mut s, "zipper.add", &on_seam).contains("sewn"));
        run(&mut s, "zipper.delete", &format!(r#"{{"zipper":{z}}}"#));
        fails(&mut s, "zipper.delete", &format!(r#"{{"zipper":{z}}}"#));
    }

    #[test]
    fn a_ray_finds_the_place_the_edge_and_the_button() {
        let (mut s, t) = fronts();
        let p = t[0].0;
        let b =
            id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":-50,"y":40}}"#)), "fastener");
        let pick = |s: &mut Session, x: f32, y: f32| {
            run(s, "trims.pick", &format!(r#"{{"ox":{x},"oy":{y},"oz":2000,"dx":0,"dy":0,"dz":-1}}"#))
        };
        let hit = pick(&mut s, -47.0, 1142.0);
        assert_eq!((id_of(&hit, "pattern"), id_of(&hit, "fastener")), (p, b));
        // Between the points of the mesh, not at the nearest.
        let hit = pick(&mut s, 13.3, 957.7);
        let at = |k: &str| hit.get(k).and_then(Json::as_f32).unwrap();
        assert!((at("x") - 13.3).abs() < 0.05 && (at("y") + 142.3).abs() < 0.05, "{} {}", at("x"), at("y"));
        assert!(hit.get("fastener").is_none());
        let edge = hit.get("edge").unwrap();
        assert_eq!(id_of(edge, "point"), t[0].1[0]);
        assert!((edge.get("at").and_then(Json::as_f32).unwrap() - 0.5665).abs() < 1e-3);
        let halves = format!(
            r#"{{"pattern_a":{p},"point_a":{},"pattern_b":{},"point_b":{},"slider":0.5}}"#,
            t[0].1[1], t[1].0, t[1].1[3]
        );
        run(&mut s, "zipper.add", &halves);
        // Beside the right edge of the second piece there is none; 100 mm up the first's there is.
        assert!(pick(&mut s, 260.0, 1050.0).get("zipper").is_none());
        let zip = pick(&mut s, 80.0, 1050.0).get("zipper").cloned().expect("the cloth there is the second's");
        let of = |k: &str| zip.get(k).and_then(Json::as_f32).unwrap();
        assert!((of("share") - 1.0 / 3.0).abs() < 0.01 && (of("away") - 50.0).abs() < 2.0, "{zip:?}");
        assert_eq!(pick(&mut s, 900.0, 100.0).get("hit").and_then(Json::as_bool), Some(false));
    }

    #[test]
    fn merging_two_pieces_keeps_what_is_on_the_second() {
        let (mut s, t) = fronts();
        let (p, q) = (t[0].0, t[1].0);
        let b = id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{q},"x":20,"y":30}}"#)), "fastener");
        run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{q},"point":{}}}"#, t[1].1[1]));
        run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{q},"point":{}}}"#, t[1].1[3]));
        let merge =
            format!(r#"{{"pattern":{p},"point":{},"to_pattern":{q},"to_point":{}}}"#, t[0].1[1], t[1].1[3]);
        run(&mut s, "pattern.merge", &merge);
        let f = *s.doc().trims.fastener(b).unwrap();
        // The second piece's left edge is now at x = 100 of the first.
        assert!(f.pattern == p && f.at.distance(v2(220.0, 30.0)) < 0.01, "{f:?}");
        assert_eq!(s.doc().trims.stitches.len(), 1, "what ran along the joint went with it");
        assert_eq!(s.doc().trims.stitches[0].run.pattern, p);
    }

    #[test]
    fn trims_go_along_lines_inside_and_survive_the_cut() {
        let (mut s, t) = fronts();
        let (p, e) = (t[0].0, t[0].1.clone());
        // From the bottom to the top, 20 mm right of the middle.
        let line = run(&mut s, "line.add", &format!(r#"{{"pattern":{p},"points":[[20,-150],[20,150]]}}"#));
        let line = id_of(&line, "line");
        let edge = s.doc().pattern(p).unwrap().inner[0].points[0].id;
        let add = run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{p},"point":{edge}}}"#));
        let stitch = id_of(&add, "topstitch");
        assert_eq!(add.get("length").and_then(Json::as_f32), Some(300.0));
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        // It runs up: its left is towards the middle of the piece. The other side is the right.
        assert!((seen(&mut s, "topstitch", stitch).unwrap().0.x - 15.0).abs() < 0.3);
        let other = format!(r#"{{"topstitches":[{stitch}],"other_side":true}}"#);
        run(&mut s, "topstitch.update", &other);
        assert!((seen(&mut s, "topstitch", stitch).unwrap().0.x - 25.0).abs() < 0.3);
        let hem = id_of(
            &run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, e[0])),
            "topstitch",
        );
        assert!(fails(
            &mut s,
            "topstitch.update",
            &format!(r#"{{"topstitches":[{hem}],"other_side":true}}"#)
        )
        .contains("inside"));
        let row = format!(r#"{{"pattern":{p},"point":{edge},"count":3,"start":50,"inset":-10}}"#);
        assert!(s.execute("fastener.add-row", &Json::parse(&row).unwrap()).is_err(), "only inwards");
        let row = all_of(&run(&mut s, "fastener.add-row", &row.replace("-10", "10")), "fasteners");
        assert!((at(&s, row[0]).x - 10.0).abs() < 1e-3);
        // Mirrored, all of it is on the same cloth as before.
        run(&mut s, "pattern.flip", &format!(r#"{{"pattern":{p},"axis":"horizontal"}}"#));
        assert!((at(&s, row[0]).x + 10.0).abs() < 1e-3);
        run(&mut s, "sim.step", r#"{"frames":1}"#);
        assert!((seen(&mut s, "topstitch", stitch).unwrap().0.x + 25.3).abs() < 0.6);
        run(&mut s, "edit.undo", "{}");
        // A stitch all round, a button on each side, and the piece cut along the line.
        run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{p},"point":{},"around":true}}"#, e[0]));
        let left = id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":-60}}"#)), "fastener");
        let right = id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":60}}"#)), "fastener");
        let cut = run(&mut s, "line.cut", &format!(r#"{{"line":{line}}}"#));
        let other = id_of(&cut, "other");
        let on = |id: Id| s.doc().trims.fastener(id).unwrap().pattern;
        assert_ne!(on(left), on(right));
        assert!([p, other].contains(&on(left)) && [p, other].contains(&on(right)));
        // What went along the outline goes along what is left of it: 200 of the hem, 1000 all round.
        let length = |run: &Run| run.length(s.doc().pattern(run.pattern).unwrap());
        let cut_edge = 300.0;
        let total: f32 = s.doc().trims.stitches.iter().map(|x| length(&x.run)).sum();
        assert!((total - 200.0 - 1000.0 - cut_edge).abs() < 0.5, "{total}");
        assert!(s.doc().trims.stitches.len() >= 5);
    }

    #[test]
    fn stitches_piping_and_binding_follow_a_linked_piece() {
        let (mut s, t) = fronts();
        let (p, e) = (t[0].0, t[0].1.clone());
        run(&mut s, "point.move", &format!(r#"{{"pattern":{p},"point":{},"x":60}}"#, e[2]));
        let twin = id_of(&run(&mut s, "pattern.clone-linked", &format!(r#"{{"pattern":{p}}}"#)), "pattern");
        // Part of the slanted side, from below: on the mirror image that side runs downwards.
        let add = format!(r#"{{"pattern":{p},"point":{},"from":0.1,"to":0.4}}"#, e[1]);
        let stitch = id_of(&run(&mut s, "topstitch.add", &add), "topstitch");
        let on_twin = |s: &Session| s.doc().trims.stitches.iter().find(|x| x.run.pattern == twin).cloned();
        let image = on_twin(&s).expect("the twin has it too");
        let middle = |s: &Session, r: &Run| {
            let line = r.line(s.doc().pattern(r.pattern).unwrap());
            geom::point_at(&line, 0.5)
        };
        let own = s.doc().trims.stitches.iter().find(|x| x.id == stitch).unwrap().run;
        let (a, b) = (middle(&s, &own), middle(&s, &image.run));
        assert!(a.distance(v2(-b.x, b.y)) < 0.05, "{a:?} {b:?}");
        // Changed on the twin, the first follows; one step takes both back.
        run(
            &mut s,
            "topstitch.update",
            &format!(r#"{{"topstitches":[{}],"corner":"curved","lift":2}}"#, image.id),
        );
        assert!(s.doc().trims.stitches.iter().all(|x| x.lift == 2.0 && x.corner == Corner::Curved));
        run(&mut s, "edit.undo", "{}");
        assert!(s.doc().trims.stitches.iter().all(|x| x.lift == 0.0));
        run(&mut s, "topstitch.update", &format!(r#"{{"topstitches":[{stitch}],"to":0.9}}"#));
        assert_eq!(s.doc().trims.stitches.len(), 2);
        assert!((on_twin(&s).unwrap().run.from_at - 0.1).abs() < 1e-3, "{:?}", on_twin(&s));
        run(&mut s, "piping.add", &format!(r#"{{"pattern":{p},"point":{},"width":7}}"#, e[0]));
        let first = s.doc().pattern(twin).unwrap().points[0].id;
        run(&mut s, "binding.add", &format!(r#"{{"pattern":{twin},"point":{first}}}"#));
        let pipings = &s.doc().trims.pipings;
        assert!(pipings.len() == 2 && pipings.iter().all(|x| x.width == 7.0));
        assert_eq!(s.doc().trims.bindings.len(), 2);
        // An edge of one is cut: the other's is too, and the stitches are as long as before.
        run(&mut s, "point.add", &format!(r#"{{"pattern":{p},"point":{},"at":0.5}}"#, e[1]));
        let length = |s: &Session, x: &Topstitch| x.run.length(s.doc().pattern(x.run.pattern).unwrap());
        let l: Vec<f32> = s.doc().trims.stitches.iter().map(|x| length(&s, x)).collect();
        assert!(l.len() == 2 && (l[0] - l[1]).abs() < 0.1, "{l:?}");
        run(&mut s, "topstitch.delete", &format!(r#"{{"topstitches":[{stitch}]}}"#));
        assert!(s.doc().trims.stitches.is_empty());
        // Buttons are not the same on the two sides of a garment: they are copied when asked.
        let b = id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":30}}"#)), "fastener");
        assert_eq!(s.doc().trims.fasteners.len(), 1);
        let copy = format!(r#"{{"fasteners":[{b}],"opposite":true}}"#);
        let hole = all_of(&run(&mut s, "fastener.duplicate-symmetric", &copy), "fasteners")[0];
        assert_eq!((s.doc().trims.fastener(hole).unwrap().pattern, at(&s, hole)), (twin, v2(-30.0, 0.0)));
        run(&mut s, "pattern.unlink", &format!(r#"{{"pattern":{p}}}"#));
        run(&mut s, "topstitch.add", &add);
        assert_eq!(s.doc().trims.stitches.len(), 1);
    }

    #[test]
    fn pieces_made_out_of_others_keep_what_is_on_them() {
        let (mut s, t) = fronts();
        let (p, q) = (t[0].0, t[1].0);
        // The second lies over the right half of the first on the table.
        run(&mut s, "pattern.move", &format!(r#"{{"pattern":{p},"x":0,"y":0}}"#));
        run(&mut s, "pattern.move", &format!(r#"{{"pattern":{q},"x":100,"y":0}}"#));
        let a =
            id_of(&run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":-60,"y":20}}"#)), "fastener");
        let b =
            id_of(&run(&mut s, "buttonhole.add", &format!(r#"{{"pattern":{q},"x":60,"y":20}}"#)), "fastener");
        run(&mut s, "fastener.fasten", &format!(r#"{{"fasteners":[{a}],"to":[{b}]}}"#));
        // The left edge of the first comes through whole.
        run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, t[0].1[3]));
        let joined = run(
            &mut s,
            "pattern.combine",
            &format!(r#"{{"patterns":[{p},{q}],"how":"union","keep":false}}"#),
        );
        let one = all_of(&joined, "patterns")[0];
        assert_eq!(s.doc().patterns.len(), 1);
        let piece = s.doc().pattern(one).unwrap();
        let place = |id: Id| piece.to_table(at(&s, id));
        assert!(place(a).distance(v2(-60.0, 20.0)) < 0.01 && place(b).distance(v2(160.0, 20.0)) < 0.01);
        assert_eq!(s.doc().trims.fastenings().count(), 1);
        assert_eq!(s.doc().trims.stitches.len(), 1);
        assert!((s.doc().trims.stitches[0].run.length(piece) - 300.0).abs() < 0.1);
    }

    #[test]
    fn damaged_trims_are_refused_with_their_place() {
        let (mut s, t) = fronts();
        run(&mut s, "button.add", &format!(r#"{{"pattern":{}}}"#, t[0].0));
        run(&mut s, "buttonhole.add", &format!(r#"{{"pattern":{}}}"#, t[0].0));
        run(&mut s, "topstitch.add", &format!(r#"{{"pattern":{},"point":{}}}"#, t[0].0, t[0].1[0]));
        run(&mut s, "piping.add", &format!(r#"{{"pattern":{},"point":{}}}"#, t[0].0, t[0].1[0]));
        let ids: Vec<Id> = s.doc().trims.fasteners.iter().map(|f| f.id).collect();
        run(&mut s, "fastener.fasten", &format!(r#"{{"fasteners":[{}],"to":[{}]}}"#, ids[0], ids[1]));
        let good = s.project_text();
        let broken = |from: &str, to: &str| {
            let text = good.replacen(from, to, 1);
            assert_ne!(text, good, "{from} is not in the file");
            cc_core::project::read(&text).expect_err(&format!("{to} was read")).to_string()
        };
        assert!(broken("\"lift\": 0", "\"lift\": 1e9").contains("garment.trims.fasteners[0].lift"));
        assert!(broken("\"part\": \"button\"", "\"part\": \"spoon\"").contains("fasteners[0].part"));
        assert!(broken("\"rows\": 1", "\"rows\": 999").contains("topstitchStyles[0].rows"));
        let to = format!("\"fastenedTo\": {}", ids[1]);
        assert!(broken(&to, &format!("\"fastenedTo\": {}", ids[0])).contains("fastenedTo"));
        assert!(broken("\"toAt\": 1", "\"toAt\": 7").contains("topstitches[0].run.toAt"));
        assert!(broken("\"capped\": true", "\"capped\": 3").contains("pipings[0].capped"));
        assert!(broken("\"shape\": \"flat\"", "\"shape\": \"round\"").contains("buttonStyles[0].shape"));
        let twice = format!("\"id\": {}", ids[1]);
        assert!(broken(&twice, &format!("\"id\": {}", ids[0])).contains("garment"));
        // A file from before there were trims reads as one without any.
        let old = Session::new().project_text();
        let start = old.find("\"trims\"").unwrap();
        let json = Json::parse(&old).unwrap();
        assert!(start > 0 && json.get("garment").is_some());
    }

    /// A square let fall, with a button in it: how far that point falls, in millimetres, with each
    /// simulator, when the button is frozen from the start, from half way, or not at all.
    #[test]
    fn the_cloth_under_a_frozen_button_stays_where_it_is() {
        for solver in ["looma", "repackshot"] {
            let fall = |when: Option<u32>| {
                let mut s = Session::new();
                s.body_cell = 30.0;
                run(&mut s, "avatar.set", r#"{"visible":false}"#);
                run(&mut s, "sim.settings", &format!(r#"{{"particle_distance":20,"solver":"{solver}"}}"#));
                run(&mut s, "pattern.add-rectangle", r#"{"width":200,"height":200}"#);
                let p = s.doc().patterns[0].id;
                run(&mut s, "pattern.place", &format!(r#"{{"pattern":{p},"y":1200,"z":800}}"#));
                let b = id_of(
                    &run(&mut s, "button.add", &format!(r#"{{"pattern":{p},"x":0,"y":-80}}"#)),
                    "fastener",
                );
                let freeze = format!(r#"{{"fasteners":[{b}],"frozen":true}}"#);
                if when == Some(0) {
                    run(&mut s, "fastener.update", &freeze);
                }
                run(&mut s, "sim.step", r#"{"frames":60}"#);
                let half = exact(&s, p, v2(0.0, -80.0));
                if when == Some(60) {
                    run(&mut s, "fastener.update", &freeze);
                }
                run(&mut s, "sim.step", r#"{"frames":120}"#);
                let end = exact(&s, p, v2(0.0, -80.0));
                (1120.0 - end.y, half.distance(end))
            };
            let (free, still, later) = (fall(None), fall(Some(0)), fall(Some(60)));
            assert!(
                free.0 > 50.0,
                "{solver}: a button that is not frozen goes down with the cloth: {free:?}"
            );
            assert!(still.0.abs() < 0.5, "{solver}: frozen from the start it stays: {still:?}");
            assert!(later.1 < 0.5 && later.0 > 1.0, "{solver}: frozen half way, it stays there: {later:?}");
        }
    }

    #[test]
    fn a_frozen_zipper_holds_its_edges_and_its_hardware_can_be_hidden() {
        let (mut s, t) = fronts();
        let (p, q) = (t[0].0, t[1].0);
        run(&mut s, "sim.settings", r#"{"gravity":9.8}"#);
        run(&mut s, "avatar.set", r#"{"visible":false}"#);
        let halves =
            format!(r#""pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}"#, t[0].1[1], t[1].1[3]);
        let z = id_of(&run(&mut s, "zipper.add", &format!(r#"{{{halves},"slider":0}}"#)), "zipper");
        let edge = |s: &Session| exact(s, p, v2(99.99, 0.0));
        // Not frozen, the two pieces fall.
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        assert!(edge(&s).y < 1100.0 - 20.0, "{:?}", edge(&s));
        run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"frozen":true}}"#));
        let start = edge(&s);
        run(&mut s, "sim.step", r#"{"frames":120}"#);
        assert!(edge(&s).distance(start) < 0.5, "{:?} {start:?}", edge(&s));
        // Slider, puller and stoppers: each, when hidden, takes something away from what is drawn.
        let drawn = |s: &mut Session| -> usize {
            s.trim_parts(false).iter().filter(|x| x.kind == "zipper").map(|x| x.surface.positions.len()).sum()
        };
        run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"slider":0.5}}"#));
        let mut before = drawn(&mut s);
        for name in ["hide_slider", "hide_puller", "hide_stoppers"] {
            run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"{name}":true}}"#));
            let now = drawn(&mut s);
            assert!(now < before, "{name}: {now} of {before}");
            before = now;
        }
        assert_eq!(s.doc().trims.zippers[0].hide, [true; 3]);
        // A file that says it in another way is refused with its place.
        let text = s.project_text();
        let at = text.find(r#""hide""#).unwrap();
        let end = at + text[at..].find(']').unwrap() + 1;
        let text = format!(r#"{}"hide":[true]{}"#, &text[..at], &text[end..]);
        let wrong = cc_core::project::read(&text).unwrap_err().to_string();
        assert!(wrong.contains("hide"), "{wrong}");
    }

    /// The points of a binding or a piping that is cloth, in the room.
    fn strip(s: &Session, id: Id) -> Vec<Vec3> {
        let cloth = s.cloth().unwrap();
        let piece = cloth.pieces.iter().find(|p| p.pattern == id).expect("it is not cloth");
        let range = piece.first_point as usize..(piece.first_point + piece.point_count) as usize;
        cloth.positions_mm()[range].to_vec()
    }

    fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
        points.iter().fold((points[0], points[0]), |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }

    #[test]
    fn a_binding_is_a_strip_of_cloth_round_its_edge() {
        let (mut s, t) = fronts();
        let (p, e) = (t[0].0, t[0].1.clone());
        let add = format!(r#"{{"pattern":{p},"point":{},"width":10}}"#, e[0]);
        let b = id_of(&run(&mut s, "binding.add", &add), "binding");
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        // Along the bottom (y 950 in the room, z 700): 10 mm up the piece on both sides of it.
        let (lo, hi) = bounds(&strip(&s, b));
        assert!((hi.x - lo.x - 200.0).abs() < 1.0, "{lo:?} {hi:?}");
        assert!((hi.y - 960.0).abs() < 1.5 && lo.y > 946.0 && lo.y < 950.5, "{lo:?} {hi:?}");
        assert!(lo.z < 699.5 && hi.z > 700.5 && hi.z - lo.z < 5.0, "{lo:?} {hi:?}");
        // Drawn as cloth, of its fabric, and not again as a trim.
        assert!(seen(&mut s, "binding", b).is_none());
        let drawn = s.drawn_cloth().unwrap();
        assert!(drawn.runs.iter().any(|r| r.pattern == b && r.fabric == s.doc().fabrics[0].id));
        run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"length_mm":150,"grain":0}}"#));
        assert_eq!(s.doc().trims.bindings[0].grain, 0.0);
        assert!((s.doc().trims.bindings[0].length - 0.75).abs() < 1e-3);
        fails(&mut s, "binding.update", &format!(r#"{{"binding":{b},"length_mm":50}}"#));
        fails(&mut s, "binding.update", &format!(r#"{{"binding":{b},"length":300}}"#));
        run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"length":100}}"#));
        // A gap kept from it: the two halves stand further off the piece.
        let thick = |s: &mut Session, gap: f32| {
            run(s, "binding.update", &format!(r#"{{"binding":{b},"gap":{gap}}}"#));
            run(s, "binding.reset", &format!(r#"{{"binding":{b}}}"#));
            run(s, "sim.step", r#"{"frames":60}"#);
            // Its two halves, five rows to a column: how far apart the first and the last are.
            let points = strip(s, b);
            let apart: Vec<f32> = points.chunks(5).map(|c| c[0].distance(c[4])).collect();
            apart.iter().sum::<f32>() / apart.len() as f32
        };
        let (thin, wide) = (thick(&mut s, 0.0), thick(&mut s, 4.0));
        // Each half stands off the piece by half the two thicknesses and a millimetre, and the gap.
        assert!(thin < 4.5 && (wide - thin - 8.0).abs() < 2.0, "{thin} {wide}");
        let middle = exact(&s, p, v2(0.0, 0.0));
        // Off, it is drawn along the edge and is no cloth; on again, it is.
        run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"active":false}}"#));
        assert!(s.cloth().unwrap().pieces.iter().all(|x| x.pattern != b));
        assert!(seen(&mut s, "binding", b).is_some());
        fails(&mut s, "binding.reset", &format!(r#"{{"binding":{b}}}"#));
        fails(&mut s, "binding.reset", r#"{"binding":999}"#);
        run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"active":true}}"#));
        // The piece kept where it was all along: only the binding is laid anew, on it.
        assert!(exact(&s, p, v2(0.0, 0.0)).distance(middle) < 0.5);
        let (lo, hi) = bounds(&strip(&s, b));
        assert!(lo.y > 946.0 && hi.y < 965.0, "{lo:?} {hi:?}");
    }

    #[test]
    fn a_binding_cut_short_gathers_its_edge() {
        // A square hung by its top corners, with no weight, a binding on its hem: how long the hem is.
        let hem = |length: f32| {
            let (mut s, t) = fronts();
            let (p, e) = (t[0].0, t[0].1.clone());
            for x in [-100, 100] {
                run(&mut s, "pin.add", &format!(r#"{{"pattern":{p},"x":{x},"y":150}}"#));
            }
            let b = id_of(
                &run(&mut s, "binding.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, e[0])),
                "binding",
            );
            run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"length":{length}}}"#));
            run(&mut s, "sim.step", r#"{"frames":240}"#);
            let at = |x: f32| exact(&s, p, v2(x, -150.0));
            (0..10).map(|k| at(-100.0 + 20.0 * k as f32).distance(at(-80.0 + 20.0 * k as f32))).sum::<f32>()
        };
        let (whole, short, long) = (hem(100.0), hem(80.0), hem(120.0));
        assert!((whole - 200.0).abs() < 2.0, "{whole}");
        assert!((short - 160.0).abs() < 6.0, "cut at 80 %: {short} mm");
        assert!(long > 210.0, "cut at 120 %: {long} mm");
    }

    #[test]
    fn a_frozen_binding_stays_and_a_free_one_falls_with_its_piece() {
        for solver in ["looma", "repackshot"] {
            let (mut s, t) = fronts();
            let (p, e) = (t[0].0, t[0].1.clone());
            run(&mut s, "sim.settings", &format!(r#"{{"gravity":9.8,"solver":"{solver}"}}"#));
            run(&mut s, "avatar.set", r#"{"visible":false}"#);
            let b = id_of(
                &run(&mut s, "binding.add", &format!(r#"{{"pattern":{p},"point":{}}}"#, e[0])),
                "binding",
            );
            run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"frozen":true}}"#));
            run(&mut s, "sim.step", r#"{"frames":2}"#);
            let before = strip(&s, b);
            run(&mut s, "sim.step", r#"{"frames":60}"#);
            let moved = strip(&s, b).iter().zip(&before).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
            assert!(moved < 0.01, "{solver}: frozen, it moved {moved} mm");
            // The piece hangs from it.
            let hem = exact(&s, p, v2(0.0, -150.0));
            let near = before.iter().map(|q| q.distance(hem)).fold(f32::INFINITY, f32::min);
            assert!(near < 4.0, "{solver}: the hem is {near} mm from its binding");
            run(&mut s, "binding.update", &format!(r#"{{"binding":{b},"frozen":false}}"#));
            // A third of a second of falling: the hem meets the floor at half a second, nearly 4 m/s, and how
            // cloth settles after that is chaos the binding has no part in (two plain pieces fail to settle
            // there once in twenty sizes of mesh, with or without one).
            run(&mut s, "sim.step", r#"{"frames":20}"#);
            let (lo, _) = bounds(&strip(&s, b));
            assert!(lo.y < before[2].y - 20.0, "{solver}: free, it falls: {}", lo.y);
            // Still sewn on as it falls: its middle row on the edge.
            let fold = exact(&s, p, v2(0.0, -150.0));
            let near = strip(&s, b).iter().map(|q| q.distance(fold)).fold(f32::INFINITY, f32::min);
            assert!(near < 2.0, "{solver}: {near} mm from the edge");
        }
    }

    #[test]
    fn a_piping_is_a_tube_of_its_fabric_on_its_edge() {
        let (mut s, t) = fronts();
        let (p, e) = (t[0].0, t[0].1.clone());
        let red = id_of(&run(&mut s, "fabric.add", r##"{"preset":"satin"}"##), "fabric");
        let add = format!(r#"{{"pattern":{p},"point":{},"width":6,"fabric":{red}}}"#, e[2]);
        let cord = id_of(&run(&mut s, "piping.add", &add), "piping");
        run(&mut s, "sim.step", r#"{"frames":60}"#);
        // Along the top (y 1250): a round cord 6 mm thick just beyond the edge.
        let (lo, hi) = bounds(&strip(&s, cord));
        assert!((hi.x - lo.x - 200.0).abs() < 1.0, "{lo:?} {hi:?}");
        assert!((hi.y - 1256.0).abs() < 1.2 && (lo.y - 1250.0).abs() < 1.2, "{lo:?} {hi:?}");
        assert!((hi.z - lo.z - 6.0).abs() < 1.2, "{lo:?} {hi:?}");
        let drawn = s.drawn_cloth().unwrap();
        assert!(drawn.runs.iter().any(|r| r.pattern == cord && r.fabric == red));
        assert!(seen(&mut s, "piping", cord).is_none());
        // Hidden on its own or with every piping, it is not drawn but still there.
        for hide in [format!(r#"{{"piping":{cord},"hidden":true}}"#), String::new()] {
            if hide.is_empty() {
                run(&mut s, "piping.show-all", "{}");
                run(&mut s, "trims.show", r#"{"what":"piping","visible":false}"#);
            } else {
                run(&mut s, "piping.update", &hide);
            }
            assert!(s.drawn_cloth().unwrap().runs.iter().all(|r| r.pattern != cord));
            assert!(!strip(&s, cord).is_empty());
        }
        run(&mut s, "trims.show", r#"{"what":"piping","visible":true}"#);
        // Pulled out of shape and laid again, every one of them.
        run(&mut s, "sim.grab", r#"{"ox":0,"oy":1253,"oz":3000,"dx":0,"dy":0,"dz":-1}"#);
        run(&mut s, "sim.drag", r#"{"x":0,"y":1320,"z":760}"#);
        run(&mut s, "sim.step", r#"{"frames":30}"#);
        run(&mut s, "sim.release", "{}");
        assert!(bounds(&strip(&s, cord)).1.y > 1270.0);
        let laid = run(&mut s, "piping.refresh", "{}");
        assert_eq!(laid.get("laid").and_then(Json::as_u32), Some(1));
        let (_, hi) = bounds(&strip(&s, cord));
        let edge = exact(&s, p, v2(0.0, 149.99));
        assert!(hi.y < edge.y.max(1250.0) + 30.0, "{hi:?} {edge:?}");
        // A frozen one stays as it is; one that is off is no cloth.
        run(&mut s, "piping.update", &format!(r#"{{"piping":{cord},"frozen":true}}"#));
        let before = strip(&s, cord);
        run(&mut s, "sim.step", r#"{"frames":20}"#);
        assert!(strip(&s, cord).iter().zip(&before).all(|(a, b)| a.distance(*b) < 0.01));
        run(&mut s, "piping.update", &format!(r#"{{"piping":{cord},"active":false}}"#));
        assert!(s.cloth().unwrap().pieces.iter().all(|x| x.pattern != cord));
        fails(&mut s, "piping.refresh", "{}");
    }

    #[test]
    fn a_zippers_hardware_weighs_and_its_parts_have_names() {
        // Two pieces hung by their tops, zipped closed: how low the middle of the zipper hangs.
        let low = |grams: f32| {
            let (mut s, t) = fronts();
            let (p, q) = (t[0].0, t[1].0);
            run(&mut s, "sim.settings", r#"{"gravity":9.8}"#);
            run(&mut s, "avatar.set", r#"{"visible":false}"#);
            for (piece, x) in [(p, -100), (q, 100)] {
                run(&mut s, "pin.add", &format!(r#"{{"pattern":{piece},"x":{x},"y":150}}"#));
            }
            let halves =
                format!(r#""pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}"#, t[0].1[1], t[1].1[3]);
            run(&mut s, "zipper.add", &format!(r#"{{{halves},"slider":0.5}}"#));
            let w = format!(r#"{{"slider_weight":{grams},"puller_weight":{grams},"stopper_weight":2}}"#);
            run(&mut s, "zipper-style.update", &w);
            run(&mut s, "sim.step", r#"{"frames":240}"#);
            exact(&s, p, v2(99.99, 0.0)).y
        };
        let (light, heavy) = (low(0.0), low(40.0));
        assert!(heavy < light - 2.0 && heavy > light - 80.0, "{light} {heavy}");
        let (mut s, _) = fronts();
        let names = r#"{"tape_name":"Tape A","teeth_name":"Coil","slider_name":"Auto lock","puller_name":"Tab","stopper_name":"Stop"}"#;
        run(&mut s, "zipper-style.update", names);
        assert_eq!(s.doc().trims.zip_styles[0].parts[2], "Auto lock");
        fails(&mut s, "zipper-style.update", r#"{"slider_weight":-1}"#);
        let text = s.project_text();
        let at = text.find(r#""parts""#).unwrap();
        let end = at + text[at..].find(']').unwrap() + 1;
        let wrong = format!(r#"{}"parts":["x"]{}"#, &text[..at], &text[end..]);
        assert!(cc_core::project::read(&wrong).unwrap_err().to_string().contains("parts"));
    }

    #[test]
    fn a_zipper_is_lengthened_at_either_end() {
        let (mut s, t) = fronts();
        let (p, q) = (t[0].0, t[1].0);
        let halves =
            format!(r#""pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}"#, t[0].1[1], t[1].1[3]);
        let z = id_of(
            &run(
                &mut s,
                "zipper.add",
                &format!(r#"{{{halves},"from_a":0.2,"to_a":0.7,"from_b":0.3,"to_b":0.8}}"#),
            ),
            "zipper",
        );
        let ends = |s: &Session| {
            let z = &s.doc().trims.zippers[0];
            let (a, b) = (z.a, z.b);
            ((a.from_at * 300.0, a.to_at * 300.0), (b.from_at * 300.0, b.to_at * 300.0))
        };
        // 150 mm, from 60 to 210 up the first edge; the second runs down its edge the other way.
        let ((a0, a1), (b0, b1)) = ends(&s);
        assert!((a0 - 60.0).abs() < 0.1 && (a1 - 210.0).abs() < 0.1 && (b1 - b0 - 150.0).abs() < 0.1);
        run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"extend":30}}"#));
        let ((a2, a3), (b2, b3)) = ends(&s);
        assert!((a2 - a0).abs() < 0.1 && (a3 - 240.0).abs() < 0.1, "{a2} {a3}");
        assert!(
            (b3 - b2 - 180.0).abs() < 0.1 && (b3 - b1).abs() < 0.1,
            "the other half grows at its far end"
        );
        run(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"extend":40,"at":"start"}}"#));
        let ((a4, _), _) = ends(&s);
        assert!((a4 - 20.0).abs() < 0.1, "{a4}");
        // Closing from the other end, that end is its start.
        run(
            &mut s,
            "zipper.update",
            &format!(r#"{{"zipper":{z},"reverse":true,"extend":-20,"at":"start"}}"#),
        );
        let ((a5, a6), _) = ends(&s);
        assert!((a5 - 20.0).abs() < 0.1 && (a6 - 220.0).abs() < 0.1, "{a5} {a6}");
        fails(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"extend":200}}"#));
        fails(&mut s, "zipper.update", &format!(r#"{{"zipper":{z},"extend":-300}}"#));
    }

    #[test]
    fn a_zipper_is_copied_to_the_mirror_pieces() {
        let (mut s, t) = fronts();
        let (p, q) = (t[0].0, t[1].0);
        // Neither piece is its own mirror image, nor the other's.
        run(&mut s, "point.move", &format!(r#"{{"pattern":{p},"point":{},"dx":30}}"#, t[0].1[3]));
        run(&mut s, "point.move", &format!(r#"{{"pattern":{q},"point":{},"dx":40}}"#, t[1].1[3]));
        let halves =
            format!(r#""pattern_a":{p},"point_a":{},"pattern_b":{q},"point_b":{}"#, t[0].1[1], t[1].1[3]);
        let z =
            id_of(&run(&mut s, "zipper.add", &format!(r#"{{{halves},"to_a":0.6,"slider":0.4}}"#)), "zipper");
        fails(&mut s, "zipper.copy-symmetric", &format!(r#"{{"zipper":{z}}}"#));
        let mut images = Vec::new();
        for piece in [p, q] {
            let made = run(&mut s, "pattern.duplicate", &format!(r#"{{"pattern":{piece},"mirror":true}}"#));
            images.push(id_of(&made, "pattern"));
        }
        let copy = id_of(&run(&mut s, "zipper.copy-symmetric", &format!(r#"{{"zipper":{z}}}"#)), "zipper");
        let (orig, made) = (s.doc().trims.zippers[0].clone(), s.doc().trims.zippers[1].clone());
        assert_eq!((made.id, made.a.pattern, made.b.pattern), (copy, images[0], images[1]));
        assert_eq!((made.slider, made.style, made.reverse), (orig.slider, orig.style, !orig.reverse));
        // As long, and where the first half was, seen in a mirror: on the image's edge, 0 to 180 up.
        let len = |r: &Run| r.length(s.doc().pattern(r.pattern).unwrap());
        assert!((len(&made.a) - len(&orig.a)).abs() < 0.1 && (len(&made.b) - len(&orig.b)).abs() < 0.1);
        let image = s.doc().pattern(images[0]).unwrap();
        let line = made.a.line(image);
        let (lo, hi) = cc_core::geom::bounds(&line);
        let shown = s.doc().pattern(p).unwrap().bounds();
        assert!((hi.y - lo.y - 180.0).abs() < 0.2 && (lo.y - shown.0.y).abs() < 0.2, "{lo:?} {hi:?}");
        assert!(
            (lo.x - image.bounds().0.x).abs() < 0.2 && (hi.x - lo.x).abs() < 0.2,
            "on its left edge: {lo:?}"
        );
        fails(&mut s, "zipper.copy-symmetric", r#"{"zipper":999}"#);
    }
}
